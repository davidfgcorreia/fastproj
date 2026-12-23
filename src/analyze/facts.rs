//! What source files say about tables, routes, pages and outgoing requests, before symbols are resolved.

use std::{collections::HashMap, path::Path, sync::LazyLock};

use anyhow::{Context, Result};
use regex::Regex;
use tree_sitter::{Node, Parser};

use super::{bundles::Bundles, orm::Orm, python::Python, symbols::Symbol};
use crate::graph::{Certainty, LinkKind, Location};

/// Stands for an interpolated value inside a string literal.
pub const HOLE: char = '\0';

#[derive(Default)]
pub struct Facts {
    pub tables: Vec<Table>,
    pub queries: Vec<Query>,
    pub routes: Vec<Route>,
    pub requests: Vec<Request>,
    pub pages: Vec<Page>,
    /// Components in tags, such as `<Total />`.
    pub tags: Vec<Tag>,
    /// Names that are handed on, as in `<Table columns={columns} />` and `useTable({ columns })`.
    pub handed_on: Vec<Mention>,
    pub python: Python,
    pub orm: Orm,
    pub bundles: Bundles,
    /// Functions around `fetch`, by name. `None` when functions with the same name differ.
    pub helpers: HashMap<String, Option<Helper>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Definition {
    /// Code or a schema file that says what the table looks like now.
    Model,
    /// `CREATE TABLE`, often in a migration that is never edited again.
    Created,
    /// `ALTER TABLE`. Says nothing about where the table comes from.
    Altered,
}

pub struct Table {
    pub name: String,
    pub definition: Definition,
    pub location: Location,
    /// The last line of the definition.
    pub end: u32,
}

pub struct Query {
    pub table: String,
    /// `Reads` or `Writes`.
    pub access: LinkKind,
    pub certainty: Certainty,
    pub location: Location,
}

pub struct Route {
    pub method: String,
    pub path: String,
    pub handler: String,
    pub location: Location,
}

pub struct Request {
    /// `None` when the method is only known at runtime.
    pub method: Option<String>,
    pub url: Url,
    /// The request goes through a client that can put a base path in front of the path.
    pub has_base: bool,
    /// The function that is told the path and the method, when it is not a known one.
    pub helper: Option<String>,
    pub location: Location,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Helper {
    /// Requests exactly the path it is given.
    ThisApp,
    /// Puts the address of another service in front.
    Elsewhere,
}

pub struct Url {
    pub expression: String,
    /// A segment that is only known at runtime is a single `HOLE`.
    /// `None` when a runtime value is only part of a segment, or the host is an outside service.
    pub path: Option<String>,
    /// The host, or the end of the path, is only known at runtime.
    pub is_partial: bool,
}

pub struct Page {
    pub path: String,
    pub component: String,
    pub location: Location,
}

pub struct Mention {
    pub name: String,
    pub location: Location,
}

pub struct Tag {
    pub name: String,
    pub location: Location,
    /// Inside of a tag such as `<Modal>`, which shows nothing until it is opened.
    pub in_dialog: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Sql,
    Prisma,
    Python,
    Rust,
    TypeScript,
    /// Also parses plain JavaScript.
    Tsx,
}

impl Language {
    pub fn of(file: &str) -> Option<Self> {
        Some(match Path::new(file).extension()?.to_str()? {
            "sql" => Self::Sql,
            "prisma" => Self::Prisma,
            "py" => Self::Python,
            "rs" => Self::Rust,
            "ts" | "mts" | "cts" => Self::TypeScript,
            "tsx" | "jsx" | "js" | "mjs" | "cjs" => Self::Tsx,
            _ => return None,
        })
    }
}

impl Facts {
    pub fn read(&mut self, file: &str, source: &str, language: Language) -> Result<()> {
        let grammar = match language {
            Language::Sql => {
                self.read_sql(source, Certainty::Proven, |offset| Location {
                    file: file.to_owned(),
                    line: 1 + source[..offset].matches('\n').count() as u32,
                });
                return Ok(());
            }
            Language::Prisma => {
                self.orm.read_prisma(file, source, &mut self.tables);
                return Ok(());
            }
            Language::Python => tree_sitter_python::LANGUAGE.into(),
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        };
        let mut parser = Parser::new();
        parser.set_language(&grammar)?;
        let tree = parser.parse(source, None).with_context(|| format!("parse {file}"))?;
        let code = Code { file, source };

        if language == Language::Python {
            self.python.add_file(file);
        }
        let mut pending = vec![tree.root_node()];
        while let Some(node) = pending.pop() {
            if is_string(node) {
                self.read_query(&code, node);
            } else {
                match language {
                    Language::Python => self.read_python(&code, node),
                    Language::Rust => self.read_rust(&code, node),
                    Language::TypeScript | Language::Tsx => {
                        self.read_fetch(&code, node);
                        self.read_client_request(&code, node);
                        self.read_helper(&code, node);
                        self.read_page(&code, node);
                        self.read_mention(&code, node);
                        self.orm.read(&code, node, &mut self.tables);
                        self.bundles.read(&code, node);
                    }
                    Language::Sql | Language::Prisma => unreachable!("handled above"),
                }
                pending.extend(children(node).into_iter().rev());
            }
        }
        Ok(())
    }

