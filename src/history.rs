//! How fast the pages were in earlier commits, and which commit made them slower.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::{
    config,
    demo::Demo,
    gallery,
    git::git,
    graph::{Graph, NodeKind},
    job::Job,
    preview::Preview,
    report::{self, App, Loaded, PageSpeed, Speed},
    run::worktree,
    setup,
};

const FILE: &str = "speed.json";
/// Commits to look at before going into the parts where something happened.
const SPREAD: usize = 6;
/// Commits that one search measures at most. Each one installs what it needs and starts the app.
const MOST: usize = 14;
pub const MOST_PAGES: usize = 4;
/// Pages to measure in one commit.
const MOST_AT_ONCE: usize = 12;
pub const MOST_COMMITS: usize = 200;
/// Nobody notices less, and a busy computer easily causes it.
const NOTICEABLE_MS: f64 = 20.0;
/// How much more or less code counts, as a part of what there was.
const NOTICEABLE_CODE: f64 = 0.1;

#[derive(Debug, Clone, Serialize)]
pub struct Commit {
    pub id: String,
    pub subject: String,
    /// In seconds since 1970.
    pub at: i64,
}

/// One commit, measured on its own.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Point {
    pub pages: BTreeMap<String, Loaded>,
    /// Why there are no numbers.
    pub problem: Option<String>,
}

/// Two commits that took turns, so that a busy moment of the computer hits both.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Compared {
    pub from: String,
    pub to: String,
    pub pages: Vec<PageSpeed>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct History {
    /// By commit.
    pub points: BTreeMap<String, Point>,
    pub compared: Vec<Compared>,
}

/// The last commits of the branch that is checked out, the oldest first. What came in with a merge counts as one.
///
/// Those that only change texts or what runs on GitHub are left out, because the app stays the same.
pub fn commits(root: &Path, most: usize) -> Result<Vec<Commit>> {
    let count = format!("--max-count={}", most.min(MOST_COMMITS));
    let format = "--format=%H%x00%ct%x00%s";
    let files = [".", ":(exclude,glob)**/*.md", ":(exclude,top).github"];
    let log = git(root, &[&["log", "--first-parent", &count, format, "--"], files.as_slice()].concat())?;
    let read = |line: &str| {
        let mut parts = line.splitn(3, '\0');
        let (id, at) = (parts.next()?.to_owned(), parts.next()?.parse().ok()?);
        Some(Commit { id, at, subject: parts.next()?.to_owned() })
    };
    let mut commits: Vec<_> = log.lines().filter_map(read).collect();
    commits.reverse();
    Ok(commits)
}

/// The pages that open without a value in their address, the shortest address first.
pub fn pages(graph: &Graph) -> Vec<String> {
    let pages = graph.nodes.iter().filter(|node| node.kind == NodeKind::Page).map(|node| node.label.clone());
    let mut pages: Vec<_> = pages.filter(|path| !path.contains([':', '{', '$', '*', '['])).collect();
    pages.sort_by_key(|path| (path.len(), path.clone()));
    pages.dedup();
    pages
}

