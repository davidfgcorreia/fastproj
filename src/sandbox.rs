//! Runs code an agent wrote. It can change its worktree, and nothing else of the user's.

use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};

use crate::git;

/// Toolchains and package caches. Changes to them are thrown away when the command ends.
const TOOLS: [&str; 10] = [
    ".rustup",
    ".bun",
    ".npm",
    ".npm-global",
    ".cache/uv",
    ".cache/ms-playwright",
    ".cache/pnpm",
    ".local/share/mise",
    ".local/share/pnpm",
    ".local/share/uv",
];
/// What cargo downloads, below its own folder.
pub const DOWNLOADS: [&str; 2] = ["registry", "git"];
/// Saved logins inside of the folders that the sandbox shows.
const LOGINS: [&str; 3] = [".cargo/credentials", ".cargo/credentials.toml", ".local/share/uv/credentials"];
/// Places where people keep files of their own.
const PRIVATE: [&str; 3] = ["/mnt", "/media", "/srv"];
const KEPT_VARIABLES: [&str; 5] = ["PATH", "HOME", "USER", "LANG", "TERM"];

/// Found before any agent code runs, and never through a variable that agent code can set.
static LAUNCHER: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    env::split_paths(&env::var_os("PATH")?).map(|folder| folder.join("bwrap")).find(|path| path.is_file())
});

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// No network.
    Check,
    /// Has the network. Rust crates it downloads stay available to later checks of the same run.
    AddDependency,
    /// Shares the network, because the browser has to reach it.
    Serve,
}

/// The folder of a layer that holds what was written.
const ADDED: &str = "added";

pub struct Sandbox<'a> {
    pub purpose: Purpose,
    /// The repo inside the worktree.
    pub workspace: &'a Path,
    /// Where the command runs, relative to the workspace.
    pub directory: &'a Path,
    /// Folders outside the worktree that the command may change.
    pub shared: Vec<PathBuf>,
    /// Folders outside the worktree that the command may read, although they lie in a hidden one.
    pub readable: Vec<PathBuf>,
    /// Whether what the command writes to the worktree is thrown away.
    pub is_scratch: bool,
    pub variables: Vec<(String, String)>,
    /// A file that is shown in the place of another one.
    pub instead: Option<(&'a Path, &'a Path)>,
}

