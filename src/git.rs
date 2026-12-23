use std::{
    ffi::OsStr,
    fs::{self, Permissions},
    io::{ErrorKind, Write},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
    process::{Command, Output},
};

use anyhow::{Context, Result, ensure};

/// Settings a repo could use to make git run a program, or work in repositories inside of it.
const SETTINGS: [&str; 8] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "safe.bareRepository=explicit",
    "-c",
    "submodule.recurse=false",
];

/// The files of a run that git leaves out: the user's own list, and what checks made. It lies in the run's folder.
pub const IGNORED: &str = "ignored";

/// Runs git. Agent code may have been at work in `directory`, so nothing found there decides what git runs.
pub fn git(directory: &Path, arguments: &[&str]) -> Result<String> {
    run(directory, None, arguments)
}

/// Runs git with an index of its own, so that it leaves alone what is staged.
pub fn git_with_index(directory: &Path, index: &Path, arguments: &[impl AsRef<OsStr>]) -> Result<String> {
    run(directory, Some(index), arguments)
}

fn run(directory: &Path, index: Option<&Path>, arguments: &[impl AsRef<OsStr>]) -> Result<String> {
    let output = output(directory, index, arguments)?;
    let errors = String::from_utf8_lossy(&output.stderr);
    let mut words = arguments.iter().map(|argument| argument.as_ref().to_string_lossy());
    let name = words.find(|word| word != "-c" && !word.contains('=')).unwrap_or_default();
    ensure!(output.status.success(), "git {name}: {}", errors.trim());
    // One file with a strange name must not make the whole repo unusable.
    Ok(String::from_utf8_lossy(&output.stdout).trim_end().to_owned())
}

/// Copies an index with its time. Git compares that with the times of files, to know which of them it has to read again.
pub fn copy_index(from: &Path, to: &Path) -> Result<()> {
    let time = fs::metadata(from)?.modified()?;
    fs::copy(from, to)?;
    fs::File::options().write(true).open(to)?.set_modified(time)?;
    Ok(())
}

/// For commands whose exit code is an answer.
pub fn output(directory: &Path, index: Option<&Path>, arguments: &[impl AsRef<OsStr>]) -> Result<Output> {
    let mut command = Command::new("git");
    command.envs(index.map(|index| ("GIT_INDEX_FILE", index)));
    command.args(SETTINGS).current_dir(directory);
    if let Some(run) = run_folder(directory) {
        command.arg("-c").arg(format!("core.excludesFile={}", run.join(IGNORED).display()));
        // Agent code could plant a `.git` in a subfolder. Naming the repository means git never looks for one.
        let worktree = run.join("worktree");
        let link = fs::read_to_string(worktree.join(".git")).context("read the worktree's git link")?;
        let repository = link.trim().strip_prefix("gitdir: ").context("the worktree's git link is damaged")?;
        command.env("GIT_DIR", repository).env("GIT_WORK_TREE", worktree);
    }
    command.args(arguments).output().context("run git")
}

/// Lies next to the worktree of a checkout that belongs to no run.
pub const CHECKOUT: &str = "checkout";

/// The folder of the run or checkout that `path` belongs to: the outermost one, because agent code only controls inner
/// ones.
pub fn run_folder(path: &Path) -> Option<PathBuf> {
    let is_run = |folder: &&Path| {
        ["run.json", CHECKOUT].iter().any(|name| folder.join(name).is_file())
            && path.starts_with(folder.join("worktree"))
    };
    path.ancestors().filter(is_run).last().map(Path::to_owned)
}

pub fn worktree_of(workspace: &Path) -> Result<PathBuf> {
    if let Some(run) = run_folder(workspace) {
        return Ok(run.join("worktree"));
    }
    let worktree = workspace.ancestors().find(|folder| folder.join(".git").exists());
    Ok(worktree.with_context(|| format!("{} is not in a git worktree", workspace.display()))?.to_owned())
}

/// Git runs programs named in the settings of repositories nested in the one it works on, so there must be none.
pub fn refuse_nested_repositories(worktree: &Path) -> Result<()> {
    let mut folders = vec![worktree.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder)? {
            let entry = entry?;
            ensure!(
                folder == worktree || entry.file_name() != ".git",
                "The agent created a git repository in {}. Remove it, then send the agent a message to continue.",
                folder.display()
            );
            if entry.file_type()?.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    Ok(())
}

/// Writes a file into a worktree where agent code has run. Links that it left there are not followed.
pub fn write_inside(workspace: &Path, file: &str, content: &[u8]) -> Result<()> {
    let top = worktree_of(workspace)?;
    let mut folder = top.canonicalize()?;
    let inside = workspace.strip_prefix(&top).context("the project lies in its worktree")?.join(file);
    let name = inside.file_name().context("a file has a name")?;
    for part in inside.parent().into_iter().flat_map(Path::components) {
        ensure!(matches!(part, Component::Normal(_)), "{file} leads out of the worktree");
        folder.push(part);
        match folder.symlink_metadata() {
            Ok(found) => ensure!(found.is_dir(), "{} is not a folder", folder.display()),
            Err(error) if error.kind() == ErrorKind::NotFound => fs::create_dir(&folder)?,
            Err(error) => return Err(error.into()),
        }
    }
    let mut draft = tempfile::NamedTempFile::new_in(&folder)?;
    draft.write_all(content)?;
    draft.as_file().set_permissions(Permissions::from_mode(0o644))?;
    // This replaces a link, and not what it leads to.
    draft.persist(folder.join(name)).with_context(|| format!("write {file}"))?;
    Ok(())
}
