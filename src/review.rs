//! What a run changed, as one graph that holds both versions.

use std::{
    collections::{BTreeMap, BTreeSet},
    ops::RangeInclusive,
    path::Path,
};

use anyhow::Result;
use serde::Serialize;

use crate::{
    git::git,
    graph::{Graph, Link, LinkKey, Node, NodeId},
    reach::{Reached, reached},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Change {
    Added,
    Changed,
    Removed,
    Same,
}

#[derive(Debug, Serialize)]
pub struct Changed<T> {
    #[serde(flatten)]
    pub item: T,
    pub change: Change,
}

#[derive(Debug, Serialize)]
pub struct FileDiff {
    pub file: String,
    pub patch: String,
    #[serde(skip)]
    lines: Vec<RangeInclusive<u32>>,
}

impl FileDiff {
    /// The new or edited line that is closest to `line`. `None` when the change only took lines away.
    pub fn nearest_line(&self, line: u32) -> Option<u32> {
        let filled = self.lines.iter().filter(|lines| !lines.is_empty() && *lines.end() > 0);
        filled.map(|lines| line.clamp(*lines.start(), *lines.end())).min_by_key(|near| near.abs_diff(line))
    }
}

/// What changed since the user last looked at a run.
#[derive(Debug, Serialize)]
pub struct News {
    /// When that was, in milliseconds since 1970.
    pub since: u64,
    pub nodes: BTreeMap<NodeId, Change>,
    pub links: Vec<Changed<LinkKey>>,
    pub files: Vec<FileDiff>,
}

impl Review {
    /// Reads this as what changed since an earlier look. `whole` is everything the run changed, and what is not in there
    /// is not its work, such as what came in with the branch of the user.
    pub fn into_news(self, since: u64, whole: &Review) -> News {
        let own_nodes: BTreeSet<_> =
            whole.nodes.iter().filter(|node| node.change != Change::Same).map(|node| &node.item.id).collect();
        let own_links: BTreeSet<_> =
            whole.links.iter().filter(|link| link.change != Change::Same).map(|link| &link.item.key).collect();
        let own_files: BTreeSet<_> = whole.files.iter().map(|diff| &diff.file).collect();
        let nodes =
            self.nodes.into_iter().filter(|node| node.change != Change::Same && own_nodes.contains(&node.item.id));
        let links =
            self.links.into_iter().filter(|link| link.change != Change::Same && own_links.contains(&link.item.key));
        News {
            since,
            nodes: nodes.map(|node| (node.item.id, node.change)).collect(),
            links: links.map(|link| Changed { item: link.item.key, change: link.change }).collect(),
            files: self.files.into_iter().filter(|diff| own_files.contains(&diff.file)).collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub nodes: Vec<Changed<Node>>,
    pub links: Vec<Changed<Link>>,
    pub files: Vec<FileDiff>,
    /// Pages that did not change themselves, but can notice what did.
    pub reached: Vec<Reached>,
}

pub fn compare(before: Graph, after: Graph, files: Vec<FileDiff>) -> Review {
    let is_touched = |node: &Node| {
        let parts = node.parts.iter().map(|part| (&part.location, part.end));
        [(&node.location, node.end)].into_iter().chain(parts).any(|(start, end)| {
            let diffs = files.iter().filter(|diff| diff.file == start.file);
            diffs.flat_map(|diff| &diff.lines).any(|lines| *lines.start() <= end && start.line <= *lines.end())
        })
    };
    let nodes = merge(before.nodes, after.nodes, |node| node.id.clone(), is_touched);
    let links = merge(before.links, after.links, |link| link.key.clone(), |_| false);
    let changed_nodes = nodes.iter().filter(|node| node.change != Change::Same).map(|node| &node.item.id);
    let changed_links = links.iter().filter(|link| link.change != Change::Same).map(|link| &link.item.key.from);
    let changed: BTreeSet<_> = changed_nodes.chain(changed_links).cloned().collect();
    let reached = reached(links.iter().map(|link| &link.item), &changed.into_iter().collect::<Vec<_>>());
    Review { nodes, links, files, reached }
}

fn merge<T, K: Ord>(
    before: Vec<T>,
    after: Vec<T>,
    key: impl Fn(&T) -> K,
    is_changed: impl Fn(&T) -> bool,
) -> Vec<Changed<T>> {
    let mut old: BTreeMap<K, T> = before.into_iter().map(|item| (key(&item), item)).collect();
    let mut merged: Vec<_> = after
        .into_iter()
        .map(|item| {
            let change = match old.remove(&key(&item)) {
                None => Change::Added,
                Some(_) if is_changed(&item) => Change::Changed,
                Some(_) => Change::Same,
            };
            Changed { item, change }
        })
        .collect();
    merged.extend(old.into_values().map(|item| Changed { item, change: Change::Removed }));
    merged
}

pub fn diff(workspace: &Path, base: &str) -> Result<Vec<FileDiff>> {
    let run = |context: &str| {
        let options = [
            "diff",
            "--relative",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--ignore-submodules=all",
            "--no-color",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            context,
            base,
        ];
        git(workspace, &[["-c", "core.quotePath=false"].as_slice(), &options].concat()).map(|text| parse(&text))
    };
    // The patch shows lines around each change for reading. The line ranges must not include them.
    let mut files = run("--unified=3")?;
    for (file, exact) in files.iter_mut().zip(run("--unified=0")?) {
        file.lines = exact.lines;
    }
    Ok(files)
}

fn parse(text: &str) -> Vec<FileDiff> {
    let mut files: Vec<FileDiff> = Vec::new();
    for line in text.lines() {
        if let Some(names) = line.strip_prefix("diff --git ") {
            // Without renames both halves have the same length: `a/<path> b/<path>`.
            let file = path(&names[..names.len() / 2]);
            files.push(FileDiff { file, patch: String::new(), lines: Vec::new() });
            continue;
        }
        let Some(diff) = files.last_mut() else { continue };
        if let Some(lines) = line.strip_prefix("@@ ").and_then(new_lines) {
            diff.lines.push(lines);
        }
        if !diff.patch.is_empty() || line.starts_with("@@ ") || line.starts_with("Binary files") {
            diff.patch.push_str(line);
            diff.patch.push('\n');
        }
    }
    files
}

/// Reads `a/path`, or `"a/path"` with escapes when the path has unusual characters.
fn path(name: &str) -> String {
    let Some(quoted) = name.strip_prefix('"').and_then(|name| name.strip_suffix('"')) else {
        return name["a/".len()..].to_owned();
    };
    let (mut bytes, mut rest) = (Vec::new(), quoted["a/".len()..].bytes());
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'\\' => match rest.next().unwrap_or_default() {
                b'a' => 7,
                b'b' => 8,
                b't' => b'\t',
                b'n' => b'\n',
                b'v' => 11,
                b'f' => 12,
                b'r' => b'\r',
                digit @ b'0'..=b'7' => {
                    let digits = [digit, rest.next().unwrap_or(b'0'), rest.next().unwrap_or(b'0')];
                    digits.iter().fold(0_u8, |sum, digit| sum.wrapping_mul(8).wrapping_add(digit.wrapping_sub(b'0')))
                }
                plain => plain,
            },
            plain => plain,
        });
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Reads `+12,3` from `-10,2 +12,3 @@`.
fn new_lines(header: &str) -> Option<RangeInclusive<u32>> {
    let range = header.split(" @@").next()?.split(' ').nth(1)?.strip_prefix('+')?;
    let (start, count) = range.split_once(',').unwrap_or((range, "1"));
    let start: u32 = start.parse().ok()?;
    let count: u32 = count.parse().ok()?;
    Some(start..=(start + count).saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_files_and_line_ranges_from_a_diff() {
        let text = "diff --git a/src/a b.py b/src/a b.py\nindex 1..2 100644\n--- a/src/a b.py\n+++ b/src/a b.py\n\
                    @@ -10 +12,3 @@ def f():\n-old\n+new\n+new\n+new\n\
                    diff --git a/x.rs b/x.rs\nnew file mode 100644\n--- /dev/null\n+++ b/x.rs\n@@ -0,0 +1 @@\n+a\n";
        let files = parse(text);
        let found: Vec<_> = files.iter().map(|diff| (diff.file.as_str(), diff.lines[0].clone())).collect();
        assert_eq!(found, [("src/a b.py", 12..=14), ("x.rs", 1..=1)]);
        assert!(files[0].patch.starts_with("@@ -10 +12,3 @@"));
        assert!(!files[0].patch.contains("diff --git"));
    }
}
