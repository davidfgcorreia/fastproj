//! Pictures of the components and pages of the app, taken while the app runs.
//!
//! A component alone would need made-up values. In the running app it has real ones, so this opens the pages, asks
//! React which component drew which part, and photographs that part.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    browser::Browser,
    config,
    demo::Demo,
    git::git,
    graph::{Graph, NodeKind},
    preview::Preview,
    setup,
};

/// The app is let go after this, with the pictures there are.
const LIMIT: Duration = Duration::from_secs(300);
/// How long a step of a demo may take that this version of the app may not have.
const PATIENCE: Duration = Duration::from_secs(3);
const SETTLE_LIMIT: Duration = Duration::from_secs(8);
const PAUSE: Duration = Duration::from_millis(150);
/// Tabs, dialogs and menus to open on one page, and entries to choose in one menu.
const OPENERS: usize = 10;
const ENTRIES: usize = 6;
/// A new picture has to show this much more to replace one.
const BETTER: f64 = 1.2;
const INDEX: &str = "index.json";

/// Set when the server stops, so that it does not have to wait for the end of the tour.
pub static STOPS: AtomicBool = AtomicBool::new(false);

/// By block id.
pub type Pictures = BTreeMap<String, Picture>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Picture {
    /// The name of its file, without the ending.
    pub file: String,
    pub width: f64,
    pub height: f64,
    /// The address of the page it was found on.
    pub page: String,
}

/// Where the pictures of the last commit are.
pub fn folder(root: &Path, data: &Path) -> Result<PathBuf> {
    let commit = git(root, &["rev-parse", "--verify", "HEAD"]).context("the repo needs at least one commit")?;
    Ok(data.join("gallery").join(commit))
}

/// The finished pictures of the last commit.
pub fn read(root: &Path, data: &Path) -> Result<Option<Pictures>> {
    let index = folder(root, data)?.join(INDEX);
    if !index.exists() {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(&fs::read(index)?)?))
}

/// Starts the app of the last commit with the user's own `fastproj.toml`, and signs in. `name` keeps its data apart.
pub fn start(root: &Path, data: &Path, name: &str, demo: Option<&Demo>) -> Result<(Preview, Option<Browser>)> {
    let text = fs::read_to_string(root.join(config::FILE)).context("there is no fastproj.toml yet")?;
    let config = config::parse(&text)?;
    ensure!(!config.services.is_empty(), "fastproj.toml has no services, so there is nothing to start");
    let preview = setup::start_app(root, data, name, &text)?;
    let browser = enter(&preview, &config, demo).ok();
    Ok((preview, browser))
}

/// Signs in, and does what the demo does, as far as this version of the app can.
pub fn enter(preview: &Preview, config: &config::Config, demo: Option<&Demo>) -> Result<Browser> {
    let mut browser = Browser::open()?;
    let way_in = if config.sign_in.is_empty() {
        demo.map(|demo| demo.start.clone()).unwrap_or_default()
    } else {
        config.sign_in.clone()
    };
    let steps = demo.map(|demo| demo.steps.clone()).unwrap_or_default();
    let demo = Demo { start: way_in, steps: Vec::new() };
    demo.rush(&mut browser, &preview.url);
    // These leave some data behind, so that the pages have something to show. They can be about code that is not here.
    Demo { steps, ..demo }.fill(&mut browser, &preview.url, PATIENCE, &[]);
    Ok(browser)
}

/// Takes the pictures. `folder` only gets an index when all went well.
pub fn make(app: &Preview, browser: Browser, graph: &Graph, folder: &Path) -> Result<Pictures> {
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    let mut tour = Tour::new(browser, &app.url, graph, folder, LIMIT, &|| false);
    tour.run(graph)?;
    fs::write(folder.join(INDEX), serde_json::to_vec(&tour.pictures)?)?;
    Ok(tour.pictures)
}

/// One walk through the app.
pub struct Tour<'a> {
    browser: Browser,
    url: &'a str,
    folder: &'a Path,
    /// Block ids by the name of the component.
    names: HashMap<String, Vec<String>>,
    /// How large the picture of each component is.
    sizes: HashMap<String, f64>,
    /// Buttons that were pressed already. A menu is often on every page, and in every row of a table.
    pressed: HashSet<String>,
    links: BTreeSet<String>,
    deadline: Instant,
    /// Whether the user stopped what this is for.
    stops: &'a dyn Fn() -> bool,
    pub pictures: Pictures,
}

