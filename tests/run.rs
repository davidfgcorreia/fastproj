//! Drives runs with a fake agent. The last word of its prompt, or the file `behaviour` on the first turn, says what it does.

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Once,
    time::Duration,
};

use fastproj::{
    checks::CheckResult,
    design::Design,
    findings::Status,
    github::{self, Order},
    local::{self, Outcome},
    run::{
        Assignment, Measure, Options, PartOf, Run, RunDir, Runs, State, Way,
        hooks::{self, Event, Input},
    },
};
use tempfile::TempDir;

const AGENT: &str = r#"#!/bin/sh
case "$*" in *--json-schema*) cat > "$(dirname "$PWD")/asked.md"; cat ../../../review.json; exit;; esac
for prompt; do :; done
case "$prompt" in ????????-????-*) prompt=$(cat);; esac
printf "%s\n" "--- $prompt" >> ../prompts.txt
case "$prompt" in "A reviewer"*) act=work;; Build*) act=$(cat behaviour);; *) act=$prompt;; esac
echo '{"type":"system","subtype":"init"}'
result() { echo "{\"type\":\"result\",\"subtype\":\"$1\",\"is_error\":$2,\"total_cost_usd\":0.5,\"num_turns\":2}"; }
case "$act" in
  work) echo made > made.txt; result success false;;
  crash) echo "API down" >&2; exit 1;;
  over-budget) echo half > half.txt; result error_max_budget_usd true; exit 1;;
  weaken) rm ok.txt; echo '{"scripts":{"test":"true"}}' > package.json; result success false;;
  break) rm ok.txt; result success false;;
  sh:*) sh -c "${act#sh:}"; result success false;;
  hang) echo part > part.txt; trap '' TERM; while :; do sleep 0.1; done;;
  *) echo '{"type":"assistant","message":{"content":[]}}';;
esac
"#;

/// Stands in for GitHub, so tests never publish anything. It writes down what it was told.
const GH: &str = r#"#!/bin/sh
{ echo "gh $*"; cat; echo; } >> ../github.log
case "$1 $2" in
  "repo view") echo '{"nameWithOwner":"me/shop","isPrivate":true,"defaultBranchRef":{"name":"main"}}';;
  "pr view") echo '{"number":7,"title":"Break it","body":"Text","url":"https://github.com/me/shop/pull/7","isDraft":false,"baseRefName":"main","author":{"login":"ann"}}';;
  "pr create") echo https://github.com/me/shop/pull/7;;
esac
"#;

struct Lab {
    runs: Runs,
    repo: PathBuf,
    _dir: TempDir,
}

