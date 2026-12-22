use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Run;
use crate::{
    checks::{detect, is_check_setting, is_test, manifest_settings, package_settings, set_up},
    demo,
    git::{git, git_with_index, output, refuse_nested_repositories, worktree_of},
    local::RUN_BRANCHES,
};

pub struct Worktree {
    pub workspace: PathBuf,
    pub base: String,
}

/// Makes a worktree for a new branch that starts at `commit`.
pub fn create(repo: &Path, target: &Path, branch: &str, commit: &str) -> Result<Worktree> {
    let base = git(repo, &["rev-parse", "--verify", commit]).context("the repo needs at least one commit")?;
    let subfolder = git(repo, &["rev-parse", "--show-prefix"])?;
    let path = target.to_str().context("the data folder path is not valid text")?;
    git(repo, &["worktree", "add", "--quiet", "-b", branch, path, &base])?;
    Ok(Worktree { workspace: target.join(subfolder), base })
}

/// Removes what `create` made.
pub fn remove(repo: &Path, target: &Path, branch: &str) -> Result<()> {
    ensure!(branch.starts_with(RUN_BRANCHES), "{branch} is not the branch of a run");
    let path = target.to_str().context("the data folder path is not valid text")?;
    // Twice, because the worktree can be locked.
    let forget = || git(repo, &["worktree", "remove", "--force", "--force", path]);
    // Git refuses a folder that is damaged, but forgets one that is gone.
    if forget().is_err() {
        if target.exists() {
            fs::remove_dir_all(target)?;
        }
        let _ = forget();
    }
    if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
        git(repo, &["branch", "--quiet", "-D", branch])?;
    }
    Ok(())
}

/// The user's own list of files that git leaves out in every repo.
pub fn ignored_everywhere(repo: &Path) -> String {
    let file = git(repo, &["config", "--type=path", "--get", "core.excludesFile"]).map(PathBuf::from);
    let file = file.ok().or_else(|| Some(dirs::config_dir()?.join("git/ignore")));
    file.and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default()
}

/// Runs `work`, and then undoes what it did. Checks build things and write reports, which are not part of the feature.
///
/// With `may_fix`, edits of files the agent wrote stay, because linters repair code. The code of a person stays exactly
/// as it was.
pub fn without_traces<T>(run: &Run, ignored: &Path, may_fix: bool, work: impl FnOnce() -> T) -> Result<T> {
    let of_agent: BTreeSet<_> =
        if may_fix && run.source.is_none() { changed_files(run)?.into_iter().collect() } else { BTreeSet::new() };
    let before = tree(run)?;
    let result = work();
    let after = tree(run)?;
    let differ = |filter: &str| -> Result<Vec<String>> {
        let options = ["diff", "-z", "--relative", "--name-only", "--no-renames", "--ignore-submodules=all", filter];
        let files = git(&run.workspace, &[options.as_slice(), &[&before, &after]].concat())?;
        Ok(files.split('\0').filter(|file| !file.is_empty()).map(str::to_owned).collect())
    };
    let deleted = differ("--diff-filter=D")?;
    let edited = differ("--diff-filter=ad")?;
    for file in deleted.iter().chain(edited.iter().filter(|file| !of_agent.contains(*file))) {
        git(&run.workspace, &["--literal-pathspecs", "restore", "--worktree", "--source", &before, "--", file])?;
    }
    let mut list = OpenOptions::new().append(true).create(true).open(ignored)?;
    for file in differ("--diff-filter=A")? {
        // The work deleted this file, and a check made it again.
        if git(&run.workspace, &["cat-file", "-e", &format!("{}:./{file}", run.base)]).is_ok() {
            fs::remove_file(run.workspace.join(&file))?;
        } else {
            writeln!(list, "\n{}", ignore_entry(run, &file)?)?;
        }
    }
    Ok(result)
}