    /// The first `<name>` in the code of a symbol, and rather one that shows at once.
    pub fn tag_in(&self, symbol: &Symbol, name: &str) -> Option<&Tag> {
        let is_there = |tag: &&Tag| {
            tag.name == name
                && tag.location.file == symbol.file
                && (symbol.start..=symbol.end).contains(&tag.location.line)
        };
        self.tags.iter().filter(is_there).min_by_key(|tag| (tag.in_dialog, tag.location.line))
    }

    fn read_query(&mut self, code: &Code, node: Node) {
        static SQL_START: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^(?:\s|--[^\n]*\n)*(select|insert|update|delete|with|create\s+table|alter\s+table)\s")
                .expect("valid pattern")
        });
        // A string that stands alone is a Python docstring.
        if node.parent().is_some_and(|parent| parent.kind() == "expression_statement") {
            return;
        }
        let text = code.literal(node);
        if let Some(verb) = SQL_START.captures(&text).map(|start| start[1].to_owned()) {
            // "Select an item from orders" reads like SQL, but people write queries as SELECT or select.
            let is_sentence = verb.starts_with(char::is_uppercase) && verb.contains(char::is_lowercase);
            let certainty = if is_sentence { Certainty::Guessed } else { Certainty::Proven };
            self.read_sql(&text, certainty, |_| code.at(node));
        }
    }