impl<'a> Tour<'a> {
    pub fn new(
        browser: Browser,
        url: &'a str,
        graph: &Graph,
        folder: &'a Path,
        limit: Duration,
        stops: &'a dyn Fn() -> bool,
    ) -> Self {
        let mut names: HashMap<String, Vec<String>> = HashMap::new();
        for node in graph.nodes.iter().filter(|node| node.kind == NodeKind::Component) {
            // Two components with one name are told apart by their files, which React does not know.
            let name = node.label.split([' ', '(']).next().unwrap_or(&node.label);
            names.entry(name.to_owned()).or_default().push(node.id.to_string());
        }
        Self {
            browser,
            url,
            folder,
            names,
            sizes: HashMap::new(),
            pressed: HashSet::new(),
            links: BTreeSet::new(),
            deadline: Instant::now() + limit,
            stops,
            pictures: Pictures::new(),
        }
    }

    pub fn run(&mut self, graph: &Graph) -> Result<()> {
        let pages = graph.nodes.iter().filter(|node| node.kind == NodeKind::Page);
        let (fixed, open): (Vec<_>, Vec<_>) = pages.partition(|node| !is_open(&node.label));
        for node in fixed {
            self.page(&node.id.to_string(), &node.label);
        }
        // The address of these has a value in it, such as the number of an order. Another page may link to one.
        for node in open {
            if let Some(path) = self.links.iter().find(|link| fits(&node.label, link)).cloned() {
                self.page(&node.id.to_string(), &path);
            }
        }
        // Some pages, such as the login, send away who is signed in. This visitor is not.
        let missed = graph.nodes.iter().filter(|node| node.kind == NodeKind::Page && !is_open(&node.label));
        let missed: Vec<_> = missed.filter(|node| !self.pictures.contains_key(&node.id.to_string())).collect();
        if !missed.is_empty() {
            self.browser = Browser::open()?;
            for node in missed {
                self.page(&node.id.to_string(), &node.label);
            }
        }
        ensure!(!self.pictures.is_empty(), "no page could be opened");
        Ok(())
    }

    /// A page that does not work only lacks its picture.
    fn page(&mut self, id: &str, path: &str) {
        if let Err(error) = self.try_page(id, path) {
            eprintln!("no pictures of {path}: {error:#}");
        }
    }

