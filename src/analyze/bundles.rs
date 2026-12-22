//! Functions that hand out several things at once, such as `const { user, logout } = useAuth()`.
//!
//! Who takes only `user` can never start the login that the same function hands out.

use std::collections::{BTreeSet, HashMap, HashSet};

use tree_sitter::Node;

use super::{
    facts::{Code, children},
    symbols::Symbol,
};
use crate::graph::Location;

/// Calls whose functions run when somebody uses the result, not when the call is made.
const DEFERS: [&str; 4] = ["useCallback", "useMutation", "useSWRMutation", "useLazyQuery"];

/// The parts of a function that can never run because of a call.
#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Unused {
    pub lines: BTreeSet<u32>,
    /// Functions inside of it. The line that hands several of them out does not tell which one is taken.
    pub names: BTreeSet<String>,
}

#[derive(Default)]
pub struct Bundles {
    /// By file and name. `None` when a file has two functions with the same name.
    functions: HashMap<(String, String), Option<Bundle>>,
    /// What is taken out of the result of a call, by the place of the call.
    picks: HashMap<Location, Pick>,
}

struct Bundle {
    /// What only runs once somebody uses it.
    deferred: Vec<Deferred>,
    /// Lines that run on every call.
    lines: HashSet<u32>,
    /// Names that those lines use.
    names: HashSet<String>,
    /// The names behind each property of the result.
    properties: HashMap<String, HashSet<String>>,
}

struct Deferred {
    name: String,
    lines: HashSet<u32>,
    names: HashSet<String>,
}

struct Pick {
    function: String,
    properties: Vec<String>,
}

impl Bundles {
    pub fn read(&mut self, code: &Code, node: Node) {
        match node.kind() {
            "function_declaration" => self.read_function(code, code.field(node, "name"), node),
            "variable_declarator" => {
                let Some(value) = node.child_by_field_name("value") else { return };
                if is_function(value) {
                    self.read_function(code, code.field(node, "name"), value);
                }
                self.read_pick(code, node, value);
            }
            _ => {}
        }
    }

    fn read_function(&mut self, code: &Code, name: &str, function: Node) {
        if let Some(bundle) = function.child_by_field_name("body").and_then(|body| Bundle::read(code, body)) {
            let key = (code.file.to_owned(), name.to_owned());
            let is_known = self.functions.contains_key(&key);
            self.functions.insert(key, (!is_known).then_some(bundle));
        }
    }

    fn read_pick(&mut self, code: &Code, declarator: Node, value: Node) {
        let Some(pattern) = declarator.child_by_field_name("name").filter(|name| name.kind() == "object_pattern")
        else {
            return;
        };
        if value.kind() != "call_expression" {
            return;
        }
        let properties: Option<Vec<_>> = children(pattern)
            .into_iter()
            .map(|entry| match entry.kind() {
                "shorthand_property_identifier_pattern" => Some(code.text(entry).to_owned()),
                "pair_pattern" => Some(code.field(entry, "key").to_owned()),
                "object_assignment_pattern" => Some(code.field(entry, "left").to_owned()),
                // The rest can hold anything.
                _ => None,
            })
            .collect();
        if let Some(properties) = properties {
            let function = code.field(value, "function").to_owned();
            // Links only know the line of a call, so another call on it could take something else.
            let line = code.source.lines().nth(value.start_position().row).unwrap_or_default();
            if line.matches(&function).count() > 1 {
                return;
            }
            self.picks.insert(code.at(value), Pick { function, properties });
        }
    }

    pub fn unused(&self, function: &Symbol, call: &Location) -> Unused {
        let bundle = self.functions.get(&(function.file.clone(), function.name.clone())).and_then(Option::as_ref);
        let pick = self.picks.get(call).filter(|pick| pick.function == function.name);
        bundle.zip(pick).map(|(bundle, pick)| bundle.unused(&pick.properties)).unwrap_or_default()
    }
}