/// Everything in the worktree that git does not leave out, as a git tree. Stages nothing.
fn tree(run: &Run) -> Result<String> {
    refuse_nested_repositories(&worktree_of(&run.workspace)?)?;
    let folder = tempfile::tempdir()?;
    let index = folder.path().join("index");
    // Git only reads files again that differ from what the index says.
    fs::copy(git(&run.workspace, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?, &index)?;
    git_with_index(&run.workspace, &index, &["add", "--all", "."])?;
    git_with_index(&run.workspace, &index, &["write-tree"])
}

/// Remembers a file the agent wrote, and takes it off the list of things that checks made.
pub fn agent_wrote(run: &Run, file: &str, written: &Path, ignored: &Path) -> Result<()> {
    writeln!(OpenOptions::new().append(true).create(true).open(written)?, "{file}")?;
    let list = fs::read_to_string(ignored).unwrap_or_default();
    let entry = ignore_entry(run, file)?;
    if list.lines().any(|line| line == entry) {
        fs::write(ignored, list.lines().filter(|line| *line != entry).collect::<Vec<_>>().join("\n") + "\n")?;
    }
    Ok(())
}

/// Files the agent wrote that git leaves out, so they would be missing from the branch.
pub fn left_out(run: &Run, written: &Path) -> Vec<String> {
    let files: BTreeSet<String> = fs::read_to_string(written).unwrap_or_default().lines().map(str::to_owned).collect();
    let is_left_out = |file: &String| {
        *file != demo::FILE
            && run.workspace.join(file).exists()
            && git(&run.workspace, &["check-ignore", "--quiet", "--", file]).is_ok()
    };
    files.into_iter().filter(is_left_out).collect()
}

/// Characters with a meaning in a list of ignored files are taken as they are.
fn ignore_entry(run: &Run, file: &str) -> Result<String> {
    let prefix = git(&run.workspace, &["rev-parse", "--show-prefix"])?;
    let plain: String = file.chars().flat_map(|c| ["\\*?[ ".contains(c).then_some('\\'), Some(c)]).flatten().collect();
    Ok(format!("/{prefix}{plain}"))
}

/// The repo as it was before the run, with its dependencies installed. All runs from one commit share it.
///
/// Checks run here too, so there can be files that are not in the commit.
pub fn base(run: &Run, folder: &Path) -> Result<PathBuf> {
    checkout(&run.workspace, &run.base, folder)
}

/// Exactly the files of the commit from before the run.
pub fn base_code(run: &Run, folder: &Path) -> Result<PathBuf> {
    check_out(&run.workspace, &run.base, folder, "code", |_| Ok(()))
}

/// A checkout of `commit` with its dependencies installed. It is made once and kept in `folder`.
pub fn checkout(repo: &Path, commit: &str, folder: &Path) -> Result<PathBuf> {
    check_out(repo, commit, folder, "worktree", |workspace| {
        for step in set_up(workspace, &detect(workspace)?) {
            ensure!(step.passed, "{} failed: {}", step.name, step.output);
        }
        Ok(())
    })
}

fn check_out(
    repo: &Path,
    commit: &str,
    folder: &Path,
    name: &str,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let stamp = if name == "worktree" { "ready" } else { name };
    let ready = folder.join(format!("{commit}.{stamp}"));
    let folder = folder.join(commit);
    fs::create_dir_all(&folder)?;
    let lock = File::create(folder.join("lock"))?;
    lock.lock()?;
    let worktree = folder.join(name);
    let workspace = worktree.join(git(repo, &["rev-parse", "--show-prefix"])?);
    if !ready.exists() {
        // What an interrupted attempt left behind.
        let path = worktree.to_str().context("the data folder path is not valid text")?;
        let _ = git(repo, &["worktree", "remove", "--force", path]);
        git(repo, &["worktree", "add", "--quiet", "--force", "--detach", path, commit])?;
        // The project can be a folder that did not exist yet.
        fs::create_dir_all(&workspace)?;
        prepare(&workspace)?;
        File::create(ready)?;
    }
    Ok(workspace)
}

/// A file that both sides changed, as git left it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Conflict {
    /// Relative to the workspace.
    pub file: String,
    /// Git marks the places in text. It cannot when a side deleted the file, or in a picture.
    pub is_marked: bool,
    content: u64,
}

/// The conflicts of a run that nobody settled yet.
#[derive(Default)]
pub struct Unsettled {
    /// Files in which a conflict is still marked.
    pub marked: Vec<String>,
    /// Files without marks that are still as git left them, and what that is. Keeping them so can be right, but nobody
    /// can tell.
    pub undecided: Vec<String>,
}

/// Merges `commit` into the worktree without saving the result, and returns the conflicts.
///
/// After an error the worktree is as it was before.
pub fn bring_in(run: &Run, commit: &str) -> Result<Vec<Conflict>> {
    let merge = || -> Result<Vec<Conflict>> {
        let options = ["-c", "rerere.enabled=false", "merge", "--quiet", "--no-ff", "--no-commit", commit];
        let merged = output(&run.workspace, None, &options)?;
        let files = git(&run.workspace, &["diff", "-z", "--no-relative", "--name-only", "--diff-filter=U"])?;
        let files: BTreeSet<_> = files.split('\0').filter(|file| !file.is_empty()).collect();
        let errors = String::from_utf8_lossy(&merged.stderr);
        ensure!(merged.status.success() || !files.is_empty(), "git merge: {}", errors.trim());
        let prefix = git(&run.workspace, &["rev-parse", "--show-prefix"])?;
        let conflicts = files.into_iter().map(|file| {
            let inside = file.strip_prefix(&prefix);
            let file = inside.with_context(|| format!("{file} has a conflict, and is outside of this project"))?;
            // Both sides moved the file away, each to another place. Those places are in the list too.
            let Ok(content) = fs::read(run.workspace.join(file)) else { return Ok(None) };
            let is_marked = MARKS.iter().any(|mark| has_mark(&content, *mark));
            Ok(Some(Conflict { file: file.to_owned(), is_marked, content: hash(&Some(content)) }))
        });
        let conflicts = conflicts.filter_map(Result::transpose).collect::<Result<_>>()?;
        // The agent settles the conflicts in the files. For git they are settled now.
        git(&run.workspace, &["add", "--all", ":/"])?;
        Ok(conflicts)
    };
    merge().inspect_err(|_| {
        // Does nothing when git refused before it began.
        let _ = git(&run.workspace, &["merge", "--abort"]);
    })
}

