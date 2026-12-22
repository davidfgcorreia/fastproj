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
    design::Design,
    run::{
        Options, Run, RunDir, Runs, State,
        hooks::{self, Event, Input},
    },
};
use tempfile::TempDir;

const AGENT: &str = r#"#!/bin/sh
for prompt; do :; done
case "$prompt" in Build*) act=$(cat behaviour);; *) act=$prompt;; esac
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
        fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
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
        self.runs.create(design, Options { model: None, budget_usd: 1.0 }).unwrap()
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
    let run = runs.create(design, Options { model: None, budget_usd: 1.0 }).unwrap();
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
