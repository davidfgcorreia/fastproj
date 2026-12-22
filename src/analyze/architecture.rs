use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use super::{
    facts::Facts,
    symbols::{Edge, Symbol, SymbolGraph},
};
use crate::graph::{Certainty, Graph, Hop, Link, LinkKey, LinkKind, Location, Node, NodeId, NodeKind, UnresolvedCall};

/// Something a function does directly that links it to another block.
struct Step {
    to: NodeId,
    kind: LinkKind,
    certainty: Certainty,
    location: Location,
}

/// Blocks, plus the function where the code of each block starts.
#[derive(Default)]
struct Blocks<'a> {
    nodes: BTreeMap<NodeId, Node>,
    entries: BTreeMap<NodeId, &'a Symbol>,
}

impl<'a> Blocks<'a> {
    fn add(
        &mut self,
        kind: NodeKind,
        label: &str,
        language: &str,
        location: Location,
        entry: Option<&'a Symbol>,
    ) -> NodeId {
        let id = NodeId::new(kind, label);
        if !self.nodes.contains_key(&id) {
            // A route can be declared far from its handler, so the handler only extends a block it directly follows.
            let end = entry
                .filter(|entry| entry.file == location.file)
                .map_or(location.line, |entry| entry.end.max(location.line));
            let node =
                Node { id: id.clone(), kind, label: label.to_owned(), language: language.to_owned(), location, end };
            self.nodes.insert(id.clone(), node);
            self.entries.extend(entry.map(|entry| (id.clone(), entry)));
        }
        id
    }

    /// The only endpoint at `path`, for a request whose method is not known.
    fn only_endpoint(&self, path: &str) -> Option<NodeId> {
        let mut found = ["GET", "POST", "PUT", "PATCH", "DELETE"].into_iter().filter_map(|m| self.endpoint(m, path));
        found.next().filter(|_| found.next().is_none())
    }

    /// Route parameters such as `{id}` and `:id` match any one path segment.
    fn endpoint(&self, method: &str, path: &str) -> Option<NodeId> {
        let exact = NodeId::new(NodeKind::Endpoint, &format!("{method} {path}"));
        if self.nodes.contains_key(&exact) {
            return Some(exact);
        }
        let matches = |pattern: &str| {
            pattern.split('/').count() == path.split('/').count()
                && pattern.split('/').zip(path.split('/')).all(|(expected, actual)| {
                    expected == actual
                        || expected.starts_with(':')
                        || (expected.starts_with('{') && expected.ends_with('}'))
                })
        };
        self.nodes
            .values()
            .filter(|node| node.kind == NodeKind::Endpoint)
            .find(|node| node.label.split_once(' ').is_some_and(|(verb, pattern)| verb == method && matches(pattern)))
            .map(|node| node.id.clone())
    }
}

/// Finds functions by position or name.
struct Functions<'a> {
    by_file: HashMap<&'a str, Vec<&'a Symbol>>,
    by_name: HashMap<&'a str, Vec<&'a Symbol>>,
    used_by_file: HashSet<(&'a str, &'a str)>,
}

impl<'a> Functions<'a> {
    fn new(symbols: &'a SymbolGraph) -> Self {
        let mut by_file = HashMap::<_, Vec<_>>::new();
        let mut by_name = HashMap::<_, Vec<_>>::new();
        for symbol in symbols.sorted().into_iter().filter(|symbol| symbol.is_function()) {
            by_file.entry(symbol.file.as_str()).or_default().push(symbol);
            by_name.entry(symbol.name.as_str()).or_default().push(symbol);
        }
        let used_by_file = symbols
            .edges
            .iter()
            .filter_map(|edge| Some((symbols.get(&edge.source)?.file.as_str(), edge.target.as_str())))
            .collect();
        Self { by_file, by_name, used_by_file }
    }

    fn enclosing(&self, location: &Location) -> Option<&'a Symbol> {
        self.by_file
            .get(location.file.as_str())?
            .iter()
            .filter(|symbol| (symbol.start..=symbol.end).contains(&location.line))
            .min_by_key(|symbol| symbol.end - symbol.start)
            .copied()
    }

    /// The function `name` as seen from `file`: defined there, then imported there, then the only one with that name.
    fn named(&self, file: &str, name: &str) -> Option<&'a Symbol> {
        let named = self.by_name.get(name)?;
        named
            .iter()
            .find(|symbol| symbol.file == file)
            .or_else(|| named.iter().find(|symbol| self.used_by_file.contains(&(file, symbol.id.as_str()))))
            .or_else(|| named.first().filter(|_| named.len() == 1))
            .copied()
    }
}

