//! Needs podman or docker, and downloads a small image the first time.

use std::{path::Path, process::Command};

use fastproj::{
    config::Config,
    sandbox::{Purpose, Sandbox},
    surroundings::Surroundings,
};

const CONFIG: &str = r#"
[[containers]]
name = "box"
image = "docker.io/library/busybox:stable"
sockets = "/files"
command = "touch /files/file && sleep 300"
ready = "test -e /files/file"

[env]
BOX = "{box}/file"

[[prepare]]
command = "test -e $BOX && echo filled > filled.txt"
"#;

#[test]
fn containers_are_separate_reachable_without_a_network_and_removed() {
    let config: Config = toml::from_str(CONFIG).unwrap();
    let worktree = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    assert!(Command::new("git").args(["init", "-q"]).current_dir(&worktree).status().unwrap().success());

    let [first, second] = [(); 2].map(|()| Surroundings::start(&config).unwrap());
    assert_ne!(first.variables["BOX"], second.variables["BOX"]);
    first.prepare(&config, worktree.path(), Purpose::Check, None).unwrap();
    assert!(worktree.path().join("filled.txt").exists());

    let sees = |surroundings: &Surroundings, file: &str| {
        let sandbox = Sandbox {
            instead: None,
            purpose: Purpose::Check,
            workspace: worktree.path(),
            directory: Path::new(""),
            shared: surroundings.shared().collect(),
            readable: Vec::new(),
            is_scratch: false,
            variables: Vec::new(),
        };
        sandbox.command("test").unwrap().args(["-e", file]).status().unwrap().success()
    };
    assert!(sees(&first, &first.variables["BOX"]));
    assert!(!sees(&first, &second.variables["BOX"]), "a run can reach the database of another run");
    let file = first.variables["BOX"].clone();
    drop(first);
    assert!(!Path::new(&file).exists());
}
