use std::{collections::BTreeSet, fs, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use tempfile::TempDir;

/// Every file git tracks or would track. Ignored files such as `node_modules` are left out.
pub fn list_files(root: &Path) -> Result<Vec<String>> {
    let listing = Command::new("git")
        .args(["ls-files", "-z", "--cached", "--others", "--exclude-standard", "."])
        .current_dir(root)
        .output()
        .with_context(|| format!("list files in {}", root.display()))?;
    ensure!(listing.status.success(), "git ls-files: {}", String::from_utf8_lossy(&listing.stderr).trim());
    Ok(String::from_utf8(listing.stdout)?.split_terminator('\0').map(str::to_owned).collect())
}

/// A throwaway copy of a repo, so indexing never writes into the user's working copy.
pub struct Snapshot {
    dir: TempDir,
    pub files: BTreeSet<String>,
}

impl Snapshot {
    pub fn take(root: &Path) -> Result<Self> {
        let dir = tempfile::Builder::new().prefix("fastproj-").tempdir()?;
        let mut files = BTreeSet::new();
        for file in list_files(root)? {
            let source = root.join(&file);
            // A tracked file can be deleted in the working copy, and a symlink could point outside the repo.
            if !source.symlink_metadata().is_ok_and(|info| info.is_file()) {
                continue;
            }
            let target = dir.path().join(&file);
            fs::create_dir_all(target.parent().expect("a joined path has a parent"))?;
            fs::copy(&source, &target).with_context(|| format!("copy {file}"))?;
            files.insert(file);
        }
        Ok(Self { dir, files })
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }
}