    fn read_sql(&mut self, sql: &str, certainty: Certainty, at: impl Fn(usize) -> Location) {
        static IGNORED: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?s)--[^\n]*|/\*.*?\*/|'(?:[^']|'')*'").expect("valid pattern"));
        // `for update` and `do update` are listed so that they are not read as an UPDATE statement.
        static CLAUSE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r#"(?ix)\b(create\s+table(?:\s+if\s+not\s+exists)?|alter\s+table(?:\s+if\s+exists)?(?:\s+only)?|insert\s+(?:or\s+\w+\s+)?into|delete\s+from
                   |for\s+update|do\s+update|update|from|join)
                   \s+["`\[]?(?:\w+["`\]]?\.["`\[]?)?(\w+)["`\]]?(\s+(?:(?:as\s+)?\w+\s+)?set\b)?"#,
            )
            .expect("valid pattern")
        });
        // Blanks keep every offset valid.
        let code = IGNORED.replace_all(sql, |found: &regex::Captures| {
            found[0].bytes().map(|byte| if byte == b'\n' { '\n' } else { ' ' }).collect::<String>()
        });
        for clause in CLAUSE.captures_iter(&code) {
            let location = at(clause.get(0).expect("group 0 always matches").start());
            let name = clause[2].to_owned();
            let verb = clause[1].split_whitespace().next().unwrap_or_default().to_lowercase();
            match verb.as_str() {
                "create" | "alter" => {
                    let start = clause.get(0).expect("group 0 always matches").start();
                    let length = code[start..].find(';').unwrap_or(code.len() - start);
                    let end = location.line + code[start..start + length].trim_end().matches('\n').count() as u32;
                    let definition = if verb == "create" { Definition::Created } else { Definition::Altered };
                    self.tables.push(Table { name, definition, location, end });
                }
                "update" if clause.get(3).is_none() => {}
                "insert" | "delete" | "update" => {
                    self.queries.push(Query { table: name, access: LinkKind::Writes, certainty, location });
                }
                "from" | "join" => {
                    self.queries.push(Query { table: name, access: LinkKind::Reads, certainty, location })
                }
                _ => {}
            }
        }
    }

    fn read_python(&mut self, code: &Code, node: Node) {
        self.python.read(code, node, &mut self.tables);
        if node.kind() != "call" {
            return;
        }
        let callee = code.field(node, "function");
        if let Some(("httpx" | "requests", name)) = callee.rsplit_once('.') {
            self.read_request(code, node, name);
        }
    }

    fn read_rust(&mut self, code: &Code, node: Node) {
        if node.kind() != "call_expression" {
            return;
        }
        let Some(callee) = node.child_by_field_name("function") else { return };
        if let Some(("reqwest" | "reqwest::blocking", name)) = code.text(callee).rsplit_once("::") {
            self.read_request(code, node, name);
        }
        if code.field(callee, "field") != "route" {
            return;
        }
        let arguments = arguments(node);
        let [path, handlers, ..] = arguments.as_slice() else { return };
        if !is_string(*path) {
            return;
        }
        // `get(list).post(create)` nests from the last method to the first.
        let mut next = Some(*handlers);
        while let Some(call) = next.filter(|call| call.kind() == "call_expression") {
            let Some(callee) = call.child_by_field_name("function") else { break };
            let is_chained = callee.kind() == "field_expression";
            let name = if is_chained { code.field(callee, "field") } else { code.text(callee) };
            if let (Some(method), Some(handler)) = (http_method(last_segment(name)), self::arguments(call).first()) {
                self.routes.push(Route {
                    method,
                    path: code.literal(*path),
                    handler: last_segment(code.text(*handler)).to_owned(),
                    location: code.at(*path),
                });
            }
            next = if is_chained { callee.child_by_field_name("value") } else { None };
        }
    }

    fn read_request(&mut self, code: &Code, call: Node, name: &str) {
        let arguments = arguments(call);
        if let (Some(method), Some(url)) = (http_method(name), arguments.first().filter(|url| is_string(**url))) {
            self.requests.push(Request {
                method: Some(method),
                url: code.url(*url),
                has_base: false,
                helper: None,
                location: code.at(call),
            });
        }
    }

    /// Reads `fetch(url, options)`, `useSWR(url)` and helpers such as `send("/path", { method: "POST" })`.
    fn read_fetch(&mut self, code: &Code, node: Node) {
        if node.kind() != "call_expression" {
            return;
        }
        let arguments = arguments(node);
        let Some(url) = arguments.first() else { return };
        let options = arguments.get(1).filter(|options| options.kind() == "object");
        let function = code.field(node, "function");
        let mut helper = None;
        if function == "fetch" && !is_string(*url) {
            return self.read_chosen_fetch(code, node, *url, arguments.get(1).copied());
        }
        let method = match function {
            "fetch" => match arguments.get(1) {
                None => Some("GET".to_owned()),
                Some(_) => options.and_then(|options| code.method_option(*options)),
            },
            "useSWR" | "useSWRImmutable" | "useSWRInfinite" => Some("GET".to_owned()),
            "useSWRMutation" => None,
            _ => {
                let method = options.and_then(|options| code.entry(*options, "method")).map(|it| code.literal(it));
                let Some(method) = method.filter(|method| http_method(&method.to_lowercase()).is_some()) else {
                    return;
                };
                static LOG: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new(r"(?i)(^|\.)(console|log|logger)\.\w+$").expect("valid pattern"));
                if LOG.is_match(function) {
                    return;
                }
                // `partner.send` is not the function `send` of this app, so it stays a guess.
                helper = Some(function.to_owned());
                Some(method.to_uppercase())
            }
        };
        for url in possible_strings(*url) {
            // The key of a cache and the first argument of a helper can be any text.
            if function == "fetch" || code.literal(url).starts_with('/') {
                self.requests.push(Request {
                    method: method.clone(),
                    url: code.url(url),
                    has_base: false,
                    helper: helper.clone(),
                    location: code.at(node),
                });
            }
        }
    }

    /// Reads a `fetch` whose address was put together before, such as `fetch(endpoint.url, { method: endpoint.method })`.
    fn read_chosen_fetch(&mut self, code: &Code, call: Node, url: Node, options: Option<Node>) {
        let method_of = |chosen: &Conditions| -> Option<String> {
            let Some(options) = options else { return Some("GET".to_owned()) };
            if options.kind() != "object" {
                return None;
            }
            code.method_option(options).or_else(|| {
                let entry = children(options).into_iter().find(|it| code.field(*it, "key") == "method")?;
                let value = entry.child_by_field_name("value")?;
                let mut found: Vec<_> = outcomes(code, value, 0)
                    .into_iter()
                    .filter(|(conditions, method)| is_string(*method) && can_both_be(conditions, chosen))
                    .map(|(_, method)| code.literal(method).to_uppercase())
                    .collect();
                found.dedup();
                found.pop().filter(|method| found.is_empty() && http_method(&method.to_lowercase()).is_some())
            })
        };
        for (conditions, url) in outcomes(code, url, 0) {
            if is_string(url) {
                self.requests.push(Request {
                    method: method_of(&conditions),
                    url: code.url(url),
                    has_base: false,
                    helper: None,
                    location: code.at(call),
                });
            }
        }
    }

    /// Reads `function send(path, options) { return fetch(path, options) }`.
    fn read_helper(&mut self, code: &Code, node: Node) {
        let function = match node.kind() {
            "function_declaration" => node,
            "variable_declarator" => match node.child_by_field_name("value") {
                Some(value) if matches!(value.kind(), "arrow_function" | "function_expression") => value,
                _ => return,
            },
            _ => return,
        };
        let first = function.child_by_field_name("parameters").and_then(|parameters| parameters.named_child(0));
        let Some(first) = first.and_then(|first| first.child_by_field_name("pattern")) else { return };
        let mut pending: Vec<_> = function.child_by_field_name("body").into_iter().collect();
        while let Some(part) = pending.pop() {
            if part.kind() == "call_expression"
                && code.field(part, "function") == "fetch"
                && let Some(url) = arguments(part).first()
            {
                let text = code.text(*url);
                let kind = if text == code.text(first) {
                    (!is_changed(code, function, text)).then_some(Helper::ThisApp)
                } else if text.contains("://") {
                    where_to(text)
                } else {
                    continue;
                };
                let known = self.helpers.entry(code.field(node, "name").to_owned()).or_insert(kind);
                if *known != kind {
                    *known = None;
                }
            }
            pending.extend(children(part));
        }
    }

    /// Reads `api.get("/path")`, `client.get({ url: "/path" })` and `request({ url: "/path", method: "GET" })`.
    fn read_client_request(&mut self, code: &Code, node: Node) {
        static CLIENT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)(axios|api|client|http|ky|request|instance)$").expect("valid pattern"));
        let Some(function) = node.child_by_field_name("function").filter(|_| node.kind() == "call_expression") else {
            return;
        };
        let arguments = arguments(node);
        let entry = |name: &str| {
            arguments.iter().filter(|it| it.kind() == "object").find_map(|object| code.entry(*object, name))
        };
        let property = http_method(code.field(function, "property"));
        let receiver = code.field(function, "object").trim_end_matches("()");
        let path = arguments.first().copied().filter(|path| is_string(*path) && CLIENT.is_match(receiver));
        // A server declares its routes in the same way, but passes a function.
        let is_route =
            arguments.iter().any(|argument| matches!(argument.kind(), "arrow_function" | "function_expression"));
        let method = property.clone().or_else(|| entry("method").map(|method| code.literal(method).to_uppercase()));
        let url = entry("url").or(path.filter(|_| property.is_some() && !is_route));
        if let (Some(method), Some(url)) = (method, url) {
            let url = code.url(url);
            self.requests.push(Request {
                method: Some(method),
                url,
                has_base: true,
                helper: None,
                location: code.at(node),
            });
        }
    }

    fn read_mention(&mut self, code: &Code, node: Node) {
        let mention = |name: &str| Mention { name: name.to_owned(), location: code.at(node) };
        match node.kind() {
            "jsx_self_closing_element" | "jsx_opening_element" => {
                let name = code.field(node, "name");
                if name.starts_with(char::is_uppercase) && !name.contains('.') {
                    self.tags.push(Tag {
                        name: name.to_owned(),
                        location: code.at(node),
                        in_dialog: is_in_dialog(code, node),
                    });
                }
            }
            "shorthand_property_identifier" => self.handed_on.push(mention(code.text(node))),
            "identifier" => {
                let is_handed_on = node.parent().is_some_and(|parent| match parent.kind() {
                    "jsx_expression" | "arguments" => true,
                    "pair" => parent.child_by_field_name("value") == Some(node),
                    _ => false,
                });
                if is_handed_on {
                    self.handed_on.push(mention(code.text(node)));
                }
            }
            _ => {}
        }
    }

    /// Reads `"/path": Component` entries, `{ path, element }` objects and `<Route path element>` tags.
    fn read_page(&mut self, code: &Code, node: Node) {
        let (path, component) = match node.kind() {
            "pair" => {
                let value = node.child_by_field_name("value").filter(|value| value.kind() == "identifier");
                (node.child_by_field_name("key"), value)
            }
            "object" => {
                let value = |names: &[&str]| {
                    children(node)
                        .into_iter()
                        .find(|pair| pair.kind() == "pair" && names.contains(&code.field(*pair, "key")))
                        .and_then(|pair| pair.child_by_field_name("value"))
                };
                (value(&["path"]), value(&["element", "component", "Component"]))
            }
            "jsx_self_closing_element" | "jsx_opening_element" if code.field(node, "name") == "Route" => {
                let value = |names: &[&str]| {
                    children(node)
                        .into_iter()
                        .find(|child| {
                            child.kind() == "jsx_attribute"
                                && child.named_child(0).is_some_and(|name| names.contains(&code.text(name)))
                        })
                        .and_then(|attribute| attribute.named_child(1))
                };
                (value(&["path"]), value(&["element", "component", "Component"]))
            }
            _ => return,
        };
        let (Some(path), Some(component)) = (path.filter(|path| is_string(*path)), component) else { return };
        let path = code.literal(path);
        let component: String = code
            .text(component)
            .trim_start_matches(['{', '<', ' '])
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if path.starts_with('/') && !path.contains(HOLE) && component.starts_with(char::is_uppercase) {
            self.pages.push(Page { path, component, location: code.at(node) });
        }
    }
}