impl Sandbox<'_> {
    /// The command ends when the thread that spawned it ends.
    ///
    /// Do not set variables on the returned command. They would reach the launcher, which is not in the sandbox.
    pub fn command(&self, program: impl AsRef<OsStr>) -> Result<Command> {
        let launcher = LAUNCHER.as_ref().context("install bubblewrap, which keeps agent code away from your files")?;
        let home = dirs::home_dir().context("find your home folder")?;
        let workspace = self.workspace.canonicalize().context("open the worktree")?;
        let directory = workspace.join(self.directory).canonicalize();
        let directory = directory.with_context(|| format!("open {}", self.directory.display()))?;
        ensure!(directory.starts_with(&workspace), "{} is outside the repo", self.directory.display());
        let worktree = git::worktree_of(&workspace)?;

        let mut command = Command::new(launcher);
        command.env_clear();
        command.args(["--die-with-parent", "--new-session", "--unshare-pid", "--unshare-ipc"]);
        if self.purpose == Purpose::Check {
            command.arg("--unshare-net");
        }
        command.args(["--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run"]);
        // Name lookups still have to work.
        command.args(["--ro-bind-try", "/run/systemd/resolve", "/run/systemd/resolve"]);
        let hidden: Vec<PathBuf> =
            PRIVATE.iter().map(PathBuf::from).chain([home.clone()]).filter(|folder| folder.is_dir()).collect();
        for folder in &hidden {
            command.arg("--tmpfs").arg(folder);
        }

        let tools: Vec<PathBuf> = TOOLS.iter().map(|tool| home.join(tool)).filter(|tool| tool.is_dir()).collect();
        for tool in &tools {
            command.arg("--overlay-src").arg(tool).arg("--tmp-overlay").arg(tool);
        }
        let cargo = home.join(".cargo");
        if cargo.is_dir() {
            self.mount_cargo(&mut command, &cargo, &worktree)?;
        }
        for login in LOGINS.iter().map(|login| home.join(login)) {
            if login.is_dir() {
                command.arg("--tmpfs").arg(login);
            } else if login.exists() {
                command.args(["--ro-bind", "/dev/null"]).arg(login);
            }
        }
        let path = env::var_os("PATH").unwrap_or_default();
        for folder in env::split_paths(&path).filter(|folder| folder.is_dir()) {
            let is_hidden = hidden.iter().any(|parent| folder.starts_with(parent));
            if is_hidden && !tools.iter().chain([&cargo]).any(|tool| folder.starts_with(tool)) {
                command.arg("--ro-bind").arg(&folder).arg(&folder);
            }
        }
        if self.is_scratch {
            command.arg("--overlay-src").arg(&worktree).arg("--tmp-overlay").arg(&worktree);
        } else {
            command.arg("--bind").arg(&worktree).arg(&worktree);
        }
        for folder in &self.readable {
            command.arg("--ro-bind").arg(folder).arg(folder);
        }
        for folder in &self.shared {
            command.arg("--bind").arg(folder).arg(folder);
        }
        // Rewriting this would point git commands in the worktree at another repository.
        command.arg("--ro-bind").arg(worktree.join(".git")).arg(worktree.join(".git"));

        if let Some((other, real)) = self.instead {
            command.arg("--ro-bind").arg(other).arg(real);
        }

        command.arg("--clearenv");
        for name in KEPT_VARIABLES {
            if let Some(value) = env::var_os(name) {
                command.args(["--setenv", name]).arg(value);
            }
        }
        for (name, value) in &self.variables {
            command.args(["--setenv", name, value]);
        }
        command.arg("--chdir").arg(directory).arg("--").arg(program);
        Ok(command)
    }

    /// Checks have no network, so crates the agent added are kept in layers that belong to the run.
    ///
    /// Each install writes to a layer of its own. A sandbox lets go of its layer some time after its command has ended,
    /// and until then no other sandbox can write there.
    fn mount_cargo(&self, command: &mut Command, cargo: &Path, worktree: &Path) -> Result<()> {
        // Only downloads are kept. Settings that an install writes here would decide how later checks run.
        command.arg("--overlay-src").arg(cargo).arg("--tmp-overlay").arg(cargo);
        let layers = git::run_folder(worktree).map(|run| run.join("cargo"));
        let known = DOWNLOADS.map(|name| layers.iter().flat_map(|layers| added(layers, name)).collect::<Vec<_>>());
        let new = match layers.filter(|_| self.purpose == Purpose::AddDependency) {
            Some(layers) => {
                std::fs::create_dir_all(&layers)?;
                let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
                // The time comes first, so that the names are in order.
                let layer = tempfile::Builder::new().prefix(&format!("{time}-")).tempdir_in(layers)?.keep();
                Some(layer)
            }
            None => None,
        };
        for (name, known) in DOWNLOADS.into_iter().zip(known) {
            let folder = cargo.join(name);
            std::fs::create_dir_all(&folder)?;
            command.arg("--overlay-src").arg(&folder);
            for layer in known {
                command.arg("--overlay-src").arg(layer);
            }
            match &new {
                Some(layer) => {
                    let [added, scratch] = [ADDED, "scratch"].map(|part| layer.join(part).join(name));
                    for folder in [&added, &scratch] {
                        std::fs::create_dir_all(folder)?;
                    }
                    command.arg("--overlay").arg(added).arg(scratch).arg(folder);
                }
                None => {
                    command.arg("--tmp-overlay").arg(folder);
                }
            }
        }
        Ok(())
    }
}

/// What installs have added so far, the oldest first. Most of them add nothing here.
fn added(layers: &Path, name: &str) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(layers).into_iter().flatten().flatten();
    let entries = entries.map(|entry| entry.path().join(ADDED).join(name));
    let mut found: Vec<_> =
        entries.filter(|layer| std::fs::read_dir(layer).is_ok_and(|mut files| files.next().is_some())).collect();
    found.sort();
    found
}
