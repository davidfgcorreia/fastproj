use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::Run;
use crate::git::git;

pub struct Worktree {
    pub workspace: PathBuf,
    pub base: String,
}

pub fn create(repo: &Path, target: &Path, branch: &str) -> Result<Worktree> {
    let base = git(repo, &["rev-parse", "--verify", "HEAD"]).context("the repo needs at least one commit")?;
    let subfolder = git(repo, &["rev-parse", "--show-prefix"])?;
    let path = target.to_str().context("the data folder path is not valid text")?;
    git(repo, &["worktree", "add", "--quiet", "-b", branch, path, &base])?;
    Ok(Worktree { workspace: target.join(subfolder), base })
}

/// Saves the agent's work on the run's own branch.
pub fn commit(run: &Run) -> Result<()> {
    git(&run.workspace, &["add", "--all", "."])?;
    if !git(&run.workspace, &["status", "--porcelain", "."])?.is_empty() {
        git(&run.workspace, &["commit", "--quiet", "--no-verify", "-m", &run.design.title])?;
    }
    Ok(())
}

/// Files the agent added, edited or deleted, relative to the workspace.
pub fn changed_files(run: &Run) -> Result<Vec<String>> {
    let edited = git(&run.workspace, &["diff", "-z", "--relative", "--name-only", "--no-renames", &run.base])?;
    let added = git(&run.workspace, &["ls-files", "-z", "--others", "--exclude-standard", "."])?;
    Ok(edited.split('\0').chain(added.split('\0')).filter(|file| !file.is_empty()).map(str::to_owned).collect())
}
