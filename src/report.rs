//! The numbers of a run: how fast the app is before and after, and what the change consists of.

use std::{collections::BTreeMap, fs, path::Path, thread, time::Duration};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    browser::{Appearance, Browser, Obstacle, Screen},
    checks::is_test,
    demo::{Demo, STEP_LIMIT, perform},
    gallery::{Pictures, Tour},
    git::git,
    graph::{Graph, Node, NodeKind},
    review::{Change, Review},
};

/// Loads per page and version. The first one only fills caches and is not counted.
const LOADS: usize = 6;
/// How long to look for the blocks that changed, in each version.
const BLOCKS_LIMIT: Duration = Duration::from_secs(60);
/// A page has settled when it made no request for this long.
const QUIET_MS: u32 = 300;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    pub pages: Vec<PageSpeed>,
    /// Why there are no numbers from before, or none at all.
    pub note: Option<String>,
    pub code: CodeSize,
    /// What the changed components and pages look like, by block id. Reports from before there were these have none.
    #[serde(default)]
    pub before: Pictures,
    #[serde(default)]
    pub after: Pictures,
}

/// Which app a picture of a block was taken in.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Side {
    Before,
    After,
}

impl Side {
    pub fn folder(self) -> &'static str {
        match self {
            Side::Before => "before",
            Side::After => "after",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageSpeed {
    pub path: String,
    pub before: Loaded,
    pub after: Loaded,
    /// Reports from before there were pictures have none.
    #[serde(default)]
    pub look: Look,
    /// The same after both versions did the steps of the demo. Only `Different` when there is something to compare,
    /// which can also be a random number in the new data.
    #[serde(default)]
    pub filled_look: Look,
    /// Some of the page is not in the pictures, so only its text was compared.
    #[serde(default)]
    pub is_cut: bool,
    /// The same as `look`, on a phone.
    #[serde(default)]
    pub phone_look: Look,
    #[serde(default)]
    pub obstacles: Vec<Found>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Found {
    #[serde(flatten)]
    pub obstacle: Obstacle,
    pub is_only_on_phone: bool,
    /// The change is not to blame for it.
    pub was_there: bool,
}

/// How the page looks now, compared with before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    Same,
    Different,
    /// It already looked different each time it was opened, for example because it shows the time.
    Unsteady,
    /// There is no picture of both versions.
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "result", rename_all = "kebab-case")]
pub enum Loaded {
    Shown(Speed),
    /// It did not show what it should, so its time means nothing.
    Failed {
        problem: String,
    },
    /// The page did not exist yet.
    Absent,
    /// The app could not be started or entered.
    Unknown,
}

/// Medians of several loads, in milliseconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Speed {
    /// Until the largest part of the page was visible.
    pub shown: f64,
    /// The fastest and the slowest of those loads.
    pub range: (f64, f64),
    /// By method and path.
    pub requests: BTreeMap<String, f64>,
    /// The bytes of the scripts and styles it loaded, unpacked. Reports from before this was measured have zero.
    #[serde(default)]
    pub code: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CodeSize {
    pub files: usize,
    pub added: usize,
    pub removed: usize,
    /// How many of the added lines are in tests.
    pub added_in_tests: usize,
}

pub fn code_size(workspace: &Path, base: &str) -> Result<CodeSize> {
    let list =
        git(workspace, &["diff", "--numstat", "-z", "--relative", "--no-renames", "--ignore-submodules=all", base])?;
    let mut size = CodeSize::default();
    for line in list.split('\0').filter(|line| !line.is_empty()) {
        let mut parts = line.splitn(3, '\t');
        // Files that are not text have a dash instead of a number.
        let mut count = || parts.next().and_then(|count| count.parse::<usize>().ok()).unwrap_or(0);
        let (added, removed) = (count(), count());
        size.files += 1;
        size.added += added;
        size.removed += removed;
        if parts.next().is_some_and(is_test) {
            size.added_in_tests += added;
        }
    }
    Ok(size)
}

/// One version of the app, with the demo's start already played, so that its pages can be opened.
pub struct App {
    browser: Browser,
    url: String,
}

impl App {
    /// An app that `browser` is already signed in to.
    pub fn of(browser: Browser, url: &str) -> Self {
        Self { browser, url: url.to_owned() }
    }

