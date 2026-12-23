//! Drives a headless Chrome over its debugging protocol.

use std::{
    env, fs,
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tempfile::TempDir;
use tungstenite::{Message, WebSocket};

const START_LIMIT: Duration = Duration::from_secs(20);
const ANSWER_LIMIT: Duration = Duration::from_secs(30);
/// Defines `__fastproj` in every page.
const PAGE_SCRIPT: &str = include_str!("page.js");
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 800;

/// What a page is looked at on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Desktop,
    Phone,
}

impl Screen {
    fn size(self) -> (u32, u32) {
        match self {
            Self::Desktop => (WIDTH, HEIGHT),
            Self::Phone => (390, 844),
        }
    }
}

/// Something that makes a page hard to use for somebody.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Obstacle {
    pub kind: ObstacleKind,
    /// The text, or where it is.
    pub what: String,
    #[serde(default)]
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObstacleKind {
    /// Text that is hard to tell from what is behind it.
    Contrast,
    /// A button or link that says nothing to a screen reader.
    Name,
    /// A field that does not say what belongs in it.
    Label,
    /// A picture without a description.
    Picture,
    /// The page is wider than the screen.
    Cut,
}

pub struct Appearance {
    /// A JPEG.
    pub picture: Vec<u8>,
    pub obstacles: Vec<Obstacle>,
    text: String,
    /// Whether some of the page is in none of it but the text, because it scrolls inside or is very long.
    pub is_cut: bool,
}

impl Appearance {
    pub fn looks_like(&self, other: &Self) -> bool {
        self.picture == other.picture && self.text == other.text && self.is_cut == other.is_cut
    }
}

/// How high the window has to be so that nothing in it scrolls.
const SCROLLED_HEIGHT: &str = r#"() => {
  const page = document.scrollingElement;
  const hidden = [...document.querySelectorAll("*")]
    .filter((element) => element !== page && ["auto", "scroll"].includes(getComputedStyle(element).overflowY))
    .map((element) => element.scrollHeight - element.clientHeight);
  return Math.max(page.scrollHeight, innerHeight + Math.max(0, ...hidden));
}"#;

const IS_CUT: &str = r#"(most) => {
  const page = document.scrollingElement;
  return page.scrollHeight > most || page.scrollWidth > most || [...document.querySelectorAll("*")].some((element) => {
    if (element === page) return false;
    const { overflowX, overflowY } = getComputedStyle(element);
    const scrolls = (overflow) => ["auto", "scroll"].includes(overflow);
    return (scrolls(overflowY) && element.scrollHeight > element.clientHeight + 1) || (scrolls(overflowX) && element.scrollWidth > element.clientWidth + 1);
  });
}"#;

