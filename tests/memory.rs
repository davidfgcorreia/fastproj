//! On its own, because only the last few folders are remembered.

use std::{fs, process::Command, sync::Arc};

use fastproj::analyze::{analyze, memory};

#[test]
fn code_is_read_again_only_when_it_changed() {
    let repo = tempfile::tempdir().unwrap();
    let git =
        |args: &[&str]| assert!(Command::new("git").args(args).current_dir(repo.path()).status().unwrap().success());
    git(&["init", "--quiet"]);
    let write = |text: &str| fs::write(repo.path().join("a.ts"), text).unwrap();
    write("export const aa = () => 1;\n");
    let first = analyze(repo.path()).unwrap();
    assert!(Arc::ptr_eq(&first, &analyze(repo.path()).unwrap()));
    // As long as before, and with the old time put back, as a program that hides a change would do.
    let old = fs::metadata(repo.path().join("a.ts")).unwrap().modified().unwrap();
    write("export const ab = () => 1;\n");
    fs::File::options().write(true).open(repo.path().join("a.ts")).unwrap().set_modified(old).unwrap();
    // The page can still show the old one until the new one is read.
    assert_eq!(memory::latest(repo.path()).unwrap().mark, first.mark);
    let second = analyze(repo.path()).unwrap();
    assert_ne!(first.mark, second.mark);
    fs::write(repo.path().join("b.ts"), "import { ab } from \"./a\";\nexport const b = ab;\n").unwrap();
    let third = analyze(repo.path()).unwrap();
    assert_eq!((second.modules.nodes.len(), third.modules.nodes.len()), (1, 2));
    fs::remove_file(repo.path().join("b.ts")).unwrap();
    assert_eq!(analyze(repo.path()).unwrap().modules.nodes.len(), 1);
}

/// Every task begins in a folder of its own.
#[test]
fn the_same_code_in_another_folder_is_not_read_again() {
    let folder = |text: &str| {
        let folder = tempfile::tempdir().unwrap();
        assert!(Command::new("git").args(["init", "--quiet"]).current_dir(folder.path()).status().unwrap().success());
        fs::write(folder.path().join("a.ts"), text).unwrap();
        folder
    };
    let [one, same, other] = ["const a = 1;\n", "const a = 1;\n", "const b = 1;\n"].map(folder);
    let [one, same, other] = [&one, &same, &other].map(|folder| analyze(folder.path()).unwrap());
    assert!(Arc::ptr_eq(&one.analysis, &same.analysis));
    assert!(!Arc::ptr_eq(&one.analysis, &other.analysis));
}
