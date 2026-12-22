//! Work that is already in the user's repo: branches, and changes that are not committed.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::{
    git::{git, git_with_index, output, worktree_of},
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
    // The user can stop following a file that git ignores from now on, and keep it.
    let staged =
        git(repo, &["diff", "--cached", "--relative", "--name-only", "--no-renames", "--diff-filter=D", "-z", "."])?;
    for file in staged.split('\0').filter(|file| !file.is_empty() && repo.join(file).is_file()) {
        if git(repo, &["check-ignore", "--quiet", "--", file]).is_ok() {
            run(&["--literal-pathspecs", "rm", "--cached", "--quiet", "--", file])?;
        }
    }
    let flagged = git(repo, &["ls-files", "-v", "-z", "."])?;
    let flagged = flagged.split('\0').filter_map(|line| line.split_once(' '));
    let hidden: BTreeSet<_> = flagged.filter(|(tag, _)| is_hidden(tag)).map(|(_, file)| file).collect();
    let changed = run(&["diff", "--cached", "--relative", "--name-only", "--no-renames", "-z", parent, "--", "."])?;
    for file in changed.split('\0').filter(|file| hidden.contains(file)) {
        run(&["--literal-pathspecs", "reset", "--quiet", parent, "--", file])?;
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

/// What merging a run into the branch the user is on would do.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct MergePlan {
    /// The branch the user is on.
    pub into: String,
    pub outcome: Outcome,
    /// Files that both sides changed and that cannot show a conflict, with the version that is there now.
    pub undecided: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum Outcome {
    /// Everything is on the branch already.
    Merged,
    Clean,
    /// Both sides changed the same lines.
    Conflicts {
        files: Vec<String>,
    },
}

/// Changes nothing. `base` is the commit that the work on `branch` began from.
pub fn plan_merge(repo: &Path, branch: &str, base: &str) -> Result<MergePlan> {
    Ok(try_merge(repo, branch, base)?.0)
}

/// Also returns the merged tree, when there is something to merge and nothing in the way.
fn try_merge(repo: &Path, branch: &str, base: &str) -> Result<(MergePlan, Option<String>)> {
    let into = git(repo, &["branch", "--show-current"])?;
    ensure!(!into.is_empty(), "your folder is not on a branch, so there is nothing to merge into");
    let plan = |into, outcome| MergePlan { into, outcome, undecided: Vec::new() };
    let branch = format!("refs/heads/{branch}");
    if git(repo, &["merge-base", "--is-ancestor", &branch, "HEAD"]).is_ok() {
        return Ok((plan(into, Outcome::Merged), None));
    }
    // Merging would bring along commits that nobody saw in the review.
    if git(repo, &["merge-base", "--is-ancestor", base, "HEAD"]).is_err() {
        let start = git(repo, &["log", "-1", "--format=%h \"%s\"", base])?;
        bail!("This work began from {start}, which is not on {into}. Switch to a branch that has it.");
    }
    let options = ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", "HEAD", &branch];
    let merged = output(repo, None, &options)?;
    let text = String::from_utf8(merged.stdout)?;
    let mut parts = text.split('\0').filter(|part| !part.is_empty()).map(str::to_owned);
    let tree = parts.next();
    match merged.status.code() {
        Some(0) => Ok((plan(into, Outcome::Clean), tree)),
        Some(1) => Ok((plan(into, Outcome::Conflicts { files: parts.collect() }), None)),
        _ => bail!("git merge-tree: {}", String::from_utf8_lossy(&merged.stderr).trim()),
    }
}

/// Merges a run into the branch the user is on, as one commit that can be undone.
///
/// `git merge` would follow the user's settings, overwrite ignored files, and leave traces when it fails. So this only
/// writes the files that differ, after checking that each of them is as it was committed.
pub fn merge(repo: &Path, branch: &str, base: &str, title: &str) -> Result<MergePlan> {
    let (plan, tree) = try_merge(repo, branch, base)?;
    let Some(tree) = tree else {
        return match plan.outcome {
            Outcome::Conflicts { files } => {
                bail!("{} changed in the same places as this run: {}", plan.into, files.join(", "))
            }
            _ => Ok(plan),
        };
    };
    refuse_half_done_work(repo)?;
    let top = &worktree_of(repo)?;
    let old = git(top, &["rev-parse", "--verify", "HEAD"])?;
    let touched = Touched::between(top, &old, &tree)?;
    touched.refuse_lost_work(top)?;
    let settings = ["-c", "commit.gpgSign=false", "commit-tree", &tree, "-m", title];
    let new = git(top, &[settings.as_slice(), &["-p", &old, "-p", &format!("refs/heads/{branch}")]].concat())?;
    if let Err(error) = git(top, &["read-tree", "-m", "-u", &old, &new]) {
        touched.restore(top, &old)?;
        return Err(error.context("nothing was merged"));
    }
    let into = format!("refs/heads/{}", plan.into);
    if let Err(error) = git(top, &["update-ref", "-m", &format!("merge {branch}"), &into, &new, &old]) {
        git(top, &["read-tree", "-m", "-u", &new, &old])?;
        return Err(error.context("nothing was merged"));
    }
    plan_merge(repo, branch, base)
}

/// Moving the branch in the middle of these breaks their `--continue` and `--abort`.
fn refuse_half_done_work(repo: &Path) -> Result<()> {
    for (name, work) in [
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("sequencer", "cherry-pick or revert"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase or `git am`"),
    ] {
        let path = git(repo, &["rev-parse", "--path-format=absolute", "--git-path", name])?;
        ensure!(!Path::new(&path).exists(), "Finish the {work} you are in the middle of first.");
    }
    Ok(())
}

/// The files that a merge writes or deletes, relative to the top of the repo.
struct Touched {
    added: BTreeSet<PathBuf>,
    edited: BTreeSet<PathBuf>,
    deleted: BTreeSet<PathBuf>,
}

impl Touched {
    fn between(top: &Path, old: &str, new: &str) -> Result<Self> {
        let list = |filter| paths(top, &["diff-tree", "-r", "-z", "--name-only", "--no-renames", filter, old, new]);
        Ok(Self {
            added: list("--diff-filter=A")?,
            edited: list("--diff-filter=ad")?,
            deleted: list("--diff-filter=D")?,
        })
    }

    fn contains(&self, file: &Path) -> bool {
        [&self.added, &self.edited, &self.deleted].iter().any(|files| files.contains(file))
    }

    /// Refuses when one of the files, or something in their way, is not exactly as it was committed.
    fn refuse_lost_work(&self, top: &Path) -> Result<()> {
        let refuse = |file: &Path| -> Result<()> {
            let file = file.display();
            bail!(
                "Merging would overwrite {file} in your folder, which is not committed. Commit it or move it away first."
            )
        };
        // Git says nothing about changes in files with these flags.
        let flagged = git(top, &["ls-files", "-v", "-z"])?;
        for (tag, file) in flagged.split('\0').filter_map(|line| line.split_once(' ')) {
            if is_hidden(tag) && self.contains(Path::new(file)) && top.join(file).symlink_metadata().is_ok() {
                bail!("The run changed {file}, and you told git not to look at your version of it. Merge it yourself.");
            }
        }
        let diff = ["diff", "-z", "--name-only", "--no-relative", "--no-renames", "--ignore-submodules=all", "HEAD"];
        let unstaged = paths(top, &diff)?;
        let staged = paths(top, &[diff.as_slice(), &["--cached"]].concat())?;
        if let Some(file) = unstaged.iter().chain(&staged).find(|file| self.contains(file)) {
            refuse(file)?;
        }
        for file in &self.added {
            for part in file.ancestors().filter(|part| !part.as_os_str().is_empty()) {
                let Ok(found) = top.join(part).symlink_metadata() else { continue };
                // The merge takes away what was committed, but the rest is only here.
                if !found.is_dir() && !self.deleted.contains(part) {
                    refuse(part)?;
                } else if found.is_dir()
                    && part == file
                    && let Some(kept) = files_below(top, part)?.iter().find(|file| !self.deleted.contains(*file))
                {
                    refuse(kept)?;
                }
            }
        }
        Ok(())
    }

    /// Takes back a merge that stopped halfway. Everything it touched was as committed before.
    fn restore(&self, top: &Path, commit: &str) -> Result<()> {
        for file in &self.added {
            let _ = fs::remove_file(top.join(file));
            // Only works for folders that are empty now, which git would not have kept.
            for folder in file.ancestors().skip(1).filter(|folder| !folder.as_os_str().is_empty()) {
                let _ = fs::remove_dir(top.join(folder));
            }
        }
        let diff = ["diff", "-z", "--name-only", "--no-relative", "--no-renames", "--ignore-submodules=all", commit];
        for file in paths(top, &diff)?.iter().filter(|file| self.edited.contains(*file) || self.deleted.contains(*file))
        {
            let file = file.to_str().context("the name of a file is not valid text")?;
            git(top, &["--literal-pathspecs", "restore", "--worktree", "--source", commit, "--", file])?;
        }
        Ok(())
    }
}

fn paths(repo: &Path, command: &[&str]) -> Result<BTreeSet<PathBuf>> {
    Ok(git(repo, command)?.split('\0').filter(|file| !file.is_empty()).map(PathBuf::from).collect())
}

fn files_below(top: &Path, folder: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(top.join(&folder))? {
            let entry = entry?;
            let path = folder.join(entry.file_name());
            if entry.file_type()?.is_dir() { pending.push(path) } else { found.push(path) }
        }
    }
    Ok(found)
}

/// Whether `git ls-files -v` says that git does not look at the file, for example because it holds passwords.
fn is_hidden(tag: &str) -> bool {
    tag == "S" || tag.starts_with(char::is_lowercase)
}
