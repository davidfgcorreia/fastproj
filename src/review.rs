//! What a run changed, as one graph that holds both versions.

use std::{collections::BTreeMap, ops::RangeInclusive, path::Path};

use anyhow::Result;
use serde::Serialize;

use crate::{
    git::git,
    graph::{Graph, Link, Node},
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

#[derive(Debug, Serialize)]
pub struct Review {
    pub nodes: Vec<Changed<Node>>,
    pub links: Vec<Changed<Link>>,
    pub files: Vec<FileDiff>,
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
    Review { nodes, links, files }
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
        if let Some(names) = line.strip_prefix("diff --git a/") {
            // Without renames both halves are the same path: `<path> b/<path>`.
            let file = names[..(names.len() - " b/".len()) / 2].to_owned();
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
