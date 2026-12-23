//! Where the code is hard to keep: files that change all the time, that no test reaches, that nothing uses, and
//! folders that use each other in a circle.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    path::Path,
    sync::LazyLock,
};

use anyhow::Result;
use regex::Regex;
use serde::Serialize;

use crate::{
    analyze::{Analysis, list_files},
    checks::{is_check_setting, is_test},
    git::git,
    graph::Location,
    mistakes::OWN_TESTS,
};

const SINCE: &str = "6 months ago";
/// A file that changed less often than this is not worth a look.
const OFTEN: usize = 5;
/// Of the files that changed, one in this many counts as changing often.
const SHARE: usize = 10;
/// Shorter files rarely need a test of their own.
const SHORT: u32 = 15;
/// Files larger than this are data, and say nothing about what is used.
const TEXT_LIMIT: u64 = 1_000_000;

#[derive(Debug, Serialize)]
pub struct Health {
    /// Only files with something to say, the most urgent first.
    pub files: Vec<FileHealth>,
    pub circles: Vec<Circle>,
}

#[derive(Debug, Default, Serialize)]
pub struct FileHealth {
    pub file: String,
    pub lines: u32,
    /// Commits in the last six months.
    pub changes: usize,
    /// Those that say they fix something.
    pub fixes: usize,
    pub is_busy: bool,
    /// No test loads it, not even through other files.
    pub is_untested: bool,
    /// No other file uses it or names it.
    pub is_unused: bool,
}

/// Folders where each uses the next, and the last one uses the first.
#[derive(Debug, Serialize)]
pub struct Circle {
    pub folders: Vec<String>,
    /// The fewest uses that have to go to open the circle.
    pub closing: Vec<Use>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Use {
    pub from: String,
    pub to: String,
    pub location: Location,
}

pub fn examine(root: &Path, analysis: &Analysis) -> Result<Health> {
    let tracked = list_files(root)?;
    let changes = changes(root);
    let least = often(changes.values().map(|(count, _)| *count).collect());
    let texts: Vec<(&String, String)> = tracked
        .iter()
        .filter(|file| fs::metadata(root.join(file)).is_ok_and(|info| info.is_file() && info.len() < TEXT_LIMIT))
        .filter_map(|file| Some((file, fs::read_to_string(root.join(file)).ok()?)))
        .collect();
    let tested = tested(root, analysis)?;
    let users: HashSet<&str> = analysis.modules.links.iter().map(|link| link.key.to.label()).collect();
    // The framework or the server opens these.
    let blocks =
        analysis.architecture.nodes.iter().filter(|node| ["page", "endpoint", "table"].contains(&node.id.kind()));
    let entries: HashSet<&str> = blocks.map(|node| node.location.file.as_str()).collect();
    let mut files = Vec::new();
    for node in &analysis.modules.nodes {
        let file = node.location.file.as_str();
        if !is_code(file) {
            continue;
        }
        let (count, fixes) = changes.get(file).copied().unwrap_or_default();
        let is_named = || texts.iter().any(|(other, text)| *other != file && has_word(text, name(file)));
        let found = FileHealth {
            file: file.to_owned(),
            lines: node.end,
            changes: count,
            fixes,
            is_busy: count >= least,
            is_untested: node.end >= SHORT && !tested.contains(file),
            is_unused: !users.contains(file) && !entries.contains(file) && !is_entry(file) && !is_named(),
        };
        if found.is_busy || found.is_untested || found.is_unused {
            files.push(found);
        }
    }
    files.sort_by_key(|file| std::cmp::Reverse((file.is_busy && file.is_untested, file.changes, file.lines)));
    Ok(Health { files, circles: circles(analysis) })
}

/// How often each file was committed, and how often to fix something. Empty without commits.
fn changes(root: &Path) -> HashMap<String, (usize, usize)> {
    static FIX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(fix(e[sd]|ing)?|bugs?|hotfix|regression)\b").expect("valid pattern"));
    let since = format!("--since={SINCE}");
    let arguments = ["log", "--no-merges", &since, "--relative", "--name-only", "--format=%x00%s", "--", "."];
    let log = git(root, &arguments).unwrap_or_default();
    let mut found = HashMap::<String, (usize, usize)>::new();
    for commit in log.split('\0').skip(1) {
        let mut lines = commit.lines();
        let is_fix = lines.next().is_some_and(|subject| FIX.is_match(subject));
        for file in lines.filter(|line| !line.is_empty()) {
            let (count, fixes) = found.entry(file.to_owned()).or_default();
            *count += 1;
            *fixes += usize::from(is_fix);
        }
    }
    found
}

/// From how many changes on a file is one of those that change the most.
fn often(mut counts: Vec<usize>) -> usize {
    counts.sort_unstable_by(|a, b| b.cmp(a));
    counts.get(counts.len() / SHARE).copied().unwrap_or(OFTEN).max(OFTEN)
}

/// Everything that a test loads, directly or through other files.
pub fn tested(root: &Path, analysis: &Analysis) -> Result<HashSet<String>> {
    let has_own_tests = |file: &str| {
        file.ends_with(".rs") && fs::read_to_string(root.join(file)).is_ok_and(|text| text.contains(OWN_TESTS))
    };
    let mut uses: HashMap<&str, Vec<&str>> = HashMap::new();
    for link in &analysis.modules.links {
        uses.entry(link.key.from.label()).or_default().push(link.key.to.label());
    }
    let files = analysis.modules.nodes.iter().map(|node| node.location.file.as_str());
    let mut queue: VecDeque<_> = files.filter(|file| is_test(file) || has_own_tests(file)).collect();
    let mut seen: HashSet<&str> = queue.iter().copied().collect();
    while let Some(file) = queue.pop_front() {
        for next in uses.get(file).into_iter().flatten().copied() {
            if seen.insert(next) {
                queue.push_back(next);
            }
        }
    }
    Ok(seen.into_iter().map(str::to_owned).collect())
}

/// Whether people write and change the file by hand.
fn is_code(file: &str) -> bool {
    static OTHER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?x)\.d\.ts$|\.gen\.\w+$|(^|/)(generated|__generated__|migrations|alembic|vendor|node_modules|fixtures|examples)/|_pb2(_grpc)?\.py$",
        )
        .expect("valid pattern")
    });
    !is_test(file) && !is_check_setting(file) && !OTHER.is_match(file)
}

