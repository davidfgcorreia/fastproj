//! Tables and queries of the TypeScript database libraries Prisma, Drizzle and Supabase.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;
use tree_sitter::Node;

use super::facts::{Code, Query, Table, arguments, is_string};
use crate::graph::{Certainty, LinkKind, Location};

#[derive(Default)]
pub struct Orm {
    /// The name that code uses for a table, such as `noteTag`, and the name of the table.
    models: HashMap<String, String>,
    uses: Vec<Use>,
}

struct Use {
    name: String,
    /// The code names the table itself, not a model of it.
    is_table: bool,
    access: LinkKind,
    certainty: Certainty,
    location: Location,
}

impl Orm {
    pub fn read_prisma(&mut self, file: &str, source: &str, tables: &mut Vec<Table>) {
        static MODEL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?ms)^model\s+(\w+)\s*\{(.*?)^\}").expect("valid pattern"));
        static NAME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r#"(?m)^\s*@@map\(\s*(?:name:\s*)?"([^"]+)""#).expect("valid pattern"));
        for model in MODEL.captures_iter(source) {
            let whole = model.get(0).expect("group 0 always matches");
            let line = |offset: usize| 1 + source[..offset].matches('\n').count() as u32;
            let name = NAME.captures(&model[2]).map_or(&model[1], |name| name.get(1).expect("not optional").as_str());
            let mut letters = model[1].chars();
            let accessor = letters.next().into_iter().flat_map(char::to_lowercase).chain(letters).collect();
            self.models.insert(accessor, name.to_owned());
            tables.push(Table {
                name: name.to_owned(),
                location: Location { file: file.to_owned(), line: line(whole.start()) },
                end: line(whole.end()),
            });
        }
    }

    pub fn read(&mut self, code: &Code, node: Node, tables: &mut Vec<Table>) {
        match node.kind() {
            "variable_declarator" => self.read_definition(code, node, tables),
            "call_expression" => {
                self.uses.extend(query(code, node));
            }
            _ => {}
        }
    }

    /// Reads `const users = pgTable("users", { ... })`.
    fn read_definition(&mut self, code: &Code, node: Node, tables: &mut Vec<Table>) {
        let Some(call) = node.child_by_field_name("value").filter(|value| value.kind() == "call_expression") else {
            return;
        };
        let is_table =
            matches!(code.field(call, "function"), "pgTable" | "mysqlTable" | "sqliteTable" | "singlestoreTable");
        let Some(name) = arguments(call).first().copied().filter(|name| is_table && is_string(*name)) else { return };
        let name = code.literal(name);
        self.models.insert(code.field(node, "name").to_owned(), name.clone());
        tables.push(Table { name, location: code.at(node), end: node.end_position().row as u32 + 1 });
    }

    /// The queries behind every use of a model.
    pub fn queries(&self) -> Vec<Query> {
        let found = self.uses.iter().filter_map(|found| {
            let table = if found.is_table { &found.name } else { self.models.get(&found.name)? };
            Some(Query {
                table: table.clone(),
                access: found.access,
                certainty: found.certainty,
                location: found.location.clone(),
            })
        });
        found.collect()
    }
}

fn query(code: &Code, call: Node) -> Option<Use> {
    static CLIENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(prisma\w*|drizzle|db|database|client|conn|connection|tx|trx|transaction|orm)$")
            .expect("valid pattern")
    });
    let function = call.child_by_field_name("function").filter(|function| function.kind() == "member_expression")?;
    let object = function.child_by_field_name("object")?;
    let operation = code.field(function, "property");
    let argument = arguments(call).first().copied();
    let found = |name: &str, access, is_client: bool| {
        let certainty = if is_client { Certainty::Proven } else { Certainty::Guessed };
        Some(Use { name: name.to_owned(), is_table: false, access, certainty, location: code.at(call) })
    };

    // Prisma: `prisma.note.findMany()`. Drizzle: `db.query.notes.findMany()`.
    if object.kind() == "member_expression" {
        let access = prisma_access(operation);
        let client = code.field(object, "object");
        let client = client.strip_suffix(".query").unwrap_or(client).trim_end_matches("()");
        if let Some(access) = access {
            return found(code.field(object, "property"), access, CLIENT.is_match(client));
        }
    }
    // Supabase: `supabase.from("notes").select()`.
    if object.kind() == "call_expression"
        && let Some(from) = object.child_by_field_name("function")
        && code.field(from, "property") == "from"
        && let Some(name) = arguments(object).first().filter(|name| is_string(**name))
    {
        let access = match operation {
            "select" => LinkKind::Reads,
            "insert" | "update" | "upsert" | "delete" => LinkKind::Writes,
            _ => return None,
        };
        let name = code.literal(*name);
        return found(&name, access, true).map(|found| Use { is_table: true, ..found });
    }
    // Drizzle: `db.select().from(notes)` and `db.insert(notes)`. The table can be `schema.notes`.
    let table = argument.filter(|table| matches!(table.kind(), "identifier" | "member_expression"))?;
    let name = code.text(table).rsplit('.').next()?;
    match operation {
        "from" | "leftJoin" | "innerJoin" | "rightJoin" | "fullJoin" if object.kind() == "call_expression" => {
            found(name, LinkKind::Reads, true)
        }
        // `set.delete(note)` looks the same, so only a database counts.
        "insert" | "update" | "delete" if CLIENT.is_match(code.text(object).trim_end_matches("()")) => {
            found(name, LinkKind::Writes, true)
        }
        _ => None,
    }
}

fn prisma_access(operation: &str) -> Option<LinkKind> {
    Some(match operation {
        "findUnique" | "findUniqueOrThrow" | "findFirst" | "findFirstOrThrow" | "findMany" | "count" | "aggregate"
        | "groupBy" => LinkKind::Reads,
        "create"
        | "createMany"
        | "createManyAndReturn"
        | "update"
        | "updateMany"
        | "updateManyAndReturn"
        | "upsert"
        | "delete"
        | "deleteMany" => LinkKind::Writes,
        _ => return None,
    })
}