pub struct Code<'a> {
    pub file: &'a str,
    pub source: &'a str,
}

impl<'a> Code<'a> {
    pub fn at(&self, node: Node) -> Location {
        Location { file: self.file.to_owned(), line: node.start_position().row as u32 + 1 }
    }

    pub fn text(&self, node: Node) -> &'a str {
        &self.source[node.byte_range()]
    }

    /// The text of a field, or an empty string when the node has no such field.
    pub fn field(&self, node: Node, name: &str) -> &'a str {
        node.child_by_field_name(name).map_or("", |field| self.text(field))
    }

    /// The contents of a string literal, with each interpolated value replaced by `HOLE`.
    pub fn literal(&self, node: Node) -> String {
        if node.kind() == "concatenated_string" {
            return children(node).into_iter().map(|part| self.literal(part)).collect();
        }
        let mut text = String::new();
        let mut cursor = node.start_byte();
        for part in children(node) {
            if matches!(part.kind(), "interpolation" | "template_substitution") {
                text.push_str(&self.source[cursor..part.start_byte()]);
                text.push(HOLE);
                cursor = part.end_byte();
            }
        }
        text.push_str(&self.source[cursor..node.end_byte()]);
        text.trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '#')
            .trim_end_matches('#')
            .trim_matches(['"', '\'', '`'])
            .to_owned()
    }

    /// The text that an object has for `name`.
    fn entry<'t>(&self, object: Node<'t>, name: &str) -> Option<Node<'t>> {
        let entry = children(object).into_iter().find(|entry| self.field(*entry, "key") == name)?;
        entry.child_by_field_name("value").filter(|value| is_string(*value))
    }

    /// The `method` of a `fetch` options object, or `None` when a variable or a spread decides it.
    fn method_option(&self, options: Node) -> Option<String> {
        let entries = children(options);
        let is_open = |entry: &Node| {
            entry.kind() == "spread_element"
                || (entry.kind() == "shorthand_property_identifier" && self.text(*entry) == "method")
        };
        if entries.iter().any(is_open) {
            return None;
        }
        match entries.iter().find(|entry| self.field(**entry, "key").trim_matches(['"', '\'']) == "method") {
            None => Some("GET".to_owned()),
            Some(entry) => {
                let value = entry.child_by_field_name("value").filter(|value| is_string(*value))?;
                Some(self.literal(value).to_uppercase()).filter(|method| !method.contains(HOLE))
            }
        }
    }

    fn url(&self, node: Node) -> Url {
        let text = self.literal(node);
        let is_partial = text.starts_with(HOLE);
        let rest = text.trim_start_matches(HOLE);
        let (host, path) = match rest.split_once("://") {
            Some((_, rest)) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
            None => ("", rest),
        };
        let name = host.split(':').next().unwrap_or_default();
        let is_outside = !matches!(name, "" | "localhost" | "127.0.0.1" | "0.0.0.0") && !name.contains(HOLE);
        let is_partial = is_partial || host.contains(HOLE);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        // In `/logs${query}` the value is most likely what follows the `?`.
        let (path, has_open_end) = match path.strip_suffix(HOLE).filter(|path| !path.ends_with('/')) {
            Some(start) if !start.is_empty() => (start, true),
            _ => (path, false),
        };
        let is_known = path.starts_with('/') && path.split('/').all(|part| part == "\0" || !part.contains(HOLE));
        Url {
            expression: self.text(node).to_owned(),
            path: (!is_outside && is_known).then(|| path.to_owned()),
            is_partial: is_partial || has_open_end,
        }
    }
}

