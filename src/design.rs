use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::graph::{Graph, LinkKey, LinkKind, NodeId, NodeKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Design {
    pub title: String,
    pub goal: String,
    pub blocks: Vec<Block>,
    pub links: Vec<LinkKey>,
}

/// A block to add or change, and the contract its code must meet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    pub kind: NodeKind,
    pub label: String,
    pub purpose: String,
    #[serde(default)]
    pub inputs: String,
    #[serde(default)]
    pub outputs: String,
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub acceptance: Vec<String>,
    /// Sentences that have to be true for every input, and are proven.
    #[serde(default)]
    pub promises: Vec<String>,
    /// The row of the map that the user wants it in. Otherwise the map decides.
    #[serde(default)]
    pub flow: String,
}

impl Block {
    pub fn id(&self) -> NodeId {
        NodeId::new(self.kind, &self.label)
    }

    pub fn brief(&self) -> String {
        let mut text = format!("\n### {}\n{}\n", self.id(), self.purpose);
        for (name, value) in [("Inputs", &self.inputs), ("Outputs", &self.outputs)] {
            if !value.is_empty() {
                writeln!(text, "{name}: {value}").expect("write to a string");
            }
        }
        for (name, items) in
            [("Rules", &self.rules), ("Accepted when", &self.acceptance), ("Proven for every input", &self.promises)]
        {
            if !items.is_empty() {
                writeln!(text, "{name}:\n- {}", items.join("\n- ")).expect("write to a string");
            }
        }
        text
    }
}

/// What one member of a team builds.
pub struct Part<'a> {
    pub name: &'static str,
    pub blocks: Vec<&'a Block>,
}

impl Design {
    /// Splits the work into the side people see and the side that serves it.
    pub fn parts(&self) -> Vec<Part<'_>> {
        let is_seen = |block: &&Block| matches!(block.kind, NodeKind::Page | NodeKind::Component);
        let (frontend, backend) = self.blocks.iter().partition(is_seen);
        [Part { name: "frontend", blocks: frontend }, Part { name: "backend", blocks: backend }]
            .into_iter()
            .filter(|part| !part.blocks.is_empty())
            .collect()
    }

    pub fn brief(&self) -> String {
        let mut text = format!("# {}\n\n{}\n\n## Blocks to build\n", self.title, self.goal);
        text.extend(self.blocks.iter().map(Block::brief));
        text.push_str("\n## Links that must exist in the code\n");
        for link in &self.links {
            writeln!(text, "- {}", describe(link)).expect("write to a string");
        }
        text
    }

    /// What the code still gets wrong: missing blocks and links, and existing links it broke.
    pub fn problems(&self, before: &Graph, after: &Graph) -> Vec<String> {
        let has_link = |key: &LinkKey| has_link(after, key);
        let blocks = self
            .blocks
            .iter()
            .map(Block::id)
            .filter(|id| !after.nodes.iter().any(|node| node.id == *id))
            .map(|id| format!("The design has the block `{id}`, but the code does not."));
        let links = self
            .links
            .iter()
            .filter(|key| !has_link(key))
            .map(|key| format!("The design says `{}`, but no code path does that.", describe(key)));
        let broken = before
            .links
            .iter()
            .filter(|link| !has_link(&link.key))
            .map(|link| format!("`{}` worked before and is now gone.", describe(&link.key)));
        blocks.chain(links).chain(broken).collect()
    }
}

/// Whether the code does what `key` says. A page may leave it to a component that it shows.
fn has_link(graph: &Graph, key: &LinkKey) -> bool {
    let mut shown = vec![&key.from];
    let mut next = 0;
    while let Some(block) = shown.get(next).copied() {
        for link in graph.links.iter().filter(|link| link.key.from == *block) {
            if link.key.to == key.to && link.key.kind == key.kind {
                return true;
            }
            if link.key.kind == LinkKind::Renders && !shown.contains(&&link.key.to) {
                shown.push(&link.key.to);
            }
        }
        next += 1;
    }
    false
}

pub fn describe(key: &LinkKey) -> String {
    format!("{} {} {}", key.from, key.kind.verb(), key.to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Certainty, Link};

    #[test]
    fn a_page_may_leave_a_request_to_a_component_it_shows() {
        let id = |kind, label| NodeId::new(kind, label);
        let (page, table) = (id(NodeKind::Page, "/stats"), id(NodeKind::Component, "StatsTable"));
        let (rows, stats) = (id(NodeKind::Component, "Rows"), id(NodeKind::Endpoint, "GET /stats"));
        let key = |from: &NodeId, to: &NodeId, kind| LinkKey { from: from.clone(), to: to.clone(), kind };
        let link =
            |key| Link { key, certainty: Certainty::Proven, evidence: Vec::new(), shared: None, in_dialog: false };
        // The two components show each other, which must not go on forever.
        let shows = [(&page, &table), (&table, &rows), (&rows, &table)];
        let mut links: Vec<_> = shows.map(|(from, to)| link(key(from, to, LinkKind::Renders))).into();
        let wanted = key(&page, &stats, LinkKind::Http);
        assert!(!has_link(&Graph { links: links.clone(), ..Graph::default() }, &wanted));
        links.push(link(key(&rows, &stats, LinkKind::Http)));
        assert!(has_link(&Graph { links, ..Graph::default() }, &wanted));
    }
}
