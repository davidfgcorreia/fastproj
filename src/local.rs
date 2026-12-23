//! Work that is already in the user's repo: branches, and changes that are not committed.

use std::{
    collections::BTreeSet,
    ffi::OsStr,
    fs,
    io::{ErrorKind, Write},
    ops::Deref,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    git::{copy_index, git, git_with_index, output, worktree_of},
    run::{Source, TakenIn},
};

/// The first word in the lock of a merge. The number of the process follows.
const OWNER: &str = "fastproj ";

/// The start of the names of the branches that runs make.
pub const RUN_BRANCHES: &str = "fastproj/";

#[derive(Debug, Serialize)]
pub struct Work {
    /// How many files have changes that are not committed.
    pub uncommitted: usize,
    /// Branches with commits that the main branch does not have.
    pub branches: Vec<Branch>,
    /// The newest ones on the branch the user is on.
    pub commits: Vec<Commit>,
}

#[derive(Debug, Serialize)]
pub struct Commit {
    pub id: String,
    pub subject: String,
    pub author: String,
    /// Milliseconds since 1970.
    pub at: u64,
}

const NEWEST: &str = "-6";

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
    Ok(Work { uncommitted, branches, commits: newest(repo) })
}

/// A repo without commits has none, and there is nothing to compare the first one with.
fn newest(repo: &Path) -> Vec<Commit> {
    let format = "--format=%H%x09%P%x09%ct%x09%an%x09%s";
    let log = git(repo, &["log", NEWEST, "--first-parent", format, "HEAD", "--", "."]).unwrap_or_default();
    let read = |line: &str| {
        let mut parts = line.splitn(5, '\t');
        let (id, parents, at) = (parts.next()?, parts.next()?, parts.next()?.parse::<u64>().ok()?);
        let (author, subject) = (parts.next()?.to_owned(), parts.next()?.to_owned());
        (!parents.is_empty()).then(|| Commit { id: id.to_owned(), subject, author, at: at * 1000 })
    };
    log.lines().filter_map(read).collect()
}