pub fn build(symbols: &SymbolGraph, facts: &Facts) -> Graph {
    let functions = Functions::new(symbols);
    let mut outgoing = HashMap::<&str, Vec<&Edge>>::new();
    for edge in &symbols.edges {
        outgoing.entry(edge.source.as_str()).or_default().push(edge);
    }

    let mut blocks = Blocks::default();
    for table in &facts.tables {
        blocks.add(NodeKind::Table, &table.name, "sql", table.location.clone(), None);
    }
    let mut endpoint_of_route = HashMap::<&str, NodeId>::new();
    for route in symbols.sorted().into_iter().filter(|symbol| symbol.kind == "route") {
        let handler = outgoing
            .get(route.id.as_str())
            .into_iter()
            .flatten()
            .filter_map(|edge| symbols.get(&edge.target))
            .find(|target| target.is_function());
        let location = Location { file: route.file.clone(), line: route.start };
        let id = blocks.add(NodeKind::Endpoint, &route.name, &route.language, location, handler);
        endpoint_of_route.insert(&route.id, id);
    }
    for route in &facts.routes {
        let handler = functions.named(&route.location.file, &route.handler);
        let label = format!("{} {}", route.method, route.path);
        blocks.add(NodeKind::Endpoint, &label, "rust", route.location.clone(), handler);
    }
    let mut page_symbols = HashSet::new();
    for page in &facts.pages {
        if let Some(symbol) = functions.named(&page.location.file, &page.component) {
            let location = Location { file: symbol.file.clone(), line: symbol.start };
            blocks.add(NodeKind::Page, &page.path, &symbol.language, location, Some(symbol));
            page_symbols.insert(symbol.id.as_str());
        }
    }

    let mut steps = HashMap::<&str, Vec<Step>>::new();
    let mut unresolved = Vec::new();
    for edge in &symbols.edges {
        let Some((source, target)) = symbols.ends(edge) else { continue };
        let location = Location { file: source.file.clone(), line: edge.line.unwrap_or(source.start) };
        // CodeGraph reads a method it cannot see as GET.
        if endpoint_of_route.contains_key(target.id.as_str())
            && facts.requests.iter().any(|request| request.method.is_none() && request.location == location)
        {
            continue;
        }
        let (to, kind) =
            if let Some(endpoint) = endpoint_of_route.get(target.id.as_str()).filter(|_| edge.kind == "calls") {
                (endpoint.clone(), LinkKind::Http)
            } else if edge.is_render() && !page_symbols.contains(target.id.as_str()) {
                let defined = Location { file: target.file.clone(), line: target.start };
                let id = blocks.add(NodeKind::Component, &target.name, &target.language, defined, Some(target));
                (id, LinkKind::Renders)
            } else {
                continue;
            };
        steps.entry(&source.id).or_default().push(Step { to, kind, certainty: Certainty::Proven, location });
    }
    for query in &facts.queries {
        let to = NodeId::new(NodeKind::Table, &query.table);
        if let Some(symbol) = functions.enclosing(&query.location).filter(|_| blocks.nodes.contains_key(&to)) {
            let step = Step { to, kind: query.access, certainty: query.certainty, location: query.location.clone() };
            steps.entry(&symbol.id).or_default().push(step);
        }
    }
    for request in &facts.requests {
        let endpoint = request.url.path.as_ref().and_then(|path| match &request.method {
            Some(method) => blocks.endpoint(method, path),
            None => blocks.only_endpoint(path),
        });
        let is_certain = request.method.is_some() && !request.url.host_is_dynamic;
        match (endpoint, functions.enclosing(&request.location)) {
            (Some(to), Some(symbol)) => {
                let certainty = if is_certain { Certainty::Proven } else { Certainty::Guessed };
                let step = Step { to, kind: LinkKind::Http, certainty, location: request.location.clone() };
                steps.entry(&symbol.id).or_default().push(step);
            }
            (None, _) => unresolved.push(UnresolvedCall {
                expression: request.url.expression.clone(),
                location: request.location.clone(),
            }),
            (Some(_), None) => {}
        }
    }

    let mut links = BTreeMap::new();
    for (id, entry) in &blocks.entries {
        trace(id, entry, symbols, &outgoing, &steps, &mut links);
    }
    Graph { nodes: blocks.nodes.into_values().collect(), links: links.into_values().collect(), unresolved }
}

/// Follows calls from the entry function of a block, and links the block to everything reached on the way.
fn trace<'a>(
    from: &NodeId,
    entry: &'a Symbol,
    symbols: &'a SymbolGraph,
    outgoing: &HashMap<&str, Vec<&'a Edge>>,
    steps: &HashMap<&str, Vec<Step>>,
    links: &mut BTreeMap<LinkKey, Link>,
) {
    let mut seen = HashSet::from([entry.id.as_str()]);
    let mut queue = VecDeque::from([(entry, Vec::<Hop>::new())]);
    while let Some((symbol, trail)) = queue.pop_front() {
        let extended = |location: Location| {
            let mut trail = trail.clone();
            trail.push(Hop { symbol: symbol.name.clone(), location });
            trail
        };
        for step in steps.get(symbol.id.as_str()).into_iter().flatten().filter(|step| step.to != *from) {
            let key = LinkKey { from: from.clone(), to: step.to.clone(), kind: step.kind };
            links.entry(key.clone()).or_insert_with(|| Link {
                key,
                certainty: step.certainty,
                evidence: extended(step.location.clone()),
            });
        }
        for edge in outgoing.get(symbol.id.as_str()).into_iter().flatten() {
            let Some(next) = symbols.get(&edge.target) else { continue };
            let is_followed = !edge.is_render() && matches!(edge.kind.as_str(), "calls" | "references");
            if is_followed && next.is_function() && seen.insert(&next.id) {
                let line = edge.line.unwrap_or(symbol.start);
                queue.push_back((next, extended(Location { file: symbol.file.clone(), line })));
            }
        }
    }
}
