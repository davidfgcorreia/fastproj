mod architecture;
mod bundles;
mod facts;
pub mod memory;
mod modules;
mod orm;
mod python;
mod snapshot;
mod symbols;

use std::{fs, path::Path, sync::Arc};

use anyhow::Result;
use serde::{Deserialize, Serialize};

pub use self::snapshot::list_files;
use crate::graph::Graph;

#[derive(Debug, Serialize, Deserialize)]
pub struct Analysis {
    /// Pages, components, endpoints and tables.
    pub architecture: Graph,
    /// Source files and what they use from each other.
    pub modules: Graph,
}

/// What the code says now. The same code is only read once.
pub fn analyze(root: &Path) -> Result<Arc<memory::Known>> {
    memory::known(root)
}

/// Only looks at what is in the files, so code that is the same always gives the same.
fn read_code(snapshot: &snapshot::Snapshot) -> Result<Analysis> {
    let symbols = symbols::index(snapshot.path())?;
    let mut facts = facts::Facts::default();
    for file in &snapshot.files {
        if let Some(language) = facts::Language::of(file) {
            let source = fs::read(snapshot.path().join(file))?;
            facts.read(file, &String::from_utf8_lossy(&source), language)?;
        }
    }
    facts.queries.extend(facts.python.queries());
    facts.queries.extend(facts.orm.queries());
    Ok(Analysis { architecture: architecture::build(&symbols, &facts), modules: modules::build(&symbols) })
}