    pub fn enter(url: &str, demo: Option<&Demo>) -> Result<Self> {
        let mut browser = Browser::open()?;
        for step in demo.iter().flat_map(|demo| &demo.start) {
            perform(&mut browser, url, &step.action)?;
        }
        thread::sleep(Duration::from_millis(QUIET_MS.into()));
        Ok(Self { browser, url: url.to_owned() })
    }

    /// Photographs the blocks of `graph`. What cannot be found only lacks its picture.
    pub fn photograph(self, graph: &Graph, folder: &Path, stops: &dyn Fn() -> bool) -> Result<Pictures> {
        fs::create_dir_all(folder)?;
        let mut tour = Tour::new(self.browser, &self.url, graph, folder, BLOCKS_LIMIT, stops);
        if let Err(error) = tour.run(graph) {
            eprintln!("no pictures of what changed: {error:#}");
        }
        Ok(tour.pictures)
    }

    /// Loads a page once. The inner error says that the page did not show what it should.
    fn load(&mut self, path: &str) -> Result<Result<Load, String>> {
        self.browser.take_errors();
        self.browser.visit(&format!("{}{path}", self.url))?;
        let load = self.browser.run(MEASURE, &[json!(QUIET_MS)])?;
        let at = load["path"].as_str().unwrap_or_default();
        let status = load["status"].as_u64().unwrap_or_default();
        if at.trim_end_matches('/') != path.trim_end_matches('/') {
            return Ok(Err(format!("It leads to {at} instead.")));
        }
        if status >= 400 {
            return Ok(Err(format!("The server answered with error {status}.")));
        }
        let shown = load["shown"].as_f64().unwrap_or_default();
        if shown == 0.0 {
            let error = self.browser.take_errors().into_iter().next().unwrap_or_default();
            return Ok(Err(format!("It stayed empty. {error}").trim().to_owned()));
        }
        let requests = load["requests"].as_array().into_iter().flatten();
        let requests =
            requests.filter_map(|request| Some((request["path"].as_str()?.to_owned(), request["ms"].as_f64()?)));
        let code = load["code"].as_f64().unwrap_or_default();
        Ok(Ok(Load { shown, code, requests: requests.collect() }))
    }
}

struct Load {
    shown: f64,
    code: f64,
    requests: Vec<(String, f64)>,
}

/// Which picture of a page.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Shot {
    Before,
    After,
    /// After the steps of the demo.
    FilledBefore,
    FilledAfter,
    PhoneBefore,
    PhoneAfter,
}

/// The file with the picture of the page at this place in the report.
pub fn picture_name(page: usize, shot: Shot) -> String {
    let name = match shot {
        Shot::Before => "before",
        Shot::After => "after",
        Shot::FilledBefore => "filled-before",
        Shot::FilledAfter => "filled-after",
        Shot::PhoneBefore => "phone-before",
        Shot::PhoneAfter => "phone-after",
    };
    format!("{page}-{name}.jpg")
}

