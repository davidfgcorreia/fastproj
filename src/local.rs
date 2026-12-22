//! Work that is already in the user's repo: branches, and changes that are not committed.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::{
    git::{git, git_with_index},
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
    let status = git(repo, &["status", "--porcelain", "--untracked-files=all", "."])?;
    // Only a repository of its own is listed as a folder.
    let uncommitted = status.lines().filter(|line| !line.trim_end_matches('"').ends_with('/')).count();
    let mut branches = Vec::new();
    // Without a main branch there is nothing to compare with.
    if let Ok(main) = Main::of(repo) {
        let format = "--format=%(refname:lstrip=2)%09%(contents:subject)";
        for line in git(repo, &["for-each-ref", "--sort=-committerdate", format, "refs/heads"])?.lines() {
            let (name, subject) = line.split_once('\t').unwrap_or((line, ""));
            if name.starts_with(RUN_BRANCHES) || name == main.name {
                continue;
            }
            let commits = main.missing(repo, &format!("refs/heads/{name}"), &["rev-list", "--count"])?.parse()?;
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
        let mut goal =
            if name.is_empty() { String::new() } else { format!("Changes on {name} that are not committed.") };
        let nested = nested_repositories(repo)?;
        if !nested.is_empty() {
            goal += &format!(" Without {}, which has a git repository of its own.", nested.join(", "));
        }
        return Ok(TakenIn { title, goal: goal.trim().to_owned(), head, base, source: Source::Local { branch: None } });
    };
    let head = git(repo, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")])?;
    let main = Main::of(repo)?;
    let base = main.base(repo, &head)?.with_context(|| format!("{branch} shares nothing with {}", main.name))?;
    ensure!(base != head, "{branch} has no commits that {} does not have", main.name);
    let goal = main.missing(repo, &head, &["log", "--reverse", "--format=%s"])?;
    let source = Source::Local { branch: Some(branch.to_owned()) };
    Ok(TakenIn { title: branch.to_owned(), goal, head, base, source })
}

/// Folders that git leaves out because they are repositories themselves.
fn nested_repositories(repo: &Path) -> Result<Vec<String>> {
    let others = git(repo, &["ls-files", "-z", "--others", "--exclude-standard", "."])?;
    Ok(others.split('\0').filter(|path| path.ends_with('/')).map(str::to_owned).collect())
}

/// A commit with everything in the user's folder. It is on no branch.
fn snapshot(repo: &Path, parent: &str) -> Result<String> {
    let folder = tempfile::tempdir()?;
    let index = folder.path().join("index");
    let run = |arguments: &[&str]| git_with_index(repo, &index, arguments);
    run(&["read-tree", parent])?;
    // Git would add the other repositories as links to their commits, and refuses those without one.
    let others: Vec<_> =
        nested_repositories(repo)?.iter().map(|folder| format!(":(exclude,literal){folder}")).collect();
    run(&["add", "--all", "--", "."].into_iter().chain(others.iter().map(String::as_str)).collect::<Vec<_>>())?;
    // The user can stage a file that git would leave out.
    let staged = git(repo, &["diff", "--cached", "--relative", "--name-only", "--diff-filter=A", "-z", "."])?;
    for file in staged.split('\0').filter(|file| repo.join(file).is_file()) {
        run(&["--literal-pathspecs", "add", "--force", "--", file])?;
    }
    let tree = run(&["write-tree"])?;
    ensure!(tree != git(repo, &["rev-parse", &format!("{parent}^{{tree}}")])?, "there are no uncommitted changes");
    run(&["commit-tree", &tree, "-p", parent, "-m", "Uncommitted changes"])
}

/// The branch that finished work goes into.
struct Main {
    name: String,
    /// The local branch and the one on the server, as far as they exist. Either can be ahead of the other.
    ///
    /// These are full names, because a tag can have the same short name.
    refs: Vec<String>,
}

impl Main {
    fn of(repo: &Path) -> Result<Self> {
        let exists = |name: &String| git(repo, &["rev-parse", "--verify", "--quiet", name]).is_ok();
        let named = |name: &str| Self {
            name: name.to_owned(),
            refs: ["heads", "remotes/origin"]
                .map(|place| format!("refs/{place}/{name}"))
                .into_iter()
                .filter(exists)
                .collect(),
        };
        let server = git(repo, &["symbolic-ref", "refs/remotes/origin/HEAD"]).ok();
        let server = server.as_deref().and_then(|name| name.strip_prefix("refs/remotes/origin/")).map(named);
        let usual = ["main", "master", "trunk", "develop"].into_iter().map(named);
        let found = server.into_iter().chain(usual).find(|main| !main.refs.is_empty());
        found.context("the repo has no branch called main or master")
    }

    /// What `command` says about the commits that this branch does not have.
    fn missing(&self, repo: &Path, head: &str, command: &[&str]) -> Result<String> {
        let refs = self.refs.iter().map(String::as_str);
        git(repo, &command.iter().copied().chain([head, "--not"]).chain(refs).chain(["--"]).collect::<Vec<_>>())
    }

    /// Where `head` left this branch: the latest commit that is on both.
    fn base(&self, repo: &Path, head: &str) -> Result<Option<String>> {
        let mut found: Option<(usize, String)> = None;
        for name in &self.refs {
            let Ok(base) = git(repo, &["merge-base", name, head]) else { continue };
            let distance = git(repo, &["rev-list", "--count", &format!("{base}..{head}"), "--"])?.parse()?;
            if found.as_ref().is_none_or(|(nearest, _)| distance < *nearest) {
                found = Some((distance, base));
            }
        }
        Ok(found.map(|(_, base)| base))
    }
}
