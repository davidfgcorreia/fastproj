//! Which pages can notice that a block changes.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::Serialize;

use crate::graph::{Link, LinkKind, NodeId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    /// The page shows, requests or reads the block, directly or through others.
    Uses,
    /// The page shows data that the block writes.
    Data,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reached {
    pub page: NodeId,
    pub why: Why,
    /// The blocks from the one that changes to the page, without the page.
    pub through: Vec<NodeId>,
}

/// The pages that can notice a change of `blocks`, the nearest first. Pages in `blocks` are left out.
///
/// Links through a function that most blocks share, such as a login check, would make everything reach everything.
pub fn reached<'a>(links: impl Iterator<Item = &'a Link>, blocks: &[NodeId]) -> Vec<Reached> {
    let mut users: HashMap<&NodeId, Vec<&NodeId>> = HashMap::new();
    let (mut readers, mut writers, mut writes) = (HashMap::new(), HashMap::new(), HashMap::new());
    // An endpoint can leave the writing to another one.
    let mut requests: HashMap<&NodeId, Vec<&NodeId>> = HashMap::new();
    for link in links.filter(|link| link.shared.is_none()) {
        let (from, to) = (&link.key.from, &link.key.to);
        if from.kind() == "endpoint" && link.key.kind == LinkKind::Http {
            requests.entry(from).or_default().push(to);
        }
        match link.key.kind {
            LinkKind::Renders | LinkKind::Http => users.entry(to).or_default().push(from),
            LinkKind::Reads => readers.entry(to).or_insert_with(Vec::new).push(from),
            LinkKind::Writes => {
                writers.entry(to).or_insert_with(Vec::new).push(from);
                writes.entry(from).or_insert_with(Vec::new).push(to);
            }
            LinkKind::Imports => {}
        }
    }
    let mut found: BTreeMap<&NodeId, Reached> = BTreeMap::new();
    let mut climb = |starts: Vec<Vec<&'a NodeId>>, why: Why| {
        let mut seen: HashSet<&NodeId> = starts.iter().filter_map(|path| path.last().copied()).collect();
        let mut queue = VecDeque::from(starts);
        while let Some(path) = queue.pop_front() {
            let Some(block) = path.last().copied() else { continue };
            if block.kind() == "page" && !blocks.contains(block) {
                let through = path[..path.len() - 1].iter().map(|block| (*block).clone()).collect();
                found.entry(block).or_insert_with(|| Reached { page: block.clone(), why, through });
            }
            for user in users.get(block).into_iter().flatten().copied().filter(|user| seen.insert(user)) {
                queue.push_back(path.iter().copied().chain([user]).collect());
            }
        }
    };
    let step = |paths: &[Vec<&'a NodeId>], next: &HashMap<&'a NodeId, Vec<&'a NodeId>>| -> Vec<Vec<&'a NodeId>> {
        let longer = |path: &Vec<&'a NodeId>| {
            let ends = path.last().and_then(|end| next.get(*end)).into_iter().flatten();
            ends.map(|end| path.iter().copied().chain([*end]).collect::<Vec<_>>()).collect::<Vec<_>>()
        };
        paths.iter().flat_map(longer).collect()
    };
    // The ids have to live as long as the links, so blocks without any link drop out here.
    let known = |id: &NodeId| {
        let sides = [&users, &readers, &writers, &writes, &requests];
        sides.iter().find_map(|side| side.get_key_value(id).map(|(id, _)| *id))
    };
    let starts: Vec<_> = blocks.iter().filter_map(known).map(|id| vec![id]).collect();
    let of_tables = [step(&starts, &readers), step(&starts, &writers)].concat();
    climb([starts.clone(), of_tables].concat(), Why::Uses);
    let mut working = starts;
    let mut known: HashSet<_> = working.iter().filter_map(|path| path.last().copied()).collect();
    let mut place = 0;
    while place < working.len() {
        let next = step(&working[place..=place], &requests);
        working.extend(next.into_iter().filter(|path| path.last().is_some_and(|end| known.insert(end))));
        place += 1;
    }
    climb(step(&step(&working, &writes), &readers), Why::Data);
    let mut pages: Vec<_> = found.into_values().collect();
    pages.sort_by_key(|reached| (reached.why, reached.through.len()));
    pages
}
