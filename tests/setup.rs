//! Needs Chrome, or a browser that Playwright downloaded.

use std::{fs, process::Command};

use fastproj::setup::attempt;
use tempfile::TempDir;

#[test]
fn trying_a_config_shows_the_first_page_or_says_what_is_wrong() {
    let dir = TempDir::new().unwrap();
    let (repo, data) = (dir.path().join("repo"), dir.path().join("data"));
    fs::create_dir_all(&repo).unwrap();
    fs::create_dir_all(&data).unwrap();
    fs::write(repo.join("index.html"), "<h1>Shop</h1>").unwrap();
    fs::write(repo.join("empty.html"), "").unwrap();
    let commit = "git init -q && git add -A && git -c user.name=t -c user.email=t@t commit -qm first";
    assert!(Command::new("sh").args(["-c", commit]).current_dir(&repo).status().unwrap().success());

    let config = |command: &str| format!("[[services]]\nname = \"web\"\npages = true\ncommand = '''{command}'''\n");
    let problem = |toml: &str| format!("{:#}", attempt(&repo, &data, toml).unwrap_err());

    let server = "python3 -m http.server --bind 127.0.0.1 {port}";
    let shown = attempt(&repo, &data, &config(server)).unwrap();
    assert_eq!(shown.path, "/");
    assert!(shown.picture.len() > 1000);
    assert!(!repo.join("fastproj.toml").exists(), "trying it does not save it");

    assert!(problem(&config("echo no such module; exit 1")).contains("no such module"));
    let missing = problem(&config(&format!("{server} --directory /nowhere")));
    assert!(missing.contains("404") && missing.contains("GET /"), "{missing}");
    assert!(problem("[[service]]").contains("unknown field"));
    assert!(problem("").contains("no services"));
}
