//! The databases and other containers that a repo's tests and app need, filled and ready to use.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use tempfile::TempDir;

use crate::{
    config::{Config, Container, fill},
    sandbox::{Purpose, Sandbox},
};

/// A container is called `fastproj-<process>-<unique>`, so that the ones of a process that was killed can be found.
const PREFIX: &str = "fastproj-";
const START_LIMIT: Duration = Duration::from_secs(60);

/// Dropping this removes the containers and everything in them.
#[derive(Default)]
pub struct Surroundings {
    containers: Vec<Running>,
    /// Folders that belong to somebody else's containers.
    borrowed: Vec<PathBuf>,
    /// What placeholders such as `{db}` stand for: the folder with the sockets of that container.
    pub values: BTreeMap<String, String>,
    pub variables: BTreeMap<String, String>,
}

struct Running {
    id: String,
    sockets: TempDir,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = remove(&self.id);
    }
}

impl Surroundings {
    pub fn start(config: &Config) -> Result<Self> {
        if config.containers.is_empty() {
            return Ok(Self { variables: config.env.clone(), ..Self::default() });
        }
        remove_abandoned()?;
        let mut started = Self::default();
        for container in &config.containers {
            let running = start(container).with_context(|| format!("start the container {}", container.name))?;
            started.values.insert(container.name.clone(), running.sockets.path().to_string_lossy().into_owned());
            started.containers.push(running);
        }
        started.variables =
            config.env.iter().map(|(name, value)| (name.clone(), fill(value, &started.values))).collect();
        for (container, running) in config.containers.iter().zip(&started.containers) {
            wait(container, &running.id)?;
        }
        Ok(started)
    }

    /// Runs the commands that fill the containers. `data` is a folder they may write to.
    pub fn prepare(&self, config: &Config, workspace: &Path, purpose: Purpose, data: Option<&Path>) -> Result<()> {
        let mut values = self.values.clone();
        values.extend(data.map(|data| ("data".to_owned(), data.to_string_lossy().into_owned())));
        for step in &config.prepare {
            let sandbox = Sandbox {
                purpose,
                workspace,
                directory: Path::new(&step.dir),
                shared: data.map(Path::to_owned).into_iter().chain(self.shared()).collect(),
                readable: Vec::new(),
                is_scratch: false,
                instead: None,
                variables: self.variables.iter().map(|(name, value)| (name.clone(), fill(value, &values))).collect(),
            };
            let output = sandbox.command("sh")?.args(["-c", &fill(&step.command, &values)]).output()?;
            let text = String::from_utf8_lossy(&[output.stdout, output.stderr].concat()).trim().to_owned();
            ensure!(output.status.success(), "`{}` failed:\n{text}", step.command);
        }
        Ok(())
    }

    /// The folders that a sandbox has to see.
    pub fn shared(&self) -> impl Iterator<Item = PathBuf> {
        self.containers.iter().map(|container| container.sockets.path().to_owned()).chain(self.borrowed.clone())
    }

    /// The same surroundings for somebody who does not decide when they end.
    ///
    /// `values` are all that placeholders can stand for, and `env` adds variables that use them.
    pub fn lend(&self, values: &BTreeMap<String, String>, env: &BTreeMap<String, String>) -> Self {
        let variables = self.variables.iter().chain(env).map(|(name, value)| (name.clone(), fill(value, values)));
        Self {
            containers: Vec::new(),
            borrowed: self.shared().collect(),
            values: values.clone(),
            variables: variables.collect(),
        }
    }
}

fn start(container: &Container) -> Result<Running> {
    // The path of a socket can only be about 100 characters long, so it does not go in the data folder.
    let folder = env::var_os("XDG_RUNTIME_DIR").map_or_else(env::temp_dir, PathBuf::from);
    let sockets = tempfile::Builder::new().prefix("fastproj-").tempdir_in(folder)?;
    // The program in the container is another user than the one who starts it.
    fs::set_permissions(sockets.path(), Permissions::from_mode(0o777))?;
    let mut command = Command::new(engine()?);
    let name = format!("{PREFIX}{}-{}", std::process::id(), uuid::Uuid::new_v4().simple());
    command.args(["run", "--detach", "--name", &name]);
    command.arg("--volume").arg(format!("{}:{}", sockets.path().display(), container.sockets));
    for (name, value) in &container.env {
        command.arg("--env").arg(format!("{name}={value}"));
    }
    command.arg(&container.image);
    if let Some(program) = &container.command {
        command.args(["sh", "-c", program]);
    }
    let id = run(&mut command)?;
    Ok(Running { id, sockets })
}

fn wait(container: &Container, id: &str) -> Result<()> {
    let deadline = Instant::now() + START_LIMIT;
    while let Err(error) = run(Command::new(engine()?).args(["exec", id, "sh", "-c", &container.ready])) {
        if Instant::now() > deadline {
            let log = run(Command::new(engine()?).args(["logs", "--tail", "20", id])).unwrap_or_default();
            bail!("the container {} did not get ready: {error}\n{log}", container.name);
        }
        thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn remove_abandoned() -> Result<()> {
    let filter = format!("name=^{PREFIX}");
    let names = run(Command::new(engine()?).args(["ps", "--all", "--filter", &filter, "--format", "{{.Names}}"]))?;
    for name in names.lines() {
        let owner = name.strip_prefix(PREFIX).and_then(|rest| rest.split('-').next());
        if owner.is_some_and(|owner| !Path::new("/proc").join(owner).exists()) {
            // Another process may be removing it right now.
            let _ = remove(name);
        }
    }
    Ok(())
}

/// Nothing in a container is kept, so it does not get the time to shut down that `rm` alone gives it.
fn remove(container: &str) -> Result<String> {
    let engine = engine()?;
    let _ = run(Command::new(&engine).args(["kill", container]));
    run(Command::new(&engine).args(["rm", "--force", "--volumes", container]))
}

fn engine() -> Result<PathBuf> {
    let folders: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    let find = |name: &str| folders.iter().map(|folder| folder.join(name)).find(|path| path.is_file());
    find("podman").or_else(|| find("docker")).context("install podman or docker, which run the repo's containers")
}

fn run(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    ensure!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr).trim());
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
