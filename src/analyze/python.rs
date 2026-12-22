//! What Python files say about where routers are mounted and which database models they use.

use std::collections::{HashMap, HashSet, VecDeque};

use tree_sitter::Node;

use super::facts::{Code, Definition, Query, Table, arguments, children, is_string};
use crate::graph::{Certainty, LinkKind, Location, Part};

/// How far to follow a variable back to the model it holds.
const MAX_STEPS: usize = 12;

#[derive(Default)]
pub struct Python {
    files: HashSet<String>,
    /// What a name means in a file: the module path and the name in it.
    imports: HashMap<(String, String), String>,
    mounts: Vec<Mount>,
    /// The router variable that each route decorator uses, by the line of the decorator.
    decorators: HashMap<Location, String>,
    /// Constants with one value in the whole repo. `None` when files disagree.
    constants: HashMap<String, Option<String>>,
    /// Table names by model class.
    models: HashMap<String, String>,
    /// Every class, by its file and name.
    classes: HashMap<(String, String), Class>,
    /// Names that stand for a model: type aliases, and functions that return one.
    aliases: HashMap<String, Vec<String>>,
    uses: Vec<ModelUse>,
}

struct Class {
    parents: Vec<String>,
    lines: Part,
}

/// `parent.include_router(child, prefix=...)`
struct Mount {
    file: String,
    parent: String,
    child: String,
    prefix: Vec<Piece>,
}

/// A piece of a prefix: text, or the name of a constant.
enum Piece {
    Text(String),
    Name(String),
}

struct ModelUse {
    /// Names that could be the model, the most likely first.
    names: Vec<String>,
    access: LinkKind,
    certainty: Certainty,
    location: Location,
}

impl Python {
    pub fn add_file(&mut self, file: &str) {
        self.files.insert(file.to_owned());
    }

    pub fn read(&mut self, code: &Code, node: Node, tables: &mut Vec<Table>) {
        match node.kind() {
            "import_statement" | "import_from_statement" => self.read_import(code, node),
            "class_definition" => self.read_model(code, node, tables),
            "assignment" => self.read_assignment(code, node),
            "function_definition" => {
                if let Some(result) = node.child_by_field_name("return_type") {
                    self.aliases.entry(code.field(node, "name").to_owned()).or_insert(names(code, result));
                }
            }
            "decorator" => {
                let router = node.named_child(0).and_then(|call| call.child_by_field_name("function"));
                if let Some(router) = router.and_then(|function| function.child_by_field_name("object")) {
                    self.decorators.insert(code.at(node), code.text(router).to_owned());
                }
            }
            "call" => {
                self.read_mount(code, node);
                self.read_use(code, node);
            }
            _ => {}
        }
    }

    fn read_import(&mut self, code: &Code, node: Node) {
        let from = node.child_by_field_name("module_name").map(|module| {
            let text = code.text(module);
            let name = text.trim_start_matches('.');
            let levels = text.len() - name.len();
            // `.` is the folder of the file, and each further dot is one folder up.
            let folder = code.file.split('/').rev().skip(levels).collect::<Vec<_>>().into_iter().rev();
            let base: Vec<&str> = if levels == 0 { Vec::new() } else { folder.collect() };
            let relative = if levels == 0 { "" } else { "/" };
            let path = base.into_iter().chain(name.split('.').filter(|part| !part.is_empty()));
            format!("{relative}{}", path.collect::<Vec<_>>().join("/"))
        });
        for name in node.children_by_field_name("name", &mut node.walk()) {
            let is_renamed = name.kind() == "aliased_import";
            let original = if is_renamed { code.field(name, "name") } else { code.text(name) };
            let known_as = if is_renamed { code.field(name, "alias") } else { original };
            let path = original.replace('.', "/");
            let path = from.as_ref().map_or(path.clone(), |from| format!("{from}/{path}"));
            self.imports.insert((code.file.to_owned(), known_as.to_owned()), path);
        }
    }