/// Loads each page several times. The two versions take turns, so that a busy moment of the computer hits both.
pub fn measure(
    paths: &[(String, bool)],
    mut before: Option<&mut App>,
    after: &mut App,
    demo: Option<&Demo>,
    pictures: &Path,
) -> Result<Vec<PageSpeed>> {
    fs::create_dir_all(pictures)?;
    let mut pages = Vec::new();
    for (index, (path, is_new)) in paths.iter().enumerate() {
        let mut old = before.as_deref_mut().filter(|_| !is_new);
        let (mut old_loads, mut new_loads) = (Vec::new(), Vec::new());
        for _ in 0..LOADS {
            if let Some(app) = &mut old {
                old_loads.push(app.load(path)?);
            }
            new_loads.push(after.load(path)?);
            // One failure decides it, so more loads would only take time.
            if old_loads.last().is_some_and(Result::is_err) || new_loads.last().is_some_and(Result::is_err) {
                break;
            }
        }
        let mut obstacles = Vec::new();
        let mut look = |screen: Screen, [before, now]: [Shot; 2]| -> Result<(Look, bool)> {
            let shoot = |app: &mut App, shot| -> Result<Appearance> {
                let picture = app.browser.appearance(screen)?;
                fs::write(pictures.join(picture_name(index, shot)), &picture.picture)?;
                Ok(picture)
            };
            let new_picture = shoot(after, now)?;
            let old_picture = old.as_mut().map(|app| shoot(app, before)).transpose()?;
            note(&mut obstacles, &new_picture, old_picture.as_ref(), screen);
            let look = match (&mut old, old_picture) {
                (Some(app), Some(old_picture)) if !old_picture.looks_like(&new_picture) => {
                    // The change is only to blame when the page looks the same every time without it.
                    let _ = app.load(path)?;
                    let is_steady = app.browser.appearance(screen)?.looks_like(&old_picture);
                    if is_steady { Look::Different } else { Look::Unsteady }
                }
                (Some(_), Some(_)) => Look::Same,
                _ => Look::Unknown,
            };
            Ok((look, new_picture.is_cut))
        };
        let (look_on_desktop, is_cut) = look(Screen::Desktop, [Shot::Before, Shot::After])?;
        let (phone_look, _) = look(Screen::Phone, [Shot::PhoneBefore, Shot::PhoneAfter])?;
        // What was seen is another page.
        if new_loads.iter().any(Result::is_err) {
            obstacles.clear();
        }
        let before = match old {
            Some(_) => loaded(old_loads),
            None if *is_new => Loaded::Absent,
            None => Loaded::Unknown,
        };
        pages.push(PageSpeed {
            path: path.clone(),
            before,
            after: loaded(new_loads),
            look: look_on_desktop,
            filled_look: Look::Unknown,
            is_cut,
            phone_look,
            obstacles,
        });
    }
    if let Some(demo) = demo {
        look_filled(&mut pages, before, after, demo, pictures)?;
    }
    Ok(pages)
}

/// Adds what is not known yet. The same thing on a larger screen counts once.
fn note(found: &mut Vec<Found>, now: &Appearance, before: Option<&Appearance>, screen: Screen) {
    let is_same = |one: &Obstacle, other: &Obstacle| one.kind == other.kind && one.what == other.what;
    for obstacle in &now.obstacles {
        if !found.iter().any(|known| is_same(&known.obstacle, obstacle)) {
            found.push(Found {
                obstacle: obstacle.clone(),
                is_only_on_phone: screen == Screen::Phone,
                was_there: before.is_some_and(|page| page.obstacles.iter().any(|old| is_same(old, obstacle))),
            });
        }
    }
}

/// Many changes only show on a page that has something to list.
fn look_filled(
    pages: &mut [PageSpeed],
    mut before: Option<&mut App>,
    after: &mut App,
    demo: &Demo,
    pictures: &Path,
) -> Result<()> {
    /// The old version has no part of what is new, and waiting for it takes time.
    const PATIENCE: Duration = Duration::from_secs(3);
    let route = demo.fill(&mut after.browser, &after.url, STEP_LIMIT, &[]);
    if let Some(app) = before.as_deref_mut() {
        demo.fill(&mut app.browser, &app.url, PATIENCE, &route);
    }
    for (index, page) in pages.iter_mut().enumerate() {
        let shoot = |app: &mut App, shot| -> Result<Appearance> {
            let _ = app.load(&page.path)?;
            let picture = app.browser.appearance(Screen::Desktop)?;
            fs::write(pictures.join(picture_name(index, shot)), &picture.picture)?;
            Ok(picture)
        };
        let new = shoot(after, Shot::FilledAfter)?;
        page.is_cut |= new.is_cut;
        let mut old_page = None;
        if let Some(app) = before.as_mut().filter(|_| page.before != Loaded::Absent) {
            let old = shoot(app, Shot::FilledBefore)?;
            page.filled_look = if old.looks_like(&new) { Look::Same } else { Look::Different };
            old_page = Some(old);
        }
        if matches!(page.after, Loaded::Shown(_)) {
            note(&mut page.obstacles, &new, old_page.as_ref(), Screen::Desktop);
        }
    }
    Ok(())
}

/// One failed load is enough to distrust the page.
fn loaded(loads: Vec<Result<Load, String>>) -> Loaded {
    match loads.into_iter().collect::<Result<Vec<_>, _>>() {
        // The other version failed at once, so there is only the load that fills caches.
        Ok(loads) => Loaded::Shown(summary(if loads.len() > 1 { &loads[1..] } else { &loads })),
        Err(problem) => Loaded::Failed { problem },
    }
}

