//! Runs the app of a worktree so its pages can be shown live.

use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    net::{Ipv4Addr, TcpListener, TcpStream},
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use serde::Deserialize;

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

pub struct Preview {
    pub url: String,
    services: Vec<Running>,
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
    /// Starts every service in `fastproj.toml` and waits until all of them accept connections.
    pub fn start(workspace: &Path, data: &Path) -> Result<Self> {
        let path = workspace.join("fastproj.toml");
        let text = fs::read_to_string(&path).context("add a fastproj.toml that says how to run the app")?;
        let config: Config = toml::from_str(&text).with_context(|| format!("parse {}", path.display()))?;
        let pages = config.services.iter().find(|service| service.pages);
        let pages = pages.context("mark the service that shows the pages with `pages = true`")?.name.clone();
        fs::create_dir_all(data)?;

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

        let mut services = Vec::new();
        for service in &config.services {
            let port = ports[&service.name];
            let fill = |text: &str| {
                let text = text.replace("{port}", &port.to_string()).replace("{data}", &data.to_string_lossy());
                ports.iter().fold(text, |text, (name, port)| {
                    text.replace(&format!("{{{name}}}"), &format!("http://127.0.0.1:{port}"))
                })
            };
            let log = File::create(data.join(format!("{}.log", service.name)))?;
            let command = fill(&service.command);
            let mut words = command.split_whitespace();
            let child = Command::new(words.next().with_context(|| format!("{} has no command", service.name))?)
                .args(words)
                .envs(service.env.iter().map(|(name, value)| (name, fill(value))))
                .current_dir(workspace.join(&service.dir))
                .stdin(Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .process_group(0)
                .spawn()
                .with_context(|| format!("start {}", service.name))?;
            services.push(Running { name: service.name.clone(), port, child });
        }
        let mut preview = Self { url: format!("http://127.0.0.1:{}", ports[&pages]), services };
        preview.wait(data)?;
        Ok(preview)
    }

    fn wait(&mut self, data: &Path) -> Result<()> {
        let deadline = Instant::now() + START_LIMIT;
        for service in &mut self.services {
            while TcpStream::connect((Ipv4Addr::LOCALHOST, service.port)).is_err() {
                if service.child.try_wait()?.is_some() {
                    let log = fs::read_to_string(data.join(format!("{}.log", service.name)))?;
                    bail!("{} stopped while starting:\n{}", service.name, log.trim());
                }
                ensure!(Instant::now() < deadline, "{} did not open its port in time", service.name);
                thread::sleep(Duration::from_millis(100));
            }
        }
        Ok(())
    }

    pub fn is_running(&mut self) -> bool {
        self.services.iter_mut().all(|service| matches!(service.child.try_wait(), Ok(None)))
    }
}