    fn read_model(&mut self, code: &Code, node: Node, tables: &mut Vec<Table>) {
        let class = code.field(node, "name");
        let parents = node.child_by_field_name("superclasses").map(children).unwrap_or_default();
        let lines = Part { location: code.at(node), end: node.end_position().row as u32 + 1 };
        self.classes.insert(
            (code.file.to_owned(), class.to_owned()),
            Class { parents: parents.iter().map(|parent| code.text(*parent).to_owned()).collect(), lines },
        );
        let is_sqlmodel = parents.iter().any(|parent| code.text(*parent).replace(' ', "") == "table=True");
        let is_django = parents.iter().any(|parent| code.text(*parent) == "models.Model");
        let named = node
            .child_by_field_name("body")
            .map(children)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|statement| statement.named_child(0))
            .find(|assignment| code.field(*assignment, "left") == "__tablename__")
            .and_then(|assignment| assignment.child_by_field_name("right"))
            .filter(|name| is_string(*name))
            .map(|name| code.literal(name));
        let app = || code.file.rsplit('/').find(|part| !matches!(*part, "models.py" | "models")).unwrap_or_default();
        let table = named
            .or_else(|| is_sqlmodel.then(|| class.to_lowercase()))
            .or_else(|| is_django.then(|| format!("{}_{}", app(), class.to_lowercase())));
        if let Some(name) = table {
            self.models.insert(class.to_owned(), name.clone());
            tables.push(Table {
                name,
                definition: Definition::Model,
                location: code.at(node),
                end: node.end_position().row as u32 + 1,
            });
        }
    }

    fn read_assignment(&mut self, code: &Code, node: Node) {
        let name = code.field(node, "left");
        let Some(value) = node.child_by_field_name("right") else { return };
        let is_constant = name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if is_constant && is_string(value) {
            let text = code.literal(value);
            let known = self.constants.entry(name.to_owned()).or_insert_with(|| Some(text.clone()));
            if known.as_ref() != Some(&text) {
                *known = None;
            }
        } else if code.text(value).starts_with("Annotated[") {
            self.aliases.insert(name.to_owned(), names(code, value));
        }
    }

    fn read_mount(&mut self, code: &Code, call: Node) {
        let Some(function) = call.child_by_field_name("function") else { return };
        if code.field(function, "attribute") != "include_router" {
            return;
        }
        let arguments = arguments(call);
        let keyword = |name: &str| {
            let found = arguments.iter().find(|argument| code.field(**argument, "name") == name);
            found.and_then(|argument| argument.child_by_field_name("value"))
        };
        let positional = arguments.first().copied().filter(|argument| argument.kind() != "keyword_argument");
        if let Some(child) = positional.or_else(|| keyword("router")) {
            self.mounts.push(Mount {
                file: code.file.to_owned(),
                parent: code.field(function, "object").to_owned(),
                child: code.text(child).to_owned(),
                prefix: keyword("prefix").map(|prefix| parts(code, prefix)).unwrap_or_default(),
            });
        }
    }

    fn read_use(&mut self, code: &Code, call: Node) {
        let Some(function) = call.child_by_field_name("function") else { return };
        let arguments = arguments(call);
        let mut add = |names: Vec<String>, access, is_certain: bool| {
            let certainty = if is_certain { Certainty::Proven } else { Certainty::Guessed };
            self.uses.push(ModelUse { names, access, certainty, location: code.at(call) });
        };
        // `Order.objects.filter(...)`
        if let Some((model, chain)) = code.text(function).split_once(".objects.") {
            let is_write = ["create", "bulk_", "update", "delete", "get_or_create"];
            let is_write = is_write.iter().any(|name| chain.rsplit('.').next().unwrap_or_default().starts_with(name));
            return add(vec![model.to_owned()], if is_write { LinkKind::Writes } else { LinkKind::Reads }, true);
        }
        let is_method = function.kind() == "attribute";
        let name = if is_method { code.field(function, "attribute") } else { code.text(function) };
        let receiver = code.field(function, "object").rsplit('.').next().unwrap_or_default().to_lowercase();
        let is_session = receiver.contains("session") || receiver == "db";
        // `select(Order)` and `session.get(Order, id)` name the model itself.
        let models_in = |argument: &Node| {
            let is_class = |name: &String| name.starts_with(char::is_uppercase);
            names(code, *argument).into_iter().filter(is_class).map(|name| vec![name]).collect::<Vec<_>>()
        };
        let access = match name {
            "select" | "select_from" | "join" | "outerjoin" | "query" | "get" | "get_one" => LinkKind::Reads,
            "insert" | "update" | "delete" => LinkKind::Writes,
            "add" | "merge" | "save" => LinkKind::Writes,
            _ => return,
        };
        let models: Vec<_> = arguments.iter().flat_map(models_in).collect();
        if !models.is_empty() {
            for names in models {
                add(names, access, true);
            }
        } else if matches!(name, "add" | "merge" | "delete") && is_method {
            // `session.add(order)` needs the model behind the variable.
            if let [object] = arguments.as_slice() {
                add(names_behind(code, *object), LinkKind::Writes, is_session);
            }
        } else if name == "save"
            && arguments.is_empty()
            && let Some(object) = function.child_by_field_name("object")
        {
            add(names_behind(code, object), LinkKind::Writes, true);
        }
    }

    /// The queries behind every use of a model.
    pub fn queries(&self) -> Vec<Query> {
        let found = self.uses.iter().filter_map(|found| {
            let table = found.names.iter().find_map(|name| self.table(name, 3))?;
            let (access, certainty) = (found.access, found.certainty);
            Some(Query { table: table.to_owned(), access, certainty, location: found.location.clone() })
        });
        found.collect()
    }

    fn table(&self, name: &str, steps: usize) -> Option<&str> {
        if let Some(table) = self.models.get(name) {
            return Some(table);
        }
        let steps = steps.checked_sub(1)?;
        self.aliases.get(name)?.iter().find_map(|name| self.table(name, steps))
    }

    /// What `include_router` calls put in front of the route that is declared at `location`.
    pub fn prefix(&self, location: &Location) -> String {
        let Some(router) = self.decorators.get(location) else { return String::new() };
        self.prefix_of(&location.file, router, &mut HashSet::new())
    }

    fn prefix_of<'a>(&'a self, file: &str, router: &str, seen: &mut HashSet<*const Mount>) -> String {
        let mount: Option<&'a Mount> = self.mounts.iter().find(|mount| {
            let target = self.resolve(&mount.file, &mount.child);
            target.is_some_and(|(target, name)| target == file && name == router)
        });
        let Some(mount) = mount.filter(|mount| seen.insert(std::ptr::from_ref(*mount))) else { return String::new() };
        let own: String = mount
            .prefix
            .iter()
            .map(|part| match part {
                Piece::Text(text) => text.as_str(),
                Piece::Name(name) => self.constants.get(name).and_then(Option::as_deref).unwrap_or_default(),
            })
            .collect();
        let (file, parent) =
            self.resolve(&mount.file, &mount.parent).unwrap_or((mount.file.clone(), mount.parent.clone()));
        self.prefix_of(&file, &parent, seen) + &own
    }

    /// The file and variable that `expression` in `file` refers to.
    /// The classes of this repo that the class at a location gets its fields from.
    pub fn bases(&self, class: &Location) -> Vec<Part> {
        let mut found: Vec<Part> = Vec::new();
        let start = self.classes.iter().find(|(_, known)| known.lines.location == *class);
        let mut open: Vec<_> = start.into_iter().collect();
        while let Some(((file, _), class)) = open.pop() {
            for parent in &class.parents {
                let Some(base) = self.resolve(file, parent).and_then(|key| self.classes.get_key_value(&key)) else {
                    continue;
                };
                if !found.contains(&base.1.lines) {
                    found.push(base.1.lines.clone());
                    open.push(base);
                }
            }
        }
        found
    }

    fn resolve(&self, file: &str, expression: &str) -> Option<(String, String)> {
        let (mut file, mut name) = match expression.rsplit_once('.') {
            Some((module, name)) => {
                let path = self.imports.get(&(file.to_owned(), module.to_owned()))?;
                (self.module(file, path)?, name.to_owned())
            }
            None => (file.to_owned(), expression.to_owned()),
        };
        // A package can pass on what it imports, so follow the name to where it is made.
        for _ in 0..MAX_STEPS {
            let Some(path) = self.imports.get(&(file.clone(), name.clone())) else { break };
            let (module, original) = path.rsplit_once('/')?;
            (file, name) = (self.module(&file, module)?, original.to_owned());
        }
        Some((file, name))
    }

    /// The file of a module. Import paths start at a folder that only the running app knows, so any folder can match.
    fn module(&self, from: &str, path: &str) -> Option<String> {
        let candidates = [format!("{path}.py"), format!("{path}/__init__.py")];
        if path.starts_with('/') {
            return candidates
                .iter()
                .map(|path| path.trim_start_matches('/'))
                .find(|path| self.files.contains(*path))
                .map(str::to_owned);
        }
        let shared = |file: &str| file.split('/').zip(from.split('/')).take_while(|(a, b)| a == b).count();
        let matches = |file: &&String| candidates.iter().any(|end| *file == end || file.ends_with(&format!("/{end}")));
        self.files.iter().filter(matches).max_by_key(|file| (shared(file), std::cmp::Reverse(file.as_str()))).cloned()
    }
}