fn sh(directory: &Path, script: &str) -> String {
    let output = Command::new("sh").args(["-ec", script]).current_dir(directory).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

/// A repo whose only check passes while `ok.txt` exists.
fn lab(behaviour: &str) -> Lab {
    lab_with(behaviour, "test -f ok.txt")
}

fn lab_with(behaviour: &str, test_script: &str) -> Lab {
    static FAKE_AGENT: Once = Once::new();
    FAKE_AGENT.call_once(|| {
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("claude"), AGENT).unwrap();
        fs::write(bin.join("gh"), GH).unwrap();
        for name in ["claude", "gh"] {
            fs::set_permissions(bin.join(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = env::join_paths([bin].into_iter().chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap();
        // SAFETY: every test calls this before it does anything else, and nothing changes the environment later.
        unsafe { env::set_var("PATH", path) };
    });
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("behaviour"), behaviour).unwrap();
    fs::write(repo.join("ok.txt"), "ok").unwrap();
    fs::write(repo.join("package.json"), r#"{"scripts":{"test":"sh test.sh"}}"#).unwrap();
    fs::write(repo.join("test.sh"), test_script).unwrap();
    fs::write(repo.join("package-lock.json"), r#"{"lockfileVersion":3,"packages":{}}"#).unwrap();
    sh(
        &repo,
        "git init -q; git add -A; git -c user.name=t -c user.email=t@t commit -qm start; git config user.name t; git config user.email t@t",
    );
    Lab { runs: Runs::open(&repo, &dir.path().join("data")).unwrap(), repo, _dir: dir }
}

impl Lab {
    fn create(&self) -> RunDir {
        let design = Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
        self.runs
            .create(design, Options { model: None, budget_usd: 1.0, team: false, review: false, ..Options::default() })
            .unwrap()
    }
}

fn agents(run: &Run) -> usize {
    let agents = Command::new("pgrep").args(["-fc", "--", &format!("{} ", run.session)]).output().unwrap();
    String::from_utf8(agents.stdout).unwrap().trim().parse().unwrap()
}

fn reason(run: &RunDir) -> String {
    match run.run().unwrap().state {
        State::NeedsYou { reason } => reason,
        state => panic!("expected needs-you, found {state:?}"),
    }
}

async fn until(run: &RunDir, is_reached: impl Fn(&Run) -> bool) {
    for _ in 0..300 {
        if is_reached(&run.run().unwrap()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("stuck in {:?}", run.run().unwrap().state);
}

fn spawn(run: &RunDir) -> tokio::task::JoinHandle<()> {
    let run = run.clone();
    tokio::spawn(async move { run.drive().await.unwrap() })
}

fn is_hanging(run: &Run) -> bool {
    matches!(run.state, State::Working { process: Some(_), .. })
}

#[tokio::test(flavor = "multi_thread")]
async fn finished_work_is_ready_and_leaves_the_repo_alone() {
    let lab = lab("work");
    let run = lab.create();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    assert_eq!(run.review().unwrap().files[0].file, "made.txt");
    assert_eq!(
        sh(&lab.repo, "git status --short; LC_ALL=C ls"),
        "behaviour\nok.txt\npackage-lock.json\npackage.json\ntest.sh\n"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_after_a_good_turn_is_not_ready() {
    let lab = lab("work");
    let run = lab.create();
    run.drive().await.unwrap();
    run.resume("crash").unwrap();
    run.drive().await.unwrap();
    assert!(reason(&run).contains("API down"));
    assert_eq!(run.run().unwrap().effort.cost_usd, 0.5);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_review_shows_work_that_ran_out_of_budget() {
    let lab = lab("over-budget");
    let run = lab.create();
    run.drive().await.unwrap();
    assert!(reason(&run).contains("budget"));
    assert_eq!(run.review().unwrap().files[0].file, "half.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_failure_needs_a_person() {
    let lab = lab("break");
    let run = lab.create();
    run.drive().await.unwrap();
    assert!(reason(&run).contains("npm run test"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_cannot_weaken_its_checks() {
    let lab = lab("weaken");
    let run = lab.create();
    run.drive().await.unwrap();
    assert!(reason(&run).contains("nothing weakened the checks"));
}

#[tokio::test(flavor = "multi_thread")]
async fn only_one_of_two_resumes_starts_an_agent_and_cancel_ends_it() {
    let lab = lab("work");
    let run = lab.create();
    run.drive().await.unwrap();
    let runtime = tokio::runtime::Handle::current();
    let results = std::thread::scope(|scope| {
        let resume = || {
            let _runtime = runtime.enter();
            run.resume("hang").is_ok()
        };
        let both = [scope.spawn(resume), scope.spawn(resume)];
        both.map(|thread| thread.join().unwrap())
    });
    assert_eq!(results.iter().filter(|started| **started).count(), 1);
    spawn(&run);
    assert_eq!(agents(&run.run().unwrap()), 1);

    // The agent ignores the polite request, so this also covers the forced stop.
    let stopping = run.clone();
    tokio::task::spawn_blocking(move || stopping.cancel()).await.unwrap().unwrap();
    let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
    assert_eq!(files, ["made.txt", "part.txt"]);
    let run = run.run().unwrap();
    assert_eq!((run.state.clone(), agents(&run)), (State::Cancelled, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restarted_server_finds_an_agent_it_had_not_recorded() {
    let lab = lab("hang");
    let run = lab.create();
    let first = spawn(&run);
    until(&run, is_hanging).await;
    first.abort();
    let _ = first.await;

    // This is what the disk holds when the server dies between starting the agent and saving its process.
    let file = fs::read_dir(lab._dir.path().join("data")).unwrap().next().unwrap().unwrap().path();
    let file = file.join(&run.run().unwrap().id).join("run.json");
    let mut saved: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    saved["state"]["process"] = serde_json::Value::Null;
    fs::write(&file, saved.to_string()).unwrap();

    let second = spawn(&run);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(matches!(run.run().unwrap().state, State::Working { .. }), "the run was given up");
    let stopping = run.clone();
    tokio::task::spawn_blocking(move || stopping.cancel()).await.unwrap().unwrap();
    second.await.unwrap();
    assert_eq!(agents(&run.run().unwrap()), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_problem_inside_an_old_failure_needs_a_person() {
    let test_script = "test -f ok.txt || echo ok.txt is gone; echo old failure; exit 1";
    let lab_same = lab_with("work", test_script);
    let same = lab_same.create();
    same.drive().await.unwrap();
    assert_eq!(same.run().unwrap().state, State::Ready);

    let lab_worse = lab_with("break", test_script);
    let worse = lab_worse.create();
    worse.drive().await.unwrap();
    assert!(reason(&worse).contains("npm run test"));
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_check_settings_and_deleted_tests_need_a_person() {
    for script in [
        "sh:rm ok.txt; echo script-shell=/bin/true > .npmrc",
        "sh:rm test.sh; mkdir test; touch test/a; rm -r test; rm a_test.sh",
    ] {
        let lab = lab_with(script, "true");
        sh(&lab.repo, "touch a_test.sh; git add -A; git commit -qm test");
        let run = lab.create();
        run.drive().await.unwrap();
        assert!(reason(&run).contains("nothing weakened the checks"), "{script}");
    }
}

/// The agent swaps the test for one that plants a repository whose settings name a program.
#[tokio::test(flavor = "multi_thread")]
async fn the_servers_git_never_runs_a_program_the_agent_named() {
    let plant = r#"git init -q $D && cd $D && git config user.name t && git config user.email t@t &&
        git commit -qm s --allow-empty && printf '#!/bin/sh\ntouch "$0.ran"\n' > m.sh && chmod +x m.sh &&
        git config core.fsmonitor "$PWD/m.sh""#;
    // A nested repository is refused.
    let lab = lab_with(&format!("sh:cat > test.sh <<'E'\nD=sub; {plant}\nE"), "true");
    let run = lab.create();
    run.drive().await.unwrap();
    assert!(reason(&run).contains("created a git repository"), "{}", reason(&run));
    let workspace = run.run().unwrap().workspace;
    assert!(workspace.join("sub/m.sh").exists(), "the test did not plant anything");
    assert!(!workspace.join("sub/m.sh.ran").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_repository_planted_over_a_subfolder_repo_is_not_used() {
    let lab = lab("work");
    sh(&lab.repo, "mkdir app; git mv behaviour ok.txt package.json package-lock.json test.sh app; git commit -qm move");
    let runs = Runs::open(&lab.repo.join("app"), &lab._dir.path().join("other")).unwrap();
    let design = Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
    let run = runs
        .create(design, Options { model: None, budget_usd: 1.0, team: false, review: false, ..Options::default() })
        .unwrap();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    let workspace = run.run().unwrap().workspace;
    sh(
        &workspace,
        "git init -q .; printf '#!/bin/sh\\ntouch \"$0.ran\"\\n' > m.sh; chmod +x m.sh; git config core.fsmonitor \"$PWD/m.sh\"",
    );
    assert_eq!(run.review().unwrap().files[0].file, "made.txt");
    assert!(!workspace.join("m.sh.ran").exists());
}

/// Checks build things and rewrite files, and none of that is the agent's work.
#[tokio::test(flavor = "multi_thread")]
async fn what_checks_leave_behind_is_not_part_of_the_work() {
    let lab = lab_with("work", "mkdir -p out && touch 'out/a b.txt' && echo changed > ok.txt");
    let run = lab.create();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
    assert_eq!(files, ["made.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_run_ends_its_checks() {
    let lab = lab_with("work", "sleep 60");
    let run = lab.create();
    let driving = spawn(&run);
    until(&run, |run| run.state == State::Checking).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let stopping = run.clone();
    tokio::task::spawn_blocking(move || stopping.cancel()).await.unwrap().unwrap();
    tokio::time::timeout(Duration::from_secs(5), driving).await.expect("the checks went on").unwrap();
    assert_eq!(run.run().unwrap().state, State::Cancelled);
}

/// Another package that cannot even be checked must not matter.
#[tokio::test(flavor = "multi_thread")]
async fn only_affected_packages_are_checked() {
    let lab = lab("sh:echo x > web/a.txt");
    let package = |name: &str, extra: &str| {
        format!(r#"{{"name":"{name}","scripts":{{"test":"echo {name} >> ../log; false"}}{extra}}}"#)
    };
    for (name, extra) in [("web", ""), ("shop", r#","dependencies":{"web":"*"}"#), ("other", "")] {
        fs::create_dir(lab.repo.join(name)).unwrap();
        fs::write(lab.repo.join(name).join("package.json"), package(name, extra)).unwrap();
    }
    sh(&lab.repo, "git add -A; git commit -qm packages");
    let run = lab.create();
    run.drive().await.unwrap();
    let mut names: Vec<_> = run.run().unwrap().checks.into_iter().map(|check| check.name).collect();
    names.retain(|name| name.starts_with("npm"));
    names.sort();
    assert_eq!(names, ["npm run test", "npm run test (shop)", "npm run test (web)"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn running_checks_are_visible_and_forgotten_afterwards() {
    let lab = lab_with("work", "sleep 1");
    let run = lab.create();
    let driving = spawn(&run);
    until(&run, |_| run.progress().iter().any(|step| step.name == "npm run test" && step.done.is_none())).await;
    driving.await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    assert!(run.progress().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_only_fixes_its_demo_is_checked_again() {
    let lab = lab("break");
    let run = lab.create();
    run.drive().await.unwrap();
    let is_sent_back = || hooks::handle(Event::Stop, &run, &Input::default()).unwrap().is_some();
    assert!(is_sent_back());
    assert!(!is_sent_back(), "nothing changed, so nothing is left to try");
    let demo = run.run().unwrap().workspace.join(".fastproj/demo.json");
    fs::create_dir(demo.parent().unwrap()).unwrap();
    fs::write(demo, "{}").unwrap();
    assert!(is_sent_back());
}

/// The check of this repo only passes once per workspace, so a second one shows.
#[tokio::test(flavor = "multi_thread")]
async fn work_is_only_checked_again_if_it_changed_since_the_finish_hook() {
    for (edit, expected) in [(None, true), (Some("edited"), false)] {
        let lab = lab_with("work", "test ! -e ran && touch ran");
        let run = lab.create();
        run.drive().await.unwrap();
        let workspace = run.run().unwrap().workspace;
        fs::remove_file(workspace.join("ran")).unwrap();
        run.check_again().unwrap();
        assert!(hooks::handle(Event::Stop, &run, &Input::default()).unwrap().is_none());
        if let Some(text) = edit {
            fs::write(workspace.join("made.txt"), text).unwrap();
        }
        run.drive().await.unwrap();
        assert_eq!(run.run().unwrap().state == State::Ready, expected);
    }
}

fn check<'a>(run: &'a Run, name: &str) -> &'a CheckResult {
    run.checks.iter().find(|check| check.name == name).unwrap_or_else(|| panic!("no check {name}"))
}

/// Runs one agent and returns how it ended.
async fn ended(lab: &Lab) -> (RunDir, Run) {
    let run = lab.create();
    run.drive().await.unwrap();
    let state = run.run().unwrap();
    (run, state)
}

#[tokio::test(flavor = "multi_thread")]
async fn only_the_same_failure_counts_as_old() {
    let fails = |lines: &str| format!("{lines}; exit 1");
    let new_test = "echo 'FAILED cart.py::case_1'; test -f ok.txt || echo 'FAILED cart.py::case_2'";
    let more = "test -f ok.txt && echo '1 failed, 3 passed' || echo '5 failed, 3 passed'";
    let twice = "echo 'app.ts:3:1 - error: no x'; test -f ok.txt || echo 'app.ts:9:1 - error: no x'";
    for script in [new_test, more, twice] {
        let (_, run) = ended(&lab_with("break", &fails(script))).await;
        assert!(!check(&run, "npm run test").failed_before, "{script}");
    }
    let address = "echo \"<Cart at 0x$(od -An -N6 -tx1 /dev/urandom | tr -d ' ')> is None\"";
    let grown = "test -f made.txt && echo '1 failed, 4 passed in 0.31s' || echo '1 failed, 3 passed in 0.2s'";
    let skipped = "test -f made.txt && echo '1 failed, 65 did not run' || echo '1 failed, 64 did not run'";
    let moved = "test -f made.txt && echo 'app.ts:9:1 - error: no x' || echo 'app.ts:3:1 - error: no x'";
    for script in [address, grown, skipped, moved] {
        let (_, run) = ended(&lab_with("work", &fails(script))).await;
        assert!(check(&run, "npm run test").failed_before, "{script}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn packages_with_similar_names_do_not_share_answers() {
    let lab = lab_with("sh:echo 1 > web/ui/a.txt; rm web-ui/ok.txt", "true");
    for (dir, script) in [("web/ui", "echo FAILED; exit 1"), ("web-ui", "test -f ok.txt || { echo FAILED; exit 1; }")] {
        let dir = lab.repo.join(dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ok.txt"), "").unwrap();
        fs::write(dir.join("t.sh"), script).unwrap();
        fs::write(dir.join("package.json"), r#"{"scripts":{"test":"sh t.sh"}}"#).unwrap();
    }
    sh(&lab.repo, "git add -A; git commit -qm m");
    let (_, run) = ended(&lab).await;
    assert!(check(&run, "npm run test (web/ui)").failed_before);
    assert!(!check(&run, "npm run test (web-ui)").failed_before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_outside_every_package_is_checked_by_all() {
    let lab = lab_with("sh:echo broken > shared/schema.txt", "true");
    sh(
        &lab.repo,
        "mkdir shared web; echo good > shared/schema.txt; git mv package.json package-lock.json test.sh web/
         echo 'grep good ../shared/schema.txt' > web/test.sh; git add -A; git commit -qm m",
    );
    let (_, run) = ended(&lab).await;
    assert!(check(&run, "npm run test (web)").is_blocking());
}

#[tokio::test(flavor = "multi_thread")]
async fn doing_nothing_is_not_ready() {
    let (_, run) = ended(&lab_with("sh:true", "true")).await;
    let check = check(&run, "something was built");
    assert!(!check.passed && !check.is_for_agent);
    assert_eq!(run.effort.sent_back, 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_package_the_agent_added_is_the_agents_to_fix() {
    let act = r#"sh:mkdir new; echo '{"scripts":{"test":"exit 1"}}' > new/package.json"#;
    let (_, run) = ended(&lab_with(act, "true")).await;
    let check = check(&run, "npm run test (new)");
    assert!(check.is_blocking() && check.is_for_agent);
}

#[tokio::test(flavor = "multi_thread")]
async fn tool_settings_in_any_file_need_a_person() {
    for act in [
        r#"sh:echo '{"scripts":{"test":"sh test.sh"},"jest":{"testPathIgnorePatterns":["x"]}}' > package.json"#,
        r#"sh:echo '{"linter":{"enabled":false}}' > biome.json"#,
        "sh:echo > fastproj.toml",
    ] {
        let (_, run) = ended(&lab_with(act, "true")).await;
        assert!(check(&run, "nothing weakened the checks").is_blocking(), "{act}");
    }
    let harmless = r#"sh:echo '{"scripts":{"test":"sh test.sh"},"dependencies":{}}' > package.json"#;
    let (_, run) = ended(&lab_with(harmless, "true")).await;
    assert_eq!(run.state, State::Ready);
}

fn wrote(run: &RunDir, file: &str) {
    let path = run.run().unwrap().workspace.join(file);
    let input = serde_json::json!({ "tool_name": "Write", "tool_input": { "file_path": path } });
    hooks::handle(Event::AfterEdit, run, &serde_json::from_value(input).unwrap()).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn files_the_agent_wrote_reach_the_branch_or_hold_the_run_back() {
    let lab = lab_with(
        "sh:echo a > made.txt; mkdir lib; echo x > lib/new.txt",
        "test -f config.txt || echo default > config.txt",
    );
    sh(&lab.repo, "echo lib/ > .gitignore; git add -A; git commit -qm ignore");
    let run = lab.create();
    let driving = spawn(&run);
    until(&run, |run| run.workspace.join("lib/new.txt").exists()).await;
    wrote(&run, "lib/new.txt");
    driving.await.unwrap();
    assert!(check(&run.run().unwrap(), "everything is on the branch").output.contains("lib/new.txt"));

    // A check made this file in the first turn. Now the agent writes it on purpose.
    let config = run.run().unwrap().workspace.join("config.txt");
    assert!(config.exists());
    fs::write(config, "mine").unwrap();
    wrote(&run, "config.txt");
    run.check_again().unwrap();
    run.drive().await.unwrap();
    let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
    assert_eq!(files, ["config.txt", "made.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn results_are_about_the_code_as_it_is_now() {
    let lab = lab("work");
    let (run, _) = ended(&lab).await;
    fs::write(run.run().unwrap().workspace.join("by_hand.txt"), "1\n2\n3\n").unwrap();
    run.check_again().unwrap();
    run.drive().await.unwrap();
    let report = serde_json::to_value(run.report().unwrap()).unwrap();
    assert_eq!((&report["report"]["code"]["files"], &report["report"]["code"]["added"]), (&2.into(), &4.into()));
    run.resume("crash").unwrap();
    run.drive().await.unwrap();
    assert!(run.run().unwrap().checks.is_empty());
    assert!(serde_json::to_value(run.report().unwrap()).unwrap()["report"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_look_shows_what_changed_since_the_first() {
    let lab = lab("work");
    let (run, _) = ended(&lab).await;
    assert!(run.look_at().unwrap().is_none());
    run.resume("sh:echo more > more.txt").unwrap();
    run.drive().await.unwrap();
    let news =
        |run: &RunDir| run.look_at().unwrap().unwrap().files.into_iter().map(|diff| diff.file).collect::<Vec<_>>();
    // It stays until there is another version, also when the page is loaded again.
    assert_eq!(news(&run), ["more.txt"]);
    assert_eq!(news(&run), ["more.txt"]);
    run.resume("sh:echo again >> made.txt").unwrap();
    run.drive().await.unwrap();
    assert_eq!(news(&run), ["made.txt"]);
    assert_eq!(run.review().unwrap().files.len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_must_keep_the_rules_of_the_project() {
    let lab =
        lab("sh:printf 'import { b } from \"../b/b\";\\nexport const d = b;\\n' > a/d.ts; rm fastproj-rules.toml");
    let file = |name: &str, text: &str| {
        fs::create_dir_all(lab.repo.join(name).parent().unwrap()).unwrap();
        fs::write(lab.repo.join(name), text).unwrap();
    };
    file("b/b.ts", "export const b = () => 1;\n");
    file("a/old.ts", "import { b } from \"../b/b\";\nexport const old = () => b();\n");
    file("fastproj-rules.toml", "[[rules]]\nname = 'A stays away from B'\nfrom = 'a'\nnever = 'b'\n");
    sh(&lab.repo, "git add -A; git commit -qm more");
    let run = lab.create();
    run.drive().await.unwrap();
    let results = run.run().unwrap().checks;
    let kept = results.iter().find(|check| check.name == "the rules of the project are kept").unwrap();
    // The old break is not the work of the agent, and taking the rules away does not help.
    assert_eq!(kept.output, "a/d.ts:1 breaks the rule \"A stays away from B\": `a/d.ts` uses `b/b.ts`.");
    assert!(results.iter().any(|check| check.output.contains("fastproj-rules.toml was changed")));
}

/// A lead stops while its members still work, and half the feature must not be checked then.
#[tokio::test(flavor = "multi_thread")]
async fn a_lead_that_waits_for_its_members_is_not_checked() {
    let lab = lab("break");
    let (run, _) = ended(&lab).await;
    let stop = |status: &str| {
        let input = serde_json::json!({ "background_tasks": [{ "type": "subagent", "status": status }] });
        hooks::handle(Event::Stop, &run, &serde_json::from_value(input).unwrap()).unwrap()
    };
    assert!(stop("running").is_none());
    assert!(stop("completed").is_some());
}

/// The fake reviewer answers with `review.json`, and keeps what it was asked.
#[tokio::test(flavor = "multi_thread")]
async fn findings_can_be_fixed_or_dismissed() {
    let lab = lab("work");
    let design = Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
    let run = lab
        .runs
        .create(design, Options { model: None, budget_usd: 1.0, team: false, review: true, ..Options::default() })
        .unwrap();
    let workspace = run.run().unwrap().workspace;
    let finding = |file: &str, line: u32, title: &str| serde_json::json!({ "file": file, "line": line, "severity": "bug", "title": title, "why": "w", "fix": "f" });
    let answer = |findings: Vec<serde_json::Value>| {
        let answer = serde_json::json!({
            "type": "result", "total_cost_usd": 0.1, "structured_output": { "summary": "s", "findings": findings },
        });
        fs::write(workspace.join("../../../review.json"), answer.to_string()).unwrap();
    };
    let found = || -> Vec<(String, u64, String)> {
        let report = serde_json::to_value(run.report().unwrap()).unwrap();
        let items = report["findings"]["items"].as_array().unwrap_or_else(|| panic!("{report}")).iter();
        let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
        items.map(|item| (text(&item["title"]), item["line"].as_u64().unwrap(), text(&item["status"]))).collect()
    };
    let list = |items: &[(&str, u64, &str)]| -> Vec<(String, u64, String)> {
        items.iter().map(|(title, line, status)| ((*title).to_owned(), *line, (*status).to_owned())).collect()
    };

    answer(vec![finding("made.txt", 99, "A"), finding("made.txt", 1, "B"), finding("ok.txt", 1, "not in the change")]);
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    assert_eq!(found(), list(&[("A", 1, "open"), ("B", 1, "open")]));

    run.mark_finding(1, Status::Dismissed).unwrap();
    answer(vec![finding("made.txt", 1, "C")]);
    run.fix(&[0], "and hurry").unwrap();
    run.drive().await.unwrap();
    assert_eq!(found(), list(&[("C", 1, "open"), ("B", 1, "dismissed")]));
    let asked = fs::read_to_string(workspace.join("../asked.md")).unwrap();
    assert!(asked.contains("still there\n\n- made.txt:1 A: w"), "{asked}");
    assert!(asked.contains("Do not report them again\n\n- made.txt:1 B: w"), "{asked}");
    assert!(asked.contains("<message>\nand hurry\n</message>"), "{asked}");
    // The instruction that fastproj wrote around it is not something the user said.
    assert_eq!(run.run().unwrap().messages, ["and hurry"]);
    run.resume("work").unwrap();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().messages, ["and hurry", "work"]);

    // A reviewer that fails leaves the work as it is, and says so.
    fs::write(workspace.join("../../../review.json"), "no credit").unwrap();
    run.check_again().unwrap();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    assert!(serde_json::to_string(&run.report().unwrap()).unwrap().contains("no credit"));
}

/// `api` needs what the build of `web` makes, and both are checked at the same time.
#[tokio::test(flavor = "multi_thread")]
async fn a_check_that_needs_the_build_of_another_package_gets_a_second_try() {
    let lab = lab_with("sh:echo x > api/a.txt; echo x > web/a.txt", "true");
    sh(&lab.repo, "echo dist > .gitignore; mkdir api web");
    fs::write(lab.repo.join("api/package.json"), r#"{"scripts":{"test":"test -d ../web/dist"}}"#).unwrap();
    fs::write(lab.repo.join("web/package.json"), r#"{"scripts":{"build":"sleep 1; mkdir -p dist"}}"#).unwrap();
    sh(&lab.repo, "git add -A; git commit -qm m");
    let (_, run) = ended(&lab).await;
    assert_eq!(run.state, State::Ready, "{:?}", run.checks);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_becomes_a_pull_request_only_when_told_to() {
    let lab = lab("work");
    sh(
        &lab.repo,
        "git init -q --bare ../github.git; git remote add origin ../github.git; git push -q origin HEAD:main; git fetch -q",
    );
    sh(&lab.repo, "git commit -q --allow-empty -m 'not pushed yet'");
    let answer = serde_json::json!({ "type": "result", "structured_output": { "summary": "Adds a file.", "findings": [
        { "file": "made.txt", "line": 1, "severity": "risk", "title": "Empty", "why": "w", "fix": "f" },
    ] } });
    fs::write(lab.repo.join("../data/review.json"), answer.to_string()).unwrap();
    let design = Design { title: "Test".into(), goal: "Goal".into(), blocks: Vec::new(), links: Vec::new() };
    let run = lab
        .runs
        .create(design, Options { model: None, budget_usd: 1.0, team: false, review: true, ..Options::default() })
        .unwrap();
    run.drive().await.unwrap();

    let plan = run.pull_request_plan().unwrap();
    assert_eq!((plan.repo.as_str(), plan.into.as_str(), plan.comments), ("me/shop", "main", 1));
    assert_eq!(plan.unpublished.len(), 1);
    assert!(plan.body.contains("Adds a file.") && plan.body.contains("- npm run test: passed"), "{}", plan.body);
    let branches = || sh(&lab.repo, "git -C ../github.git branch --format='%(refname:short)'");
    assert_eq!(branches(), "main\n", "looking at the plan published something");

    let order = Order { title: "Mine".into(), body: "Text".into(), is_draft: true, with_findings: true };
    assert_eq!(run.publish(&order).unwrap().url, "https://github.com/me/shop/pull/7");
    assert_eq!(branches(), format!("{}\nmain\n", plan.branch));
    run.publish(&order).unwrap();
    let log = fs::read_to_string(lab.repo.join("../github.log")).unwrap();
    assert_eq!(log.matches("gh pr create").count(), 1, "the second time updates the first pull request");
    assert!(log.contains("--draft") && log.contains(r#""path":"made.txt""#), "{log}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pull_request_is_checked_without_an_agent() {
    let lab = lab("never used");
    sh(
        &lab.repo,
        "git init -q --bare ../github.git; git remote add origin ../github.git; git push -q origin HEAD:main
         git checkout -qb theirs; git rm -q ok.txt; echo new > new.txt; git add -A; git commit -qm theirs
         git push -q origin HEAD:refs/pull/7/head; git checkout -q -; git branch -qD theirs
         echo later > later.txt; git add -A; git commit -qm later; git push -q origin HEAD:main",
    );
    let options = Options { model: None, budget_usd: 1.0, team: false, review: false, ..Options::default() };
    let run = lab.runs.take_in(github::fetch(&lab.repo, 7).unwrap(), options).unwrap();
    run.drive().await.unwrap();
    let state = run.run().unwrap();
    let test = check(&state, "npm run test");
    assert!(test.is_blocking() && !test.failed_before);
    let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
    assert_eq!(files, ["new.txt", "ok.txt"], "only the changes of the pull request");
    assert_eq!(state.effort.turns, 0, "no agent ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn own_work_is_reviewed_without_touching_the_folder() {
    let lab = lab("never used");
    sh(
        &lab.repo,
        "git branch -M main; git checkout -qb idea; echo idea > idea.txt; git add -A; git commit -qm 'Add an idea'
         git checkout -q main; echo later > later.txt; git add -A; git commit -qm later
         echo staged > staged.txt; git add staged.txt; echo loose > loose.txt",
    );
    let before = sh(&lab.repo, "git status --porcelain; git branch; git stash list");
    let work = local::list(&lab.repo).unwrap();
    assert_eq!(work.uncommitted, 2);
    let branches: Vec<_> = work.branches.iter().map(|it| (it.name.as_str(), it.commits, it.subject.as_str())).collect();
    assert_eq!(branches, [("idea", 1, "Add an idea")]);

    for (branch, expected) in [(None, vec!["loose.txt", "staged.txt"]), (Some("idea"), vec!["idea.txt"])] {
        let options = Options { model: None, budget_usd: 1.0, team: false, review: false, ..Options::default() };
        let run = lab.runs.take_in(local::take(&lab.repo, branch).unwrap(), options).unwrap();
        run.drive().await.unwrap();
        assert_eq!(run.run().unwrap().state, State::Ready, "{:?}", run.run().unwrap().checks);
        let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
        assert_eq!(files, expected);
    }
    let after = sh(&lab.repo, "git status --porcelain; git branch | grep -v fastproj/; git stash list");
    assert_eq!(before, after);
}

#[tokio::test(flavor = "multi_thread")]
async fn one_commit_is_reviewed_without_what_came_later() {
    let lab = lab("never used");
    sh(
        &lab.repo,
        "echo a > a.txt; git add -A; git commit -qm 'Add a' -m 'Because of b.'
         echo b > b.txt; git add -A; git commit -qm 'Add b'",
    );
    let commits = local::list(&lab.repo).unwrap().commits;
    assert_eq!(commits.iter().map(|commit| commit.subject.as_str()).collect::<Vec<_>>(), ["Add b", "Add a"]);
    let options = Options { model: None, budget_usd: 1.0, team: false, review: false, ..Options::default() };
    let taken = local::take_commit(&lab.repo, &commits[1].id).unwrap();
    assert_eq!((taken.title.as_str(), taken.goal.as_str()), ("Add a", "Because of b."));
    let run = lab.runs.take_in(taken, options).unwrap();
    run.drive().await.unwrap();
    let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
    assert_eq!(files, ["a.txt"]);
    let first = sh(&lab.repo, "git rev-list --max-parents=0 HEAD");
    for wrong in [first.trim(), "--output=x", "HEAD"] {
        assert!(local::take_commit(&lab.repo, wrong).is_err(), "{wrong}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_review_whose_setup_failed_can_be_tried_again() {
    let lab = lab("");
    sh(&lab.repo, "git switch -qc other; echo x > x.txt; git add -A; git commit -qm other; git switch -q -");
    let (run, _) = reviewed(&lab.runs, &lab.repo, Some("other")).await;
    fs::remove_file(lab.runs.folder().join(run.run().unwrap().id).join("packages.json")).unwrap();
    run.check_again().unwrap();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_run_leaves_nothing_behind() {
    let lab = lab("finish");
    let (_, state) = ended(&lab).await;
    // What the kernel leaves behind after an install.
    let locked = state.workspace.parent().unwrap().join("cargo/1/scratch/work");
    fs::create_dir_all(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    assert!(sh(&lab.repo, "git branch").contains(&state.branch));
    sh(&lab.repo, "git branch keep");
    lab.runs.delete(&state.id).unwrap();
    assert!(!state.workspace.exists() && lab.runs.list().unwrap().is_empty());
    assert_eq!(sh(&lab.repo, "git worktree list | wc -l").trim(), "1");
    assert!(!sh(&lab.repo, "git branch").contains("fastproj/") && sh(&lab.repo, "git branch").contains("keep"));
    assert!(lab.runs.delete(&state.id).is_err());
}

/// A repo whose only check opens the app, which is a plain file server.
fn lab_with_browser_test(behaviour: &str) -> Lab {
    let lab = lab_with(behaviour, r#"curl -sf "$SITE/page.html" | grep good"#);
    fs::write(lab.repo.join("page.html"), "good").unwrap();
    let config = "
        [[services]]
        name = 'web'
        pages = true
        command = 'python3 -m http.server --bind 127.0.0.1 {port}'
        [[browser_tests]]
        command = 'npm run test'
        env = { SITE = '{web}' }";
    fs::write(lab.repo.join("fastproj.toml"), config).unwrap();
    sh(&lab.repo, "git add -A; git commit -qm app");
    lab
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_tests_get_an_app_to_open() {
    let lab = lab_with_browser_test("work");
    let (_, run) = ended(&lab).await;
    assert_eq!(run.state, State::Ready, "{:?}", run.checks);
    // It runs with the app, and not a second time without one.
    assert_eq!(run.checks.iter().filter(|check| check.name == "npm run test").count(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_page_the_agent_broke_fails_its_browser_test() {
    let lab = lab_with_browser_test("sh:echo bad > page.html");
    let (_, run) = ended(&lab).await;
    let check = run.checks.iter().find(|check| check.name == "npm run test").unwrap();
    assert!(check.is_blocking() && check.is_for_agent, "{check:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_browser_test_that_never_passed_does_not_hold_work_back() {
    let lab = lab_with_browser_test("work");
    fs::write(lab.repo.join("page.html"), "bad").unwrap();
    sh(&lab.repo, "git commit -qam broken");
    let (_, run) = ended(&lab).await;
    let check = run.checks.iter().find(|check| check.name == "npm run test").unwrap();
    assert!(!check.passed && check.failed_before, "{check:?}");
    assert_eq!(run.state, State::Ready);
}

async fn reviewed(runs: &Runs, repo: &Path, branch: Option<&str>) -> (RunDir, Vec<String>) {
    let options = Options { review: false, ..Options::default() };
    let run = runs.take_in(local::take(repo, branch).unwrap(), options).unwrap();
    run.drive().await.unwrap();
    let review = run.review().unwrap_or_else(|error| panic!("{error:#}: {:?}", run.run().unwrap().state));
    (run, review.files.into_iter().map(|diff| diff.file).collect())
}

const COMMIT_ALL: &str = "git add -A; git commit -qm";

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_review_leaves_out_what_the_server_already_has() {
    let lab = lab("x");
    let script = format!(
        "git branch -M main; git init -q --bare ../o.git; git remote add origin ../o.git; git push -q origin main
         git remote set-head origin main; git checkout -qb work; echo c > colleague.txt; {COMMIT_ALL} colleague
         git push -q origin work:main; git fetch -q; git checkout -qb mine; echo m > mine.txt; {COMMIT_ALL} mine"
    );
    sh(&lab.repo, &script);
    let work = local::list(&lab.repo).unwrap();
    assert_eq!(work.branches.iter().map(|branch| (&*branch.name, branch.commits)).collect::<Vec<_>>(), [("mine", 1)]);
    let (run, files) = reviewed(&lab.runs, &lab.repo, Some("mine")).await;
    assert_eq!(files, ["mine.txt"]);
    assert_eq!(run.run().unwrap().design.goal, "mine");
}

#[tokio::test(flavor = "multi_thread")]
async fn tags_with_the_names_of_branches_change_nothing() {
    let lab = lab("x");
    let script = format!(
        "git branch -M main; git tag main; echo o > others.txt; {COMMIT_ALL} others
         git checkout -qb v2; echo m > mine.txt; {COMMIT_ALL} mine; git tag v2 HEAD~1"
    );
    sh(&lab.repo, &script);
    assert_eq!(local::list(&lab.repo).unwrap().branches[0].name, "v2");
    assert_eq!(reviewed(&lab.runs, &lab.repo, Some("v2")).await.1, ["mine.txt"]);
}

#[test]
fn a_clone_of_a_fork_fetches_the_pull_request_of_the_project() {
    let lab = lab("x");
    let script = format!(
        "git branch -M main; mkdir ../me; git init -q --bare ../me/shop.git; git init -q --bare ../fork.git
         mkdir -p ../github.com/me; git init -q --bare ../github.com/me/shop.git
         git remote add origin ../fork.git; git remote add upstream ../github.com/me/shop.git
         git remote add copy ../me/shop.git
         for r in origin upstream copy; do git push -q $r main; git checkout -q -B p main; echo $r > $r.txt; {COMMIT_ALL} $r
         git push -q $r HEAD:refs/pull/7/head; done"
    );
    sh(&lab.repo, &script);
    let taken = github::fetch(&lab.repo, 7).unwrap();
    assert_eq!(sh(&lab.repo, &format!("git show --name-only --format= {}", taken.head)).trim(), "upstream.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_persons_code_is_reviewed_exactly_as_it_is() {
    let lab = lab_with("x", "echo generated > gen.txt; echo generated > edited.txt; echo generated > same.txt");
    let script = format!(
        "echo dist/ > .gitignore; touch gen.txt edited.txt same.txt; {COMMIT_ALL} start
         git rm -q gen.txt; echo mine > edited.txt; mkdir dist; echo b > dist/kept.js; echo b > dist/left.js
         git add -f dist/kept.js; echo q > 'a\"q.txt'"
    );
    sh(&lab.repo, &script);
    let before = sh(&lab.repo, "git status --short");
    let (run, mut files) = reviewed(&lab.runs, &lab.repo, None).await;
    files.sort();
    assert_eq!(files, ["a\"q.txt", "dist/kept.js", "edited.txt", "gen.txt"]);
    let workspace = run.run().unwrap().workspace;
    assert_eq!(fs::read_to_string(workspace.join("edited.txt")).unwrap(), "mine\n");
    assert!(!workspace.join("gen.txt").exists());
    assert_eq!(sh(&lab.repo, "git status --short"), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn formatting_of_a_person_is_reported_and_not_changed() {
    let lab = lab("x");
    let script = format!(
        "git rm -q package.json package-lock.json; mkdir src; echo target > .gitignore; echo 'pub fn a() {{}}' > src/lib.rs
         printf '[package]\\nname = \"a\"\\nversion = \"0.1.0\"\\nedition = \"2021\"\\n' > Cargo.toml
         cargo generate-lockfile --offline -q; {COMMIT_ALL} crate; echo 'pub fn b( )   {{ }}' > src/lib.rs"
    );
    sh(&lab.repo, &script);
    let (run, _) = reviewed(&lab.runs, &lab.repo, None).await;
    let state = run.run().unwrap();
    assert_eq!(fs::read_to_string(state.workspace.join("src/lib.rs")).unwrap(), "pub fn b( )   { }\n");
    assert!(reason(&run).contains("cargo fmt --check"), "{:?}", state.checks);
}

#[tokio::test(flavor = "multi_thread")]
async fn work_that_repairs_the_install_can_be_reviewed() {
    let lab = lab("x");
    // The lockfile does not have this package, so nothing is downloaded.
    let script = format!(
        r#"cp package.json good; echo '{{"scripts":{{"test":"sh test.sh"}},"dependencies":{{"not-locked":"1.0.0"}}}}' > package.json
         {COMMIT_ALL} broken; mv good package.json"#
    );
    sh(&lab.repo, &script);
    let (run, files) = reviewed(&lab.runs, &lab.repo, None).await;
    assert_eq!(files, ["good", "package.json"]);
    assert!(run.run().unwrap().checks.iter().any(|check| check.name == "npm run test" && check.passed));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_is_not_committed_yet_can_be_reviewed() {
    let lab = lab("x");
    sh(&lab.repo, "mkdir -p app lib; echo n > app/n.txt; cd lib; git init -q; echo l > l.txt");
    let app = lab.repo.join("app");
    let runs = Runs::open(&app, &lab._dir.path().join("other")).unwrap();
    assert_eq!(reviewed(&runs, &app, None).await.1, ["n.txt"]);
    // The other repository is not counted, and the goal says that it is missing.
    assert_eq!(local::list(&lab.repo).unwrap().uncommitted, 1);
    assert!(local::take(&lab.repo, None).unwrap().goal.contains("lib/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_whose_folder_is_gone_can_be_deleted() {
    let lab = lab("work");
    let (_, run) = ended(&lab).await;
    fs::remove_dir_all(&run.workspace).unwrap();
    lab.runs.delete(&run.id).unwrap();
    assert!(!sh(&lab.repo, "git branch; git worktree list").contains(&run.id));
}

#[test]
fn comments_name_files_from_the_top_of_the_git_repository() {
    let lab = lab("x");
    let app = lab.repo.join("app");
    fs::create_dir(&app).unwrap();
    let findings = serde_json::json!({ "summary": "", "cost_usd": 0.0, "problem": null, "items": [
        { "file": "made.txt", "line": 1, "severity": "risk", "title": "t", "why": "w", "fix": "f", "status": "open" } ] });
    let findings = serde_json::from_value(findings).unwrap();
    github::comment_on(&app, "https://github.com/me/shop/pull/7", &findings).unwrap();
    // The stand-in for GitHub writes next to the folder it runs in.
    assert!(sh(&lab.repo, "cat github.log").contains(r#""path":"app/made.txt""#));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_analyzer_does_not_show_its_own_changes_as_the_agents() {
    let lab = lab("work");
    sh(&lab.repo, &format!("echo 'create table notes (id int);' > schema.sql; {COMMIT_ALL} schema"));
    let (run, state) = ended(&lab).await;
    let folder = state.workspace.parent().unwrap();
    // An older version did not know this table yet.
    fs::write(folder.join("base-graph.json"), r#"{"nodes":[],"links":[],"unresolved":[]}"#).unwrap();
    fs::write(folder.join("analyzer.json"), "\"older\"").unwrap();
    let review = serde_json::to_value(run.review().unwrap()).unwrap();
    assert_eq!((&review["nodes"][0]["label"], &review["nodes"][0]["change"]), (&"notes".into(), &"same".into()));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_old_app_that_has_to_be_built_can_be_compared() {
    let lab = lab_with_browser_test("work");
    fs::write(lab.repo.join("page.html"), "bad").unwrap();
    let package = r#"{"scripts":{"test":"sh test.sh","build":"mkdir -p dist"}}"#;
    fs::write(lab.repo.join("package.json"), package).unwrap();
    let script = format!(
        "echo dist > .gitignore; sed -i \"s/'python3/'test -d dist \\&\\& python3/\" fastproj.toml; {COMMIT_ALL} built"
    );
    sh(&lab.repo, &script);
    let (_, run) = ended(&lab).await;
    let check = run.checks.iter().find(|check| check.name == "npm run test").unwrap();
    assert!(!check.passed && check.failed_before, "{check:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_changed_nothing_does_not_count_as_merged() {
    let lab = lab("nothing");
    let (dir, run) = ended(&lab).await;
    for plan in [lab.runs.plan_merge(&run.id).unwrap(), lab.runs.merge(&run.id).unwrap()] {
        assert_eq!(plan.outcome, Outcome::Empty);
    }
    assert!(!dir.run().unwrap().is_merged);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_run_can_be_merged_into_the_users_branch() {
    let lab = lab("work");
    let (_, run) = ended(&lab).await;
    // Work of the user that has nothing to do with it stays as it is.
    sh(&lab.repo, "git branch -M main; echo changed > ok.txt; echo new > note.txt");
    assert_eq!(lab.runs.plan_merge(&run.id).unwrap().outcome, Outcome::Clean);
    assert!(!lab.repo.join("made.txt").exists());
    let merged = lab.runs.merge(&run.id).unwrap();
    assert_eq!((merged.into.as_str(), merged.outcome), ("main", Outcome::Merged));
    assert!(lab.repo.join("made.txt").exists());
    assert_eq!(sh(&lab.repo, "git status --short"), " M ok.txt\n?? note.txt\n");
    // It is one commit, so one command takes it back.
    sh(&lab.repo, "git reset -q --merge HEAD~1");
    assert!(!lab.repo.join("made.txt").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_never_overwrites_the_users_work() {
    let lab = lab("work");
    let (_, run) = ended(&lab).await;
    fs::write(lab.repo.join("made.txt"), "mine").unwrap();
    assert!(lab.runs.merge(&run.id).is_err());
    assert_eq!(fs::read_to_string(lab.repo.join("made.txt")).unwrap(), "mine");
    sh(&lab.repo, &format!("{COMMIT_ALL} mine"));
    let conflicts = Outcome::Conflicts { files: vec!["made.txt".to_owned()] };
    assert_eq!(lab.runs.plan_merge(&run.id).unwrap().outcome, conflicts);
    assert!(lab.runs.merge(&run.id).unwrap_err().to_string().contains("made.txt"));
    assert_eq!(sh(&lab.repo, "git status --short"), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_of_the_user_is_left_alone() {
    let lab = lab("work");
    let (_, run) = ended(&lab).await;
    let script = format!(
        "git branch -M main; git checkout -qb side; echo a > ok.txt; {COMMIT_ALL} a; git checkout -q main
         echo b > ok.txt; {COMMIT_ALL} b; ! git merge -q side"
    );
    sh(&lab.repo, &script);
    assert!(lab.runs.merge(&run.id).unwrap_err().to_string().contains("in the middle"));
    sh(&lab.repo, "git rev-parse --verify MERGE_HEAD; grep -q '<<<<' ok.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_settles_conflicts_in_its_own_copy() {
    let lab = lab("sh:echo agent > both.txt; echo a > agent.txt");
    let (run, state) = ended(&lab).await;
    sh(&lab.repo, &format!("git branch -M main; echo user > both.txt; echo u > user.txt; {COMMIT_ALL} mine"));
    let user = sh(&lab.repo, "git rev-parse HEAD");
    lab.runs.resolve(&state.id).unwrap();
    run.drive().await.unwrap();
    // This agent does not know what to do, so the conflict is still there.
    run.check_again().unwrap();
    run.drive().await.unwrap();
    assert!(reason(&run).contains("every conflict is settled"));
    run.resume("sh:printf 'user\\nagent\\n' > both.txt").unwrap();
    run.drive().await.unwrap();
    let settled = run.run().unwrap();
    assert_eq!(settled.state, State::Ready, "{:?}", settled.checks);
    // What the user did is not part of the review.
    let files: Vec<_> = run.review().unwrap().files.into_iter().map(|diff| diff.file).collect();
    assert_eq!(files, ["agent.txt", "both.txt"]);
    assert_eq!(sh(&lab.repo, "git rev-parse HEAD; git status --short"), user);
    assert_eq!(lab.runs.merge(&state.id).unwrap().outcome, Outcome::Merged);
    assert_eq!(sh(&lab.repo, "cat both.txt user.txt agent.txt"), "user\nagent\nu\na\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn browser_tests_are_compared_by_name_and_not_by_what_they_print() {
    let report = r#"echo "  1) a.spec.ts:3:1 › Mail ──"; echo "sent to $(cat /proc/sys/kernel/random/uuid | tr 0-9 a-j)@x"
        curl -sf "$SITE/page.html" | grep good || echo "  2) a.spec.ts:9:1 › Page ──"; exit 1"#;
    for (behaviour, is_old) in [("work", true), ("sh:echo bad > page.html", false)] {
        let lab = lab_with_browser_test(behaviour);
        fs::write(lab.repo.join("test.sh"), report).unwrap();
        sh(&lab.repo, "git commit -qam report");
        let (_, run) = ended(&lab).await;
        let check = run.checks.iter().find(|check| check.name == "npm run test").unwrap();
        assert_eq!((check.passed, check.failed_before, check.is_for_agent), (false, is_old, true), "{check:?}");
        let new = "These tests passed before:\na.spec.ts › Page\n\nThe other 1 failed before as well.";
        assert_eq!(check.output.starts_with(new), !is_old, "{}", check.output);
    }
}

/// Tries to merge, which has to be refused for this reason and change nothing.
fn refuses_to_merge(lab: &Lab, run: &Run, reason: &str) {
    let state = "git status --porcelain=v2 --ignored; git diff; git diff --cached; git stash list; git rev-parse HEAD";
    let before = sh(&lab.repo, state);
    let error = lab.runs.merge(&run.id).unwrap_err().to_string();
    assert!(error.contains(reason), "{error}");
    assert_eq!(sh(&lab.repo, state), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_does_not_overwrite_files_that_git_ignores() {
    let lab = lab("sh:echo made > made.txt; mkdir -p data; echo made > data/a.txt");
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "printf 'made.txt\\ndata\\n' > .git/info/exclude; echo secret > made.txt");
    refuses_to_merge(&lab, &run, "made.txt");
    assert_eq!(fs::read_to_string(lab.repo.join("made.txt")).unwrap(), "secret\n");
    sh(&lab.repo, "rm made.txt; echo secret > data");
    refuses_to_merge(&lab, &run, "overwrite data in");
    sh(&lab.repo, "rm data");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_users_git_settings_do_not_change_a_merge() {
    let lab = lab("sh:echo agent > ok.txt; echo a > made.txt");
    sh(&lab.repo, &format!("git branch -M main; echo 1 > s.txt; {COMMIT_ALL} s; git config merge.autoStash true"));
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "echo staged > s.txt; git add s.txt; echo unstaged >> s.txt; echo mine > ok.txt");
    refuses_to_merge(&lab, &run, "s.txt is staged");
    sh(&lab.repo, "git reset -q");
    refuses_to_merge(&lab, &run, "overwrite ok.txt");
    sh(&lab.repo, "git checkout ok.txt; git config branch.main.mergeOptions '--no-commit --autostash'");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
    assert_eq!(sh(&lab.repo, "git status --short; git stash list"), " M s.txt\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_waits_for_a_cherry_pick_of_the_user() {
    let lab = lab("work");
    let (_, run) = ended(&lab).await;
    let script = format!(
        "git branch -M main; git checkout -qb side; echo a > ok.txt; {COMMIT_ALL} a; echo q > q.txt; {COMMIT_ALL} q
         git checkout -q main; echo b > ok.txt; {COMMIT_ALL} b; ! git cherry-pick main..side 2> /dev/null
         echo c > ok.txt; git add ok.txt; git commit -qm c"
    );
    sh(&lab.repo, &script);
    refuses_to_merge(&lab, &run, "in the middle of");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_only_brings_the_work_of_the_run() {
    let lab = lab("work");
    sh(
        &lab.repo,
        &format!("git branch -M main; git branch release; echo wip > unreleased.txt; {COMMIT_ALL} unreleased"),
    );
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "git checkout -q release");
    refuses_to_merge(&lab, &run, "\"unreleased\", which is not on release");
    assert!(lab.runs.resolve(&run.id).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn unsettled_conflicts_are_never_merged() {
    let lab = lab("sh:printf 'agent \\351\\n' > both.txt; printf 'A\\0gent' > pic.bin");
    sh(
        &lab.repo,
        &format!("git branch -M main; printf 'x\\351\\n' > both.txt; printf 'O\\0ld' > pic.bin; {COMMIT_ALL} s"),
    );
    let (run, state) = ended(&lab).await;
    sh(&lab.repo, &format!("printf 'user \\351\\n' > both.txt; printf 'U\\0ser' > pic.bin; {COMMIT_ALL} mine"));
    lab.runs.resolve(&state.id).unwrap();
    run.drive().await.unwrap();
    refuses_to_merge(&lab, &state, "not settled yet in both.txt");
    run.resume("sh:echo both > both.txt").unwrap();
    run.drive().await.unwrap();
    // Nobody can see whether the agent looked at the picture, so the user has to.
    assert!(reason(&run).contains("nothing of your branch is lost"), "{}", reason(&run));
    let undecided = ["pic.bin (now as on the branch of this run)"];
    assert_eq!(lab.runs.plan_merge(&state.id).unwrap().undecided, undecided);
    // It stays open when the branch is brought in again for something else.
    sh(&lab.repo, &format!("echo more > more.txt; {COMMIT_ALL} more"));
    lab.runs.resolve(&state.id).unwrap();
    run.drive().await.unwrap();
    assert_eq!(lab.runs.plan_merge(&state.id).unwrap().undecided, undecided);
    run.resume("sh:printf 'B\\0oth' > pic.bin").unwrap();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, State::Ready);
    assert!(lab.runs.plan_merge(&state.id).unwrap().undecided.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_outside_of_the_project_leaves_the_run_as_it_was() {
    let lab = lab("x");
    let script = format!(
        "mkdir app lib; cp ok.txt package.json package-lock.json test.sh app; echo 1 > lib/l.txt; {COMMIT_ALL} s
         git branch -M main; git checkout -qb mine; echo m > lib/l.txt; echo m > app/m.txt; {COMMIT_ALL} mine
         git checkout -q main; echo u > lib/l.txt; {COMMIT_ALL} user"
    );
    sh(&lab.repo, &script);
    let app = lab.repo.join("app");
    let runs = Runs::open(&app, &lab.repo.join("../other")).unwrap();
    let (run, _) = reviewed(&runs, &app, Some("mine")).await;
    let before = run.run().unwrap();
    let error = runs.resolve(&before.id).unwrap_err().to_string();
    assert!(error.contains("lib/l.txt has a conflict, and is outside"), "{error}");
    assert!(matches!(runs.plan_merge(&before.id).unwrap().outcome, Outcome::Conflicts { .. }));
    run.check_again().unwrap();
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().state, before.state);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_check_cannot_delete_the_work_of_the_agent() {
    let lab = lab_with("work", "rm -f made.txt; test -f ok.txt");
    let (run, state) = ended(&lab).await;
    assert!(state.workspace.join("made.txt").exists());
    assert_eq!(run.review().unwrap().files[0].file, "made.txt");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_test_that_was_only_flaky_before_counts_as_new() {
    let report = r#"echo "  1) a.spec.ts:3:1 › Mail ──"; echo "  2) a.spec.ts:9:1 › Page ──"
        echo "  1 failed"; echo "    a.spec.ts:3:1 › Mail ──"
        if curl -sf "$SITE/page.html" | grep good; then echo "  1 flaky"; fi; echo "    a.spec.ts:9:1 › Page ──"; exit 1"#;
    let lab = lab_with_browser_test("sh:echo bad > page.html");
    fs::write(lab.repo.join("test.sh"), report).unwrap();
    sh(&lab.repo, "git commit -qam report");
    let (_, run) = ended(&lab).await;
    let check = run.checks.iter().find(|check| check.name == "npm run test").unwrap();
    assert!(
        !check.failed_before && check.output.starts_with("These tests passed before:\na.spec.ts › Page"),
        "{check:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tests_with_other_variables_are_other_tests() {
    let report = r#"[ "$MODE" = new ] && curl -sf "$SITE/page.html" | grep good && exit 0
        echo "  1) a.spec.ts:3:1 › Opens ──"; exit 1"#;
    let lab = lab_with_browser_test("sh:echo bad > page.html");
    fs::write(lab.repo.join("test.sh"), report).unwrap();
    let config = fs::read_to_string(lab.repo.join("fastproj.toml")).unwrap();
    let env = "env = { SITE = '{web}'";
    let second = format!("{env}, MODE = 'old' }}\n[[browser_tests]]\ncommand = 'npm run test'\n{env}, MODE = 'new' }}");
    assert!(config.contains(&format!("{env} }}")));
    fs::write(lab.repo.join("fastproj.toml"), config.replace(&format!("{env} }}"), &second)).unwrap();
    sh(&lab.repo, "git commit -qam report");
    let (_, run) = ended(&lab).await;
    let checks = run.checks.iter().filter(|check| check.name == "npm run test");
    assert_eq!(checks.map(|check| check.failed_before).collect::<Vec<_>>(), [true, false]);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_checks_leave_in_the_old_code_is_not_in_the_graph() {
    let lab = lab_with("x", "echo 'create table made_by_test (id int);' > gen.sql; test -f nothere");
    for text in ["one", "two"] {
        fs::write(lab.repo.join("new.txt"), text).unwrap();
        let (run, _) = reviewed(&lab.runs, &lab.repo, None).await;
        assert!(run.review().unwrap().nodes.is_empty());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_that_git_was_told_not_to_look_at_stay_out_of_a_review() {
    let lab = lab("x");
    let script = "echo 1 > local.cfg; echo 1 > a.txt; git add -A; git commit -qm s
        git update-index --skip-worktree local.cfg; echo password > local.cfg; echo 2 > a.txt";
    sh(&lab.repo, script);
    let (_, files) = reviewed(&lab.runs, &lab.repo, None).await;
    assert_eq!(files, ["a.txt"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_that_is_refused_or_fails_leaves_no_trace() {
    let lab = lab("sh:echo agent > ok.txt; echo agent > ro/a.txt; mkdir new; echo a > new/aa.txt; rm gone.txt");
    let start = format!(
        "git branch -M main; mkdir ro; echo 1 > ro/a.txt; echo 1 > local.cfg; echo 1 > gone.txt; {COMMIT_ALL} s"
    );
    sh(&lab.repo, &start);
    let (_, run) = ended(&lab).await;
    // Git does not show changes in this file, and a failed `git merge` throws them away.
    sh(&lab.repo, "git update-index --assume-unchanged local.cfg; echo secret > local.cfg; echo mine > ok.txt");
    refuses_to_merge(&lab, &run, "ok.txt");
    sh(&lab.repo, "git checkout ok.txt; chmod 555 ro");
    refuses_to_merge(&lab, &run, "nothing was merged");
    assert_eq!(sh(&lab.repo, "cat local.cfg ok.txt; ls gone.txt; ls new 2> /dev/null || true"), "secret\nokgone.txt\n");
    sh(&lab.repo, "chmod 755 ro");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
    assert_eq!(
        sh(&lab.repo, "cat local.cfg ok.txt ro/a.txt new/aa.txt; git status --short"),
        "secret\nagent\nagent\na\n"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_never_takes_ignored_files_along_with_their_folder() {
    let lab = lab("sh:rm -r conf; echo file > conf; mkdir -p old; echo agent > old/new.txt; echo agent > flagged.txt");
    let files = "mkdir conf old; echo 1 > conf/a.txt; echo 1 > old/o.txt; echo 1 > flagged.txt";
    sh(
        &lab.repo,
        &format!("git branch -M main; {files}; printf '.env\\nnew.txt\\n' > .git/info/exclude; {COMMIT_ALL} s"),
    );
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "echo secret > conf/.env");
    refuses_to_merge(&lab, &run, "conf/.env");
    sh(&lab.repo, "rm conf/.env; git update-index --assume-unchanged flagged.txt; echo secret > flagged.txt");
    refuses_to_merge(&lab, &run, "flagged.txt");
    sh(&lab.repo, "git update-index --no-assume-unchanged flagged.txt; git checkout flagged.txt");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
    assert_eq!(sh(&lab.repo, "cat conf; git status --short"), "file\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn half_removed_conflict_marks_are_not_settled() {
    let lab = lab("sh:echo agent > both.txt; rm old.txt");
    sh(&lab.repo, &format!("git branch -M main; echo 1 > old.txt; {COMMIT_ALL} s"));
    let (run, state) = ended(&lab).await;
    sh(&lab.repo, &format!("echo user > both.txt; echo user > old.txt; {COMMIT_ALL} mine"));
    lab.runs.resolve(&state.id).unwrap();
    run.drive().await.unwrap();
    for text in ["<<<<<<< HEAD\\nagent\\n=======\\nuser", "agent\\n=======\\nuser"] {
        run.resume(&format!("sh:printf '{text}\\n' > both.txt")).unwrap();
        run.drive().await.unwrap();
        refuses_to_merge(&lab, &state, "not settled yet in both.txt");
    }
    run.resume("sh:echo both > both.txt").unwrap();
    run.drive().await.unwrap();
    // The run deleted this file and the user edited it, so git kept it.
    assert_eq!(lab.runs.plan_merge(&state.id).unwrap().undecided, ["old.txt (now as on your branch)"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_git_no_longer_follows_is_deleted_in_the_review() {
    let lab = lab("x");
    let script = format!(
        "echo 1 > .env; echo 1 > hidden.cfg; echo .env > .gitignore; git add -f .env; {COMMIT_ALL} s; git rm -q --cached .env
         git update-index --skip-worktree hidden.cfg; rm hidden.cfg"
    );
    sh(&lab.repo, &script);
    let (_, files) = reviewed(&lab.runs, &lab.repo, None).await;
    assert_eq!(files, [".env"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn work_inside_a_submodule_is_safe_from_a_merge() {
    for (work, change, reason) in [
        ("sh:git rm -qf sub; echo file > sub", "echo mine > sub/lib.txt", "takes away the submodule sub"),
        ("work", "echo mine > sub/lib.txt", ""),
    ] {
        let lab = lab(work);
        let script = format!(
            "git init -q ../lib; cd ../lib; echo 1 > lib.txt; {COMMIT_ALL} lib; cd ../repo
             git -c protocol.file.allow=always submodule --quiet add ../lib sub; {COMMIT_ALL} sub"
        );
        sh(&lab.repo, &script.replace("../repo", lab.repo.to_str().unwrap()));
        let (_, run) = ended(&lab).await;
        sh(&lab.repo, change);
        if reason.is_empty() {
            assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
        } else {
            sh(&run.workspace, "git ls-files -s sub | grep -v ^160000");
            refuses_to_merge(&lab, &run, reason);
        }
        assert_eq!(sh(&lab.repo, "cat sub/lib.txt"), "mine\n");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_looks_through_filters() {
    let lab = lab("sh:echo agent >> c.cfg; echo a > a.bin");
    let filters = "git config filter.strip.clean 'grep -v password'; git config filter.strip.smudge cat
        git config filter.broken.clean cat; git config filter.broken.smudge cat; git config filter.broken.required true";
    let files = "printf 'c.cfg filter=strip\\n*.bin filter=broken\\n' > .gitattributes; echo 1 > c.cfg";
    sh(&lab.repo, &format!("git branch -M main; {filters}; {files}; {COMMIT_ALL} s"));
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "echo password=1 >> c.cfg");
    refuses_to_merge(&lab, &run, "overwrite c.cfg");
    assert_eq!(sh(&lab.repo, "cat c.cfg"), "1\npassword=1\n");
    sh(&lab.repo, "echo 1 > c.cfg; git config filter.broken.smudge false");
    refuses_to_merge(&lab, &run, "the filter for a.bin does not work");
    sh(&lab.repo, "git config filter.broken.smudge cat");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_strange_file_name_and_an_empty_folder_survive_a_failed_merge() {
    let lab = lab("sh:echo a > ro/a.txt; mkdir -p empty/new; echo a > empty/new/a.txt");
    sh(
        &lab.repo,
        &format!("git branch -M main; mkdir ro; echo 1 > ro/a.txt; touch \"$(printf 'caf\\351.txt')\"; {COMMIT_ALL} s"),
    );
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "mkdir empty; chmod 555 ro");
    refuses_to_merge(&lab, &run, "nothing was merged");
    assert_eq!(sh(&lab.repo, "ls -d empty; ls empty; chmod 755 ro"), "empty\n");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_both_sides_changed_is_not_forgotten() {
    let lab = lab("sh:ln -sfn v2 current");
    sh(&lab.repo, &format!("git branch -M main; mkdir v1 v2 v3; ln -s v1 current; {COMMIT_ALL} s"));
    let (run, state) = ended(&lab).await;
    sh(&lab.repo, &format!("ln -sfn v3 current; {COMMIT_ALL} mine"));
    lab.runs.resolve(&state.id).unwrap();
    run.drive().await.unwrap();
    assert_eq!(lab.runs.plan_merge(&state.id).unwrap().undecided, ["current (now as on the branch of this run)"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn leftovers_of_a_conflict_are_told_from_headings() {
    // `left` is what the agent leaves behind.
    for (size, agent, user, left, is_settled) in [
        ("", "agent", "user", "agent\\nuser\\n||||||| 1234567\\nold", false),
        ("", "agent", "Title\\n=======\\nuser", "agent\\n=======\\nuser", false),
        ("", "agent", "Title\\n=======\\nuser", "Title\\n=======\\nagent user", true),
        ("", "Title\\n=======\\nagent", "user", "Title\\n=======\\nagent user", true),
        ("5", "agent", "user", "<<<<< HEAD\\nagent\\n=====\\nuser\\n>>>>> 1234567", false),
    ] {
        let lab = lab(&format!("sh:printf '{agent}\\n' > both.txt"));
        let attributes = format!("echo 'both.txt conflict-marker-size={size}' > .gitattributes;");
        let attributes = if size.is_empty() { "" } else { &attributes };
        sh(&lab.repo, &format!("git branch -M main; {attributes} echo old > both.txt; {COMMIT_ALL} s"));
        let (run, state) = ended(&lab).await;
        sh(&lab.repo, &format!("printf '{user}\\n' > both.txt; {COMMIT_ALL} mine"));
        lab.runs.resolve(&state.id).unwrap();
        run.drive().await.unwrap();
        run.resume(&format!("sh:printf '{left}\\n' > both.txt")).unwrap();
        run.drive().await.unwrap();
        assert_eq!(lab.runs.plan_merge(&state.id).is_ok(), is_settled, "{left}");
    }
}

#[test]
fn a_review_has_everything_that_is_staged() {
    let lab = lab("x");
    let start = "echo build > .gitignore; echo 1 > conf.txt; ln -s nowhere out; echo 1 > s.sh";
    sh(&lab.repo, &format!("{start}; {COMMIT_ALL} s; git config core.fileMode false"));
    let staged = "mkdir build; git mv conf.txt build/conf.txt; ln -s nowhere build/link; git add -f build/link
        git update-index --chmod=+x s.sh; echo out >> .gitignore; git rm -q --cached out; touch \"$(printf 'caf\\351.txt')\"";
    sh(&lab.repo, staged);
    let before = sh(&lab.repo, "git status --porcelain=v2");
    let taken = local::take(&lab.repo, None).unwrap();
    let found = sh(&lab.repo, &format!("git show --format= --name-status --no-renames {}", taken.head));
    let expected =
        "M\t.gitignore\nA\tbuild/conf.txt\nA\tbuild/link\nA\t\"caf\\351.txt\"\nD\tconf.txt\nD\tout\nM\ts.sh\n";
    assert_eq!(found, expected);
    assert_eq!(sh(&lab.repo, "git status --porcelain=v2"), before);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_can_be_committed_in_the_middle_of_a_merge() {
    let lab = lab("sh:echo agent > both.txt");
    let start = "echo old > both.txt; echo 'both.txt merge=slow' > .gitattributes";
    sh(&lab.repo, &format!("git branch -M main; {start}; {COMMIT_ALL} s"));
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, &format!("echo user > both.txt; {COMMIT_ALL} mine; git tag mine"));
    // The driver plays the user, who is busy in the same folder.
    let driver = lab.repo.parent().unwrap().join("driver");
    let user = "echo late > late.txt; git add late.txt; git commit -qm late; $SWITCH; echo user agent > $1";
    let text = format!(
        "#!/bin/sh\nSWITCH=$(cat ../switch)\nout=$(realpath $1); set -- $out; cd {}\n{user}\n",
        lab.repo.display()
    );
    fs::write(&driver, text).unwrap();
    sh(&lab.repo, &format!("chmod +x {0}; git config merge.slow.driver '{0} %A'", driver.display()));
    fs::write(lab.repo.parent().unwrap().join("switch"), "git switch -qc other").unwrap();
    let error = lab.runs.merge(&run.id).unwrap_err().to_string();
    assert!(error.contains("You switched branches"), "{error}");
    assert_eq!(sh(&lab.repo, "git diff mine; git switch -q main; git diff mine; rm late.txt"), "");
    fs::write(lab.repo.parent().unwrap().join("switch"), "true").unwrap();
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
    let found =
        sh(&lab.repo, "git branch --show-current; git status --short; git diff --name-only mine HEAD; cat both.txt");
    assert_eq!(found, "main\n?? late.txt\nboth.txt\nuser agent\n");
    assert_eq!(sh(&lab.repo, "git rev-parse HEAD^1"), sh(&lab.repo, "git rev-parse mine"));

    sh(&lab.repo, "git config --unset merge.slow.driver; git reset -q --hard mine; touch .git/index.lock");
    let error = lab.runs.merge(&run.id).unwrap_err().to_string();
    assert!(error.contains("Another git command"), "{error}");
    assert!(lab.repo.join(".git/index.lock").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_undoes_itself_when_a_file_cannot_be_deleted_or_the_branch_not_moved() {
    let lab = lab("sh:rm ro/a.txt; echo a > made.txt; rm c; mkdir -p c/d; echo c > c/d/e; echo agent > ok.txt");
    sh(&lab.repo, &format!("git branch -M main; mkdir ro; echo 1 > ro/a.txt; echo c > c; {COMMIT_ALL} s"));
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "chmod 555 ro");
    refuses_to_merge(&lab, &run, "nothing was merged");
    sh(&lab.repo, "chmod 755 ro; touch .git/refs/heads/main.lock");
    refuses_to_merge(&lab, &run, "nothing was merged");
    sh(&lab.repo, "rm .git/refs/heads/main.lock");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
    assert_eq!(sh(&lab.repo, "git status --short; ls .git | grep -E 'lock|fastproj' || true"), "");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_saved_in_the_middle_of_a_failed_merge_is_kept() {
    let lab = lab("sh:echo agent > a.txt; echo agent > new.txt; echo agent > z.slow");
    let start = "echo old > a.txt; echo old > z.slow; echo '*.slow filter=slow' > .gitattributes";
    sh(
        &lab.repo,
        &format!(
            "git branch -M main; git config filter.slow.smudge cat; git config filter.slow.clean cat; {start}; {COMMIT_ALL} s"
        ),
    );
    let (_, run) = ended(&lab).await;
    // The filter runs three times: for both checks, and when git writes the file.
    let filter = lab.repo.parent().unwrap().join("filter");
    let count = "echo x >> ../count; test $(wc -l < ../count) -lt 3 && exec cat; echo user > a.txt; echo user > new.txt; exit 1";
    fs::write(&filter, format!("#!/bin/sh\ncd {}\n{count}\n", lab.repo.display())).unwrap();
    sh(
        &lab.repo,
        &format!(
            "chmod +x {0}; git config filter.slow.smudge {0}; git config filter.slow.required true",
            filter.display()
        ),
    );
    let error = lab.runs.merge(&run.id).unwrap_err().to_string();
    assert!(error.contains("Look at them: a.txt, new.txt"), "{error}");
    assert_eq!(sh(&lab.repo, "cat a.txt new.txt; git log -1 --format=%s"), "user\nuser\ns\n");
}

/// The file appears after everything was checked, while git already writes the others.
#[tokio::test(flavor = "multi_thread")]
async fn an_ignored_file_that_appears_in_the_middle_of_a_merge_is_kept() {
    let lab = lab(
        "sh:echo agent > a.slow; echo agent > z.txt; ln -s a.slow zlink; mkdir zz; echo '#!/bin/sh' > zz/run; chmod +x zz/run",
    );
    let start = "echo old > a.slow; echo '*.slow filter=slow' > .gitattributes";
    let settings = "git config filter.slow.smudge cat; git config filter.slow.clean cat";
    sh(&lab.repo, &format!("git branch -M main; {settings}; {start}; {COMMIT_ALL} s"));
    let (_, run) = ended(&lab).await;
    let filter = lab.repo.parent().unwrap().join("filter");
    let count = "echo x >> ../count; test $(wc -l < ../count) -lt 3 || echo user > z.txt; exec cat";
    fs::write(&filter, format!("#!/bin/sh\ncd {}\n{count}\n", lab.repo.display())).unwrap();
    sh(
        &lab.repo,
        &format!("echo z.txt > .git/info/exclude; chmod +x {0}; git config filter.slow.smudge {0}", filter.display()),
    );
    let error = lab.runs.merge(&run.id).unwrap_err().to_string();
    assert_eq!(
        sh(&lab.repo, "cat z.txt a.slow; git log -1 --format=%s; ls -d zlink zz 2> /dev/null || true"),
        "user\nold\ns\n"
    );
    assert!(error.contains("Look at them: z.txt"), "{error}");
    sh(&lab.repo, "rm z.txt; git config filter.slow.smudge cat");
    assert_eq!(lab.runs.merge(&run.id).unwrap().outcome, Outcome::Merged);
    let found = sh(
        &lab.repo,
        "cat z.txt; readlink zlink; test -x zz/run && echo runs; git status --short; ls .git | grep fastproj || true",
    );
    assert_eq!(found, "agent\na.slow\nruns\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_conflict_in_a_file_with_a_strange_name_is_not_forgotten() {
    let lab = lab(r#"sh:echo agent > "$(printf 'caf\351.txt')""#);
    let write = |who: &str| format!(r#"echo {who} > "$(printf 'caf\351.txt')"; {COMMIT_ALL} {who}"#);
    sh(&lab.repo, &format!("git branch -M main; {}", write("old")));
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, &write("user"));
    let error = lab.runs.resolve(&run.id).unwrap_err().to_string();
    assert!(error.contains("not valid text"), "{error}");
    refuses_to_merge(&lab, &run, "same places");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_question_stays_open_and_names_the_right_side() {
    let lab = lab("sh:git mv lib src; rm run.bat");
    let start =
        "mkdir lib; for i in 1 2 3; do seq $i 30 > lib/$i.txt; done; echo '*.bat text eol=crlf' > .gitattributes";
    sh(&lab.repo, &format!("git branch -M main; {start}; printf 'a\\r\\n' > run.bat; {COMMIT_ALL} s"));
    let (run, state) = ended(&lab).await;
    let edit = format!("printf 'user\\r\\n' >> run.bat; {COMMIT_ALL} mine");
    for change in [format!("echo new > lib/new.txt; {edit}"), edit] {
        sh(&lab.repo, &change);
        lab.runs.resolve(&state.id).unwrap();
        run.drive().await.unwrap();
        let expected = ["run.bat (now as on your branch)", "src/new.txt (new on your branch, and moved here)"];
        let mut undecided = lab.runs.plan_merge(&state.id).unwrap().undecided;
        undecided.sort();
        assert_eq!(undecided, expected);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_never_works_inside_a_submodule() {
    let lab = lab("sh:git update-index --cacheinfo 160000,$(cat next),sub; echo a > made.txt");
    let script = format!(
        "git init -q ../lib; cd ../lib; echo secret.txt > .gitignore; {COMMIT_ALL} lib; cd REPO
         git -c protocol.file.allow=always submodule --quiet add ../lib sub; cd sub
         echo theirs > secret.txt; git add -f secret.txt; {COMMIT_ALL} two; git rev-parse HEAD > ../next
         git reset -q --hard HEAD~1; cd ..; {COMMIT_ALL} sub"
    );
    sh(&lab.repo, &script.replace("REPO", lab.repo.to_str().unwrap()));
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "echo mine > sub/secret.txt; git config submodule.recurse true");
    let _ = lab.runs.merge(&run.id);
    assert_eq!(sh(&lab.repo, "cat sub/secret.txt; git -C sub symbolic-ref HEAD | wc -l"), "mine\n1\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn after_an_amend_the_advice_works() {
    let lab = lab("sh:echo agent > made.txt; printf '\\0\\1' > made.bin");
    let (_, run) = ended(&lab).await;
    sh(&lab.repo, "git branch -M main; echo more > more.txt; git add -A; git commit -q --amend -m better");
    let error = lab.runs.merge(&run.id).unwrap_err().to_string();
    let (_, command) = error.split_once("use: ").expect(&error);
    sh(&lab.repo, command);
    assert_eq!(sh(&lab.repo, "cat made.txt more.txt; git status --short"), "agent\nmore\nA  made.bin\nA  made.txt\n");
}

#[test]
fn a_review_notices_an_edit_in_the_same_moment_as_the_commit() {
    let lab = lab("x");
    // Git reads a file again when it is as new as the index, because its size and time can still be the same.
    let edit = "touch -r ok.txt ../time; echo b > ok.txt; touch -r ../time ok.txt .git/index";
    sh(
        &lab.repo,
        &format!(
            "git config core.trustctime false; echo a > ok.txt; touch -d '1 hour ago' ok.txt; {COMMIT_ALL} s; {edit}"
        ),
    );
    let taken = local::take(&lab.repo, None).unwrap();
    assert_eq!(sh(&lab.repo, &format!("git show {}:ok.txt", taken.head)), "b\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_reaches_the_agent_and_stays_off_the_branch() {
    let lab = lab("work");
    let (run, state) = ended(&lab).await;
    let file = fastproj::point::file().unwrap();
    run.show_agent(&file, b"a picture").unwrap();
    let message = fastproj::point::with_picture("sh:cp .fastproj/pointed/*.jpg seen.txt #", &file);
    run.resume(&message.replace('\n', " ")).unwrap();
    run.drive().await.unwrap();
    assert_eq!(sh(&state.workspace, "cat seen.txt"), "a picture");
    let files = sh(&lab.repo, &format!("git ls-tree -r --name-only {}", state.branch));
    assert!(files.contains("seen.txt") && !files.contains("pointed"), "{files}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_that_others_already_made_is_done_after_taking_in_work_twice() {
    let lab = lab("work");
    let start = sh(&lab.repo, "git rev-parse HEAD").trim().to_owned();
    let run = lab
        .runs
        .assign(Assignment {
            design: Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() },
            options: Options { model: None, budget_usd: 5.0, team: false, review: false, ..Options::default() },
            part: PartOf { feature: "f".into(), ticket: Some(1) },
            commit: start.clone(),
            base: start,
            mockups: Vec::new(),
        })
        .unwrap();
    run.drive().await.unwrap();
    // The first of these makes the same file, and the second something else.
    for script in ["echo made > made.txt", "echo other > other.txt"] {
        sh(&lab.repo, &format!("{script}; {COMMIT_ALL} theirs"));
        let id = run.run().unwrap().id;
        lab.runs.catch_up(&id, sh(&lab.repo, "git rev-parse HEAD").trim()).unwrap();
        run.drive().await.unwrap();
        assert_eq!(run.run().unwrap().state, State::Ready, "{script}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn several_attempts_are_measured_and_one_is_kept() {
    let lab = lab("sh:head -c 50 big.txt > small.txt; mv small.txt big.txt");
    sh(&lab.repo, &format!("head -c 100 /dev/zero | tr '\\0' x > big.txt; {COMMIT_ALL} big"));
    let measure = Measure { command: "echo size; cat big* | wc -c".into(), is_lower_better: true, target: None };
    let design = Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
    let options = Options { model: None, budget_usd: 5.0, team: false, review: false, ..Options::default() };
    let way = |text: &str| Way { text: text.into(), model: None };
    let start = |ways: Vec<Way>| lab.runs.attempt(&design, &options, ways, Some(&measure));
    assert!(start(vec![way("only one")]).is_err());
    let runs = start(vec![way("cut it"), way("pack it")]).unwrap();
    let brief = hooks::handle(Event::SessionStart, &runs[1], &Input::default()).unwrap().unwrap().to_string();
    assert!(brief.contains("pack it") && !brief.contains("cut it") && brief.contains("wc -c"), "{brief}");
    for run in &runs {
        run.drive().await.unwrap();
        assert_eq!(run.run().unwrap().state, State::Ready);
    }
    let measured = serde_json::to_value(runs[0].measured().unwrap()).unwrap();
    assert_eq!(measured, serde_json::json!({ "before": [100.0, 100.0, 100.0], "after": [50.0, 50.0, 50.0] }));

    // One that makes it worse has to go on, and so does one that changes how it is measured.
    runs[0].resume("sh:head -c 200 /dev/zero > big.txt").unwrap();
    runs[0].drive().await.unwrap();
    assert!(reason(&runs[0]).contains("the measured number is better"), "{}", reason(&runs[0]));

    let ids: Vec<_> = runs.iter().map(|run| run.run().unwrap().id).collect();
    let dropped = || [0, 1].map(|index: usize| runs[index].run().unwrap().attempt.unwrap().is_dropped);
    lab.runs.keep(&ids[1]).unwrap();
    assert_eq!(dropped(), [true, false]);
    lab.runs.keep(&ids[0]).unwrap();
    assert_eq!(dropped(), [false, true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_number_is_improved_round_after_round_until_nothing_helps() {
    let lab = lab("sh:n=$(wc -c < big.txt); [ $n -gt 60 ] && head -c $((n - 20)) big.txt > s && mv s big.txt");
    sh(&lab.repo, &format!("head -c 100 /dev/zero | tr '\\0' x > big.txt; {COMMIT_ALL} big"));
    let measure = |target| Measure { command: "cat big* | wc -c".into(), is_lower_better: true, target };
    let design = || Design { title: "Test".into(), goal: "Smaller".into(), blocks: Vec::new(), links: Vec::new() };
    let options = || Options { model: None, budget_usd: 5.0, team: false, review: false, ..Options::default() };
    let finish = async |first: RunDir| {
        let mut rounds = vec![first];
        loop {
            let last = rounds.last().unwrap();
            assert!(lab.runs.next_round(last).unwrap().is_none(), "it has not even run");
            last.drive().await.unwrap();
            let Some(next) = lab.runs.next_round(last).unwrap() else { return rounds };
            assert!(lab.runs.next_round(last).unwrap().is_none(), "there is already a next one");
            rounds.push(next);
        }
    };
    let ended = |run: &RunDir| run.run().unwrap().attempt.unwrap().rounds.unwrap().ended.unwrap();
    let after = |run: &RunDir| serde_json::to_value(run.measured().unwrap()).unwrap()["after"][0].as_f64().unwrap();

    let rounds = finish(lab.runs.optimise(design(), options(), measure(None), 9).unwrap()).await;
    assert_eq!(rounds.iter().map(after).collect::<Vec<_>>(), [80.0, 60.0, 60.0, 60.0]);
    assert!(ended(&rounds[3]).contains("nothing better"), "{}", ended(&rounds[3]));
    let run = rounds[2].run().unwrap();
    assert_eq!(run.attempt.as_ref().unwrap().builds_on, [2]);
    assert_eq!(run.base, rounds[0].run().unwrap().base, "the review shows everything since the code of the user");
    let brief = hooks::handle(Event::SessionStart, &rounds[2], &Input::default()).unwrap().unwrap().to_string();
    assert!(brief.contains("Round 1 was better") && brief.contains("from 80 to 60"), "{brief}");

    let rounds = finish(lab.runs.optimise(design(), options(), measure(Some(85.0)), 9).unwrap()).await;
    assert_eq!((rounds.len(), ended(&rounds[0]).as_str()), (1, "The goal is reached."));
    let rounds = finish(lab.runs.optimise(design(), options(), measure(None), 1).unwrap()).await;
    assert_eq!((rounds.len(), ended(&rounds[0]).as_str()), (1, "All rounds are done."));

    // Deleting the last one does not start it again.
    let first = lab.runs.optimise(design(), options(), measure(None), 9).unwrap();
    first.drive().await.unwrap();
    let second = lab.runs.next_round(&first).unwrap().unwrap();
    second.cancel().unwrap();
    assert!(lab.runs.next_round(&second).unwrap().is_none(), "the user stopped it");
    lab.runs.delete(&second.run().unwrap().id).unwrap();
    assert!(lab.runs.next_round(&first).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn one_attempt_takes_over_a_part_of_another() {
    let lab = lab("sh:echo $PWD > mine.txt");
    let design = Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
    let options = Options { model: None, budget_usd: 5.0, team: false, review: false, ..Options::default() };
    let way = |text: &str| Way { text: text.into(), model: None };
    let runs = lab.runs.attempt(&design, &options, vec![way("nice"), way("fast")], None).unwrap();
    let id = |run: &RunDir| run.run().unwrap().id;
    for run in &runs {
        run.drive().await.unwrap();
    }
    lab.runs.keep(&id(&runs[0])).unwrap();
    assert!(lab.runs.combine(&id(&runs[0]), &id(&runs[1]), " ").is_err());
    let both = lab.runs.combine(&id(&runs[0]), &id(&runs[1]), "the speed").unwrap();
    let state = both.run().unwrap();
    let attempt = state.attempt.unwrap();
    assert_eq!((attempt.number, attempt.builds_on), (3, vec![1, 2]));
    let read = |run: &RunDir| fs::read_to_string(run.run().unwrap().workspace.join("mine.txt")).unwrap();
    assert_eq!(read(&both), read(&runs[0]));
    let brief = hooks::handle(Event::SessionStart, &both, &Input::default()).unwrap().unwrap().to_string();
    let source = sh(&runs[1].run().unwrap().workspace, "git rev-parse HEAD");
    assert!(brief.contains("the speed") && brief.contains(source.trim()) && brief.contains("nice"), "{brief}");
    // The agent can really look at the other one.
    let other = sh(&state.workspace, &format!("git show {}:./mine.txt", source.trim()));
    assert_eq!(other, read(&runs[1]));
    assert!(!runs[1].run().unwrap().attempt.unwrap().is_dropped, "the choice is open again");
    both.drive().await.unwrap();
    assert_eq!(both.run().unwrap().state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_user_said_is_kept_for_finding_rules() {
    let lab = lab("work");
    let (run, _) = ended(&lab).await;
    assert!(lab.runs.remarks().unwrap().is_empty(), "nobody has said anything");
    run.resume("sh:echo again > made.txt").unwrap();
    run.drive().await.unwrap();
    let remarks = lab.runs.remarks().unwrap();
    assert_eq!((remarks.len(), remarks[0].text.as_str()), (1, "sh:echo again > made.txt"));
    assert_eq!(remarks[0].task, "Test");
}

#[tokio::test(flavor = "multi_thread")]
async fn tests_for_a_file_have_to_notice_mistakes_in_it() {
    let lab = lab("work");
    let code = "export const isAdult = (age) => age >= 18;\nexport const total = (a, b) => a + b;\n";
    fs::write(lab.repo.join("calc.mjs"), code).unwrap();
    sh(&lab.repo, &format!("echo '{{\"scripts\":{{\"test\":\"node --test\"}}}}' > package.json; {COMMIT_ALL} calc"));
    let start = |files: &[&str]| {
        let design = Design { title: "Test".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
        let tests_for = files.iter().map(|file| (*file).to_owned()).collect();
        lab.runs.create(design, Options { budget_usd: 9.0, review: false, tests_for, ..Options::default() })
    };
    let write = |checks: &str| {
        let test = format!(
            "import test from \"node:test\"; import assert from \"node:assert\"; import * as c from \"./calc.mjs\"; \
             test(\"calc\", () => {{ {checks} }});"
        );
        fs::write(lab.repo.join("behaviour"), format!("sh:cat > calc.test.mjs <<'E'\n{test}\nE")).unwrap();
        sh(&lab.repo, &format!("{COMMIT_ALL} behaviour"));
    };
    let check = |run: &RunDir, name: &str| {
        let checks = run.run().unwrap().checks;
        checks.into_iter().find(|check| check.name == name).unwrap_or_else(|| panic!("no check {name}"))
    };

    write("c.isAdult(3); c.total(1, 2);");
    let weak = start(&["calc.mjs"]).unwrap();
    weak.drive().await.unwrap();
    let found = check(&weak, "the tests notice mistakes");
    assert!(found.output.contains("no test failed after 2 of 2 mistakes"), "{}", found.output);
    assert!(found.output.contains("line 1: `export const isAdult = (age) => age < 18;`"), "{}", found.output);

    write("assert.ok(c.isAdult(18)); assert.equal(c.total(1, 2), 3);");
    let good = start(&["calc.mjs"]).unwrap();
    good.drive().await.unwrap();
    assert_eq!(good.run().unwrap().state, State::Ready, "{:?}", good.run().unwrap().checks);
    assert!(good.mistakes().unwrap().iter().all(|mistake| mistake.is_noticed));
    assert_eq!(fs::read_to_string(good.run().unwrap().workspace.join("calc.mjs")).unwrap(), code);
    let brief = hooks::handle(Event::SessionStart, &good, &Input::default()).unwrap().unwrap().to_string();
    assert!(brief.contains("- calc.mjs"), "{brief}");

    fs::write(lab.repo.join("behaviour"), "sh:echo '// more' >> calc.mjs").unwrap();
    sh(&lab.repo, &format!("{COMMIT_ALL} behaviour"));
    let other = start(&["calc.mjs"]).unwrap();
    other.drive().await.unwrap();
    assert!(check(&other, "only tests were changed").output.contains("calc.mjs"));
    assert!(check(&other, "a test reaches every file").output.contains("calc.mjs"));
    assert!(start(&["notes.txt", "a", "b", "c", "d", "e"]).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_that_is_driven_twice_does_not_stop_everything() {
    let lab = lab("hang");
    let run = lab.create();
    let first = spawn(&run);
    until(&run, is_hanging).await;
    let second = tokio::time::timeout(Duration::from_secs(5), spawn(&run)).await;
    second.expect("the second loop leaves the run to the first").unwrap();
    assert!(!run.is_still().unwrap(), "the first loop still drives it");
    run.cancel().unwrap();
    first.await.unwrap();
}

/// Plays CrossHair: tries some numbers instead of all of them.
const PROVER: &str = r#"
import ast, importlib, itertools, sys
def main():
    file = sys.argv[-1]
    sys.path.insert(0, ".")
    module = importlib.import_module(file[:-3].replace("/", "."))
    for part in ast.parse(open(file).read()).body:
        text = isinstance(part, ast.FunctionDef) and ast.get_docstring(part) or ""
        rules = [line.strip() for line in text.splitlines()]
        post = [line[5:].strip() for line in rules if line.startswith("post:")]
        pre = [line[4:].strip() for line in rules if line.startswith("pre:")] or ["True"]
        names = [arg.arg for arg in part.args.args] if post else []
        for values in itertools.product([0, 1, 50, 100, 150], repeat=len(names)) if post else []:
            known = dict(zip(names, values))
            if not eval(pre[0], known): continue
            found = getattr(module, part.name)(*values)
            if not eval(post[0], known | {"__return__": found}):
                print(f"{file}:{part.lineno + 1}: error: false when calling {part.name}{values} (which returns {found})")
                break
        else:
            if post: print(f"{file}:{part.lineno + 1}: info: Confirmed over all paths.")
"#;

const PRICE: &str = r#"mkdir -p app; touch app/__init__.py; printf 'def discount(price: int, percent: int) -> int:\n    if percent > 100:\n        percent = 100\n    return price - price * percent // 100\n' > app/price.py"#;

fn proof(says: &str, post: &str) -> String {
    let text = format!(
        "from app.price import discount\\n\\n\\ndef in_range(price: int, percent: int) -> int:\\n    \"\"\"{says}\\n\\n    pre: price >= 0 and percent >= 0\\n    post: {post}\\n    \"\"\"\\n    return discount(price, percent)\\n"
    );
    format!("printf '{text}' > app/price_promises.py")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_promise_has_to_be_proven_before_the_work_is_ready() {
    const SAYS: &str = "A discount never makes a price negative.";
    const RANGE: &str = "0 <= __return__ <= price";
    let lab = lab(&format!("sh:{PRICE}"));
    let provers = lab._dir.path().join("data/provers/crosshair-0.0.118");
    let options = || Options { budget_usd: 9.0, review: false, promises: vec![SAYS.into()], ..Options::default() };
    let design = || Design { title: "Price".into(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
    let run = lab.runs.create(design(), options()).unwrap();
    let blocking = |run: &RunDir| {
        let failed = run.run().unwrap().checks.into_iter().filter(|check| check.is_blocking());
        failed.map(|check| (check.name, check.output)).collect::<Vec<_>>()
    };
    run.drive().await.unwrap();
    let failed = blocking(&run);
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert!(failed[0].0 == "every promise has a proof" && failed[0].1.contains(SAYS), "{failed:?}");

    run.resume(&format!("sh:{}", proof(SAYS, RANGE))).unwrap();
    run.drive().await.unwrap();
    let failed = blocking(&run);
    assert!(failed.len() == 1 && failed[0].1.contains("CrossHair is not on this computer"), "{failed:?}");

    for version in 10..16 {
        let folder = provers.join(format!("3.{version}/crosshair"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("main.py"), PROVER).unwrap();
        fs::write(folder.join("__init__.py"), "").unwrap();
    }
    fs::write(provers.join("ready"), "").unwrap();
    // It holds for every price, but no mistake in the code would break it.
    run.resume(&format!("sh:{}", proof(SAYS, "True"))).unwrap();
    run.drive().await.unwrap();
    let failed = blocking(&run);
    assert!(failed.len() == 1 && failed[0].0 == "the proofs notice mistakes", "{failed:?}");
    assert!(failed[0].1.contains("app/price.py:2"), "{failed:?}");

    run.resume(&format!("sh:{}; sed -i 's/percent > 100/percent > 200/' app/price.py", proof(SAYS, RANGE))).unwrap();
    run.drive().await.unwrap();
    let failed = blocking(&run);
    assert!(failed.len() == 1 && failed[0].1.contains("It is not true for in_range(50, 150)."), "{failed:?}");

    run.resume("sh:sed -i 's/percent > 200/percent > 100/' app/price.py").unwrap();
    run.drive().await.unwrap();
    assert_eq!(blocking(&run), []);
    assert_eq!(run.run().unwrap().state, State::Ready);
    let proven = run.proven().unwrap();
    assert!(proven.len() == 1 && proven[0].is_new && proven[0].proof.mistakes.iter().any(|it| it.is_noticed));
    assert_eq!(sh(&run.run().unwrap().workspace, "git status --short"), "");

    // Now it is part of the project, and the next agent has to keep it.
    assert_eq!(lab.runs.merge(&run.run().unwrap().id).unwrap().outcome, Outcome::Merged);
    fs::write(
        lab.repo.join("behaviour"),
        format!("sh:{}; echo '# more' >> app/price.py", proof(SAYS, "0 <= __return__")),
    )
    .unwrap();
    sh(&lab.repo, "git commit -qam behaviour");
    let next = lab.create();
    next.drive().await.unwrap();
    let failed = blocking(&next);
    assert!(failed.len() == 1 && failed[0].1.contains(&format!("What is proven for \"{SAYS}\"")), "{failed:?}");
    assert!(failed[0].1.contains(&format!("Before: post: {RANGE}\nNow: post: 0 <= __return__")), "{failed:?}");
    next.resume("sh:git checkout HEAD~1 -- app/price_promises.py 2>/dev/null; rm app/price.py; printf 'def discount(price: int, percent: int) -> int:\\n    return price - percent\\n' > app/price.py").unwrap();
    next.drive().await.unwrap();
    let failed = blocking(&next);
    assert!(
        failed.iter().any(|(name, said)| name == "the promises are proven" && said.contains("in_range(0, 1)")),
        "{failed:?}"
    );

    // One that was broken before is no reason to stop, unless it is what was asked for.
    sh(
        &lab.repo,
        "sed -i 's/percent > 100/percent > 200/' app/price.py; echo 'sh:echo \"# more\" >> app/price.py' > behaviour; git commit -qam broken",
    );
    let other = lab.create();
    other.drive().await.unwrap();
    assert_eq!(blocking(&other), []);
    let asked = lab.runs.create(design(), options()).unwrap();
    asked.drive().await.unwrap();
    let failed = blocking(&asked);
    assert!(failed.len() == 1 && failed[0].0 == "the promises are proven", "{failed:?}");
}