fn summary(loads: &[Load]) -> Speed {
    let mut requests = BTreeMap::<String, Vec<f64>>::new();
    for (path, ms) in loads.iter().flat_map(|load| &load.requests) {
        requests.entry(path.clone()).or_default().push(*ms);
    }
    let shown: Vec<_> = loads.iter().map(|load| load.shown).collect();
    let fastest = shown.iter().copied().fold(f64::INFINITY, f64::min);
    let slowest = shown.iter().copied().fold(0.0, f64::max);
    Speed {
        shown: median(shown),
        code: median(loads.iter().map(|load| load.code).collect()),
        range: (fastest, slowest),
        requests: requests.into_iter().map(|(path, times)| (path, median(times))).collect(),
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied().unwrap_or_default()
}

/// Waits until the page is quiet, but not forever, and then reads what the browser measured.
const MEASURE: &str = r#"async (quiet) => {
  let shown = 0;
  new PerformanceObserver((list) => { for (const entry of list.getEntries()) shown = entry.startTime; })
    .observe({ type: "largest-contentful-paint", buffered: true });
  const requests = () => performance.getEntriesByType("resource").filter((entry) => ["fetch", "xmlhttprequest"].includes(entry.initiatorType));
  const start = performance.now();
  for (let last = start, count = requests().length; performance.now() - last < quiet && performance.now() - start < 5000;) {
    await new Promise((resolve) => setTimeout(resolve, 50));
    if (requests().length !== count) { count = requests().length; last = performance.now(); }
  }
  // A busy browser reports late what it drew. A page that stays empty never does.
  while (shown === 0 && performance.now() - start < 3000) await new Promise((resolve) => setTimeout(resolve, 50));
  const status = performance.getEntriesByType("navigation")[0]?.responseStatus;
  const code = performance.getEntriesByType("resource").filter(({ name }) => /\.(m?[jt]sx?|css|vue|svelte)$/.test(new URL(name).pathname)).reduce((sum, { decodedBodySize }) => sum + decodedBodySize, 0);
  return { code, shown, status, path: location.pathname, requests: requests().map((entry) => ({ path: new URL(entry.name).pathname, ms: entry.duration })) };
}"#;

/// The components that changed and the pages that show them, as they are on one side.
pub fn blocks_to_photograph(review: &Review, side: Side) -> Graph {
    let is_there = |change| match side {
        Side::Before => matches!(change, Change::Changed | Change::Removed),
        Side::After => matches!(change, Change::Changed | Change::Added),
    };
    let is_reached = |node: &Node| review.reached.iter().any(|reached| reached.page == node.id);
    let nodes = review.nodes.iter().filter(|node| match node.item.kind {
        NodeKind::Component => is_there(node.change),
        NodeKind::Page => is_there(node.change) || is_reached(&node.item),
        _ => false,
    });
    let nodes: Vec<_> = nodes.map(|node| node.item.clone()).collect();
    // Pages that only notice a change were compared already.
    let has_components = nodes.iter().any(|node| node.kind == NodeKind::Component);
    Graph { nodes: if has_components { nodes } else { Vec::new() }, ..Graph::default() }
}

/// The pages worth measuring: new and changed ones first, then those that notice the change, and none that need a value in their address.
pub fn choose_pages(review: &Review) -> Vec<(String, bool)> {
    const MOST: usize = 4;
    let mut pages: Vec<_> = review
        .nodes
        .iter()
        .filter(|node| node.item.kind == NodeKind::Page && !node.item.label.contains([':', '{', '$', '*', '[']))
        .filter_map(|node| {
            let reached = review.reached.iter().position(|reached| reached.page == node.item.id);
            let rank = match node.change {
                Change::Added => 0,
                Change::Changed => 1,
                Change::Same => reached.map_or(usize::MAX, |place| place + 2),
                Change::Removed => return None,
            };
            Some((rank, node.item.label.clone()))
        })
        .collect();
    pages.sort();
    pages.into_iter().take(MOST).map(|(rank, path)| (path, rank == 0)).collect()
}
