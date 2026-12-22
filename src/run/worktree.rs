use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use super::Run;
use crate::{
    checks::{is_check_setting, is_test, manifest_settings},
    git::{git, refuse_nested_repositories, worktree_of},
};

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
    refuse_nested_repositories(&worktree_of(&run.workspace)?)?;
    git(&run.workspace, &["add", "--all", "."])?;
    if !git(&run.workspace, &["diff", "--cached", "--name-only", "--ignore-submodules=all"])?.is_empty() {
        let options = ["-c", "commit.gpgSign=false", "commit", "--quiet", "--no-verify", "-m", &run.design.title];
        git(&run.workspace, &options)?;
    }
    Ok(())
}

/// Files the agent added, edited or deleted, relative to the workspace.
pub fn changed_files(run: &Run) -> Result<Vec<String>> {
    let edited = git(
        &run.workspace,
        &["diff", "-z", "--relative", "--name-only", "--no-renames", "--ignore-submodules=all", &run.base],
    )?;
    let added = git(&run.workspace, &["ls-files", "-z", "--others", "--exclude-standard", "."])?;
    Ok(edited.split('\0').chain(added.split('\0')).filter(|file| !file.is_empty()).map(str::to_owned).collect())
}

/// Changes that could make a check pass without the code being right. Only a person can judge these.
pub fn check_setting_changes(run: &Run, changed: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    for file in changed {
        let now = fs::read_to_string(run.workspace.join(file)).ok();
        let before = git(&run.workspace, &["show", &format!("{}:./{file}", run.base)]).ok();
        let settings = |text: &Option<String>| text.as_deref().and_then(manifest_settings);
        if is_check_setting(file) {
            notes.push(format!("{file} was changed."));
        } else if is_test(file) && before.is_some() && now.is_none() {
            notes.push(format!("{file} was deleted."));
        } else if (file.ends_with("pyproject.toml") || file.ends_with("Cargo.toml"))
            && before.is_some()
            && settings(&now) != settings(&before)
        {
            notes.push(format!("The tool settings in {file} were changed."));
        }
    }
    notes
}
