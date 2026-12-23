use std::fmt;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Page,
    Component,
    Endpoint,
    Table,
    Module,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Renders,
    Http,
    Reads,
    Writes,
    Imports,
}

impl LinkKind {
    pub fn verb(self) -> &'static str {
        match self {
            Self::Renders => "renders",
            Self::Http => "requests",
            Self::Reads => "reads",
            Self::Writes => "writes",
            Self::Imports => "imports",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Certainty {
    Proven,
    /// The target fits, but something about it is only known at runtime.
    Guessed,
}

/// `<kind>:<label>`, for example `endpoint:GET /api/orders`. Stable across versions of a repo, so graphs can be compared.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NodeId(String);

impl NodeId {
    pub fn new(kind: NodeKind, label: &str) -> Self {
        let kind = match kind {
            NodeKind::Page => "page",
            NodeKind::Component => "component",
            NodeKind::Endpoint => "endpoint",
            NodeKind::Table => "table",
            NodeKind::Module => "module",
        };
        Self(format!("{kind}:{label}"))
    }

    /// The word before the colon, such as `endpoint`.
    pub fn kind(&self) -> &str {
        self.0.split_once(':').map_or("", |(kind, _)| kind)
    }

    /// The part after the colon.
    pub fn label(&self) -> &str {
        self.0.split_once(':').map_or("", |(_, label)| label)
    }
}

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Location {
    pub file: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub kind: NodeKind,
    pub label: String,
    pub language: String,
    pub location: Location,
    /// The last line of the code this block stands for.
    pub end: u32,
    /// Code elsewhere that belongs to the block as well, such as the class a table gets its columns from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Part {
    #[serde(flatten)]
    pub location: Location,
    /// The last line.
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct LinkKey {
    pub from: NodeId,
    pub to: NodeId,
    pub kind: LinkKind,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Hop {
    pub symbol: String,
    #[serde(flatten)]
    pub location: Location,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Link {
    #[serde(flatten)]
    pub key: LinkKey,
    pub certainty: Certainty,
    /// The code that proves the link, ordered from the source node to the target node.
    pub evidence: Vec<Hop>,
    /// A function that many blocks go through, such as a login check, makes this link. It says little about `from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shared: Option<String>,
    /// `from` shows it in a dialog, so it is not there until somebody opens that.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub in_dialog: bool,
}

/// A request that matches no endpoint in the repo: its path is only known at runtime, or it goes to an outside service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnresolvedCall {
    pub expression: String,
    #[serde(flatten)]
    pub location: Location,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    pub unresolved: Vec<UnresolvedCall>,
}
