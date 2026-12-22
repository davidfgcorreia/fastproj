//! Work that is already in the user's repo: branches, and changes that are not committed.

use std::{path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::{
    git::git,
    run::{Source, TakenIn},
};

/// The start of the names of the branches that runs make.
pub const RUN_BRANCHES: &str = "fastproj/";

#[derive(Debug, Serialize)]
pub struct Work {
    /// How many files have changes that are not committed.
    pub uncommitted: usize,
    /// Branches with commits that the main branch does not have.
    pub branches: Vec<Branch>,
}

#[derive(Debug, Serialize)]
pub struct Branch {
    pub name: String,
    pub commits: usize,
    /// The first line of the newest commit message.
    pub subject: String,
}

pub fn list(repo: &Path) -> Result<Work> {
    let uncommitted = git(repo, &["status", "--porcelain", "--untracked-files=all", "."])?.lines().count();
    let mut branches = Vec::new();
    // Without a main branch there is nothing to compare with.
    if let Ok(main) = main_branch(repo) {
        let format = "--format=%(refname:short)%09%(contents:subject)";
        for line in git(repo, &["for-each-ref", "--sort=-committerdate", format, "refs/heads"])?.lines() {
            let (name, subject) = line.split_once('\t').unwrap_or((line, ""));
            if name.starts_with(RUN_BRANCHES) || name == main {
                continue;
            }
            let commits = git(repo, &["rev-list", "--count", &format!("{main}..refs/heads/{name}"), "--"])?.parse()?;
            if commits > 0 {
                branches.push(Branch { name: name.to_owned(), commits, subject: subject.to_owned() });
            }
        }
    }
    Ok(Work { uncommitted, branches })
}

/// The commits of a branch, or what is not committed when there is no `branch`. Changes nothing in the user's folder.
pub fn take(repo: &Path, branch: Option<&str>) -> Result<TakenIn> {
    let Some(branch) = branch else {
        let base = git(repo, &["rev-parse", "--verify", "HEAD"]).context("the repo needs at least one commit")?;
        let head = snapshot(repo, &base)?;
        let name = git(repo, &["branch", "--show-current"])?;
        let title = "Uncommitted changes".to_owned();
        let goal = if name.is_empty() { String::new() } else { format!("Changes on {name} that are not committed.") };
        return Ok(TakenIn { title, goal, head, base, source: Source::Local { branch: None } });
    };
    let head = git(repo, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")])?;
    let main = main_branch(repo)?;
    let base =
        git(repo, &["merge-base", &main, &head]).with_context(|| format!("{branch} shares nothing with {main}"))?;
    ensure!(base != head, "{branch} has no commits that {main} does not have");
    let goal = git(repo, &["log", "--reverse", "--format=%s", &format!("{base}..{head}"), "--"])?;
    let source = Source::Local { branch: Some(branch.to_owned()) };
    Ok(TakenIn { title: branch.to_owned(), goal, head, base, source })
}

/// A commit with everything in the user's folder. It is on no branch.
fn snapshot(repo: &Path, parent: &str) -> Result<String> {
    // With an index of its own, git leaves the user's staged changes alone.
    let folder = tempfile::tempdir()?;
    let run = |arguments: &[&str]| -> Result<String> {
        let output = Command::new("git")
            .args(arguments)
            .current_dir(repo)
            .env("GIT_INDEX_FILE", folder.path().join("index"))
            .output()
            .context("run git")?;
        let errors = String::from_utf8_lossy(&output.stderr);
        ensure!(output.status.success(), "git {}: {}", arguments[0], errors.trim());
        Ok(String::from_utf8(output.stdout)?.trim().to_owned())
    };
    run(&["read-tree", parent])?;
    run(&["add", "--all", "."])?;
    let tree = run(&["write-tree"])?;
    ensure!(tree != git(repo, &["rev-parse", &format!("{parent}^{{tree}}")])?, "there are no uncommitted changes");
    run(&["commit-tree", &tree, "-p", parent, "-m", "Uncommitted changes"])
}

/// The branch that finished work goes into.
fn main_branch(repo: &Path) -> Result<String> {
    if let Ok(name) = git(repo, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"]) {
        // The local one can have commits that are not pushed yet. Those are finished too.
        let local = name.trim_start_matches("origin/");
        let is_local = git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{local}")]).is_ok();
        return Ok(if is_local { local.to_owned() } else { name });
    }
    let exists = |name: &&str| git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{name}")]).is_ok();
    let name = ["main", "master", "trunk", "develop"].into_iter().find(exists);
    name.map(str::to_owned).context("the repo has no branch called main or master")
}