/// Whether the function puts something else in this variable.
fn is_changed(code: &Code, function: Node, name: &str) -> bool {
    let mut pending = vec![function];
    while let Some(node) = pending.pop() {
        let is_assignment = matches!(node.kind(), "assignment_expression" | "augmented_assignment_expression");
        if is_assignment && code.field(node, "left") == name {
            return true;
        }
        pending.extend(children(node));
    }
    false
}

/// Which service an address with a host belongs to. `None` when only the running app knows.
fn where_to(address: &str) -> Option<Helper> {
    static HOST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"://([\w.-]*)").expect("valid pattern"));
    // The other choice is often this app itself, for example during development.
    if ["??", "||", " ? "].iter().any(|choice| address.contains(choice)) {
        return None;
    }
    let host = HOST.captures(address)?.get(1)?.as_str();
    match host {
        "" => None,
        "localhost" | "127.0.0.1" | "0.0.0.0" => Some(Helper::ThisApp),
        _ => Some(Helper::Elsewhere),
    }
}

pub fn children(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

pub fn arguments(call: Node) -> Vec<Node> {
    call.child_by_field_name("arguments").map(children).unwrap_or_default()
}

/// The strings an expression can turn out to be, such as both ends of `a ? "/x" : "/y"`.
fn possible_strings(node: Node) -> Vec<Node> {
    if is_string(node) {
        return vec![node];
    }
    let parts: &[&str] = match node.kind() {
        "binary_expression" => &["left", "right"],
        "ternary_expression" => &["consequence", "alternative"],
        "arrow_function" => &["body"],
        // The first part of a key such as `[url, token]`.
        "parenthesized_expression" | "as_expression" | "array" => {
            return node.named_child(0).map(possible_strings).unwrap_or_default();
        }
        _ => return Vec::new(),
    };
    parts.iter().filter_map(|part| node.child_by_field_name(part)).flat_map(possible_strings).collect()
}

/// What each `condition ? a : b` on the way was, by the text of the condition.
type Conditions<'a> = Vec<(&'a str, bool)>;

