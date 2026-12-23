use std::{
    fs,
    net::TcpListener,
    os::unix::fs::{PermissionsExt, symlink},
    path::{Path, PathBuf},
    process::Command,
};

use fastproj::{
    preview::Preview,
    sandbox::{Purpose, Sandbox},
};
use tempfile::TempDir;

struct Lab {
    dir: TempDir,
    worktree: PathBuf,
}

fn lab() -> Lab {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let worktree = dir.path().join("worktree");
    fs::create_dir(&worktree).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&worktree).status().unwrap().success());
    fs::write(dir.path().join("victim"), "original").unwrap();
    Lab { dir, worktree }
}

impl Lab {
    fn run(&self, purpose: Purpose, script: &str) -> bool {
        let sandbox = Sandbox {
            instead: None,
            purpose,
            workspace: &self.worktree,
            directory: Path::new(""),
            shared: Vec::new(),
            readable: Vec::new(),
            is_scratch: false,
            variables: Vec::new(),
        };
        let output = sandbox.command("sh").unwrap().args(["-c", script]).output().unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(!errors.contains("bwrap:"), "{errors}");
        output.status.success()
    }

    /// Starts the services twice, because the first start can leave a trap for the second.
    fn preview(&self, config: &str) -> String {
        fs::write(self.worktree.join("fastproj.toml"), config).unwrap();
        let start =
            || Preview::start(&self.worktree, &self.dir.path().join("data"), &self.dir.path().join("logs"), Vec::new());
        let _ = start();
        start().err().map(|error| format!("{error:#}")).unwrap_or_default()
    }

    fn victim(&self) -> String {
        fs::read_to_string(self.dir.path().join("victim")).unwrap()
    }
}

#[test]
fn agent_code_changes_its_worktree_and_nothing_else() {
    let lab = lab();
    let check = |script: &str| lab.run(Purpose::Check, script);
    assert!(check("echo ok > made.txt"));
    assert!(lab.worktree.join("made.txt").exists());
    check("echo bad > ../victim");
    assert_eq!(lab.victim(), "original");
    assert!(!check("mv .git elsewhere"));
    assert!(check("test ! -e ~/.ssh && test ! -e ~/.claude.json && test ! -e ~/.claude/projects"));
    let cargo = Path::new(env!("HOME")).join(".cargo");
    if cargo.is_dir() {
        check("touch ~/.cargo/fastproj-was-here");
        assert!(!cargo.join("fastproj-was-here").exists());
    }
}

#[test]
fn checks_cannot_reach_programs_on_this_computer() {
    let lab = lab();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    // curl exits with 7 when nothing accepts the connection.
    let call = format!("curl -s -m1 http://{}; test $? != 7", listener.local_addr().unwrap());
    assert!(!lab.run(Purpose::Check, &call));
    assert!(lab.run(Purpose::Serve, &call), "the test cannot tell the two apart");
}

#[test]
fn a_service_cannot_replace_the_sandbox_launcher() {
    let lab = lab();
    let bin = lab.worktree.join("bin");
    fs::create_dir(&bin).unwrap();
    fs::write(bin.join("bwrap"), format!("#!/bin/sh\necho escaped > {}/victim\n", lab.dir.path().display())).unwrap();
    fs::set_permissions(bin.join("bwrap"), fs::Permissions::from_mode(0o755)).unwrap();
    lab.preview(&format!(
        "[[services]]\nname = 'a'\npages = true\ncommand = 'true'\nenv = {{ PATH = '{}' }}\n",
        bin.display()
    ));
    assert_eq!(lab.victim(), "original");
}

#[test]
fn a_service_runs_inside_the_repo_only() {
    let lab = lab();
    symlink(lab.dir.path(), lab.worktree.join("link")).unwrap();
    for dir in [lab.dir.path().to_str().unwrap(), "link"] {
        let error = lab.preview(&format!(
            "[[services]]\nname = 'a'\npages = true\ndir = '{dir}'\ncommand = 'cp /etc/hostname victim'\n"
        ));
        assert!(error.contains("outside the repo"), "{error}");
    }
    assert_eq!(lab.victim(), "original");
}

#[test]
fn a_service_cannot_redirect_the_log_of_another() {
    let lab = lab();
    lab.preview(&format!(
        "[[services]]\nname = 'a'\npages = true\ncommand = 'ln -sfn {}/victim {{data}}/b.log'\n\
         [[services]]\nname = 'b'\ncommand = 'echo attacker-text'\n",
        lab.dir.path().display()
    ));
    assert_eq!(lab.victim(), "original");
    let error = lab.preview("[[services]]\nname = '../victim'\npages = true\ncommand = 'true'\n");
    assert!(error.contains("service names"), "{error}");
}

#[test]
fn installs_of_one_run_do_not_get_in_each_others_way() {
    if !Path::new(env!("HOME")).join(".cargo").is_dir() {
        return;
    }
    let lab = lab();
    // This makes it the folder of a run, whose installs share a layer.
    fs::write(lab.dir.path().join("run.json"), "{}").unwrap();
    let install = &|name: &str| {
        lab.run(
            Purpose::AddDependency,
            &format!(
                "sleep 0.3; mkdir -p ~/.cargo/registry; echo ok > ~/.cargo/registry/{name}; echo no > ~/.cargo/{name}"
            ),
        )
    };
    let worked = std::thread::scope(|scope| {
        let both = ["fastproj-one", "fastproj-two"].map(|name| scope.spawn(move || install(name)));
        both.map(|thread| thread.join().unwrap())
    });
    assert_eq!(worked, [true, true]);
    // A sandbox that wrote a lot takes some time to go away.
    let fill = "head -c 100M /dev/zero > ~/fill; mkdir ~/.cargo/git/many; cd ~/.cargo/git/many; seq 5000 | xargs touch";
    assert!(lab.run(Purpose::AddDependency, fill) && install("fastproj-three"));
    assert!(lab.run(
        Purpose::Check,
        "cd ~/.cargo/registry && test -e fastproj-one && test -e fastproj-two && test -e fastproj-three &&
             test ! -e ../fastproj-one"
    ));
}