fn parts(code: &Code, node: Node) -> Vec<Piece> {
    if !is_string(node) {
        return vec![Piece::Name(code.text(node).rsplit('.').next().unwrap_or_default().to_owned())];
    }
    children(node)
        .into_iter()
        .filter_map(|part| match part.kind() {
            "string_content" => Some(Piece::Text(code.text(part).to_owned())),
            "interpolation" => {
                Some(Piece::Name(code.field(part, "expression").rsplit('.').next().unwrap_or_default().to_owned()))
            }
            _ => None,
        })
        .collect()
}

/// The names in an expression that could tell what it holds, in order.
fn names(code: &Code, node: Node) -> Vec<String> {
    match node.kind() {
        "identifier" => vec![code.text(node).to_owned()],
        "attribute" => node.child_by_field_name("object").map(|object| names(code, object)).unwrap_or_default(),
        "keyword_argument" => node.child_by_field_name("value").map(|value| names(code, value)).unwrap_or_default(),
        "call" => {
            let Some(function) = node.child_by_field_name("function") else { return Vec::new() };
            let mut found = names(code, function);
            // `Order(...)` and `Order.parse(...)` make an Order, whatever goes into them.
            if found.first().is_some_and(|name| name.starts_with(char::is_uppercase)) {
                found.truncate(1);
                return found;
            }
            found.extend((function.kind() == "attribute").then(|| code.field(function, "attribute").to_owned()));
            found.extend(arguments(node).into_iter().flat_map(|argument| names(code, argument)));
            found
        }
        _ => children(node).into_iter().flat_map(|child| names(code, child)).collect(),
    }
}

