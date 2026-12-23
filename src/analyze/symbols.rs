use std::{collections::HashMap, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OpenFlags};

pub struct Symbol {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub file: String,
    pub language: String,
    pub start: u32,
    pub end: u32,
}

impl Symbol {
    pub fn is_function(&self) -> bool {
        matches!(self.kind.as_str(), "function" | "method" | "component")
    }

    /// Whether React could render it. Its name has to start with a capital.
    pub fn is_component(&self) -> bool {
        self.is_function() && self.language == "tsx" && self.name.starts_with(char::is_uppercase)
    }

    /// A value such as a list of tabs, which can hold functions.
    pub fn is_value(&self) -> bool {
        matches!(self.kind.as_str(), "constant" | "variable")
    }
}

pub struct Edge {
    pub source: String,
    pub target: String,
    pub kind: String,
    pub line: Option<u32>,
    synthesized_by: Option<String>,
}

impl Edge {
    pub fn reference(source: &Symbol, target: &Symbol, line: u32) -> Self {
        let [source, target] = [source, target].map(|symbol| symbol.id.clone());
        Self { source, target, kind: "references".to_owned(), line: Some(line), synthesized_by: None }
    }

    /// Whether the code itself says so. The others are found by looking for a name that fits.
    pub fn is_direct(&self) -> bool {
        self.synthesized_by.is_none()
    }

    pub fn is_render(&self) -> bool {
        self.synthesized_by.as_deref() == Some("jsx-render")
    }
}

pub struct SymbolGraph {
    symbols: HashMap<String, Symbol>,
    pub edges: Vec<Edge>,
}

impl SymbolGraph {
    pub fn get(&self, id: &str) -> Option<&Symbol> {
        self.symbols.get(id)
    }

    /// All symbols in source order, so results do not depend on hashing.
    pub fn sorted(&self) -> Vec<&Symbol> {
        let mut symbols: Vec<_> = self.symbols.values().collect();
        symbols.sort_by(|a, b| (&a.file, a.start, &a.id).cmp(&(&b.file, b.start, &b.id)));
        symbols
    }

    pub fn ends(&self, edge: &Edge) -> Option<(&Symbol, &Symbol)> {
        Some((self.get(&edge.source)?, self.get(&edge.target)?))
    }
}

/// Indexes `root` with CodeGraph, which writes a `.codegraph` folder there.
pub fn index(root: &Path) -> Result<SymbolGraph> {
    let output = Command::new("codegraph")
        .args(["init", "--yes"])
        .arg(root)
        .env("NO_COLOR", "1")
        .output()
        .context("run codegraph (install it with `npm i -g @colbymchenry/codegraph`)")?;
    ensure!(output.status.success(), "codegraph init: {}", String::from_utf8_lossy(&output.stderr).trim());

    let db = Connection::open_with_flags(root.join(".codegraph/codegraph.db"), OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let symbols = db
        .prepare("SELECT id, kind, name, file_path, language, start_line, end_line FROM nodes")?
        .query_map([], |row| {
            Ok(Symbol {
                id: row.get(0)?,
                kind: row.get(1)?,
                name: row.get(2)?,
                file: row.get(3)?,
                language: row.get(4)?,
                start: row.get(5)?,
                end: row.get(6)?,
            })
        })?
        .map(|symbol| symbol.map(|symbol| (symbol.id.clone(), symbol)))
        .collect::<rusqlite::Result<_>>()?;
    let edges = db
        .prepare(
            "SELECT source, target, kind, line, json_extract(metadata, '$.synthesizedBy')
             FROM edges WHERE kind != 'contains' ORDER BY id",
        )?
        .query_map([], |row| {
            Ok(Edge {
                source: row.get(0)?,
                target: row.get(1)?,
                kind: row.get(2)?,
                line: row.get(3)?,
                synthesized_by: row.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(SymbolGraph { symbols, edges })
}
