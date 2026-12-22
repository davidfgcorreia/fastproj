//! What source files say about tables, routes, pages and outgoing requests, before symbols are resolved.

use std::{path::Path, sync::LazyLock};

use anyhow::{Context, Result};
use regex::Regex;
use tree_sitter::{Node, Parser};

use crate::graph::{Certainty, LinkKind, Location};

/// Stands for an interpolated value inside a string literal.
const HOLE: char = '\0';

#[derive(Default)]
pub struct Facts {
    pub tables: Vec<Table>,
    pub queries: Vec<Query>,
    pub routes: Vec<Route>,
    pub requests: Vec<Request>,
    pub pages: Vec<Page>,
}

pub struct Table {
    pub name: String,
    pub location: Location,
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
    pub location: Location,
}

pub struct Url {
    pub expression: String,
    /// `None` when the path contains a runtime value or the host is an outside service.
    pub path: Option<String>,
    pub host_is_dynamic: bool,
}

pub struct Page {
    pub path: String,
    pub component: String,
    pub location: Location,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Sql,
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
            Language::Python => tree_sitter_python::LANGUAGE.into(),
            Language::Rust => tree_sitter_rust::LANGUAGE.into(),
            Language::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Language::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        };
        let mut parser = Parser::new();
        parser.set_language(&grammar)?;
        let tree = parser.parse(source, None).with_context(|| format!("parse {file}"))?;
        let code = Code { file, source };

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
                        self.read_page(&code, node);
                    }
                    Language::Sql => unreachable!("handled above"),
                }
                pending.extend(children(node).into_iter().rev());
            }
        }
        Ok(())
    }

    fn read_query(&mut self, code: &Code, node: Node) {
        static SQL_START: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)^\s*(select|insert|update|delete|with|create\s+table)\s").expect("valid pattern")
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
                r#"(?ix)\b(create\s+table(?:\s+if\s+not\s+exists)?|insert\s+(?:or\s+\w+\s+)?into|delete\s+from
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
                "create" => self.tables.push(Table { name, location }),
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
            self.requests.push(Request { method: Some(method), url: code.url(*url), location: code.at(call) });
        }
    }

    fn read_fetch(&mut self, code: &Code, node: Node) {
        if node.kind() != "call_expression" || code.field(node, "function") != "fetch" {
            return;
        }
        let arguments = arguments(node);
        let Some(url) = arguments.first().filter(|url| is_string(**url)) else { return };
        let method = match arguments.get(1) {
            None => Some("GET".to_owned()),
            Some(options) if options.kind() == "object" => code.method_option(*options),
            Some(_) => None,
        };
        self.requests.push(Request { method, url: code.url(*url), location: code.at(node) });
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

struct Code<'a> {
    file: &'a str,
    source: &'a str,
}

impl<'a> Code<'a> {
    fn at(&self, node: Node) -> Location {
        Location { file: self.file.to_owned(), line: node.start_position().row as u32 + 1 }
    }

    fn text(&self, node: Node) -> &'a str {
        &self.source[node.byte_range()]
    }

    /// The text of a field, or an empty string when the node has no such field.
    fn field(&self, node: Node, name: &str) -> &'a str {
        node.child_by_field_name(name).map_or("", |field| self.text(field))
    }

    /// The contents of a string literal, with each interpolated value replaced by `HOLE`.
    fn literal(&self, node: Node) -> String {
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
        let host_is_dynamic = text.starts_with(HOLE);
        let rest = text.trim_start_matches(HOLE);
        let (host, path) = match rest.split_once("://") {
            Some((_, rest)) => rest.split_at(rest.find('/').unwrap_or(rest.len())),
            None => ("", rest),
        };
        let name = host.split(':').next().unwrap_or_default();
        let is_outside = !matches!(name, "" | "localhost" | "127.0.0.1" | "0.0.0.0") && !name.contains(HOLE);
        let host_is_dynamic = host_is_dynamic || host.contains(HOLE);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        Url {
            expression: self.text(node).to_owned(),
            path: (!is_outside && path.starts_with('/') && !path.contains(HOLE)).then(|| path.to_owned()),
            host_is_dynamic,
        }
    }
}

fn children(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

fn arguments(call: Node) -> Vec<Node> {
    call.child_by_field_name("arguments").map(children).unwrap_or_default()
}

fn is_string(node: Node) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn requests(source: &str) -> Vec<(Option<String>, Option<String>, bool)> {
        let mut facts = Facts::default();
        facts.read("file", source, Language::Tsx).unwrap();
        facts.requests.into_iter().map(|r| (r.method, r.url.path, r.url.host_is_dynamic)).collect()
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
    fn prose_is_not_a_query() {
        let mut facts = Facts::default();
        let source = "def f():\n    \"\"\"SELECT rows FROM orders, nightly.\"\"\"\n    log(\"update orders is done elsewhere\")\n    \
                      log(\"Select one from orders\")\n    run(\"UPDATE orders SET a = 1\")\n";
        facts.read("file.py", source, Language::Python).unwrap();
        let found: Vec<_> = facts.queries.iter().map(|q| (q.location.line, q.access, q.certainty)).collect();
        assert_eq!(found, [(4, LinkKind::Reads, Certainty::Guessed), (5, LinkKind::Writes, Certainty::Proven)]);
    }
}