/// What one commit changed. Changes nothing in the user's folder.
pub fn take_commit(repo: &Path, id: &str) -> Result<TakenIn> {
    ensure!(id.len() >= 7 && id.chars().all(|letter| letter.is_ascii_hexdigit()), "{id} is not a commit");
    let head = git(repo, &["rev-parse", "--verify", &format!("{id}^{{commit}}")])?;
    let base = git(repo, &["rev-parse", "--verify", &format!("{head}^")]).context("nothing came before this commit")?;
    let text = git(repo, &["log", "-1", "--format=%B", &head])?;
    let (title, goal) = text.split_once('\n').unwrap_or((&text, ""));
    let source = Source::Local { branch: None, commit: Some(head.clone()) };
    Ok(TakenIn { title: title.trim().to_owned(), goal: goal.trim().to_owned(), head, base, source })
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
        return Ok(TakenIn {
            title,
            goal: goal.trim().to_owned(),
            head,
            base,
            source: Source::Local { branch: None, commit: None },
        });
    };
    let head = git(repo, &["rev-parse", "--verify", &format!("refs/heads/{branch}^{{commit}}")])?;
    let main = Main::of(repo)?;
    let base = main.base(repo, &head)?.with_context(|| format!("{branch} shares nothing with {}", main.name))?;
    ensure!(base != head, "{branch} has no commits that {} does not have", main.name);
    let goal = main.missing(repo, &head, &["log", "--reverse", "--format=%s"])?;
    let source = Source::Local { branch: Some(branch.to_owned()), commit: None };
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
    // It knows what the user staged, and which files git was told not to look at, for example because of passwords.
    let staged = git(repo, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?;
    if Path::new(&staged).exists() {
        copy_index(Path::new(&staged), &index)?;
    } else {
        run(&["read-tree", parent])?;
    }
    // Git would add the other repositories as links to their commits, and refuses those without one.
    let others: Vec<_> =
        nested_repositories(repo)?.iter().map(|folder| format!(":(exclude,literal){folder}")).collect();
    run(&["add", "--all", "--", "."].into_iter().chain(others.iter().map(String::as_str)).collect::<Vec<_>>())?;
    let tree = run(&["write-tree"])?;
    let changed = git(repo, &["diff-tree", "-r", "--relative", "--name-only", parent, &tree])?;
    ensure!(!changed.is_empty(), "there are no uncommitted changes");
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
    /// The work changes no file.
    Empty,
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
    // To git, a branch without commits of its own looks like one that is merged.
    let tree = |commit: &str| git(repo, &["rev-parse", "--verify", &format!("{commit}^{{tree}}")]);
    if tree(base)? == tree(&branch)? {
        return Ok((plan(into, Outcome::Empty), None));
    }
    if git(repo, &["merge-base", "--is-ancestor", &branch, "HEAD"]).is_ok() {
        return Ok((plan(into, Outcome::Merged), None));
    }
    // Merging would bring along commits that nobody saw in the review.
    if git(repo, &["merge-base", "--is-ancestor", base, "HEAD"]).is_err() {
        let start = git(repo, &["log", "-1", "--format=%h \"%s\"", base])?;
        let having = git(repo, &["for-each-ref", "--format=%(refname:lstrip=2)", "--contains", base, "refs/heads"])?;
        if having.lines().any(|name| !name.starts_with(RUN_BRANCHES)) {
            bail!("This work began from {start}, which is not on {into}. Switch to a branch that has it.");
        }
        // The old commit would come back with the merge, and it can be gone for a reason.
        let short = branch.trim_start_matches("refs/heads/");
        bail!(
            "This work began from {start}, which is on none of your branches any more, for example because you amended \
             it. To take over only the changes of the run, use: git diff --binary {base} {short} | git apply --3way"
        );
    }
    let options = ["merge-tree", "--write-tree", "--name-only", "--no-messages", "-z", "HEAD", &branch];
    let merged = output(repo, None, &options)?;
    let text = String::from_utf8_lossy(&merged.stdout);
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
    let top = &worktree_of(repo)?;
    recover(repo)?;
    let index = Index::lock(top)?;
    refuse_half_done_work(repo)?;
    let (plan, tree) = try_merge(repo, branch, base)?;
    let Some(tree) = tree else {
        return match plan.outcome {
            Outcome::Conflicts { files } => {
                bail!("{} changed in the same places as this run: {}", plan.into, files.join(", "))
            }
            _ => Ok(plan),
        };
    };
    let old = git(top, &["rev-parse", "--verify", "HEAD"])?;
    let touched = Touched::between(top, &old, &tree)?;
    touched.refuse_lost_work(top, &old, &tree)?;
    let made = touched.new_folders(top);
    let settings = ["-c", "commit.gpgSign=false", "commit-tree", &tree, "-m", title];
    let new = git(top, &[settings.as_slice(), &["-p", &old, "-p", &format!("refs/heads/{branch}")]].concat())?;
    // The lock does not stop `git switch --create`.
    ensure!(git(top, &["branch", "--show-current"])? == plan.into, "You switched branches just now. Try again.");
    let journal = Journal { old: old.clone(), new: new.clone(), made: made.clone() };
    let note = journal.write(top)?;
    let work = || {
        touched.write(top, &index.new, &old, &new)?;
        git(top, &["update-ref", "-m", &format!("merge {branch}"), "HEAD", &new, &old])
    };
    if let Err(error) = work() {
        let restored = touched.restore(top, &old, &new, &made);
        fs::remove_file(note)?;
        restored?;
        return Err(error.context("nothing was merged"));
    }
    index.save()?;
    fs::remove_file(note)?;
    plan_merge(repo, branch, base)
}

/// Lies next to the index while a merge writes files, so that one that was cut short can be ended later.
#[derive(Serialize, Deserialize)]
struct Journal {
    old: String,
    new: String,
    /// Folders that the merge makes.
    made: Vec<PathBuf>,
}

impl Journal {
    fn path(top: &Path) -> Result<PathBuf> {
        let name = "fastproj-merge.json";
        Ok(PathBuf::from(git(top, &["rev-parse", "--path-format=absolute", "--git-path", name])?))
    }

    fn write(&self, top: &Path) -> Result<PathBuf> {
        let path = Self::path(top)?;
        let mut file = tempfile::NamedTempFile::new_in(path.parent().context("the journal lies in a folder")?)?;
        serde_json::to_writer(&mut file, self)?;
        file.as_file().sync_all()?;
        file.persist(&path)?;
        Ok(path)
    }
}

