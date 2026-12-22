//! Work that is already in the user's repo: branches, and changes that are not committed.

use std::path::Path;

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
    // Git was told not to look at what the user did to these, for example to a file with passwords.
    let flagged = git(repo, &["ls-files", "-v", "-z", "."])?;
    let flagged = flagged.split('\0').filter_map(|line| line.split_once(' '));
    let is_hidden = |tag: &str| tag == "S" || tag.starts_with(char::is_lowercase);
    for (_, file) in flagged.filter(|(tag, file)| is_hidden(tag) && repo.join(file).exists()) {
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
    /// Files that both sides changed and that cannot show a conflict. Only the version of the run is left of them.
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
    let into = git(repo, &["branch", "--show-current"])?;
    ensure!(!into.is_empty(), "your folder is not on a branch, so there is nothing to merge into");
    let branch = format!("refs/heads/{branch}");
    if git(repo, &["merge-base", "--is-ancestor", &branch, "HEAD"]).is_ok() {
        return Ok(MergePlan { into, outcome: Outcome::Merged, undecided: Vec::new() });
    }
    // Merging would bring along commits that nobody saw in the review.
    if git(repo, &["merge-base", "--is-ancestor", base, "HEAD"]).is_err() {
        let start = git(repo, &["log", "-1", "--format=%h \"%s\"", base])?;
        bail!("This work began from {start}, which is not on {into}. Switch to a branch that has it.");
    }
    let options = ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", "HEAD", &branch];
    let merged = output(repo, None, &options)?;
    let text = String::from_utf8(merged.stdout)?;
    let outcome = match merged.status.code() {
        Some(0) => Outcome::Clean,
        // The first entry is the merged tree.
        Some(1) => Outcome::Conflicts {
            files: text.split('\0').skip(1).filter(|file| !file.is_empty()).map(str::to_owned).collect(),
        },
        _ => bail!("git merge-tree: {}", String::from_utf8_lossy(&merged.stderr).trim()),
    };
    Ok(MergePlan { into, outcome, undecided: Vec::new() })
}

/// Merges a run into the branch the user is on, as one commit that can be undone.
///
/// Refuses when that would overwrite something that is not committed.
pub fn merge(repo: &Path, branch: &str, base: &str, title: &str) -> Result<MergePlan> {
    let plan = plan_merge(repo, branch, base)?;
    match &plan.outcome {
        Outcome::Merged => return Ok(plan),
        Outcome::Conflicts { files } => {
            bail!("{} changed in the same places as this run: {}", plan.into, files.join(", "))
        }
        Outcome::Clean => {}
    }
    refuse_half_done_work(repo)?;
    let branch_name = format!("refs/heads/{branch}");
    refuse_to_overwrite(repo, &branch_name)?;
    // The user's own options for merges could stash their work, or stop before the commit.
    let no_options = format!("branch.{}.mergeOptions=", plan.into);
    let settings = ["-c", "commit.gpgSign=false", "-c", &no_options, "merge", "--quiet", "--no-edit", "-m", title];
    let options = ["--no-ff", "--commit", "--no-squash", "--no-autostash", &branch_name];
    if let Err(error) = git(repo, &[settings.as_slice(), &options].concat()) {
        // Does nothing when git refused before it began.
        let _ = git(repo, &["merge", "--abort"]);
        return Err(error);
    }
    let plan = plan_merge(repo, branch, base)?;
    ensure!(plan.outcome == Outcome::Merged, "git did not finish the merge. Look at `git status` in your folder.");
    Ok(plan)
}

/// Cleaning up after a failed merge must never end what the user began, and moving their branch breaks `--abort`.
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

/// Git asks nobody before it overwrites a file that it was told to ignore.
fn refuse_to_overwrite(repo: &Path, branch: &str) -> Result<()> {
    let top = worktree_of(repo)?;
    let list = |filter| -> Result<Vec<String>> {
        let options = ["diff", "-z", "--name-only", "--no-relative", "--no-renames", "--ignore-submodules=all", filter];
        let files = git(repo, &[options.as_slice(), &[&format!("HEAD...{branch}")]].concat())?;
        Ok(files.split('\0').filter(|file| !file.is_empty()).map(str::to_owned).collect())
    };
    let is_tracked = |file: &Path| {
        let file = format!(":(top,literal){}", file.display());
        git(repo, &["ls-files", "--error-unmatch", "--", &file]).is_ok()
    };
    for file in list("--diff-filter=A")? {
        let file = Path::new(&file);
        // A file can also be in the way of a folder.
        let in_the_way = file.ancestors().filter(|part| !part.as_os_str().is_empty()).find(|part| {
            let Ok(found) = top.join(part).symlink_metadata() else { return false };
            (*part == file || !found.is_dir()) && !is_tracked(part)
        });
        if let Some(part) = in_the_way {
            bail!(
                "Merging would overwrite {} in your folder, which is not committed. Move it away first.",
                part.display()
            );
        }
    }
    Ok(())
}