impl Bundle {
    /// `None` when the function does not end by returning an object whose properties are all known.
    fn read(code: &Code, body: Node) -> Option<Self> {
        let mut statements = children(body);
        let result = statements.pop().filter(|last| last.kind() == "return_statement")?.named_child(0)?;
        if body.kind() != "statement_block" || result.kind() != "object" {
            return None;
        }
        let mut bundle =
            Self { deferred: Vec::new(), lines: HashSet::new(), names: HashSet::new(), properties: HashMap::new() };
        for statement in statements {
            let parts = match statement.kind() {
                "lexical_declaration" => children(statement),
                _ => vec![statement],
            };
            for part in parts {
                let value = part.child_by_field_name("value");
                let is_deferred =
                    part.kind() == "function_declaration" || value.is_some_and(|value| is_deferred(code, value));
                match part.child_by_field_name("name").filter(|name| is_deferred && name.kind() == "identifier") {
                    Some(name) => bundle.defer(code, code.text(name), part),
                    None => bundle.run(code, part),
                }
            }
        }
        for entry in children(result) {
            let (key, value) = match entry.kind() {
                "shorthand_property_identifier" => (code.text(entry), entry),
                "pair" => (code.field(entry, "key"), entry.child_by_field_name("value")?),
                "method_definition" => (code.field(entry, "name"), entry),
                "comment" => continue,
                _ => return None,
            };
            if entry.kind() == "method_definition" || is_deferred(code, value) {
                // No variable can have this name.
                let name = format!("return.{key}");
                bundle.defer(code, &name, entry);
                bundle.properties.insert(key.to_owned(), HashSet::from([name]));
            } else {
                bundle.lines.extend(lines(entry));
                bundle.properties.insert(key.to_owned(), names(code, value));
            }
        }
        Some(bundle)
    }

    fn defer(&mut self, code: &Code, name: &str, node: Node) {
        self.deferred.push(Deferred { name: name.to_owned(), lines: lines(node), names: names(code, node) });
    }

    fn run(&mut self, code: &Code, node: Node) {
        self.lines.extend(lines(node));
        self.names.extend(names(code, node));
    }

    fn unused(&self, picked: &[String]) -> Unused {
        // A property that is not known can stand for anything.
        if picked.iter().any(|property| !self.properties.contains_key(property)) {
            return Unused::default();
        }
        let mut names: HashSet<&str> = self.names.iter().map(String::as_str).collect();
        names.extend(picked.iter().flat_map(|property| &self.properties[property]).map(String::as_str));
        let mut unused: Vec<_> = self.deferred.iter().collect();
        let mut lines = self.lines.clone();
        while let Some(index) = unused.iter().position(|part| names.contains(part.name.as_str())) {
            let part = unused.swap_remove(index);
            names.extend(part.names.iter().map(String::as_str));
            lines.extend(&part.lines);
        }
        Unused {
            lines: unused.iter().flat_map(|part| &part.lines).filter(|line| !lines.contains(line)).copied().collect(),
            names: unused.iter().map(|part| part.name.clone()).collect(),
        }
    }
}

fn is_function(node: Node) -> bool {
    matches!(node.kind(), "arrow_function" | "function_expression")
}

fn is_deferred(code: &Code, value: Node) -> bool {
    let function = code.field(value, "function");
    is_function(value) || DEFERS.contains(&function.rsplit('.').next().unwrap_or_default())
}

fn lines(node: Node) -> HashSet<u32> {
    (node.start_position().row as u32 + 1..=node.end_position().row as u32 + 1).collect()
}

fn names(code: &Code, node: Node) -> HashSet<String> {
    let mut found = HashSet::new();
    let mut pending = vec![node];
    while let Some(node) = pending.pop() {
        if matches!(node.kind(), "identifier" | "shorthand_property_identifier") {
            found.insert(code.text(node).to_owned());
        }
        pending.extend(children(node));
    }
    found
}