/// Whether one run of the code can take both ways.
fn can_both_be(one: &Conditions, other: &Conditions) -> bool {
    one.iter().all(|(condition, was)| other.iter().all(|(known, is)| condition != known || was == is))
}

/// A name can stand for a name that stands for a name.
const MOST_NAMES: usize = 4;

/// The strings and objects an expression can turn out to be. Follows constants and entries of objects in the same file.
fn outcomes<'t, 'a>(code: &Code<'a>, node: Node<'t>, depth: usize) -> Vec<(Conditions<'a>, Node<'t>)> {
    if is_string(node) || node.kind() == "object" {
        return vec![(Vec::new(), node)];
    }
    let part = |name: &str| node.child_by_field_name(name);
    let of = |part: Option<Node<'t>>| part.map(|part| outcomes(code, part, depth)).unwrap_or_default();
    match node.kind() {
        "parenthesized_expression" | "as_expression" | "satisfies_expression" | "non_null_expression" => {
            of(node.named_child(0))
        }
        "binary_expression" => [of(part("left")), of(part("right"))].concat(),
        "ternary_expression" => {
            let condition = code.field(node, "condition");
            let when = |name: &str, is: bool| {
                of(part(name)).into_iter().map(move |(mut conditions, node)| {
                    conditions.push((condition, is));
                    (conditions, node)
                })
            };
            when("consequence", true).chain(when("alternative", false)).collect()
        }
        "identifier" if depth < MOST_NAMES => {
            constant(code, node).map(|value| outcomes(code, value, depth + 1)).unwrap_or_default()
        }
        "member_expression" if depth < MOST_NAMES => {
            let name = code.field(node, "property");
            let mut found = Vec::new();
            for (conditions, object) in of(part("object")).into_iter().filter(|(_, it)| it.kind() == "object") {
                let entry = children(object).into_iter().find(|entry| code.field(*entry, "key") == name);
                let Some(value) = entry.and_then(|entry| entry.child_by_field_name("value")) else { continue };
                for (more, value) in outcomes(code, value, depth + 1) {
                    found.push(([conditions.clone(), more].concat(), value));
                }
            }
            found
        }
        _ => Vec::new(),
    }
}