    fn try_page(&mut self, id: &str, path: &str) -> Result<()> {
        self.check_time()?;
        self.open(path)?;
        let at = self.browser.run("() => location.pathname", &[])?;
        let is_there = at.as_str().is_some_and(|at| at.trim_end_matches('/') == path.trim_end_matches('/'));
        let links = self.browser.run(LINKS, &[])?;
        self.links.extend(links.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned));
        if is_there {
            let (width, height) = (crate::browser::WIDTH.into(), crate::browser::HEIGHT.into());
            self.save(vec![id.to_owned()], path, [0.0, 0.0, width, height])?;
        }
        self.components(path)?;
        let openers = self.browser.run("() => __fastproj.openers()", &[])?;
        for (index, key) in openers.as_array().into_iter().flatten().enumerate() {
            if self.pressed.len() > OPENERS * 8 || !self.pressed.insert(key.to_string()) {
                continue;
            }
            self.open(path)?;
            self.press("openers", index)?;
            self.components(path)?;
            let entries = self.browser.run("() => __fastproj.entries().length", &[])?.as_u64().unwrap_or_default();
            for entry in 0..(entries as usize).min(ENTRIES) {
                self.open(path)?;
                self.press("openers", index)?;
                // It can lead away, or not exist any more. The next one starts over.
                if self.press("entries", entry).is_ok() {
                    self.components(path)?;
                }
            }
            if index >= OPENERS {
                break;
            }
        }
        Ok(())
    }

    fn check_time(&self) -> Result<()> {
        ensure!(!STOPS.load(Ordering::Relaxed) && !(self.stops)(), "it was stopped");
        ensure!(Instant::now() < self.deadline, "it took too long");
        Ok(())
    }

    fn open(&mut self, path: &str) -> Result<()> {
        self.browser.visit(&format!("{}{path}", self.url))?;
        self.settle()
    }

    /// Waits until the page stops changing.
    fn settle(&mut self) -> Result<()> {
        let started = Instant::now();
        let (mut last, mut same) = (Value::Null, 0);
        while same < 3 && started.elapsed() < SETTLE_LIMIT {
            thread::sleep(PAUSE);
            let now = self.browser.run(STATE, &[]).unwrap_or_default();
            same = if now == last && now["isEmpty"] == false { same + 1 } else { 0 };
            last = now;
        }
        Ok(())
    }

    fn press(&mut self, list: &str, index: usize) -> Result<()> {
        self.check_time()?;
        let place = self.browser.run("(list, index) => __fastproj.press(list, index)", &[json!(list), json!(index)])?;
        let (x, y) = place["x"].as_f64().zip(place["y"].as_f64()).context("it is not there any more")?;
        self.browser.click(x, y)?;
        self.settle()
    }

    /// Photographs the components that are in the page now and that were not seen as large before.
    fn components(&mut self, path: &str) -> Result<()> {
        let names: Vec<_> = self.names.keys().collect();
        let found = self.browser.run("(names) => __fastproj.components(names)", &[json!(names)])?;
        for (name, size) in found.as_object().into_iter().flatten() {
            let size = size.as_f64().unwrap_or_default();
            if size < self.sizes.get(name).copied().unwrap_or(1.0) * BETTER {
                continue;
            }
            let place = self.browser.run("(name) => __fastproj.frame(name)", &[json!(name)])?;
            let place: Option<[f64; 4]> = serde_json::from_value(place)?;
            let (Some(place), Some(ids)) = (place, self.names.get(name).cloned()) else { continue };
            self.save(ids, path, place)?;
            self.sizes.insert(name.clone(), size);
        }
        Ok(())
    }

    fn save(&mut self, ids: Vec<String>, path: &str, [x, y, width, height]: [f64; 4]) -> Result<()> {
        let bytes = self.browser.part([x, y, width, height])?;
        // A better picture takes the place of the old one.
        let known = ids.first().and_then(|id| self.pictures.get(id)).map(|picture| picture.file.clone());
        let file = known.unwrap_or_else(|| {
            let files: BTreeSet<_> = self.pictures.values().map(|picture| &picture.file).collect();
            files.len().to_string()
        });
        fs::write(self.folder.join(format!("{file}.jpg")), bytes)?;
        for id in ids {
            self.pictures.insert(id, Picture { file: file.clone(), width, height, page: path.to_owned() });
        }
        Ok(())
    }
}

/// Whether a part of the address is only known when the app runs, as in `/orders/:id`, `/orders/[id]` or `/orders/{id}`.
fn is_open(label: &str) -> bool {
    label.split('/').any(|part| part.starts_with([':', '[', '{', '$', '*']))
}

fn fits(label: &str, path: &str) -> bool {
    let (wanted, given): (Vec<_>, Vec<_>) = (label.split('/').collect(), path.split('/').collect());
    wanted.len() == given.len()
        && wanted.iter().zip(&given).all(|(wanted, given)| wanted == given || is_open(wanted) && !given.is_empty())
}

const LINKS: &str = "() => [...document.querySelectorAll('a[href]')]
    .filter((link) => link.origin === location.origin).map((link) => link.pathname)";
const STATE: &str = "() => ({
    size: document.querySelectorAll('*').length, text: document.body.innerText.length, height: document.body.scrollHeight,
    isEmpty: !document.body.innerText.trim() && !document.querySelector('img, svg, canvas, input, button'),
})";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_fits_the_page_it_leads_to() {
        assert!(fits("/orders/[id]", "/orders/7"));
        assert!(fits("/orders/:id/edit", "/orders/7/edit"));
        assert!(!fits("/orders/[id]", "/orders/"));
        assert!(!fits("/orders/[id]", "/users/7"));
        assert!(!is_open("/orders/new"));
    }
}
