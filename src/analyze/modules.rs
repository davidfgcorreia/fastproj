use std::collections::BTreeMap;

use super::symbols::SymbolGraph;
use crate::graph::{Certainty, Graph, Hop, Link, LinkKey, LinkKind, Location, Node, NodeId, NodeKind};

pub fn build(symbols: &SymbolGraph) -> Graph {
    let nodes = symbols
        .sorted()
        .into_iter()
        .filter(|symbol| symbol.kind == "file")
        .map(|symbol| Node {
            id: NodeId::new(NodeKind::Module, &symbol.file),
            kind: NodeKind::Module,
            label: symbol.file.clone(),
            parts: Vec::new(),
            language: symbol.language.clone(),
            location: Location { file: symbol.file.clone(), line: 1 },
            end: symbol.end,
        })
        .collect();

    let mut links = BTreeMap::<LinkKey, Link>::new();
    for edge in &symbols.edges {
        let Some((source, target)) = symbols.ends(edge) else { continue };
        // A call to a route crosses the network, so it is not a dependency between files.
        if source.file == target.file || target.kind == "route" {
            continue;
        }
        let key = LinkKey {
            from: NodeId::new(NodeKind::Module, &source.file),
            to: NodeId::new(NodeKind::Module, &target.file),
            kind: LinkKind::Imports,
        };
        links
            .entry(key.clone())
            .or_insert_with(|| Link {
                key,
                certainty: Certainty::Proven,
                evidence: Vec::new(),
                shared: None,
                in_dialog: false,
            })
            .evidence
            .push(Hop {
                symbol: target.name.clone(),
                location: Location { file: source.file.clone(), line: edge.line.unwrap_or(source.start) },
            });
    }
    Graph { nodes, links: links.into_values().collect(), unresolved: Vec::new() }
}
