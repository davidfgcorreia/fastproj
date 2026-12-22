//! Tables and queries of the TypeScript database libraries Prisma, Drizzle and Supabase.

use std::{collections::HashMap, sync::LazyLock};

use regex::Regex;
use tree_sitter::Node;

use super::facts::{Code, Definition, Query, Table, arguments, is_string};
use crate::graph::{Certainty, LinkKind, Location};

#[derive(Default)]
pub struct Orm {
    /// The name that code uses for a table, such as `noteTag`, and the tables it stands for, each with its file.
    models: HashMap<String, Vec<(String, String)>>,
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
            self.add_model(accessor, name, file);
            tables.push(Table {
                name: name.to_owned(),
                definition: Definition::Model,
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
        self.add_model(code.field(node, "name").to_owned(), &name, code.file);
        tables.push(Table {
            name,
            definition: Definition::Model,
            location: code.at(node),
            end: node.end_position().row as u32 + 1,
        });
    }

    fn add_model(&mut self, name: String, table: &str, file: &str) {
        self.models.entry(name).or_default().push((table.to_owned(), file.to_owned()));
    }

    /// The table that `name` stands for in `file`. Packages of one repo can use the same name for different tables.
    fn table(&self, name: &str, file: &str) -> Option<(&str, Certainty)> {
        let known = self.models.get(name)?;
        let (first, _) = known.first()?;
        if known.iter().all(|(table, _)| table == first) {
            return Some((first, Certainty::Proven));
        }
        let shared = |other: &str| file.split('/').zip(other.split('/')).take_while(|(a, b)| a == b).count();
        let nearest = known.iter().map(|(_, other)| shared(other)).max()?;
        let mut near = known.iter().filter(|(_, other)| shared(other) == nearest).map(|(table, _)| table);
        let table = near.next()?;
        near.all(|other| other == table).then_some((table, Certainty::Guessed))
    }

    /// The queries behind every use of a model.
    pub fn queries(&self) -> Vec<Query> {
        let found = self.uses.iter().filter_map(|found| {
            let (table, certainty) = if found.is_table {
                (found.name.as_str(), found.certainty)
            } else {
                let (table, certainty) = self.table(&found.name, &found.location.file)?;
                (table, if certainty == Certainty::Proven { found.certainty } else { certainty })
            };
            Some(Query { table: table.to_owned(), access: found.access, certainty, location: found.location.clone() })
        });
        found.collect()
    }
}

fn query(code: &Code, call: Node) -> Option<Use> {
    // `db`, `this.prisma` or `readDb`.
    static DATABASE: LazyLock<Regex> = LazyLock::new(|| {
        let names = "prisma\\w*|drizzle|db|database|conn|connection|tx|trx|transaction|orm";
        let ends = "Prisma|PrismaClient|Drizzle|D[bB]|Database|Connection|Tx|Trx|Transaction|O[rR][mM]";
        Regex::new(&format!(r"(?:(?:^|[._])(?i:{names})|(?:{ends}))$")).expect("valid pattern")
    });
    // Clients of other services have such names too.
    static CLIENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)client$").expect("valid pattern"));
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
            return found(code.field(object, "property"), access, DATABASE.is_match(client));
        }
    }
    // Supabase: `supabase.from("notes").select()`.
    if object.kind() == "call_expression"
        && let Some(from) = object.child_by_field_name("function")
        && code.field(from, "property") == "from"
        // `supabase.storage.from("avatars")` is a folder with files.
        && !code.field(from, "object").ends_with(".storage")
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
        "from" | "leftJoin" | "innerJoin" | "rightJoin" | "fullJoin" if starts_with_select(code, object) => {
            found(name, LinkKind::Reads, true)
        }
        // `set.delete(note)` looks the same, so only a database counts.
        "insert" | "update" | "delete" => {
            let client = code.text(object).trim_end_matches("()");
            let is_database = DATABASE.is_match(client);
            found(name, LinkKind::Writes, is_database).filter(|_| is_database || CLIENT.is_match(client))
        }
        _ => None,
    }
}

/// Whether `chain` is a query such as `db.select().from(a)`. Other libraries have a `from` too.
fn starts_with_select(code: &Code, chain: Node) -> bool {
    let mut next = Some(chain).filter(|chain| chain.kind() == "call_expression");
    while let Some(function) = next.and_then(|call| call.child_by_field_name("function")) {
        if matches!(code.field(function, "property"), "select" | "selectDistinct" | "selectDistinctOn") {
            return true;
        }
        next = function.child_by_field_name("object").filter(|object| object.kind() == "call_expression");
    }
    false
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
