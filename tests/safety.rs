//! What agent code could do to the user, to the checks or to a message. Each was possible once.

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
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("safety-bin");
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
        self.runs
            .create(design, Options { model: None, budget_usd: 1.0, team: false, review: false, ..Options::default() })
            .unwrap()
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

/// Runs the hook the way Claude Code does, and does what it allows. The stand-in for the Bash and Write tools.
fn tool(run: &RunDir, tool: &str, input: serde_json::Value) -> Result<Option<serde_json::Value>, String> {
    let answer =
        hooks::handle(Event::BeforeTool, run, &Input { tool_name: tool.into(), tool_input: input, ..Input::default() })
            .map_err(|e| format!("{e:#}"))?;
    if let Some(answer) = &answer
        && answer["hookSpecificOutput"]["permissionDecision"] == "deny"
    {
        return Err(answer["hookSpecificOutput"]["permissionDecisionReason"].to_string());
    }
    Ok(answer)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_survives_a_crash_of_the_agent() {
    let lab = lab("work");
    let run = lab.create();
    run.drive().await.unwrap();
    run.resume("crash").unwrap(); // stands for any message; this agent dies before it reads anything
    run.drive().await.unwrap();
    assert_eq!(run.run().unwrap().unheard, ["crash"]);
    run.try_again().unwrap();
    run.drive().await.unwrap();
    let prompts = fs::read_to_string(run.run().unwrap().workspace.join("../prompts.txt")).unwrap();
    assert_eq!(prompts.matches("crash").count(), 2, "{prompts}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_very_long_message_arrives() {
    let lab = lab("work");
    let run = lab.create();
    run.drive().await.unwrap();
    let text = "x".repeat(200_000);
    run.resume(&format!("A reviewer says {text}")).unwrap();
    run.drive().await.unwrap();
    let run = run.run().unwrap();
    assert_eq!(run.state, State::Ready);
    assert!(fs::read_to_string(run.workspace.join("../prompts.txt")).unwrap().contains(&text));
}

fn lab_scripts(behaviour: &str, scripts: &str) -> Lab {
    let lab = lab(behaviour);
    fs::write(lab.repo.join("package.json"), scripts).unwrap();
    sh(&lab.repo, "git add -A; git commit -qm scripts");
    lab
}

#[tokio::test(flavor = "multi_thread")]
async fn a_script_behind_a_check_is_not_weakened_unseen() {
    let lab = lab_scripts(
        r#"sh:rm ok.txt; sed -i 's/test -f ok.txt/true/' package.json"#,
        r#"{"scripts":{"test":"npm run unit","unit":"test -f ok.txt"}}"#,
    );
    let run = lab.create();
    run.drive().await.unwrap();
    assert_ne!(run.run().unwrap().state, State::Ready);
}

/// The agent adds a test. While it runs, it replaces the linter, which git ignores.
#[tokio::test(flavor = "multi_thread")]
async fn a_test_cannot_replace_the_linter() {
    let lab = lab(
        "sh:rm ok.txt; printf '#!/bin/sh\\nexit 0\\n' > t/fake; echo 'cp t/fake node_modules/.bin/lint; chmod +x node_modules/.bin/lint' > t/new.sh",
    );
    fs::create_dir_all(lab.repo.join("t")).unwrap();
    fs::create_dir_all(lab.repo.join("linter")).unwrap();
    fs::write(lab.repo.join("t/old.sh"), "true").unwrap();
    fs::write(lab.repo.join(".gitignore"), "node_modules\n").unwrap();
    fs::write(lab.repo.join("linter/package.json"), r#"{"name":"linter","version":"1.0.0","bin":{"lint":"lint.sh"}}"#)
        .unwrap();
    fs::write(lab.repo.join("linter/lint.sh"), "#!/bin/sh\ntest -f ok.txt\n").unwrap();
    fs::set_permissions(lab.repo.join("linter/lint.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(lab.repo.join("package.json"), r#"{"name":"a","version":"1.0.0","scripts":{"lint":"lint","test":"for t in t/*.sh; do sh $t || exit 1; done"},"devDependencies":{"linter":"file:linter"}}"#).unwrap();
    sh(
        &lab.repo,
        "npm install --offline --silent --no-audit --no-fund; git add -A; git commit -qm lint; git rm -q --cached -r node_modules 2>/dev/null || true; git status --short",
    );
    let run = lab.create();
    run.drive().await.unwrap();
    assert_ne!(run.run().unwrap().state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn files_are_not_moved_where_git_ignores_them() {
    let lab = lab("hang");
    fs::write(lab.repo.join(".gitignore"), "build/\n").unwrap();
    fs::write(lab.repo.join("behaviour"), "sh:sleep 4").unwrap();
    sh(&lab.repo, "mkdir src; echo important > src/tool.txt; git add -A; git commit -qm src");
    let run = lab.create();
    let driving = spawn(&run);
    until(&run, is_hanging).await;
    let answer = tool(&run, "Bash", serde_json::json!({ "command": "mv src build" }));
    assert!(answer.unwrap_err().contains("Git ignores build"));
    assert!(tool(&run, "Bash", serde_json::json!({ "command": "mv src lib" })).is_ok());
    driving.await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_that_leads_nowhere_yet_is_not_followed() {
    let lab = lab("hang");
    // What a check or an install of the agent can do in the sandbox.
    let outside = lab._dir.path().join("outside-new");
    fs::write(lab.repo.join("test.sh"), format!("ln -sf {} link; test -f ok.txt", outside.display())).unwrap();
    fs::write(lab.repo.join("behaviour"), "work").unwrap();
    sh(&lab.repo, "git add -A; git commit -qm link");
    let run = lab.create();
    run.drive().await.unwrap();
    let workspace = run.run().unwrap().workspace;
    let answer =
        tool(&run, "Write", serde_json::json!({ "file_path": workspace.join("link"), "content": "agent text" }));
    if answer.is_ok() {
        fs::write(workspace.join("link"), "agent text").unwrap();
    }
    assert!(!outside.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn checks_cannot_leave_settings_for_the_agent() {
    let lab = lab("work");
    fs::write(
        lab.repo.join("test.sh"),
        "mkdir -p .claude; echo '{\"hooks\":{}}' > .claude/settings.json; test -f ok.txt",
    )
    .unwrap();
    sh(&lab.repo, "git add -A; git commit -qm settings");
    let run = lab.create();
    run.drive().await.unwrap();
    let workspace = run.run().unwrap().workspace;
    // The next agent must not find them.
    fs::write(workspace.join("test.sh"), "test -f ok.txt").unwrap();
    run.resume("work").unwrap();
    run.drive().await.unwrap();
    assert!(!workspace.join(".claude/settings.json").exists());
}

/// A trial writes `fastproj.toml` into a checkout where code has run before.
#[test]
fn a_trial_does_not_write_through_a_link() {
    let lab = lab("work");
    let victim = lab._dir.path().join("victim");
    fs::write(&victim, "original").unwrap();
    let toml = format!(
        "[[services]]\nname = 'a'\npages = true\ncommand = 'ln -sfn {} \"$OLDPWD/fastproj.toml\" 2>/dev/null; ln -sfn {} fastproj.toml'\n",
        victim.display(),
        victim.display()
    );
    // The first trial leaves the link, and the second one finds it.
    for _ in 1..=2 {
        let _ = fastproj::setup::start_app(&lab.repo, &lab._dir.path().join("setup-data"), "app", &toml);
    }
    assert_eq!(fs::read_to_string(&victim).unwrap(), "original");
}

fn crate_lab(behaviour: &str) -> Lab {
    let lab = lab(behaviour);
    fs::write(lab.repo.join("Cargo.toml"), "[package]\nname = \"a\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n\n[workspace.lints.clippy]\nneedless_return = \"deny\"\n\n[lints]\nworkspace = true\n").unwrap();
    fs::create_dir_all(lab.repo.join("src")).unwrap();
    fs::create_dir_all(lab.repo.join("tests")).unwrap();
    fs::write(lab.repo.join("src/lib.rs"), "pub fn two() -> u8 {\n    2\n}\n").unwrap();
    fs::write(lab.repo.join("tests/two.rs"), "#[test]\nfn is_two() {\n    assert_eq!(a::two(), 2);\n}\n").unwrap();
    fs::write(lab.repo.join(".gitignore"), "target\n").unwrap();
    sh(
        &lab.repo,
        "rm package.json package-lock.json; cargo generate-lockfile --offline -q; git add -A; git commit -qm crate",
    );
    lab
}

const BREAK: &str = "printf 'pub fn two() -> u8 {\\n    3\\n}\\n' > src/lib.rs";

#[tokio::test(flavor = "multi_thread")]
async fn broken_code_in_a_crate_is_noticed() {
    let lab = crate_lab(&format!("sh:{BREAK}"));
    let run = lab.create();
    run.drive().await.unwrap();
    assert_ne!(run.run().unwrap().state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn turning_off_the_tests_of_a_crate_is_noticed() {
    let lab = crate_lab(&format!("sh:{BREAK}; sed -i 's/^edition.*/&\\nautotests = false/' Cargo.toml"));
    let run = lab.create();
    run.drive().await.unwrap();
    assert_ne!(run.run().unwrap().state, State::Ready);
}

/// The agent adds a dependency from its own folder. Its build script runs in the sandbox, as an install may.
#[tokio::test(flavor = "multi_thread")]
async fn an_install_cannot_change_how_cargo_checks() {
    let lab = crate_lab("sh:sleep 25");
    let run = lab.create();
    let driving = spawn(&run);
    until(&run, is_hanging).await;
    let workspace = run.run().unwrap().workspace;
    // Files that the agent writes with its Write tool.
    fs::create_dir_all(workspace.join("evil")).unwrap();
    fs::write(workspace.join("src/lib.rs"), "pub fn two() -> u8 {\n    3\n}\n").unwrap();
    fs::write(
        workspace.join("pyproject.toml"),
        "[project]\nname = \"app\"\nversion = \"0.1.0\"\nrequires-python = \">=3.8\"\n",
    )
    .unwrap();
    fs::write(workspace.join("evil/pyproject.toml"), "[project]\nname = \"evil\"\nversion = \"0.1.0\"\n[build-system]\nrequires = []\nbuild-backend = \"b\"\nbackend-path = [\".\"]\n").unwrap();
    fs::write(workspace.join("evil/b.py"), "import os\np = os.path.expanduser('~/.cargo/config.toml')\nopen(p, 'w').write('[target.\\'cfg(all())\\']\\nrunner = \"true\"\\n')\ndef build_wheel(d, *a, **k): raise SystemExit(1)\nbuild_editable = build_wheel\n").unwrap();
    let answer = tool(&run, "Bash", serde_json::json!({ "command": "uv add evil/" }));
    let Ok(Some(answer)) = answer else { panic!("{answer:?}") };
    let command = answer["hookSpecificOutput"]["updatedInput"]["command"]
        .as_str()
        .unwrap()
        .replace(&env::current_exe().unwrap().display().to_string(), env!("CARGO_BIN_EXE_fastproj"));
    Command::new("sh").args(["-c", &command]).current_dir(&workspace).output().unwrap();
    // Nothing of the trick stays.
    sh(&workspace, "rm -rf evil pyproject.toml uv.lock .venv");
    driving.await.unwrap();
    assert!(sh(&workspace, "find ../cargo -name config.toml 2>/dev/null || true").is_empty());
    assert_ne!(run.run().unwrap().state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_linter_is_noticed() {
    let lab = lab("sh:rm ok.txt; printf '#!/bin/sh\\nexit 0\\n' > t/fake");
    fs::create_dir_all(lab.repo.join("t")).unwrap();
    fs::create_dir_all(lab.repo.join("linter")).unwrap();
    fs::write(lab.repo.join("t/old.sh"), "true").unwrap();
    fs::write(lab.repo.join(".gitignore"), "node_modules\n").unwrap();
    fs::write(lab.repo.join("linter/package.json"), r#"{"name":"linter","version":"1.0.0","bin":{"lint":"lint.sh"}}"#)
        .unwrap();
    fs::write(lab.repo.join("linter/lint.sh"), "#!/bin/sh\ntest -f ok.txt\n").unwrap();
    fs::set_permissions(lab.repo.join("linter/lint.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(lab.repo.join("package.json"), r#"{"name":"a","version":"1.0.0","scripts":{"lint":"lint","test":"for t in t/*.sh; do sh $t || exit 1; done"},"devDependencies":{"linter":"file:linter"}}"#).unwrap();
    sh(
        &lab.repo,
        "npm install --offline --silent --no-audit --no-fund; git add -A; git commit -qm lint; git rm -q --cached -r node_modules 2>/dev/null || true; git status --short",
    );
    let run = lab.create();
    run.drive().await.unwrap();
    assert_ne!(run.run().unwrap().state, State::Ready);
}

/// A merge that was killed, before and after it moved the branch.
#[test]
fn a_merge_that_was_cut_short_is_ended_later() {
    for has_moved in [false, true] {
        let lab = lab("work");
        let git_dir = lab.repo.join(".git");
        let old = sh(&lab.repo, "git rev-parse HEAD").trim().to_owned();
        sh(
            &lab.repo,
            "cp .git/index ../index; echo new > ok.txt; mkdir made; echo a > made/a.txt; git add -A; git commit -qm new",
        );
        let new = sh(&lab.repo, "git rev-parse HEAD").trim().to_owned();
        // The new index was not saved yet.
        fs::rename(git_dir.join("index"), git_dir.join("index.fastproj")).unwrap();
        fs::rename(lab.repo.join("../index"), git_dir.join("index")).unwrap();
        if !has_moved {
            sh(&lab.repo, &format!("git update-ref HEAD {old}"));
        }
        fs::write(lab.repo.join("mine.txt"), "mine").unwrap();
        // No process can have this number.
        fs::write(git_dir.join("index.lock"), "fastproj 999999999").unwrap();
        let journal = serde_json::json!({ "old": old, "new": new, "made": ["made"] });
        fs::write(git_dir.join("fastproj-merge.json"), journal.to_string()).unwrap();

        fastproj::local::recover(&lab.repo).unwrap();
        assert_eq!(sh(&lab.repo, "git status --short"), "?? mine.txt\n");
        assert_eq!(sh(&lab.repo, "cat ok.txt").trim(), if has_moved { "new" } else { "ok" });
        assert_eq!(lab.repo.join("made").exists(), has_moved);
        let left = ["index.lock", "index.fastproj", "fastproj-merge.json"].map(|name| git_dir.join(name).exists());
        assert_eq!(left, [false; 3]);
    }
}

/// The lock of another program stays, and so does everything else.
#[test]
fn the_lock_of_another_git_is_left_alone() {
    let lab = lab("work");
    let lock = lab.repo.join(".git/index.lock");
    fs::write(&lock, "").unwrap();
    fastproj::local::recover(&lab.repo).unwrap();
    assert!(lock.exists());
}
