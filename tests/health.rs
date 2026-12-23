use std::{fs, path::Path, process::Command};

use fastproj::{analyze::analyze, health::examine};

fn sh(folder: &Path, script: &str) {
    assert!(Command::new("sh").args(["-ec", script]).current_dir(folder).status().unwrap().success());
}

#[test]
fn finds_code_that_needs_care() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |name: &str, text: &str| {
        fs::create_dir_all(root.join(name).parent().unwrap()).unwrap();
        fs::write(root.join(name), text).unwrap();
    };
    let long = "\n".repeat(20);
    write("a/one.ts", &format!("import {{ two }} from \"../b/two\";{long}export const one = () => two();\n"));
    write("b/two.ts", &format!("import {{ three }} from \"../a/three\";{long}export const two = () => three();\n"));
    write("a/three.ts", "export const three = () => 3;\n");
    write("a/alone.ts", &format!("export const alone = () => 1;{long}\n"));
    write("a/named.ts", "export const named = () => 1;\n");
    write("jobs.json", "{ \"run\": \"a/named.ts\" }");
    write("a/busy.ts", &format!("import {{ one }} from \"./one\";{long}export const busy = () => one();\n"));
    write("tests/one.test.ts", "import { one } from \"../a/one\";\none();\n");
    sh(
        root,
        "git init -q; git config user.name t; git config user.email t@t; git add -A; git commit -qm start
         for n in 1 2 3 4 5 6; do echo \"// $n\" >> a/busy.ts; git commit -qam \"Fix number $n\"; done",
    );
    let health = examine(root, &analyze(root).unwrap()).unwrap();
    let of = |pick: fn(&fastproj::health::FileHealth) -> bool| -> Vec<_> {
        health.files.iter().filter(|file| pick(file)).map(|file| file.file.as_str()).collect()
    };
    assert_eq!(of(|file| file.is_busy), ["a/busy.ts"]);
    assert_eq!((health.files[0].changes, health.files[0].fixes), (7, 6));
    assert_eq!(of(|file| file.is_untested), ["a/busy.ts", "a/alone.ts"]);
    assert_eq!(of(|file| file.is_unused), ["a/busy.ts", "a/alone.ts"]);
    assert_eq!(health.circles.len(), 1);
    assert_eq!(health.circles[0].folders, ["a", "b"]);
    assert_eq!(health.circles[0].closing.len(), 1);
}
