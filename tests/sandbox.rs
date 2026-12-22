use std::{fs, path::Path};

use fastproj::sandbox;

#[test]
fn agent_code_changes_its_worktree_and_nothing_else() {
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let [worktree, outside] = ["worktree", "outside"].map(|name| dir.path().join(name));
    fs::create_dir_all(&worktree).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(worktree.join(".git"), "gitdir: /original").unwrap();
    let run = |script: &str| {
        let output = sandbox::command("sh", &worktree, &[]).unwrap().args(["-c", script]).output().unwrap();
        let errors = String::from_utf8(output.stderr).unwrap();
        assert!(!errors.contains("bwrap:"), "{errors}");
        output.status.success()
    };

    assert!(run("echo ok > made.txt"));
    assert!(worktree.join("made.txt").exists());
    assert!(!run(&format!("echo bad > {}/made.txt", outside.display())));
    assert!(!outside.join("made.txt").exists());
    assert!(!run("echo gitdir: /elsewhere > .git"));
    assert!(
        run("test ! -e ~/.ssh && test ! -e ~/.claude.json && test ! -e ~/.claude/projects"),
        "personal files are visible"
    );
    if Path::new(env!("HOME")).join(".cargo").is_dir() {
        run("touch ~/.cargo/fastproj-was-here");
        assert!(!Path::new(env!("HOME")).join(".cargo/fastproj-was-here").exists());
    }
}