/// Ends a merge that was cut short: it is completed when the branch had moved already, and taken back otherwise.
pub fn recover(repo: &Path) -> Result<()> {
    let top = &worktree_of(repo)?;
    let index = Index::at(top)?;
    match index.owner() {
        Owner::Nobody => {}
        // It is still at work, or another program is.
        Owner::Running | Owner::Other => return Ok(()),
        Owner::Gone => {
            // The git that it started can have outlived it for a moment.
            let _ = fs::remove_file(index.new.with_extension("fastproj.lock"));
        }
    }
    let path = Journal::path(top)?;
    let ended = match fs::read(&path) {
        Ok(text) => serde_json::from_slice(&text).context("read what was merged").and_then(|it| index.end(top, &it)),
        Err(error) if error.kind() == ErrorKind::NotFound => {
            if index.lock.exists() {
                index.let_go();
            }
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    index.let_go();
    fs::remove_file(path)?;
    ended.context("a merge was cut short, and could not be taken back completely")
}

enum Owner {
    Nobody,
    /// A merge of fastproj that is not there any more.
    Gone,
    Running,
    Other,
}

/// Keeps other git commands from committing, staging or switching branches in the user's folder.
struct Index {
    path: PathBuf,
    lock: PathBuf,
    /// A copy to work on. The real one stays as it is until all went well.
    new: PathBuf,
}

impl Index {
    fn at(top: &Path) -> Result<Self> {
        let path = PathBuf::from(git(top, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?);
        Ok(Self { new: path.with_extension("fastproj"), lock: path.with_extension("lock"), path })
    }

    fn lock(top: &Path) -> Result<Locked> {
        let index = Self::at(top)?;
        // The name of the owner is in it from the start, so that it is never taken for the lock of somebody else.
        let folder = index.path.parent().context("the index lies in a folder")?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        write!(file, "{OWNER}{}", std::process::id())?;
        if let Err(error) = file.persist_noclobber(&index.lock) {
            ensure!(
                error.error.kind() != ErrorKind::AlreadyExists,
                "Another git command is at work in your folder. Try again in a moment. If none is, remove {}.",
                index.lock.display()
            );
            return Err(error.error).with_context(|| format!("create {}", index.lock.display()));
        }
        // From here on the lock goes away by itself.
        let locked = Locked(index);
        copy_index(&locked.path, &locked.new).context("copy the git index")?;
        Ok(locked)
    }

    fn owner(&self) -> Owner {
        let Ok(text) = fs::read_to_string(&self.lock) else {
            return if self.lock.exists() { Owner::Other } else { Owner::Nobody };
        };
        match text.strip_prefix(OWNER) {
            None => Owner::Other,
            Some(id) if Path::new("/proc").join(id).exists() => Owner::Running,
            Some(_) => Owner::Gone,
        }
    }

    /// Ends the merge in the journal. The files of the user that it did not write stay.
    fn end(&self, top: &Path, Journal { old, new, made }: &Journal) -> Result<()> {
        let head = git(top, &["rev-parse", "--verify", "HEAD"])?;
        if head == *old {
            return Touched::between(top, old, new)?.restore(top, old, new, made);
        }
        // The branch moved, and only the index was not saved. The user can have staged something since.
        let is_as_before = || git(top, &["diff", "--cached", "--quiet", "--ignore-submodules=all", old]).is_ok();
        if head == *new && self.new.exists() && is_as_before() {
            fs::rename(&self.new, &self.path).context("save the git index")?;
        }
        Ok(())
    }

    fn let_go(&self) {
        let _ = fs::remove_file(&self.new);
        let _ = fs::remove_file(&self.lock);
    }
}

/// An index that nobody else can change.
struct Locked(Index);

impl Deref for Locked {
    type Target = Index;

    fn deref(&self) -> &Index {
        &self.0
    }
}

impl Locked {
    fn save(self) -> Result<()> {
        fs::rename(&self.new, &self.path).context("save the git index")
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        self.let_go();
    }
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
    /// Submodules that move to another commit. Git leaves their folders alone.
    submodules: BTreeSet<PathBuf>,
}

impl Touched {
    fn between(top: &Path, old: &str, new: &str) -> Result<Self> {
        let list = |filter| paths(top, &["diff-tree", "-r", "-z", "--name-only", "--no-renames", filter, old, new]);
        // `:<old mode> <new mode> ...`, and then the path.
        let raw = output(top, None, &["diff-tree", "-r", "-z", "--raw", "--no-renames", old, new])?.stdout;
        let mut parts = raw.split(|byte| *byte == 0);
        let mut submodules = BTreeSet::new();
        while let (Some(modes), Some(file)) = (parts.next(), parts.next()) {
            let is_link = |mode: &[u8]| mode.ends_with(b"160000");
            let mut modes = modes.split(|byte| *byte == b' ');
            let (was, is) = (modes.next().is_some_and(is_link), modes.next().is_some_and(is_link));
            let file = PathBuf::from(OsStr::from_bytes(file));
            // The folder has a repository of its own, with work that this one knows nothing about.
            ensure!(!was || is, "The run takes away the submodule {}. Merge it yourself.", file.display());
            if is {
                submodules.insert(file);
            }
        }
        Ok(Self {
            submodules,
            added: list("--diff-filter=A")?,
            edited: list("--diff-filter=ad")?,
            deleted: list("--diff-filter=D")?,
        })
    }

    fn contains(&self, file: &Path) -> bool {
        [&self.added, &self.edited, &self.deleted].iter().any(|files| files.contains(file))
    }

    /// Refuses when one of the files, or something in their way, is not exactly as it was committed.
    fn refuse_lost_work(&self, top: &Path, old: &str, new: &str) -> Result<()> {
        let refuse = |file: &Path| -> Result<()> {
            let file = file.display();
            bail!(
                "Merging would overwrite {file} in your folder, which is not committed. Commit it or move it away first."
            )
        };
        // Git says nothing about changes in files with these flags.
        let flagged = output(top, None, &["ls-files", "-v", "-z"])?.stdout;
        for entry in flagged.split(|byte| *byte == 0).filter(|entry| entry.len() > 2) {
            let file = Path::new(OsStr::from_bytes(&entry[2..]));
            // Files that a sparse checkout leaves out have a flag as well.
            let is_hidden =
                entry[0].is_ascii_lowercase() || entry[0] == b'S' && top.join(file).symlink_metadata().is_ok();
            if is_hidden && self.contains(file) {
                let file = file.display();
                bail!("The run changed {file}, and you told git not to look at your version of it. Merge it yourself.");
            }
        }
        // What is staged can be a version that is nowhere else, and git would mix it with the merge.
        let staged = paths(top, &["diff", "-z", "--name-only", "--no-relative", "--no-renames", "--cached", "HEAD"])?;
        if let Some(file) = staged.first() {
            bail!("{} is staged. Commit or unstage what you staged first.", file.display());
        }
        let ignores = if self.submodules.is_empty() { "all" } else { "none" };
        let ignores = format!("--ignore-submodules={ignores}");
        let unstaged = paths(top, &["diff", "-z", "--name-only", "--no-relative", "--no-renames", &ignores, "HEAD"])?;
        if let Some(file) = unstaged.iter().find(|file| self.contains(file)) {
            refuse(file)?;
        }
        // A filter can hide a change, such as a password that it takes out. And one that fails would stop the merge.
        for file in self.filtered(top)? {
            let version = |commit: &str| -> Result<Option<Vec<u8>>> {
                let name = file.to_str().context("the name of a file with a filter is not valid text")?;
                let found = output(top, None, &["cat-file", "--filters", &format!("{commit}:{name}")])?;
                let errors = String::from_utf8_lossy(&found.stderr);
                ensure!(found.status.success(), "the filter for {name} does not work: {}", errors.trim());
                Ok(Some(found.stdout))
            };
            if !self.deleted.contains(file) {
                version(new)?;
            }
            if !self.added.contains(file) && version(old)? != fs::read(top.join(file)).ok() {
                refuse(file)?;
            }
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

    /// The files that git changes when it writes or reads them.
    fn filtered(&self, top: &Path) -> Result<Vec<&PathBuf>> {
        let files: Vec<_> = [&self.added, &self.edited, &self.deleted].into_iter().flatten().collect();
        let mut found = Vec::new();
        for files in files.chunks(MANY) {
            let names: Vec<_> = files.iter().map(|file| file.to_string_lossy()).collect();
            let command = ["check-attr", "-z", "filter", "--"].into_iter().chain(names.iter().map(AsRef::as_ref));
            let answer = git(top, &command.collect::<Vec<_>>())?;
            // Three parts for each file: its name, `filter`, and the value.
            let values = answer.split('\0').skip(2).step_by(3);
            found.extend(files.iter().zip(values).filter(|(_, value)| *value != "unspecified").map(|(file, _)| *file));
        }
        Ok(found)
    }

    /// The folders that the merge makes, the innermost first.
    fn new_folders(&self, top: &Path) -> Vec<PathBuf> {
        let folders = self.added.iter().flat_map(|file| file.ancestors().skip(1));
        let new: BTreeSet<_> = folders.filter(|folder| top.join(folder).symlink_metadata().is_err()).collect();
        new.into_iter().rev().map(Path::to_owned).collect()
    }

    /// Changes the files of the user from `old` to `new`, and `index` with them.
    ///
    /// Git replaces ignored files without a word. One can appear after the checks, so git only writes files that were
    /// committed before, and new ones go where nothing is.
    fn write(&self, top: &Path, index: &Path, old: &str, new: &str) -> Result<()> {
        let folder = tempfile::tempdir_in(index.parent().context("the index lies in a folder")?)?;
        let scratch = folder.path().join("index");
        git_with_index(top, &scratch, &["read-tree", new])?;
        let added: Vec<_> = self.added.iter().collect();
        for files in added.chunks(MANY) {
            let names = files.iter().map(|file| file.as_os_str());
            let command = ["update-index", "--force-remove", "--"].map(OsStr::new).into_iter().chain(names);
            git_with_index(top, &scratch, &command.collect::<Vec<_>>())?;
        }
        let without_added = git_with_index(top, &scratch, &["write-tree"])?;
        // A file that was written again, such as by a merge that was taken back, counts as changed until git reads it.
        let refresh = || output(top, Some(index), &["update-index", "-q", "--refresh"]);
        refresh()?;
        git_with_index(top, index, &["read-tree", "-m", "-u", old, &without_added])?;
        self.check_deleted(top)?;

        git_with_index(top, index, &["read-tree", "-m", &without_added, new])?;
        let flagged = output(top, Some(index), &["ls-files", "-t", "-z"])?.stdout;
        // A sparse checkout leaves these out.
        let left_out: BTreeSet<_> = flagged
            .split(|byte| *byte == 0)
            .filter_map(|entry| entry.strip_prefix(b"S "))
            .map(|file| Path::new(OsStr::from_bytes(file)))
            .collect();
        let added: Vec<_> = added.into_iter().filter(|file| !left_out.contains(file.as_path())).collect();
        let made = folder.path().join("files");
        let prefix = format!("--prefix={}/", made.to_str().context("the path of the repo is not valid text")?);
        for files in added.chunks(MANY) {
            let names = files.iter().map(|file| file.as_os_str());
            let command = ["checkout-index", &prefix, "--"].map(OsStr::new).into_iter().chain(names);
            git_with_index(top, index, &command.collect::<Vec<_>>())?;
        }
        for file in added {
            let place = top.join(file);
            fs::create_dir_all(place.parent().context("a file lies in a folder")?)?;
            put(&made.join(file), &place).with_context(|| format!("write {}", file.display()))?;
        }
        drop(folder);
        refresh()?;
        Ok(())
    }

    /// Git only warns about files that it cannot delete.
    fn check_deleted(&self, top: &Path) -> Result<()> {
        let is_replaced = |file: &Path| file.ancestors().any(|part| self.added.contains(part));
        for file in self.deleted.iter().filter(|file| !is_replaced(file)) {
            let is_there = top.join(file).symlink_metadata().is_ok_and(|found| !found.is_dir());
            ensure!(!is_there, "{} cannot be deleted", file.display());
        }
        Ok(())
    }

    /// Takes back a merge to `new` that stopped halfway. Everything it touched was as in `commit` before.
    fn restore(&self, top: &Path, commit: &str, new: &str, made: &[PathBuf]) -> Result<()> {
        let folder = tempfile::tempdir()?;
        let index = folder.path().join("index");
        git_with_index(top, &index, &["read-tree", new])?;
        let other = output(
            top,
            Some(&index),
            &["diff", "-z", "--name-only", "--no-relative", "--no-renames", "--ignore-submodules=all"],
        )?
        .stdout;
        let other = split_paths(&other);
        // Files that are there and that the merge did not write. The user saved them in the meantime.
        let is_there = |file: &Path| top.join(file).symlink_metadata().is_ok_and(|found| !found.is_dir());
        let is_of_user = |file: &Path| is_there(file) && (other.contains(file) || self.deleted.contains(file));
        let mut kept: BTreeSet<_> = self.added.iter().filter(|file| is_of_user(file)).cloned().collect();
        for file in self.added.iter().filter(|file| !kept.contains(*file)) {
            let _ = fs::remove_file(top.join(file));
        }
        for folder in made {
            let _ = fs::remove_dir(top.join(folder));
        }
        let changed = || {
            paths(
                top,
                &["diff", "-z", "--name-only", "--no-relative", "--no-renames", "--ignore-submodules=all", commit],
            )
        };
        let is_old = |file: &&PathBuf| self.edited.contains(*file) || self.deleted.contains(*file);
        let restore = |files: &[&PathBuf]| {
            let names: Vec<_> = files.iter().map(|file| file.to_string_lossy()).collect();
            let command = ["--literal-pathspecs", "restore", "--worktree", "--source", commit, "--"];
            git_with_index(top, &index, &command.into_iter().chain(names.iter().map(AsRef::as_ref)).collect::<Vec<_>>())
        };
        let mut files = changed()?;
        kept.extend(files.iter().filter(|file| is_old(file) && is_of_user(file)).cloned());
        files.retain(|file| !kept.contains(file));
        for files in files.iter().filter(is_old).collect::<Vec<_>>().chunks(MANY) {
            if restore(files).is_err() {
                // One bad file must not keep the others from coming back.
                files.iter().for_each(|file| drop(restore(&[file])));
            }
        }
        let list =
            |files: Vec<&PathBuf>| files.iter().map(|file| file.display().to_string()).collect::<Vec<_>>().join(", ");
        let now = changed()?;
        let left = list(now.iter().filter(|file| is_old(file) && !kept.contains(*file)).collect());
        let kept = list(kept.iter().collect());
        let mut text = String::new();
        if !kept.is_empty() {
            text += &format!("These files changed at the same time and stay as they are. Look at them: {kept}. ");
        }
        if !left.is_empty() {
            text += &format!("These could not be brought back. Use `git restore` on them: {left}. ");
        }
        ensure!(text.is_empty(), "The merge stopped halfway, and your branch is as it was. {}", text.trim_end());
        Ok(())
    }
}

/// Moves a file to a place where nothing is, and fails when something is.
fn put(from: &Path, to: &Path) -> Result<()> {
    let found = from.symlink_metadata()?;
    if found.is_dir() {
        // The empty folder of a submodule.
        return Ok(fs::create_dir_all(to)?);
    }
    match fs::hard_link(from, to) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {}
        done => return Ok(done?),
    }
    // This file system has no links, or the repository lies on another one.
    if found.is_symlink() {
        return Ok(std::os::unix::fs::symlink(fs::read_link(from)?, to)?);
    }
    let mut file = fs::File::create_new(to)?;
    std::io::copy(&mut fs::File::open(from)?, &mut file)?;
    Ok(file.set_permissions(found.permissions())?)
}

/// How many files fit in one command.
const MANY: usize = 500;

fn paths(repo: &Path, command: &[&str]) -> Result<BTreeSet<PathBuf>> {
    let found = output(repo, None, command)?;
    let errors = String::from_utf8_lossy(&found.stderr);
    ensure!(found.status.success(), "git {}: {}", command[0], errors.trim());
    Ok(split_paths(&found.stdout))
}

fn split_paths(list: &[u8]) -> BTreeSet<PathBuf> {
    let files = list.split(|byte| *byte == 0).filter(|file| !file.is_empty());
    files.map(|file| PathBuf::from(OsStr::from_bytes(file))).collect()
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
