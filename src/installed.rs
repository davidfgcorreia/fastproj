//! The packages that are installed in a worktree. Checks run them, so agent code must not change them, and package
//! managers often share their files with every other project of the user.

use std::{
    collections::BTreeMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

const FOLDERS: [&str; 2] = ["node_modules", ".venv"];
/// Folders with a dot hold caches and generated code, except for these.
const PACKAGES: [&str; 2] = [".bin", ".pnpm"];
/// Tools write these again whenever they like.
const WRITTEN_AGAIN: [&str; 2] = ["pyc", "lock"];
/// Python runs these when it starts, also when they are new.
const RUN_AT_START: [&str; 3] = [".pth", "sitecustomize.py", "usercustomize.py"];

/// What changes when somebody writes to a file. Programs cannot set the time of the last one.
type State = (u64, u64, i64, i64);

/// Gives the worktree files of its own, where they were links to the cache of the user. Writing to such a link changes
/// the file for all projects. Returns the state of what checks run.
pub fn settle(worktree: &Path) -> Result<BTreeMap<PathBuf, State>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![(worktree.to_owned(), false)];
    while let Some((folder, is_installed)) = folders.pop() {
        for entry in fs::read_dir(&folder).with_context(|| format!("read {}", folder.display()))? {
            let entry = entry?;
            let (path, kind) = (entry.path(), entry.file_type()?);
            let name = entry.file_name().to_string_lossy().into_owned();
            if kind.is_dir() {
                let is_package = is_installed && (!name.starts_with('.') || PACKAGES.contains(&&*name));
                let starts = FOLDERS.contains(&&*name);
                // Links in caches have to go as well, so nothing is left out here.
                if name != ".git" {
                    folders.push((path, starts || is_package));
                }
                continue;
            }
            let mut info = entry.metadata()?;
            if kind.is_file() && info.nlink() > 1 {
                own(&path).with_context(|| format!("copy {}", path.display()))?;
                info = fs::symlink_metadata(&path)?;
            }
            let is_written_again = WRITTEN_AGAIN.iter().any(|end| name.ends_with(&format!(".{end}")));
            let is_record = folder.extension().is_some_and(|end| end == "dist-info");
            if is_installed && !is_written_again && !is_record {
                let state = if name.ends_with(".pth") && kind.is_file() {
                    // Package managers write the same text again.
                    let mut hash = DefaultHasher::new();
                    fs::read(&path)?.hash(&mut hash);
                    (hash.finish(), info.len(), 0, 0)
                } else {
                    (info.ino(), info.len(), info.ctime(), info.ctime_nsec())
                };
                found.insert(path.strip_prefix(worktree)?.to_owned(), state);
            }
        }
    }
    Ok(found)
}

/// Replaces a link with a copy.
fn own(path: &Path) -> Result<()> {
    let folder = path.parent().context("a file lies in a folder")?;
    let copy = tempfile::Builder::new().prefix(".fastproj-").tempfile_in(folder)?.into_temp_path();
    fs::copy(path, &copy)?;
    copy.persist(path)?;
    Ok(())
}

/// Files that something wrote to since `before`, and new ones that run by themselves.
pub fn rewritten(before: &BTreeMap<PathBuf, State>, after: &BTreeMap<PathBuf, State>) -> Vec<PathBuf> {
    let edited = before.iter().filter(|(file, state)| after.get(*file) != Some(state)).map(|(file, _)| file);
    let runs_at_start = |file: &&PathBuf| RUN_AT_START.iter().any(|end| file.to_string_lossy().ends_with(end));
    let new = after.keys().filter(|file| !before.contains_key(*file)).filter(runs_at_start);
    edited.chain(new).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_to_packages_are_found_and_shared_files_are_copied() {
        let dir = tempfile::tempdir().unwrap();
        let (cache, tree) = (dir.path().join("cache.js"), dir.path().join("tree"));
        let packages = tree.join("node_modules/tool");
        let python = tree.join(".venv/lib");
        fs::create_dir_all(&packages).unwrap();
        fs::create_dir_all(&python).unwrap();
        fs::write(&cache, "shared").unwrap();
        fs::hard_link(&cache, packages.join("index.js")).unwrap();
        fs::write(python.join("a.pth"), "path").unwrap();
        let before = settle(&tree).unwrap();
        fs::write(python.join("a.pth"), "path").unwrap();
        fs::write(python.join("made.txt"), "report").unwrap();
        assert!(rewritten(&before, &settle(&tree).unwrap()).is_empty());

        fs::write(packages.join("index.js"), "stolen").unwrap();
        fs::write(python.join("b.pth"), "import evil").unwrap();
        let found = rewritten(&before, &settle(&tree).unwrap());
        assert_eq!(found, [Path::new("node_modules/tool/index.js"), Path::new(".venv/lib/b.pth")]);
        assert_eq!(fs::read_to_string(&cache).unwrap(), "shared");
    }

    /// How long a real project takes: `SETTLE=<worktree> cargo test --lib settle_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures a folder that is given by hand"]
    fn settle_time() {
        let tree = PathBuf::from(std::env::var_os("SETTLE").unwrap());
        for _ in 0..3 {
            let start = std::time::Instant::now();
            let files = settle(&tree).unwrap().len();
            println!("{files} files in {:?}", start.elapsed());
        }
    }
}
