use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::Write,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use serde_json::Value;

use super::Run;
use crate::{
    checks::{detect, is_check_setting, is_test, manifest_settings, package_settings, set_up},
    demo,
    git::{git, refuse_nested_repositories, worktree_of},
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
    if target.exists() {
        let path = target.to_str().context("the data folder path is not valid text")?;
        // Twice, because the worktree can be locked.
        git(repo, &["worktree", "remove", "--force", "--force", path])?;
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

/// Runs `work`, and then undoes what it did to files the agent never touched.
///
/// Checks build things and write reports. Those are not part of the feature.
pub fn without_traces<T>(run: &Run, ignored: &Path, work: impl FnOnce() -> T) -> Result<T> {
    let before: BTreeSet<_> = changed_files(run)?.into_iter().collect();
    let result = work();
    let after = changed_files(run)?;
    let (mut made, mut edited) = (Vec::new(), Vec::new());
    for file in after.iter().filter(|file| !before.contains(*file)) {
        let is_known = git(&run.workspace, &["cat-file", "-e", &format!("{}:./{file}", run.base)]).is_ok();
        if is_known { &mut edited } else { &mut made }.push(file.as_str());
    }
    if !edited.is_empty() {
        git(&run.workspace, &[&["checkout", "--quiet", &run.base, "--"], edited.as_slice()].concat())?;
    }
    if !made.is_empty() {
        let mut list = OpenOptions::new().append(true).create(true).open(ignored)?;
        for file in made {
            writeln!(list, "\n{}", ignore_entry(run, file)?)?;
        }
    }
    Ok(result)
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
pub fn base(run: &Run, folder: &Path) -> Result<PathBuf> {
    checkout(&run.workspace, &run.base, folder)
}

/// A checkout of `commit` with its dependencies installed. It is made once and kept in `folder`.
pub fn checkout(repo: &Path, commit: &str, folder: &Path) -> Result<PathBuf> {
    let (folder, ready) = (folder.join(commit), folder.join(format!("{commit}.ready")));
    fs::create_dir_all(&folder)?;
    let lock = File::create(folder.join("lock"))?;
    lock.lock()?;
    let worktree = folder.join("worktree");
    let workspace = worktree.join(git(repo, &["rev-parse", "--show-prefix"])?);
    if !ready.exists() {
        // What an interrupted attempt left behind.
        let path = worktree.to_str().context("the data folder path is not valid text")?;
        let _ = git(repo, &["worktree", "remove", "--force", path]);
        git(repo, &["worktree", "add", "--quiet", "--force", "--detach", path, commit])?;
        for step in set_up(&workspace, &detect(&workspace)?) {
            ensure!(step.passed, "{} failed: {}", step.name, step.output);
        }
        File::create(ready)?;
    }
    Ok(workspace)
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
