use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
};

use super::{
    bundles::{Bundles, Unused},
    facts::{Definition, Facts, HOLE, Helper},
    symbols::{Edge, Symbol, SymbolGraph},
};
use crate::graph::{
    Certainty, Graph, Hop, Link, LinkKey, LinkKind, Location, Node, NodeId, NodeKind, Part, UnresolvedCall,
};

/// Something a function does directly that links it to another block.
struct Step {
    to: NodeId,
    kind: LinkKind,
    certainty: Certainty,
    location: Location,
    in_dialog: bool,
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
    /// The files that each file uses something from.
    files_used: HashSet<(&'a str, &'a str)>,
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
        let direct = || symbols.edges.iter().filter(|edge| edge.is_direct()).filter_map(|edge| symbols.ends(edge));
        let used_by_file = direct().map(|(source, target)| (source.file.as_str(), target.id.as_str())).collect();
        let files_used = direct().map(|(source, target)| (source.file.as_str(), target.file.as_str())).collect();
        Self { by_file, by_name, values, used_by_file, files_used }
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

    /// The component that a tag in `file` stands for. CodeGraph takes any component whose name fits `found`.
    ///
    /// `None` when nothing in the file leads to one with that name. The tag then comes from a library, such as `<Link>`.
    fn rendered(&self, file: &str, found: &'a Symbol) -> Option<&'a Symbol> {
        if !found.is_function() {
            return Some(found);
        }
        let named = &self.by_name[found.name.as_str()];
        let imported = |symbol: &&&Symbol| self.used_by_file.contains(&(file, symbol.id.as_str()));
        if let Some(symbol) = named.iter().find(|symbol| symbol.file == file).or_else(|| named.iter().find(imported)) {
            return Some(symbol);
        }
        // A hook can hand it out, as in `const { Dialog } = useDialog()`.
        let mut near = named.iter().filter(|symbol| self.files_used.contains(&(file, symbol.file.as_str())));
        near.next().filter(|_| near.next().is_none()).copied()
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

/// The links of lists that hold components, such as the columns of a table. CodeGraph does not see tags in a value, nor
/// who uses the value.
fn held_components(symbols: &SymbolGraph, functions: &Functions, facts: &Facts) -> Vec<Edge> {
    let mut edges = Vec::new();
    let mut holders = HashMap::<&str, Vec<&Symbol>>::new();
    for tag in &facts.tags {
        let Some(holder) = functions.enclosing(&tag.location).filter(|symbol| symbol.is_value()) else { continue };
        if let Some(target) = functions.named(&tag.location.file, &tag.name).filter(|target| target.is_component()) {
            edges.push(Edge::reference(holder, target, tag.location.line));
            holders.entry(&holder.name).or_default().push(holder);
        }
    }
    let held = symbols.edges.iter().filter(|edge| edge.kind == "references").filter_map(|edge| symbols.ends(edge));
    for (holder, _) in held.filter(|(source, target)| source.is_value() && target.is_component()) {
        holders.entry(&holder.name).or_default().push(holder);
    }
    for mention in &facts.handed_on {
        let file = mention.location.file.as_str();
        let is_seen = |holder: &&&Symbol| holder.file == file || functions.used_by_file.contains(&(file, &holder.id));
        let Some(holder) = holders.get(mention.name.as_str()).and_then(|named| named.iter().find(is_seen)) else {
            continue;
        };
        if let Some(user) = functions.enclosing(&mention.location).filter(|user| user.id != holder.id) {
            edges.push(Edge::reference(user, holder, mention.location.line));
        }
    }
    edges
}

/// Words that say nothing about what is in a file.
const PLAIN_FILES: [&str; 6] = ["index", "page", "page-client", "client", "layout", "route"];

/// What to call each component, by the id of its symbol. One name can stand for different components.
///
/// The one that most files use has the bare name. The others say where they are, as in `Menu (settings/members)`.
fn component_names(rendered: &[(&Symbol, &Symbol)]) -> HashMap<String, String> {
    let mut files_of = BTreeMap::<&str, BTreeMap<(&str, &str), HashSet<&str>>>::new();
    for (source, target) in rendered {
        let component = (target.file.as_str(), target.id.as_str());
        files_of.entry(&target.name).or_default().entry(component).or_default().insert(&source.file);
    }
    let mut names = HashMap::new();
    for (name, components) in files_of {
        let mut components: Vec<_> = components.into_iter().collect();
        components.sort_by_key(|(_, users)| Reverse(users.len()));
        let mut taken = HashSet::new();
        for (index, ((file, id), _)) in components.into_iter().enumerate() {
            let label = match index {
                0 => name.to_owned(),
                _ => places(file)
                    .map(|place| format!("{name} ({place})"))
                    .find(|label| !taken.contains(label))
                    .unwrap_or_else(|| format!("{name} ({file} {index})")),
            };
            taken.insert(label.clone());
            names.insert(id.to_owned(), label);
        }
    }
    names
}

/// Ways to say where a file is, the shortest first: `settings/members`, then `app/settings/members`.
fn places(file: &str) -> impl Iterator<Item = String> {
    let (folders, name) = file.rsplit_once('/').unwrap_or(("", file));
    let stem = name.split('.').next().unwrap_or(name);
    let own = (!PLAIN_FILES.contains(&stem)).then_some(stem);
    // Next.js groups such as `(dashboard)` are not part of any address.
    let parts: Vec<_> = folders
        .split('/')
        .filter(|part| !part.is_empty() && !part.starts_with('('))
        .chain(own)
        .map(str::to_owned)
        .collect();
    (2..=parts.len().max(2)).map(move |length| parts[parts.len().saturating_sub(length)..].join("/"))
}

pub fn build(symbols: &SymbolGraph, facts: &Facts) -> Graph {
    let functions = Functions::new(symbols);
    let held = held_components(symbols, &functions, facts);
    let mut outgoing = HashMap::<&str, Vec<&Edge>>::new();
    for edge in symbols.edges.iter().chain(&held) {
        outgoing.entry(edge.source.as_str()).or_default().push(edge);
    }

    let mut blocks = Blocks::default();
    // The first definition is where the block is, and the others are parts of it.
    for definition in [Definition::Model, Definition::Created, Definition::Altered] {
        for table in facts.tables.iter().filter(|table| table.definition == definition) {
            let part = Part { location: table.location.clone(), end: table.end };
            if let Some(node) = blocks.nodes.get_mut(&NodeId::new(NodeKind::Table, &table.name)) {
                node.parts.push(part);
            } else if definition != Definition::Altered {
                let id = blocks.add(NodeKind::Table, &table.name, "sql", part.location, None);
                let node = blocks.nodes.get_mut(&id).expect("the block was just added");
                node.end = part.end;
                node.parts = facts.python.bases(&table.location);
            }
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

    let ends = |edge| {
        let (source, target) = symbols.ends(edge)?;
        let target = if edge.is_render() { functions.rendered(&source.file, target)? } else { target };
        Some((source, target))
    };
    // A list of tabs or columns holds components, and something else renders them.
    let is_held = |edge: &Edge, source: &Symbol, target: &Symbol| {
        edge.kind == "references" && source.is_value() && target.is_component()
    };
    let is_shown = |edge: &Edge, source: &Symbol, target: &Symbol| {
        (edge.is_render() || is_held(edge, source, target)) && !page_symbols.contains(target.id.as_str())
    };
    let shown = symbols
        .edges
        .iter()
        .chain(&held)
        .filter_map(|edge| ends(edge).filter(|(source, target)| is_shown(edge, source, target)));
    let names = component_names(&shown.collect::<Vec<_>>());

    let mut steps = HashMap::<&str, Vec<Step>>::new();
    let mut unresolved = Vec::new();
    for edge in symbols.edges.iter().chain(&held) {
        let Some((source, target)) = ends(edge) else { continue };
        // CodeGraph only knows in which function a tag is.
        let tag = edge.is_render().then(|| facts.tag_in(source, &target.name)).flatten();
        let line = tag.map(|tag| tag.location.line).or(edge.line).unwrap_or(source.start);
        let in_dialog = tag.is_some_and(|tag| tag.in_dialog);
        let location = Location { file: source.file.clone(), line };
        // CodeGraph reads a method it cannot see as GET.
        if endpoint_of_route.contains_key(target.id.as_str())
            && facts.requests.iter().any(|request| request.method.is_none() && request.location == location)
        {
            continue;
        }
        let certainty = if is_held(edge, source, target) { Certainty::Guessed } else { Certainty::Proven };
        let (to, kind) =
            if let Some(endpoint) = endpoint_of_route.get(target.id.as_str()).filter(|_| edge.kind == "calls") {
                (endpoint.clone(), LinkKind::Http)
            } else if is_shown(edge, source, target) {
                let defined = Location { file: target.file.clone(), line: target.start };
                let id = blocks.add(NodeKind::Component, &names[&target.id], &target.language, defined, Some(target));
                (id, LinkKind::Renders)
            } else {
                continue;
            };
        steps.entry(&source.id).or_default().push(Step { to, kind, certainty, location, in_dialog });
    }
    for query in &facts.queries {
        let to = NodeId::new(NodeKind::Table, &query.table);
        if let Some(symbol) = functions.enclosing(&query.location).filter(|_| blocks.nodes.contains_key(&to)) {
            let (kind, certainty, location) = (query.access, query.certainty, query.location.clone());
            let step = Step { to, kind, certainty, location, in_dialog: false };
            steps.entry(&symbol.id).or_default().push(step);
        }
    }
    for request in &facts.requests {
        let helper = request.helper.as_ref().map(|name| facts.helpers.get(name).copied().flatten());
        if helper == Some(Some(Helper::Elsewhere)) {
            continue;
        }
        let is_known = matches!(helper, None | Some(Some(Helper::ThisApp)));
        let exact = request.url.path.as_ref().and_then(|path| match &request.method {
            Some(method) => blocks.endpoint(method, path),
            None => blocks.only_endpoint(path),
        });
        let is_certain = exact.is_some() && request.method.is_some() && !request.url.is_partial && is_known;
        let endpoint = exact.or_else(|| {
            let (method, path) = (request.method.as_ref()?, request.url.path.as_ref()?);
            blocks.endpoint_below_a_base(method, path).filter(|_| request.has_base)
        });
        // A function that is not known can take any text that looks like a path.
        if endpoint.is_none() && !is_known {
            continue;
        }
        match (endpoint, functions.enclosing(&request.location)) {
            (Some(to), Some(symbol)) => {
                let certainty = if is_certain { Certainty::Proven } else { Certainty::Guessed };
                let location = request.location.clone();
                let step = Step { to, kind: LinkKind::Http, certainty, location, in_dialog: false };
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
        links.extend(trace(id, entry, symbols, &facts.bundles, &outgoing, &steps, &HashSet::new()));
    }
    let shared = shared_functions(&links);
    let blocks_through: BTreeSet<_> =
        links.values().filter(|link| through(link, &shared).is_some()).map(|link| link.key.from.clone()).collect();
    // What a block does by itself as well is its own.
    for from in blocks_through {
        let entry = blocks.entries[&from];
        let own = trace(&from, entry, symbols, &facts.bundles, &outgoing, &steps, &shared);
        for link in links.values_mut().filter(|link| link.key.from == from) {
            let Some(function) = through(link, &shared) else { continue };
            match own.get(&link.key) {
                Some(own) => *link = own.clone(),
                None => link.shared = Some(function),
            }
        }
    }
    Graph { nodes: blocks.nodes.into_values().collect(), links: links.into_values().collect(), unresolved }
}

/// The kind of a block, and the name and file of a function that many blocks of this kind go through.
type Shared = HashSet<(String, String, String)>;

/// The functions between a block and what it is linked to. A hop names the function it is in, so the first is the block.
fn functions_of(link: &Link) -> impl Iterator<Item = (String, String, String)> {
    let kind = link.key.from.kind();
    link.evidence
        .iter()
        .skip(1)
        .filter(|_| link.key.kind != LinkKind::Renders)
        .map(|hop| (kind.to_owned(), hop.symbol.clone(), hop.location.file.clone()))
}

/// The first function of `shared` that a link goes through.
fn through(link: &Link, shared: &Shared) -> Option<String> {
    functions_of(link).find(|function| shared.contains(function)).map(|(_, name, _)| name)
}

/// Functions which a large part of all endpoints, or of all components, go through.
fn shared_functions(links: &BTreeMap<LinkKey, Link>) -> Shared {
    const AT_LEAST: usize = 10;
    const ONE_IN: usize = 5;
    let mut users = HashMap::<_, HashSet<&NodeId>>::new();
    let mut all = HashMap::<_, HashSet<&NodeId>>::new();
    for link in links.values().filter(|link| link.key.kind != LinkKind::Renders) {
        all.entry(link.key.from.kind()).or_default().insert(&link.key.from);
        for function in functions_of(link) {
            users.entry(function).or_default().insert(&link.key.from);
        }
    }
    let is_shared = |(kind, ..): &(String, String, String), users: &HashSet<&NodeId>| {
        users.len() >= AT_LEAST && users.len() * ONE_IN >= all[kind.as_str()].len()
    };
    users.into_iter().filter(|(function, users)| is_shared(function, users)).map(|(function, _)| function).collect()
}

/// Follows calls from the entry function of a block, and links the block to everything reached on the way.
///
/// Stays out of the functions in `avoided`.
fn trace<'a>(
    from: &NodeId,
    entry: &'a Symbol,
    symbols: &'a SymbolGraph,
    bundles: &Bundles,
    outgoing: &HashMap<&str, Vec<&'a Edge>>,
    steps: &HashMap<&str, Vec<Step>>,
    avoided: &Shared,
) -> BTreeMap<LinkKey, Link> {
    let mut links = BTreeMap::new();
    // A function counts again when another caller uses another part of it.
    let mut seen = HashSet::from([(entry.id.as_str(), Unused::default())]);
    let mut queue = VecDeque::from([(entry, Unused::default(), Vec::<Hop>::new())]);
    while let Some((symbol, unused, trail)) = queue.pop_front() {
        let extended = |location: Location| {
            let mut trail = trail.clone();
            trail.push(Hop { symbol: symbol.name.clone(), location });
            trail
        };
        for step in steps.get(symbol.id.as_str()).into_iter().flatten().filter(|step| step.to != *from) {
            if unused.lines.contains(&step.location.line) && step.location.file == symbol.file {
                continue;
            }
            let key = LinkKey { from: from.clone(), to: step.to.clone(), kind: step.kind };
            // What shows at once as well counts as that.
            if links.get(&key).is_none_or(|known: &Link| known.in_dialog && !step.in_dialog) {
                let evidence = extended(step.location.clone());
                let (certainty, in_dialog) = (step.certainty, step.in_dialog);
                links.insert(key.clone(), Link { key, certainty, evidence, shared: None, in_dialog });
            }
        }
        for edge in outgoing.get(symbol.id.as_str()).into_iter().flatten() {
            let Some(next) = symbols.get(&edge.target) else { continue };
            let is_followed = !edge.is_render() && matches!(edge.kind.as_str(), "calls" | "references");
            let is_passed_through = next.is_function() && !(symbol.is_value() && next.is_component());
            if !is_followed || !(is_passed_through || next.is_value()) {
                continue;
            }
            let is_avoided = || avoided.contains(&(from.kind().to_owned(), next.name.clone(), next.file.clone()));
            if !avoided.is_empty() && is_avoided() {
                continue;
            }
            let call = Location { file: symbol.file.clone(), line: edge.line.unwrap_or(symbol.start) };
            let is_unused =
                unused.lines.contains(&call.line) || (next.file == symbol.file && unused.names.contains(&next.name));
            let unused_there = bundles.unused(next, &call);
            if !is_unused && seen.insert((&next.id, unused_there.clone())) {
                queue.push_back((next, unused_there, extended(call)));
            }
        }
    }
    links
}