pub struct Browser {
    process: Child,
    socket: WebSocket<TcpStream>,
    session: String,
    last_id: u64,
    /// Errors the pages did not catch, since the last call to `take_errors`.
    errors: Vec<String>,
    /// Removed after the process has ended.
    _profile: TempDir,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Browser {
    pub fn open() -> Result<Self> {
        let profile = tempfile::Builder::new().prefix("fastproj-browser-").tempdir()?;
        let process = Command::new(find()?)
            .args(["--headless", "--remote-debugging-port=0", "--no-first-run", "--disable-extensions"])
            .args(["--hide-scrollbars", "--mute-audio", &format!("--window-size={WIDTH},{HEIGHT}")])
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("start the browser")?;
        // The browser writes the port it chose, and the address of its socket.
        let file = profile.path().join("DevToolsActivePort");
        let deadline = Instant::now() + START_LIMIT;
        let (port, path) = loop {
            let text = fs::read_to_string(&file).unwrap_or_default();
            if let Some((port, path)) = text.split_once('\n').filter(|(_, path)| !path.is_empty()) {
                break (port.parse::<u16>()?, path.trim().to_owned());
            }
            ensure!(Instant::now() < deadline, "the browser did not start");
            thread::sleep(Duration::from_millis(20));
        };
        let stream = TcpStream::connect(("127.0.0.1", port))?;
        stream.set_read_timeout(Some(ANSWER_LIMIT))?;
        let (socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}{path}"), stream)
            .map_err(|error| anyhow::anyhow!("connect to the browser: {error}"))?;
        let mut browser =
            Self { process, socket, session: String::new(), last_id: 0, errors: Vec::new(), _profile: profile };
        let target = browser.call("Target.createTarget", json!({ "url": "about:blank" }))?;
        let attached =
            browser.call("Target.attachToTarget", json!({ "targetId": target["targetId"], "flatten": true }))?;
        browser.session = attached["sessionId"].as_str().context("attach to the page")?.to_owned();
        browser.call("Page.enable", json!({}))?;
        browser.call("Runtime.enable", json!({}))?;
        let size = json!({ "width": WIDTH, "height": HEIGHT, "deviceScaleFactor": 1, "mobile": false });
        browser.call("Page.addScriptToEvaluateOnNewDocument", json!({ "source": PAGE_SCRIPT }))?;
        browser.call("Emulation.setDeviceMetricsOverride", size)?;
        Ok(browser)
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.last_id += 1;
        let id = self.last_id;
        let mut message = json!({ "id": id, "method": method, "params": params });
        if !self.session.is_empty() {
            message["sessionId"] = json!(self.session);
        }
        self.socket.send(Message::text(message.to_string())).with_context(|| format!("send {method}"))?;
        loop {
            let message = self.socket.read().with_context(|| format!("wait for the browser to answer {method}"))?;
            let Message::Text(text) = message else { continue };
            let reply: Value = serde_json::from_str(&text)?;
            match reply["method"].as_str() {
                Some("Runtime.exceptionThrown") => {
                    let details = &reply["params"]["exceptionDetails"];
                    let text = details["exception"]["description"].as_str().or_else(|| details["text"].as_str());
                    self.errors.push(text.unwrap_or("unknown error").lines().next().unwrap_or_default().to_owned());
                }
                // An open dialog blocks the page, and nobody is there to answer it.
                Some("Page.javascriptDialogOpening") => {
                    self.last_id += 1;
                    let accept = json!({
                        "id": self.last_id, "sessionId": self.session,
                        "method": "Page.handleJavaScriptDialog", "params": { "accept": true },
                    });
                    self.socket.send(Message::text(accept.to_string()))?;
                }
                _ => {}
            }
            if reply["id"] == id {
                if let Some(error) = reply["error"]["message"].as_str() {
                    bail!("{method}: {error}");
                }
                return Ok(reply["result"].clone());
            }
        }
    }

    /// Runs a function in the page with the given arguments, and returns what it returns.
    pub fn run(&mut self, function: &str, arguments: &[Value]) -> Result<Value> {
        let arguments: Vec<_> = arguments.iter().map(Value::to_string).collect();
        let expression = format!("({function})({})", arguments.join(", "));
        let params = json!({ "expression": expression, "awaitPromise": true, "returnByValue": true });
        let reply = self.call("Runtime.evaluate", params)?;
        if let Some(details) = reply.get("exceptionDetails") {
            bail!("{}", details["exception"]["description"].as_str().unwrap_or("the script failed"));
        }
        Ok(reply["result"]["value"].clone())
    }

    /// Opens an address and waits until the page has loaded.
    pub fn visit(&mut self, url: &str) -> Result<()> {
        let reply = self.call("Page.navigate", json!({ "url": url }))?;
        if let Some(error) = reply["errorText"].as_str() {
            bail!("{url} did not open: {error}");
        }
        let deadline = Instant::now() + ANSWER_LIMIT;
        // The page changes while it loads, which can interrupt the question.
        while !self.run("() => document.readyState === 'complete'", &[]).is_ok_and(|is_loaded| is_loaded == true) {
            ensure!(Instant::now() < deadline, "{url} did not finish loading");
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    pub fn click(&mut self, x: f64, y: f64) -> Result<()> {
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let button = if kind == "mouseMoved" { "none" } else { "left" };
            let event = json!({ "type": kind, "x": x, "y": y, "button": button, "clickCount": 1 });
            self.call("Input.dispatchMouseEvent", event)?;
        }
        Ok(())
    }

    pub fn write(&mut self, text: &str) -> Result<()> {
        self.call("Input.insertText", json!({ "text": text })).map(drop)
    }

    /// A JPEG of what the window shows.
    pub fn picture(&mut self) -> Result<Vec<u8>> {
        let reply = self.call("Page.captureScreenshot", json!({ "format": "jpeg", "quality": 80 }))?;
        Ok(BASE64_STANDARD.decode(reply["data"].as_str().context("take a picture")?)?)
    }

    /// A JPEG of a part of the window, twice as sharp because people zoom into it.
    pub fn part(&mut self, [x, y, width, height]: [f64; 4]) -> Result<Vec<u8>> {
        let clip = json!({ "x": x, "y": y, "width": width, "height": height, "scale": 2 });
        let options = json!({ "format": "jpeg", "quality": 80, "clip": clip });
        let reply = self.call("Page.captureScreenshot", options)?;
        Ok(BASE64_STANDARD.decode(reply["data"].as_str().context("take a picture")?)?)
    }

    /// What the whole page looks like, also the parts that one has to scroll to.
    pub fn appearance(&mut self, screen: Screen) -> Result<Appearance> {
        /// A page can be endless. Its text still tells whether the rest changed.
        const MOST: f64 = 8000.0;
        let (wide, high) = screen.size();
        let resize = |browser: &mut Self, height: f64| {
            let is_phone = screen == Screen::Phone;
            let size = json!({ "width": wide, "height": height, "deviceScaleFactor": 1, "mobile": is_phone });
            browser.call("Emulation.setDeviceMetricsOverride", size)?;
            // The page may arrange itself anew.
            thread::sleep(Duration::from_millis(150));
            anyhow::Ok(())
        };
        if screen != Screen::Desktop {
            resize(self, high.into())?;
        }
        // Many apps scroll inside of an element that is as high as the window, so the window has to grow.
        let height = self.run(SCROLLED_HEIGHT, &[])?.as_f64().unwrap_or_default().clamp(high.into(), MOST);
        resize(self, height.ceil())?;
        let is_cut = self.run(IS_CUT, &[json!(MOST)])? == true;
        let size = self.call("Page.getLayoutMetrics", json!({}))?;
        let [width, height] = ["width", "height"].map(|side| size["cssContentSize"][side].as_f64().unwrap_or_default());
        let (width, height) = (width.clamp(wide.into(), MOST), height.clamp(high.into(), MOST));
        let clip = json!({ "x": 0, "y": 0, "width": width, "height": height, "scale": 1 });
        let options = json!({ "format": "jpeg", "quality": 80, "clip": clip, "captureBeyondViewport": true });
        let reply = self.call("Page.captureScreenshot", options)?;
        let picture = BASE64_STANDARD.decode(reply["data"].as_str().context("take a picture")?)?;
        let text = self.run("() => document.body.innerText", &[])?;
        let obstacles = serde_json::from_value(self.run("() => __fastproj.obstacles()", &[])?)?;
        self.resize(WIDTH, HEIGHT)?;
        Ok(Appearance { picture, obstacles, text: text.as_str().unwrap_or_default().to_owned(), is_cut })
    }

    /// Changes the size of the window.
    pub fn resize(&mut self, width: u32, height: u32) -> Result<()> {
        let size = json!({ "width": width, "height": height, "deviceScaleFactor": 1, "mobile": false });
        self.call("Emulation.setDeviceMetricsOverride", size).map(drop)
    }

    pub fn take_errors(&mut self) -> Vec<String> {
        std::mem::take(&mut self.errors)
    }
}

/// Chrome from the `PATH`, or the newest one that Playwright downloaded.
fn find() -> Result<PathBuf> {
    let names = ["chromium", "google-chrome-stable", "google-chrome", "chromium-browser", "chrome"];
    let folders: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default()).collect();
    let installed = names.iter().flat_map(|name| folders.iter().map(move |folder| folder.join(name)));
    if let Some(path) = installed.into_iter().find(|path| path.is_file()) {
        return Ok(path);
    }
    let downloads = dirs::cache_dir().context("find your cache folder")?.join("ms-playwright");
    let mut found: Vec<_> = fs::read_dir(downloads)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let folder = entry.ok()?;
            let version = folder.file_name().to_str()?.strip_prefix("chromium_headless_shell-")?.parse::<u32>().ok()?;
            let path = folder.path().join("chrome-headless-shell-linux64/chrome-headless-shell");
            path.is_file().then_some((version, path))
        })
        .collect();
    found.sort();
    found.pop().map(|(_, path)| path).context("install Chrome or Chromium, or run `npx playwright install chromium`")
}
