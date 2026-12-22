//! Runs the app of a worktree so its pages can be shown live.

use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Stdio},
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use serde::Deserialize;

use crate::sandbox::{Purpose, Sandbox};

const START_LIMIT: Duration = Duration::from_secs(180);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    services: Vec<Service>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Service {
    name: String,
    #[serde(default)]
    dir: String,
    command: String,
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// Whether this service shows the pages of the app.
    #[serde(default)]
    pages: bool,
}

/// A running app. Dropping it stops the app.
pub struct Preview {
    pub url: String,
    /// The sandbox of a service ends with the thread that started it, so one thread lives as long as the preview.
    /// Closing this channel ends that thread.
    keeper: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

struct Services {
    url: String,
    running: Vec<Running>,
}

struct Running {
    name: String,
    port: u16,
    child: Child,
}

impl Drop for Running {
    fn drop(&mut self) {
        // Each service has its own process group, so this also ends what it started.
        // An error means the group is already gone.
        let _ = killpg(Pid::from_raw(self.child.id() as i32), Signal::SIGTERM);
        let _ = self.child.wait();
    }
}

impl Preview {
    /// `data` is open to the app. `logs` is not, because the server writes there.
    pub fn start(workspace: &Path, data: &Path, logs: &Path) -> Result<Self> {
        let (workspace, data, logs) = (workspace.to_owned(), data.to_owned(), logs.to_owned());
        let (keeper, closed) = mpsc::channel::<()>();
        let (started, result) = mpsc::channel();
        let thread = thread::spawn(move || {
            let services = Services::start(&workspace, &data, &logs);
            let url = services.as_ref().map(|services| services.url.clone()).map_err(|error| format!("{error:#}"));
            if started.send(url).is_ok() && services.is_ok() {
                // Returns when the preview is dropped.
                let _ = closed.recv();
            }
        });
        let url = result.recv().context("the preview thread ended")?.map_err(anyhow::Error::msg)?;
        Ok(Self { url, keeper: Some(keeper), thread: Some(thread) })
    }

    pub fn is_running(&self) -> bool {
        TcpStream::connect(self.url.trim_start_matches("http://")).is_ok()
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        drop(self.keeper.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Services {
    /// Starts every service in `fastproj.toml` and waits until all of them accept connections.
    fn start(workspace: &Path, data: &Path, logs: &Path) -> Result<Self> {
        let path = workspace.join("fastproj.toml");
        let text = fs::read_to_string(&path).context("add a fastproj.toml that says how to run the app")?;
        let config: Config = toml::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
        let pages = config.services.iter().find(|service| service.pages);
        let pages = pages.context("mark the service that shows the pages with `pages = true`")?.name.clone();
        for name in config.services.iter().map(|service| &service.name) {
            let is_plain = name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            ensure!(is_plain && !name.is_empty(), "service names can have letters, digits, - and _, not `{name}`");
        }
        fs::create_dir_all(data)?;
        fs::create_dir_all(logs)?;
        let data = &data.canonicalize()?;

        // All ports stay taken until every one is chosen, so two services never get the same one.
        let listeners = config
            .services
            .iter()
            .map(|service| Ok((service.name.clone(), TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?)))
            .collect::<Result<Vec<_>>>()?;
        let ports = listeners
            .iter()
            .map(|(name, listener)| Ok((name.clone(), listener.local_addr()?.port())))
            .collect::<Result<HashMap<_, _>>>()?;
        drop(listeners);

        let mut running = Vec::new();
        for service in &config.services {
            let port = ports[&service.name];
            let fill = |text: &str| {
                let text = text.replace("{port}", &port.to_string()).replace("{data}", &data.to_string_lossy());
                ports.iter().fold(text, |text, (name, port)| {
                    text.replace(&format!("{{{name}}}"), &format!("http://127.0.0.1:{port}"))
                })
            };
            let log = File::create(logs.join(format!("{}.log", service.name)))?;
            let command = fill(&service.command);
            let mut words = command.split_whitespace();
            let program = words.next().with_context(|| format!("{} has no command", service.name))?;
            let sandbox = Sandbox {
                purpose: Purpose::Serve,
                workspace,
                directory: Path::new(&service.dir),
                data: Some(data),
                variables: service.env.iter().map(|(name, value)| (name.clone(), fill(value))).collect(),
            };
            let child = sandbox
                .command(program)?
                .args(words)
                .stdin(Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .process_group(0)
                .spawn()
                .with_context(|| format!("start {}", service.name))?;
            running.push(Running { name: service.name.clone(), port, child });
        }
        let mut services = Self { url: format!("http://127.0.0.1:{}", ports[&pages]), running };
        services.wait(logs)?;
        Ok(services)
    }

    fn wait(&mut self, logs: &Path) -> Result<()> {
        let deadline = Instant::now() + START_LIMIT;
        for service in &mut self.running {
            while TcpStream::connect((Ipv4Addr::LOCALHOST, service.port)).is_err() {
                if service.child.try_wait()?.is_some() {
                    let log = fs::read_to_string(logs.join(format!("{}.log", service.name)))?;
                    bail!("{} stopped while starting:\n{}", service.name, log.trim());
                }
                ensure!(Instant::now() < deadline, "{} did not open its port in time", service.name);
                thread::sleep(Duration::from_millis(100));
            }
        }
        Ok(())
    }
}
