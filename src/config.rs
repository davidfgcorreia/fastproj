//! `fastproj.toml`: how to run a repo's app, and what its tests need.

use std::{collections::BTreeMap, fs, path::Path};

use anyhow::{Context, Result};
use serde::Deserialize;

use crate::{demo, git::git};

pub const FILE: &str = "fastproj.toml";

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    /// The parts of the app, for live pages.
    pub services: Vec<Service>,
    /// Databases and other things that both the app and the tests need.
    pub containers: Vec<Container>,
    /// Commands that fill those, such as migrations. They run in order, before the tests and before the app.
    pub prepare: Vec<Step>,
    /// Tests that need the whole app. They run against a fresh one, after all other checks.
    pub browser_tests: Vec<BrowserTest>,
    /// What to do in the browser to sign in, for the pictures of components and for live pages.
    pub sign_in: Vec<demo::Step>,
    /// Variables for the tests, the app and the prepare commands.
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Service {
    pub name: String,
    #[serde(default)]
    pub dir: String,
    pub command: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Whether this service shows the pages of the app.
    #[serde(default)]
    pub pages: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Container {
    pub name: String,
    pub image: String,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Runs instead of what the image starts, such as `redis-server --unixsocket /sockets/redis`.
    #[serde(default)]
    pub command: Option<String>,
    /// The folder in the container where the program puts its socket. The sandbox has no network, but it sees this.
    pub sockets: String,
    /// A command that succeeds inside the container once it can be used.
    pub ready: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    #[serde(default)]
    pub dir: String,
    pub command: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrowserTest {
    #[serde(default)]
    pub dir: String,
    pub command: String,
    /// Can name the services, such as `{web}`.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl Config {
    /// Reads the file as it is in the worktree.
    pub fn read(workspace: &Path) -> Result<Option<Self>> {
        let path = workspace.join(FILE);
        if !path.exists() {
            return Ok(None);
        }
        parse(&fs::read_to_string(path)?).map(Some)
    }

    /// Reads the file as the user committed it, so an agent has no say in it.
    pub fn read_at(workspace: &Path, commit: &str) -> Result<Self> {
        match git(workspace, &["show", &format!("{commit}:./{FILE}")]) {
            Ok(text) => parse(&text),
            Err(_) => Ok(Self::default()),
        }
    }
}

pub fn parse(text: &str) -> Result<Config> {
    toml::from_str(text).with_context(|| format!("parse {FILE}"))
}

/// Replaces `{name}` with its value.
pub fn fill(text: &str, values: &BTreeMap<String, String>) -> String {
    values.iter().fold(text.to_owned(), |text, (name, value)| text.replace(&format!("{{{name}}}"), value))
}