impl History {
    pub fn read(data: &Path) -> Self {
        fs::read(data.join(FILE)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    fn save(&self, data: &Path) -> Result<()> {
        Ok(fs::write(data.join(FILE), serde_json::to_vec(self)?)?)
    }

    /// Adds what was measured to what is known about a commit.
    fn keep(data: &Path, commit: &str, point: Point) -> Result<()> {
        let mut history = Self::read(data);
        let old = history.points.remove(commit).unwrap_or_default();
        let pages = old.pages.into_iter().chain(point.pages).collect();
        history.points.insert(commit.to_owned(), Point { pages, ..point });
        history.save(data)
    }

    /// What to do next to find out where the speed of `pages` changed.
    fn next(&self, commits: &[Commit], pages: &[String], left: usize) -> Option<Next> {
        let is_known = |commit: &Commit| {
            let point = self.points.get(&commit.id);
            point.is_some_and(|it| it.problem.is_some() || pages.iter().all(|page| it.pages.contains_key(page)))
        };
        let last = commits.len().checked_sub(1)?;
        let steps = last.min(SPREAD - 1);
        let mut spread = (0..=steps).map(|step| (last * step).checked_div(steps).unwrap_or(0));
        if let Some(place) = spread.find(|place| !is_known(&commits[*place])).filter(|_| left > 0) {
            return Some(Next::Measure(place));
        }
        let works = |place: &usize| self.points.get(&commits[*place].id).is_some_and(|point| point.problem.is_none());
        let measured: Vec<_> = (0..commits.len()).filter(|place| is_known(&commits[*place]) && works(place)).collect();
        measured.windows(2).find_map(|pair| {
            let (from, to) = (pair[0], pair[1]);
            let (a, b) = (&commits[from].id, &commits[to].id);
            let differs = |page: &String| match (self.points[a].pages.get(page), self.points[b].pages.get(page)) {
                (Some(Loaded::Shown(before)), Some(Loaded::Shown(after))) => is_apart(before, after),
                _ => false,
            };
            let known = self.compared.iter().find(|it| it.from == *a && it.to == *b);
            let is_compared = |page: &String| {
                known.is_some_and(|it| it.problem.is_some() || it.pages.iter().any(|other| other.path == *page))
            };
            if !pages.iter().any(|page| differs(page) && !is_compared(page)) {
                return None;
            }
            // The one in the middle halves what is left.
            let middle = (from + to) / 2;
            let between = (from + 1..to).filter(|place| !is_known(&commits[*place]));
            match between.min_by_key(|place| place.abs_diff(middle)) {
                Some(place) if left > 0 => Some(Next::Measure(place)),
                // Without looking in between, nobody can say which one it was.
                Some(_) => None,
                None => Some(Next::Compare(from, to)),
            }
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Next {
    Measure(usize),
    Compare(usize, usize),
}

/// Whether the difference is more than chance.
fn is_apart(before: &Speed, after: &Speed) -> bool {
    let is_slower = |a: &Speed, b: &Speed| b.range.0 >= a.range.1 + NOTICEABLE_MS;
    let code = before.code > 0.0 && ((after.code - before.code) / before.code).abs() > NOTICEABLE_CODE;
    is_slower(before, after) || is_slower(after, before) || code
}

/// Measures pages in one commit, whatever is known already. One start of the app is enough for many of them.
fn look(root: &Path, data: &Path, demo: Option<&Demo>, pages: &[String], commit: &Commit, job: &Job) -> Result<()> {
    ensure!((1..=MOST_AT_ONCE).contains(&pages.len()), "choose one to {MOST_AT_ONCE} pages");
    let toml = fs::read_to_string(root.join(config::FILE)).context("there is no fastproj.toml yet")?;
    let folder = data.join("speed");
    job.say(format!("Opening {} pages, several times each", pages.len()));
    let point = Lab { root, folder: &folder, toml: &toml, demo, pages }.measure(&commit.id);
    worktree::clear_checkouts(root, &folder, &|_| false);
    if let Some(problem) = point.problem {
        bail!(problem);
    }
    History::keep(data, &commit.id, point)
}

/// Measures commits until it is clear which ones changed the speed. Everything is kept as soon as it is known.
pub fn search(root: &Path, data: &Path, demo: Option<&Demo>, pages: &[String], most: usize, job: &Job) -> Result<()> {
    let commits = commits(root, most)?;
    if most == 1 {
        let last = commits.last().context("there is no commit yet")?;
        return look(root, data, demo, pages, last, job);
    }
    ensure!((1..=MOST_PAGES).contains(&pages.len()), "choose one to {MOST_PAGES} pages");
    ensure!(commits.len() > 1, "there is only one commit, so there is nothing to compare");
    let toml = fs::read_to_string(root.join(config::FILE)).context("there is no fastproj.toml yet")?;
    let folder = data.join("speed");
    let lab = Lab { root, folder: &folder, toml: &toml, demo, pages };
    let mut looks = 0;
    while let Some(next) = History::read(data).next(&commits, pages, MOST - looks).filter(|_| !job.is_stopped()) {
        match next {
            Next::Measure(place) => {
                looks += 1;
                job.say(format!("Measuring “{}”", commits[place].subject));
                let point = lab.measure(&commits[place].id);
                History::keep(data, &commits[place].id, point)?;
            }
            Next::Compare(from, to) => {
                job.say(format!("Making sure that it was “{}”", commits[to].subject));
                let compared = lab.compare(&commits[from].id, &commits[to].id);
                let mut history = History::read(data);
                history.compared.retain(|it| it.from != compared.from || it.to != compared.to);
                history.compared.push(compared);
                history.save(data)?;
            }
        }
        // The next step often needs the last two again.
        let keep: BTreeSet<_> = match History::read(data).next(&commits, pages, MOST - looks) {
            Some(Next::Compare(from, to)) => BTreeSet::from([&commits[from].id, &commits[to].id]),
            _ => BTreeSet::new(),
        };
        worktree::clear_checkouts(root, &folder, &|commit| keep.iter().any(|kept| *kept == commit));
    }
    worktree::clear_checkouts(root, &folder, &|_| false);
    Ok(())
}

/// Starts old versions of the app with the user's `fastproj.toml` of today.
struct Lab<'a> {
    root: &'a Path,
    folder: &'a Path,
    toml: &'a str,
    demo: Option<&'a Demo>,
    pages: &'a [String],
}

impl Lab<'_> {
    fn start(&self, commit: &str, name: &str) -> Result<(Preview, App)> {
        let preview = setup::start_commit(self.root, commit, self.folder, name, self.toml)?;
        let browser = gallery::enter(&preview, &config::parse(self.toml)?, self.demo)?;
        let app = App::of(browser, &preview.url);
        Ok((preview, app))
    }

    fn load(&self, before: Option<&mut App>, after: &mut App) -> Result<Vec<PageSpeed>> {
        let paths: Vec<_> = self.pages.iter().map(|page| (page.clone(), false)).collect();
        report::measure(&paths, before, after, None, &self.folder.join("pictures"))
    }

    fn measure(&self, commit: &str) -> Point {
        let work = || {
            let (_preview, mut app) = self.start(commit, "app")?;
            self.load(None, &mut app)
        };
        match work() {
            Ok(pages) => {
                Point { pages: pages.into_iter().map(|page| (page.path, page.after)).collect(), problem: None }
            }
            Err(error) => Point { problem: Some(format!("{error:#}")), ..Point::default() },
        }
    }

    fn compare(&self, from: &str, to: &str) -> Compared {
        let work = || {
            let (_old, mut before) = self.start(from, "app")?;
            let (_new, mut after) = self.start(to, "other-app")?;
            self.load(Some(&mut before), &mut after)
        };
        let (pages, problem) = match work() {
            Ok(pages) => (pages, None),
            Err(error) => (Vec::new(), Some(format!("{error:#}"))),
        };
        Compared { from: from.to_owned(), to: to.to_owned(), pages, problem }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Searches a history where `speed_of` says how fast each commit is. `None` is one that does not start.
    fn find(count: usize, speed_of: impl Fn(usize) -> Option<f64>) -> (Vec<usize>, Vec<(usize, usize)>) {
        let commits: Vec<_> =
            (0..count).map(|index| Commit { id: index.to_string(), subject: String::new(), at: 0 }).collect();
        let pages = ["/".to_owned()];
        let shown = |ms: f64| {
            Loaded::Shown(Speed {
                shown: ms,
                range: (ms - 5.0, ms + 5.0),
                ..serde_json::from_str("{\"shown\":0,\"range\":[0,0],\"requests\":{}}").unwrap()
            })
        };
        let (mut history, mut looks, mut compared) = (History::default(), Vec::new(), Vec::new());
        while let Some(next) = history.next(&commits, &pages, MOST - looks.len()) {
            match next {
                Next::Measure(place) => {
                    looks.push(place);
                    let point = match speed_of(place) {
                        Some(ms) => Point { pages: [("/".to_owned(), shown(ms))].into(), problem: None },
                        None => Point { problem: Some("does not start".to_owned()), ..Point::default() },
                    };
                    history.points.insert(place.to_string(), point);
                }
                Next::Compare(from, to) => {
                    compared.push((from, to));
                    let problem = Some(String::new());
                    history.compared.push(Compared {
                        from: from.to_string(),
                        to: to.to_string(),
                        pages: Vec::new(),
                        problem,
                    });
                }
            }
            assert!(looks.len() <= MOST && compared.len() < 20, "it goes on forever");
        }
        (looks, compared)
    }

    #[test]
    fn the_commit_that_made_it_slower_is_found() {
        let (looks, compared) = find(101, |place| Some(if place < 37 { 100.0 } else { 300.0 }));
        assert_eq!(compared, [(36, 37)]);
        assert!(looks.len() <= 11, "{looks:?}");
        assert_eq!(find(101, |_| Some(100.0)), (vec![0, 20, 40, 60, 80, 100], Vec::new()), "nothing happened");
        assert_eq!(find(2, |place| Some(100.0 + 100.0 * place as f64)).1, [(0, 1)]);
        // Nobody can look inside of commits that do not start, so all of them are to blame.
        let broken = |place| (!(35..=38).contains(&place)).then_some(if place < 37 { 100.0 } else { 300.0 });
        assert_eq!(find(101, broken).1, [(34, 39)]);
        assert_eq!(find(1, |_| Some(1.0)).0, [0]);
    }
}
