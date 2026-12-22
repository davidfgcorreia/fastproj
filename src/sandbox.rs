//! Runs code an agent wrote. It can change its worktree and reach the network, and nothing else of the user's.

use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result};

/// Toolchains and package caches. Changes to them are thrown away when the command ends.
const TOOLS: [&str; 10] = [
    ".cargo",
    ".rustup",
    ".bun",
    ".npm",
    ".npm-global",
    ".cache/uv",
    ".cache/pnpm",
    ".local/share/mise",
    ".local/share/pnpm",
    ".local/share/uv",
];
const KEPT_VARIABLES: [&str; 5] = ["PATH", "HOME", "USER", "LANG", "TERM"];

/// Builds a command that runs `program` in `directory`, with the worktree around it and `writable` open for changes.
///
/// The command ends when the thread that spawned it ends.
pub fn command(program: impl AsRef<OsStr>, directory: &Path, writable: &[&Path]) -> Result<Command> {
    let home = dirs::home_dir().context("find your home folder")?;
    let worktree = worktree_of(directory)?;
    let mut command = Command::new("bwrap");
    command.args(["--die-with-parent", "--new-session", "--unshare-pid", "--unshare-ipc"]);
    command.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run"]);
    // Name lookups still have to work.
    command.args(["--ro-bind-try", "/run/systemd/resolve", "/run/systemd/resolve"]);
    command.arg("--tmpfs").arg(&home);
    let tools: Vec<PathBuf> = TOOLS.iter().map(|tool| home.join(tool)).filter(|tool| tool.is_dir()).collect();
    for tool in &tools {
        command.arg("--overlay-src").arg(tool).arg("--tmp-overlay").arg(tool);
    }
    let credentials = home.join(".cargo/credentials.toml");
    if credentials.exists() {
        command.args(["--ro-bind", "/dev/null"]).arg(credentials);
    }
    let path = env::var_os("PATH").unwrap_or_default();
    for folder in env::split_paths(&path).filter(|folder| folder.starts_with(&home) && folder.is_dir()) {
        if !tools.iter().any(|tool| folder.starts_with(tool)) {
            command.arg("--ro-bind").arg(&folder).arg(&folder);
        }
    }
    for folder in writable.iter().copied().chain([worktree.as_path()]) {
        command.arg("--bind").arg(folder).arg(folder);
    }
    // Rewriting this file would point the server's own git commands at another repository.
    command.arg("--ro-bind").arg(worktree.join(".git")).arg(worktree.join(".git"));
    command.arg("--chdir").arg(directory).arg("--").arg(program);
    command.env_clear().envs(KEPT_VARIABLES.iter().filter_map(|name| Some((name, env::var_os(name)?))));
    Ok(command)
}

fn worktree_of(directory: &Path) -> Result<PathBuf> {
    let directory = directory.canonicalize().with_context(|| format!("open {}", directory.display()))?;
    let worktree = directory.ancestors().find(|folder| folder.join(".git").exists());
    Ok(worktree.with_context(|| format!("{} is not in a git worktree", directory.display()))?.to_owned())
}