/// Whether a pattern, such as `{ url, ...rest }`, gives a value to this name.
fn names(code: &Code, pattern: Node, name: &str) -> bool {
    let is_name = matches!(pattern.kind(), "identifier" | "shorthand_property_identifier_pattern");
    (is_name && code.text(pattern) == name) || children(pattern).into_iter().any(|part| names(code, part, name))
}

/// The value of the `const` that a name stands for. `None` for what can change or comes from outside.
fn constant<'t>(code: &Code, name: Node<'t>) -> Option<Node<'t>> {
    let text = code.text(name);
    let mut scope = name.parent();
    while let Some(node) = scope {
        // A parameter or a loop variable of this name hides a constant further out.
        let hiding = ["parameters", "parameter", "left"].iter().filter_map(|field| node.child_by_field_name(field));
        if hiding.into_iter().any(|part| node.kind() != "assignment_expression" && names(code, part, text)) {
            return None;
        }
        for statement in children(node) {
            let statement = if statement.kind() == "export_statement" {
                statement.child_by_field_name("declaration").unwrap_or(statement)
            } else {
                statement
            };
            if !matches!(statement.kind(), "lexical_declaration" | "variable_declaration") {
                continue;
            }
            let declares = |it: &Node| it.child_by_field_name("name").is_some_and(|name| names(code, name, text));
            let Some(found) = children(statement).into_iter().find(declares) else { continue };
            // What is taken out of an object is not known here.
            let is_constant = code.field(statement, "kind") == "const" && code.field(found, "name") == text;
            return found.child_by_field_name("value").filter(|_| is_constant);
        }
        scope = node.parent();
    }
    None
}

pub fn is_string(node: Node) -> bool {
    matches!(
        node.kind(),
        "string" | "template_string" | "concatenated_string" | "string_literal" | "raw_string_literal"
    )
}

fn last_segment(path: &str) -> &str {
    path.rsplit("::").next().unwrap_or(path)
}

fn http_method(name: &str) -> Option<String> {
    matches!(name, "get" | "post" | "put" | "patch" | "delete").then(|| name.to_uppercase())
}

