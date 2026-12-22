use std::fmt::Write;

use serde::{Deserialize, Serialize};

use crate::graph::{Graph, LinkKey, NodeId, NodeKind};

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
}

impl Block {
    pub fn id(&self) -> NodeId {
        NodeId::new(self.kind, &self.label)
    }
}

impl Design {
    pub fn brief(&self) -> String {
        let mut text = format!("# {}\n\n{}\n\n## Blocks to build\n", self.title, self.goal);
        for block in &self.blocks {
            write!(text, "\n### {}\n{}\n", block.id(), block.purpose).expect("write to a string");
            for (name, value) in [("Inputs", &block.inputs), ("Outputs", &block.outputs)] {
                if !value.is_empty() {
                    writeln!(text, "{name}: {value}").expect("write to a string");
                }
            }
            for (name, items) in [("Rules", &block.rules), ("Accepted when", &block.acceptance)] {
                if !items.is_empty() {
                    writeln!(text, "{name}:\n- {}", items.join("\n- ")).expect("write to a string");
                }
            }
        }
        text.push_str("\n## Links that must exist in the code\n");
        for link in &self.links {
            writeln!(text, "- {}", describe(link)).expect("write to a string");
        }
        text
    }

    /// What the code still gets wrong: missing blocks and links, and existing links it broke.
    pub fn problems(&self, before: &Graph, after: &Graph) -> Vec<String> {
        let has_link = |key: &LinkKey| after.links.iter().any(|link| link.key == *key);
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

fn describe(key: &LinkKey) -> String {
    format!("{} {} {}", key.from, key.kind.verb(), key.to)
}