/// The names in `object`, followed through the variables and parameters of the function around it.
fn names_behind(code: &Code, object: Node) -> Vec<String> {
    let mut function = object;
    while function.kind() != "function_definition" {
        let Some(parent) = function.parent() else { break };
        function = parent;
    }
    let mut bindings = HashMap::<&str, Vec<String>>::new();
    let mut pending = vec![function];
    while let Some(node) = pending.pop() {
        let (name, value) = match node.kind() {
            "typed_parameter" => (node.named_child(0), node.child_by_field_name("type")),
            "typed_default_parameter" => (node.child_by_field_name("name"), node.child_by_field_name("type")),
            "assignment" | "for_statement" => (node.child_by_field_name("left"), node.child_by_field_name("right")),
            _ => (None, None),
        };
        if let (Some(name), Some(value)) = (name, value) {
            bindings.entry(code.text(name)).or_default().extend(names(code, value));
        }
        pending.extend(children(node).into_iter().rev());
    }
    let mut found = Vec::new();
    let mut queue = VecDeque::from(names(code, object));
    while let Some(name) = queue.pop_front().filter(|_| found.len() < MAX_STEPS) {
        if !found.contains(&name) {
            queue.extend(bindings.get(name.as_str()).into_iter().flatten().cloned());
            found.push(name);
        }
    }
    found
}