/// Whether a tag is between the start and the end of a dialog. The tag of the dialog itself is not.
fn is_in_dialog(code: &Code, tag: Node) -> bool {
    static DIALOG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("(Modal|Dialog|Sheet|Drawer)(Content)?$").expect("valid pattern"));
    // An opening tag lies in its own element.
    let own = if tag.kind() == "jsx_opening_element" { tag.parent() } else { Some(tag) };
    let above = std::iter::successors(own.and_then(|own| own.parent()), |node| node.parent());
    above
        .filter(|node| node.kind() == "jsx_element")
        .filter_map(|element| element.child_by_field_name("open_tag"))
        .any(|open| DIALOG.is_match(code.field(open, "name")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn requests(source: &str) -> Vec<(Option<String>, Option<String>, bool)> {
        let mut facts = Facts::default();
        facts.read("file", source, Language::Tsx).unwrap();
        facts.requests.into_iter().map(|r| (r.method, r.url.path, r.url.is_partial)).collect()
    }

    #[test]
    fn a_request_to_an_outside_service_has_no_local_path() {
        assert_eq!(requests(r#"fetch("https://api.stripe.com/quote")"#), [(Some("GET".into()), None, false)]);
        assert_eq!(
            requests(r#"fetch("http://localhost:3000/quote")"#),
            [(Some("GET".into()), Some("/quote".into()), false)]
        );
    }

    #[test]
    fn a_request_keeps_its_method_and_notes_a_runtime_host() {
        let source = r#"fetch(`${BASE}/orders?x=1`, { method: "post" })"#;
        assert_eq!(requests(source), [(Some("POST".into()), Some("/orders".into()), true)]);
    }

    #[test]
    fn upserts_and_row_locks_are_not_extra_updates() {
        let mut facts = Facts::default();
        let sql =
            "INSERT INTO a VALUES (1) ON CONFLICT DO UPDATE SET x = 1; SELECT 1 FROM b FOR UPDATE; DELETE FROM c;";
        facts.read("file.sql", sql, Language::Sql).unwrap();
        let found: Vec<_> = facts.queries.iter().map(|q| (q.table.as_str(), q.access)).collect();
        assert_eq!(found, [("a", LinkKind::Writes), ("b", LinkKind::Reads), ("c", LinkKind::Writes)]);
    }
    #[test]
    fn a_method_from_a_variable_is_unknown() {
        for options in ["{ method }", "{ method: verb }", "{ ...options }", "options"] {
            let found = requests(&format!(r#"fetch("/orders", {options})"#));
            assert_eq!(found, [(None, Some("/orders".into()), false)], "{options}");
        }
    }

    #[test]
    fn an_address_that_was_chosen_before_keeps_its_own_method() {
        let known = |source: &str| -> Vec<_> {
            requests(source).into_iter().map(|(method, path, _)| (method.unwrap_or_default(), path.unwrap())).collect()
        };
        let both = [("PATCH".to_owned(), "/links/\0".to_owned()), ("POST".to_owned(), "/links".to_owned())];
        let objects = r#"function save(id) {
            const to = id ? { method: "PATCH", url: `/links/${id}` } : { method: "POST", url: "/links" };
            return () => fetch(to.url, { method: to.method });
        }"#;
        assert_eq!(known(objects), both);
        let names = r#"function save(id) {
            const url = id ? `/links/${id}` : "/links";
            const method = id ? "PATCH" : "POST";
            fetch(url, { method: method });
        }"#;
        assert_eq!(known(names), both);
        let unlike =
            r#"const url = a ? "/x" : "/y"; const method = b ? "PUT" : "POST"; fetch(url, { method: method });"#;
        assert_eq!(known(unlike), [("".to_owned(), "/x".to_owned()), ("".to_owned(), "/y".to_owned())]);
        assert!(known(r#"let url = "/x"; url = other(); fetch(url);"#).is_empty());
        assert!(known(r#"const url = "/x"; const send = (url) => fetch(url);"#).is_empty());
        assert!(known(r#"const url = "/x"; function f(to) { const { url } = to; fetch(url); }"#).is_empty());
        assert!(known(r#"const url = "/x"; function f(all) { for (const url of all) fetch(url); }"#).is_empty());
    }

    #[test]
    fn requests_through_a_client_are_found_and_server_routes_are_not() {
        let source = r#"
            (options?.client ?? client).get<A, B>({ url: "/items/{id}", ...options });
            api.delete(`/items/${id}`);
            request(config, { method: "POST", url: "/items" });
            api.get("/items", (request, reply) => {});
            cache.get("/items");
        "#;
        let found: Vec<_> =
            requests(source).into_iter().map(|(method, path, _)| (method.unwrap(), path.unwrap())).collect();
        let expected = [("GET", "/items/{id}"), ("DELETE", "/items/\0"), ("POST", "/items")];
        assert_eq!(found, expected.map(|(method, path)| (method.to_owned(), path.to_owned())));
    }

    #[test]
    fn prose_is_not_a_query() {
        let mut facts = Facts::default();
        let source = "def f():\n    \"\"\"SELECT rows FROM orders, nightly.\"\"\"\n    log(\"update orders is done elsewhere\")\n    \
                      log(\"Select one from orders\")\n    run(\"UPDATE orders SET a = 1\")\n";
        facts.read("file.py", source, Language::Python).unwrap();
        let found: Vec<_> = facts.queries.iter().map(|q| (q.location.line, q.access, q.certainty)).collect();
        assert_eq!(found, [(4, LinkKind::Reads, Certainty::Guessed), (5, LinkKind::Writes, Certainty::Proven)]);
    }
}
