//! Runs the app of a worktree so its pages can be shown live.

use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    iter,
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

use crate::{
    browser::Browser,
    config::{Config, Container, fill},
    front::{Front, Session},
    sandbox::{Purpose, Sandbox},
    surroundings::Surroundings,
};

const START_LIMIT: Duration = Duration::from_secs(180);
/// A service that prints nothing for this long and has no port is stuck, such as a server that waits for a fixed file.
const QUIET_LIMIT: Duration = Duration::from_secs(45);

/// A running app. Dropping it stops the app.
pub struct Preview {
    pub url: String,
    /// What a program needs to use this app from outside, with the address of each service.
    pub surroundings: Surroundings,
    front: Front,
    /// The sandbox of a service ends with the thread that started it, so one thread lives as long as the preview.
    /// Closing this channel ends that thread.
    keeper: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

struct Services {
    /// How to reach the app. The preview takes this.
    access: Option<(Front, Surroundings)>,
    /// Stops before the containers it uses.
    running: Vec<Running>,
    _surroundings: Surroundings,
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
    ///
    /// `containers` come from the version of `fastproj.toml` that the user committed.
    pub fn start(workspace: &Path, data: &Path, logs: &Path, containers: Vec<Container>) -> Result<Self> {
        let (workspace, data, logs) = (workspace.to_owned(), data.to_owned(), logs.to_owned());
        let (keeper, closed) = mpsc::channel::<()>();
        let (started, result) = mpsc::channel();
        let thread = thread::spawn(move || {
            let mut services = Services::start(&workspace, &data, &logs, containers);
            let access = services.as_mut().map(|services| services.access.take()).map_err(|error| format!("{error:#}"));
            if started.send(access).is_ok() && services.is_ok() {
                // Returns when the preview is dropped.
                let _ = closed.recv();
            }
        });
        let access = result.recv().context("the preview thread ended")?.map_err(anyhow::Error::msg)?;
        let (front, surroundings) = access.context("the app has no address")?;
        let url = format!("http://127.0.0.1:{}", front.port);
        Ok(Self { url, surroundings, front, keeper: Some(keeper), thread: Some(thread) })
    }

    pub fn is_running(&self) -> bool {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.front.app)).is_ok()
    }

    /// Lets the user's browser take over what `browser` did in the app, such as signing in.
    pub fn share_session(&self, browser: &mut Browser) -> Result<()> {
        self.front.share(Session::of(browser, &self.url)?);
        Ok(())
    }

    /// See [`Front::entry`].
    pub fn entry(&self) -> Option<String> {
        self.front.entry()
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
    fn start(workspace: &Path, data: &Path, logs: &Path, containers: Vec<Container>) -> Result<Self> {
        let config = Config::read(workspace)?.context("add a fastproj.toml that says how to run the app")?;
        let config = Config { containers, ..config };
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

        let surroundings = Surroundings::start(&config)?;
        surroundings.prepare(&config, workspace, Purpose::Serve, Some(data))?;
        let mut values = surroundings.values.clone();
        values.insert("data".to_owned(), data.to_string_lossy().into_owned());
        let front = Front::open(ports[&pages])?;
        values.extend(ports.iter().map(|(name, port)| {
            let port = if *name == pages { front.port } else { *port };
            (name.clone(), format!("http://127.0.0.1:{port}"))
        }));

        let lent = surroundings.lend(&values, &BTreeMap::new());

        let mut running = Vec::new();
        for service in &config.services {
            let port = ports[&service.name];
            values.insert("port".to_owned(), port.to_string());
            let log = File::create(logs.join(format!("{}.log", service.name)))?;
            let sandbox = Sandbox {
                purpose: Purpose::Serve,
                workspace,
                directory: Path::new(&service.dir),
                shared: iter::once(data.clone()).chain(surroundings.shared()).collect(),
                readable: Vec::new(),
                is_scratch: false,
                instead: None,
                variables: surroundings
                    .variables
                    .iter()
                    .chain(&service.env)
                    .map(|(name, value)| (name.clone(), fill(value, &values)))
                    .collect(),
            };
            let child = sandbox
                .command("sh")?
                .args(["-c", &fill(&service.command, &values)])
                .stdin(Stdio::null())
                .stdout(log.try_clone()?)
                .stderr(log)
                .process_group(0)
                .spawn()
                .with_context(|| format!("start {}", service.name))?;
            running.push(Running { name: service.name.clone(), port, child });
        }
        let mut services = Self { access: Some((front, lent)), running, _surroundings: surroundings };
        services.wait(logs)?;
        Ok(services)
    }

    fn wait(&mut self, logs: &Path) -> Result<()> {
        let deadline = Instant::now() + START_LIMIT;
        for service in &mut self.running {
            while TcpStream::connect((Ipv4Addr::LOCALHOST, service.port)).is_err() {
                let path = logs.join(format!("{}.log", service.name));
                let has_ended = service.child.try_wait()?.is_some();
                let is_quiet = path.metadata()?.modified()?.elapsed().is_ok_and(|quiet| quiet > QUIET_LIMIT);
                if has_ended || is_quiet || Instant::now() > deadline {
                    let what = if has_ended { "stopped while starting" } else { "did not open its port" };
                    let log = String::from_utf8_lossy(&fs::read(path)?).trim().to_owned();
                    bail!("{} {what}. It printed:\n{log}", service.name);
                }
                thread::sleep(Duration::from_millis(100));
            }
        }
        Ok(())
    }
}
