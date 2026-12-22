use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::{
    bundles::Bundles,
    facts::{Facts, HOLE},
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
            let node = Node {
                id: id.clone(),
                kind,
                label: label.to_owned(),
                language: language.to_owned(),
                location,
                end,
                parts: Vec::new(),
            };
            self.nodes.insert(id.clone(), node);
        }
        if let Some(entry) = entry {
            self.entries.entry(id.clone()).or_insert(entry);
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
        self.endpoints(method).find(|(pattern, _)| matches_path(pattern, path)).map(|(_, node)| node.id.clone())
    }

    /// The only endpoint whose path ends with `path`, for a client whose base path is not known.
    fn endpoint_below_a_base(&self, method: &str, path: &str) -> Option<NodeId> {
        let length = path.trim_end_matches('/').matches('/').count();
        let mut found = self.endpoints(method).filter(|(pattern, _)| {
            let pattern = pattern.trim_end_matches('/');
            let start = pattern.rmatch_indices('/').nth(length.saturating_sub(1)).map(|(start, _)| start);
            length > 0 && start.is_some_and(|start| matches_path(&pattern[start..], path))
        });
        found.next().filter(|_| found.next().is_none()).map(|(_, node)| node.id.clone())
    }

    fn endpoints(&self, method: &str) -> impl Iterator<Item = (&str, &Node)> {
        self.nodes.values().filter(|node| node.kind == NodeKind::Endpoint).filter_map(move |node| {
            node.label.split_once(' ').filter(|(verb, _)| *verb == method).map(|(_, path)| (path, node))
        })
    }
}

fn matches_path(pattern: &str, path: &str) -> bool {
    let (pattern, path) = (pattern.trim_end_matches('/'), path.trim_end_matches('/'));
    pattern.split('/').count() == path.split('/').count()
        && pattern.split('/').zip(path.split('/')).all(|(expected, actual)| {
            let is_parameter = expected.starts_with(':') || (expected.starts_with('{') && expected.ends_with('}'));
            is_parameter || (expected == actual && !actual.contains(HOLE))
        })
}

/// Finds functions by position or name.
struct Functions<'a> {
    by_file: HashMap<&'a str, Vec<&'a Symbol>>,
    by_name: HashMap<&'a str, Vec<&'a Symbol>>,
    /// The constants and variables of each file.
    values: HashMap<&'a str, Vec<&'a Symbol>>,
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
        let mut values = HashMap::<_, Vec<_>>::new();
        for symbol in symbols.sorted().into_iter().filter(|symbol| symbol.is_value()) {
            values.entry(symbol.file.as_str()).or_default().push(symbol);
        }
        let used_by_file = symbols
            .edges
            .iter()
            .filter_map(|edge| Some((symbols.get(&edge.source)?.file.as_str(), edge.target.as_str())))
            .collect();
        Self { by_file, by_name, values, used_by_file }
    }

    /// The innermost function around a line, or the value it belongs to, as in `const GET = withUser(async () => ...)`.
    fn enclosing(&self, location: &Location) -> Option<&'a Symbol> {
        let innermost = |symbols: &HashMap<&str, Vec<&'a Symbol>>| {
            let around = symbols.get(location.file.as_str())?.iter();
            let around = around.filter(|symbol| (symbol.start..=symbol.end).contains(&location.line));
            around.min_by_key(|symbol| symbol.end - symbol.start).copied()
        };
        innermost(&self.by_file).or_else(|| innermost(&self.values))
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
        let id = blocks.add(NodeKind::Table, &table.name, "sql", table.location.clone(), None);
        let node = blocks.nodes.get_mut(&id).filter(|node| node.location == table.location);
        if let Some(node) = node {
            node.end = table.end;
            node.parts = facts.python.bases(&table.location);
        }
    }
    let mut endpoint_of_route = HashMap::<&str, NodeId>::new();
    let mut page_symbols = HashSet::new();
    for route in symbols.sorted().into_iter().filter(|symbol| symbol.kind == "route") {
        let handler = outgoing
            .get(route.id.as_str())
            .into_iter()
            .flatten()
            .filter_map(|edge| symbols.get(&edge.target))
            .find(|target| target.is_function() || target.is_value());
        let location = Location { file: route.file.clone(), line: route.start };
        // An endpoint is named after its method and path. A page has a path only.
        let Some((method, path)) = route.name.split_once(' ') else {
            if let Some(page) = handler {
                let location = Location { file: page.file.clone(), line: page.start };
                blocks.add(NodeKind::Page, &route.name, &page.language, location, handler);
                page_symbols.insert(page.id.as_str());
            }
            continue;
        };
        let label = format!("{method} {}{path}", facts.python.prefix(&location));
        let id = blocks.add(NodeKind::Endpoint, &label, &route.language, location, handler);
        endpoint_of_route.insert(&route.id, id);
    }
    for route in &facts.routes {
        let handler = functions.named(&route.location.file, &route.handler);
        let label = format!("{} {}", route.method, route.path);
        blocks.add(NodeKind::Endpoint, &label, "rust", route.location.clone(), handler);
    }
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
        // A list of tabs or columns holds components, and something else renders them.
        let is_held = edge.kind == "references" && source.is_value() && target.is_component();
        let certainty = if is_held { Certainty::Guessed } else { Certainty::Proven };
        let (to, kind) =
            if let Some(endpoint) = endpoint_of_route.get(target.id.as_str()).filter(|_| edge.kind == "calls") {
                (endpoint.clone(), LinkKind::Http)
            } else if (edge.is_render() || is_held) && !page_symbols.contains(target.id.as_str()) {
                let defined = Location { file: target.file.clone(), line: target.start };
                let id = blocks.add(NodeKind::Component, &target.name, &target.language, defined, Some(target));
                (id, LinkKind::Renders)
            } else {
                continue;
            };
        steps.entry(&source.id).or_default().push(Step { to, kind, certainty, location });
    }
    for query in &facts.queries {
        let to = NodeId::new(NodeKind::Table, &query.table);
        if let Some(symbol) = functions.enclosing(&query.location).filter(|_| blocks.nodes.contains_key(&to)) {
            let step = Step { to, kind: query.access, certainty: query.certainty, location: query.location.clone() };
            steps.entry(&symbol.id).or_default().push(step);
        }
    }
    for request in &facts.requests {
        let exact = request.url.path.as_ref().and_then(|path| match &request.method {
            Some(method) => blocks.endpoint(method, path),
            None => blocks.only_endpoint(path),
        });
        let is_certain = exact.is_some() && request.method.is_some() && !request.url.is_partial;
        let endpoint = exact.or_else(|| {
            let (method, path) = (request.method.as_ref()?, request.url.path.as_ref()?);
            blocks.endpoint_below_a_base(method, path).filter(|_| request.has_base)
        });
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
        trace(id, entry, symbols, &facts.bundles, &outgoing, &steps, &mut links);
    }
    mark_shared(&mut links);
    Graph { nodes: blocks.nodes.into_values().collect(), links: links.into_values().collect(), unresolved }
}