pub fn unsettled(run: &Run, conflicts: &[Conflict]) -> Result<Unsettled> {
    if conflicts.is_empty() {
        return Ok(Unsettled::default());
    }
    let read = |file: &str| fs::read(run.workspace.join(file)).ok();
    let of_user = |file: &str| {
        let found = output(&run.workspace, None, &["show", &format!("{}:./{file}", run.base)]);
        found.ok().filter(|found| found.status.success()).map(|found| found.stdout)
    };
    let is_marked = |file: &String| {
        let content = read(file).unwrap_or_default();
        let count = MARKS.iter().filter(|mark| has_mark(&content, **mark)).count();
        // A half-removed conflict is not settled. The agent can also have moved the code to another file.
        let is_known = conflicts.iter().any(|conflict| conflict.is_marked && conflict.file == *file);
        let has_divider = |content: &[u8]| has_mark(content, b'=');
        count == 2
            || is_known && (count > 0 || has_divider(&content) && !of_user(file).is_some_and(|it| has_divider(&it)))
    };
    let undecided = conflicts.iter().filter(|conflict| conflict.is_undecided(run)).map(|conflict| {
        let is_of_user = read(&conflict.file) == of_user(&conflict.file);
        format!("{} (now as on {})", conflict.file, if is_of_user { "your branch" } else { "the branch of this run" })
    });
    Ok(Unsettled {
        marked: changed_files(run)?.into_iter().filter(is_marked).collect(),
        undecided: undecided.collect(),
    })
}

impl Conflict {
    pub fn is_undecided(&self, run: &Run) -> bool {
        !self.is_marked && hash(&fs::read(run.workspace.join(&self.file)).ok()) == self.content
    }
}

/// The marks around a conflict. A project can make them longer than seven characters.
const MARKS: [u8; 2] = *b"<>";

fn has_mark(content: &[u8], mark: u8) -> bool {
    content.split(|byte| *byte == b'\n').any(|line| {
        let length = line.iter().take_while(|byte| **byte == mark).count();
        let is_divider = mark == b'=' && matches!(line[length..], [] | [b'\r']);
        length >= 7 && (is_divider || line.get(length) == Some(&b' '))
    })
}

fn hash(content: &Option<Vec<u8>>) -> u64 {
    let mut hash = DefaultHasher::new();
    content.hash(&mut hash);
    hash.finish()
}

/// Saves the agent's work on the run's own branch.
pub fn commit(run: &Run) -> Result<()> {
    refuse_nested_repositories(&worktree_of(&run.workspace)?)?;
    git(&run.workspace, &["add", "--all", "."])?;
    let is_merging = git(&run.workspace, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).is_ok();
    let staged = git(&run.workspace, &["diff", "--cached", "--name-only", "--ignore-submodules=all"])?;
    if is_merging || !staged.is_empty() {
        let options = ["-c", "commit.gpgSign=false", "commit", "--quiet", "--no-verify", "-m", &run.design.title];
        git(&run.workspace, &options)?;
    }
    Ok(())
}

/// Changes whenever the agent changes a file.
pub fn fingerprint(run: &Run) -> Result<String> {
    let mut hash = DefaultHasher::new();
    // Committing changes the order in which git lists them.
    let mut files = changed_files(run)?;
    files.sort();
    // Git leaves the demo out, but it is work of the agent too.
    for file in files.into_iter().chain([demo::FILE.to_owned()]) {
        fs::read(run.workspace.join(&file)).ok().hash(&mut hash);
        file.hash(&mut hash);
    }
    Ok(format!("{:x}", hash.finish()))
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
        let name = file.rsplit('/').next().unwrap_or(file);
        let settings = |text: &Option<String>| -> Option<Value> {
            match name {
                "package.json" => package_settings(text.as_deref()?),
                "pyproject.toml" | "Cargo.toml" => serde_json::to_value(manifest_settings(text.as_deref()?)?).ok(),
                _ => None,
            }
        };
        if is_check_setting(file) {
            notes.push(format!("{file} was changed."));
        } else if is_test(file) && before.is_some() && now.is_none() {
            notes.push(format!("{file} was deleted."));
        } else if before.is_some() && settings(&now) != settings(&before) {
            notes.push(format!("The tool settings in {file} were changed."));
        }
    }
    notes
}