/// Whether a program or a tool starts here.
fn is_entry(file: &str) -> bool {
    static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?x)(^|/)(main|index|app|server|cli|lib|mod|build|setup|manage|wsgi|asgi|middleware|proxy|instrumentation|__init__|__main__|conftest)\.\w+$
              |(^|/)(bin|scripts?|cron|tasks|commands)/|\.(config|stories|story)\.\w+$|^[^/]+$",
        )
        .expect("valid pattern")
    });
    ENTRY.is_match(file)
}

/// What other files would call it.
fn name(file: &str) -> &str {
    let name = file.rsplit('/').next().unwrap_or(file);
    name.split('.').next().unwrap_or(name)
}

fn has_word(text: &str, word: &str) -> bool {
    let is_part = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    text.match_indices(word).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(is_part)
            && !text[at + word.len()..].chars().next().is_some_and(is_part)
    })
}

/// The shortest circles between folders. Each folder pair that closes one is told once.
fn circles(analysis: &Analysis) -> Vec<Circle> {
    let folder = |file: &str| file.rsplit_once('/').map_or(String::new(), |(folder, _)| folder.to_owned());
    let mut uses: BTreeMap<(String, String), Vec<Use>> = BTreeMap::new();
    for link in &analysis.modules.links {
        let (from, to) = (link.key.from.label(), link.key.to.label());
        let (a, b) = (folder(from), folder(to));
        // A folder and what lies in it belong together.
        let is_inside = |outer: &str, inner: &str| outer.is_empty() || inner.starts_with(&format!("{outer}/"));
        if a == b || is_inside(&a, &b) || is_inside(&b, &a) || !is_code(from) || !is_code(to) {
            continue;
        }
        let Some(hop) = link.evidence.first() else { continue };
        let found = Use { from: from.to_owned(), to: to.to_owned(), location: hop.location.clone() };
        uses.entry((a, b)).or_default().push(found);
    }
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (from, to) in uses.keys() {
        next.entry(from).or_default().push(to);
    }
    let mut known = BTreeSet::new();
    let mut found = Vec::new();
    for (from, to) in uses.keys() {
        let Some(mut path) = way(&next, to, from) else { continue };
        // Starts with the first folder of the alphabet, so the same circle always looks the same.
        let first = (0..path.len()).min_by_key(|place| path[*place]).unwrap_or(0);
        path.rotate_left(first);
        if !known.insert(path.clone()) {
            continue;
        }
        let steps = (0..path.len()).map(|place| (path[place].to_owned(), path[(place + 1) % path.len()].to_owned()));
        let closing = steps.filter_map(|step| uses.get(&step)).min_by_key(|uses| uses.len()).cloned();
        found.push(Circle {
            folders: path.into_iter().map(str::to_owned).collect(),
            closing: closing.unwrap_or_default(),
        });
    }
    found.sort_by_key(|circle| (circle.folders.len(), circle.closing.len()));
    found
}

/// The shortest way from one folder to another, with both.
fn way<'a>(next: &BTreeMap<&'a str, Vec<&'a str>>, from: &'a str, to: &'a str) -> Option<Vec<&'a str>> {
    let mut before: HashMap<&str, &str> = HashMap::new();
    let mut queue = VecDeque::from([from]);
    while let Some(folder) = queue.pop_front() {
        if folder == to {
            let mut path = vec![folder];
            while path.last() != Some(&from) {
                path.push(before.get(path.last()?)?);
            }
            path.reverse();
            return Some(path);
        }
        for step in next.get(folder).into_iter().flatten().copied() {
            if step != from && !before.contains_key(step) {
                before.insert(step, folder);
                queue.push_back(step);
            }
        }
    }
    None
}
