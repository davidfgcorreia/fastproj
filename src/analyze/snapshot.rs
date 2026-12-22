use std::{collections::BTreeSet, fs, path::Path};

use anyhow::{Context, Result};
use tempfile::TempDir;

use crate::git::git;

/// Every file git tracks or would track. Ignored files such as `node_modules` are left out.
pub fn list_files(root: &Path) -> Result<Vec<String>> {
    let listing = git(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard", "."])?;
    Ok(listing.split_terminator('\0').map(str::to_owned).collect())
}

/// A throwaway copy of a repo, so indexing never writes into the user's working copy.
pub struct Snapshot {
    dir: TempDir,
    pub files: BTreeSet<String>,
}

impl Snapshot {
    pub fn take(root: &Path) -> Result<Self> {
        let dir = tempfile::Builder::new().prefix("fastproj-").tempdir()?;
        let real_root = root.canonicalize()?;
        let mut files = BTreeSet::new();
        for file in list_files(root)? {
            let source = root.join(&file);
            // A tracked file can be deleted, and it or a folder above it can be a symlink that leads out of the repo.
            let is_inside = source.canonicalize().is_ok_and(|real| real.starts_with(&real_root));
            if !is_inside || !source.symlink_metadata().is_ok_and(|info| info.is_file()) {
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