/// Marks the links that come from a function which a large part of all endpoints, or of all components, go through.
fn mark_shared(links: &mut BTreeMap<LinkKey, Link>) {
    const AT_LEAST: usize = 10;
    const ONE_IN: usize = 5;
    // A hop names the function it is in, so the first one is the block itself.
    fn functions(link: &Link) -> impl Iterator<Item = (&str, &str)> {
        link.evidence.iter().skip(1).map(|hop| (hop.symbol.as_str(), hop.location.file.as_str()))
    }
    let mut users = HashMap::<_, HashSet<&NodeId>>::new();
    let mut all = HashMap::<_, HashSet<&NodeId>>::new();
    for link in links.values().filter(|link| link.key.kind != LinkKind::Renders) {
        let group = link.key.from.kind();
        all.entry(group).or_default().insert(&link.key.from);
        for function in functions(link) {
            users.entry((group, function)).or_default().insert(&link.key.from);
        }
    }
    let is_shared = |link: &Link, function| {
        let group = link.key.from.kind();
        let count = users.get(&(group, function)).map_or(0, HashSet::len);
        count >= AT_LEAST && count * ONE_IN >= all[group].len()
    };
    let found: Vec<_> = links
        .iter()
        .filter(|(key, _)| key.kind != LinkKind::Renders)
        .filter_map(|(key, link)| {
            let (name, _) = functions(link).find(|function| is_shared(link, *function))?;
            Some((key.clone(), name.to_owned()))
        })
        .collect();
    for (key, function) in found {
        links.get_mut(&key).expect("the key was just read").shared = Some(function);
    }
}

/// Follows calls from the entry function of a block, and links the block to everything reached on the way.
fn trace<'a>(
    from: &NodeId,
    entry: &'a Symbol,
    symbols: &'a SymbolGraph,
    bundles: &Bundles,
    outgoing: &HashMap<&str, Vec<&'a Edge>>,
    steps: &HashMap<&str, Vec<Step>>,
    links: &mut BTreeMap<LinkKey, Link>,
) {
    // A function counts again when another caller uses another part of it.
    let mut seen = HashSet::from([(entry.id.as_str(), BTreeSet::new())]);
    let mut queue = VecDeque::from([(entry, BTreeSet::new(), Vec::<Hop>::new())]);
    while let Some((symbol, unused, trail)) = queue.pop_front() {
        let extended = |location: Location| {
            let mut trail = trail.clone();
            trail.push(Hop { symbol: symbol.name.clone(), location });
            trail
        };
        for step in steps.get(symbol.id.as_str()).into_iter().flatten().filter(|step| step.to != *from) {
            if unused.contains(&step.location.line) && step.location.file == symbol.file {
                continue;
            }
            let key = LinkKey { from: from.clone(), to: step.to.clone(), kind: step.kind };
            links.entry(key.clone()).or_insert_with(|| Link {
                key,
                certainty: step.certainty,
                evidence: extended(step.location.clone()),
                shared: None,
            });
        }
        for edge in outgoing.get(symbol.id.as_str()).into_iter().flatten() {
            let Some(next) = symbols.get(&edge.target) else { continue };
            let is_followed = !edge.is_render() && matches!(edge.kind.as_str(), "calls" | "references");
            let is_passed_through = next.is_function() && !(symbol.is_value() && next.is_component());
            if !is_followed || !(is_passed_through || next.is_value()) {
                continue;
            }
            let call = Location { file: symbol.file.clone(), line: edge.line.unwrap_or(symbol.start) };
            let unused_there: BTreeSet<u32> = bundles.unused(next, &call).into_iter().collect();
            if !unused.contains(&call.line) && seen.insert((&next.id, unused_there.clone())) {
                queue.push_back((next, unused_there, extended(call)));
            }
        }
    }
}
