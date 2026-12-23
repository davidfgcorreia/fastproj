//! Rules that the user made for a project, such as "pages never use the database directly".

use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fmt::Write,
    fs,
    path::Path,
};

use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{
    analyze::Analysis,
    checks::is_test,
    graph::{Link, LinkKind, Location, NodeId},
};

pub const FILE: &str = "fastproj-rules.toml";

const HEAD: &str = "# The rules of this project. fastproj writes this file again when you change them on its page.\n\n";
/// How many files or blocks have to follow a rule before it is more than chance.
const ENOUGH: usize = 3;
const SUGGESTIONS: usize = 8;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    #[serde(default)]
    pub rules: Vec<Rule>,
}

/// Without `from` and `never`, only the agents that build and review can follow it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// In the words of the user.
    pub name: String,
    /// `page`, `component`, `endpoint` or `table`, also with a name such as `endpoint:GET /admin/*`, or a path.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// What `from` must not use, written in the same way.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub never: String,
    /// The parts of `from` that may.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub except: Vec<String>,
}

/// A place in the code that does what a rule forbids.
#[derive(Debug, Clone, Serialize)]
pub struct Break {
    pub rule: String,
    pub from: String,
    pub to: String,
    pub location: Location,
}

/// What stays the same when lines move, so that old breaks can be told from new ones.
pub type BreakKey = (String, String, String);

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub rule: Rule,
    /// What in the code speaks for it.
    pub why: String,
}

enum Side {
    Block { kind: String, label: Option<Regex> },
    Path(Regex),
}

impl Side {
    fn parse(text: &str) -> Result<Self> {
        let (kind, label) = text.split_once(':').map_or((text, None), |(kind, label)| (kind, Some(label)));
        if ["page", "component", "endpoint", "table"].contains(&kind) {
            let label = label.map(|label| Regex::new(&format!("^{}$", regex::escape(label).replace(r"\*", ".*"))));
            return Ok(Self::Block { kind: kind.to_owned(), label: label.transpose()? });
        }
        let path = text.trim_start_matches("./").trim_end_matches('/');
        ensure!(
            !path.is_empty() && !path.starts_with('/') && !path.contains(".."),
            "`{text}` is not a path in the repo"
        );
        let pattern = regex::escape(path).replace(r"\*\*", "\0").replace(r"\*", "[^/]*").replace('\0', ".*");
        Ok(Self::Path(Regex::new(&format!("^{pattern}(/.*)?$"))?))
    }

    fn has_block(&self, id: &NodeId) -> bool {
        let Self::Block { kind, label } = self else { return false };
        id.kind() == kind && label.as_ref().is_none_or(|label| label.is_match(id.label()))
    }

    fn has_file(&self, file: &str) -> bool {
        matches!(self, Self::Path(pattern) if pattern.is_match(file))
    }
}

impl Rule {
    pub fn is_checked(&self) -> bool {
        !self.never.is_empty()
    }

    fn sides(&self) -> Result<(Side, Side, Vec<Side>)> {
        let except = self.except.iter().map(|text| Side::parse(text)).collect::<Result<_>>()?;
        Ok((Side::parse(&self.from)?, Side::parse(&self.never)?, except))
    }

    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(!self.name.trim().is_empty(), "a rule needs words that say what it is");
        ensure!(self.from.is_empty() == self.never.is_empty(), "`{}` needs both `from` and `never`", self.name);
        if self.is_checked() {
            self.sides().with_context(|| format!("read the rule `{}`", self.name))?;
        }
        Ok(())
    }

    fn breaks(&self, analysis: &Analysis) -> Result<Vec<Break>> {
        if !self.is_checked() {
            return Ok(Vec::new());
        }
        let (from, never, except) = self.sides()?;
        let mut found = BTreeMap::new();
        let mut add = |from: String, to: String, location: &Location| {
            found.entry((from.clone(), to.clone())).or_insert_with(|| Break {
                rule: self.name.clone(),
                from,
                to,
                location: location.clone(),
            });
        };
        let nodes = &analysis.architecture.nodes;
        if matches!(never, Side::Path(_)) {
            // A block uses what its file uses.
            let files_of = |side: &Side| -> HashSet<&str> {
                nodes.iter().filter(|node| side.has_block(&node.id)).map(|node| node.location.file.as_str()).collect()
            };
            let (own, free) = (files_of(&from), except.iter().flat_map(files_of).collect::<HashSet<_>>());
            for link in &analysis.modules.links {
                let (file, other) = (link.key.from.label(), link.key.to.label());
                let is_from = from.has_file(file) || own.contains(file);
                let is_free = free.contains(file) || except.iter().any(|side| side.has_file(file));
                // What lies inside of the forbidden part may use the rest of it.
                if is_from && !is_free && never.has_file(other) && !never.has_file(file) {
                    let Some(hop) = link.evidence.first() else { continue };
                    add(file.to_owned(), other.to_owned(), &hop.location);
                }
            }
            return Ok(found.into_values().collect());
        }
        // What a login check does is not the work of the block behind it.
        for link in analysis.architecture.links.iter().filter(|link| link.shared.is_none()) {
            let Some(place) = place(link) else { continue };
            let has = |side: &Side| side.has_block(&link.key.from) || side.has_file(&place.file);
            if has(&from) && !except.iter().any(has) && never.has_block(&link.key.to) {
                let from = if matches!(from, Side::Path(_)) { place.file.clone() } else { link.key.from.to_string() };
                add(from, link.key.to.to_string(), place);
            }
        }
        Ok(found.into_values().collect())
    }
}

/// The code that does what the link says. What comes before only leads there.
fn place(link: &Link) -> Option<&Location> {
    link.evidence.last().map(|hop| &hop.location)
}

impl Break {
    pub fn key(&self) -> BreakKey {
        (self.rule.clone(), self.from.clone(), self.to.clone())
    }
}

impl Rules {
    pub fn parse(text: &str) -> Result<Self> {
        let rules: Self = toml::from_str(text).with_context(|| format!("parse {FILE}"))?;
        rules.validate()?;
        Ok(rules)
    }

    fn validate(&self) -> Result<()> {
        let mut names = HashSet::new();
        for rule in &self.rules {
            rule.validate()?;
            ensure!(names.insert(&rule.name), "there are two rules called `{}`", rule.name);
        }
        Ok(())
    }

    /// The rules in a folder. A repo does not need any.
    pub fn read(folder: &Path) -> Result<Self> {
        let path = folder.join(FILE);
        if path.exists() { Self::parse(&fs::read_to_string(path)?) } else { Ok(Self::default()) }
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        self.validate()?;
        fs::write(folder.join(FILE), format!("{HEAD}{}", toml::to_string(self)?))
            .with_context(|| format!("write {FILE}"))
    }

    pub fn breaks(&self, analysis: &Analysis) -> Result<Vec<Break>> {
        Ok(self.rules.iter().map(|rule| rule.breaks(analysis)).collect::<Result<Vec<_>>>()?.concat())
    }

    /// What an agent has to know. Empty without rules.
    pub fn brief(&self) -> String {
        if self.rules.is_empty() {
            return String::new();
        }
        let mut text =
            String::from("\n## Rules of this project\n\nThe owner made these. They hold for everything you write.\n\n");
        for rule in &self.rules {
            write!(text, "- {}", rule.name).expect("write to a string");
            if rule.is_checked() {
                write!(text, " (`{}` must not use `{}`", rule.from, rule.never).expect("write to a string");
                if !rule.except.is_empty() {
                    write!(text, ", except `{}`", rule.except.join("`, `")).expect("write to a string");
                }
                text.push(')');
            }
            text.push('\n');
        }
        text
    }
}

/// The breaks that were not there before, for the agent that made them.
pub fn describe_new(breaks: &[Break], before: &BTreeSet<BreakKey>) -> String {
    let is_new = |found: &&Break| !before.contains(&found.key());
    let lines = breaks.iter().filter(is_new).map(|Break { rule, from, to, location }| {
        format!("{}:{} breaks the rule \"{rule}\": `{from}` uses `{to}`.", location.file, location.line)
    });
    lines.collect::<Vec<_>>().join("\n")
}

/// Rules that the code follows already, although nobody wrote them down.
pub fn suggest(analysis: &Analysis, known: &Rules) -> Vec<Suggestion> {
    let mut found = Vec::new();
    let graph = &analysis.architecture;
    let count = |kind: &str| graph.nodes.iter().filter(|node| node.id.kind() == kind).count();
    for (kind, name) in [("page", "Pages"), ("component", "Components")] {
        let uses =
            |link: &Link| link.key.from.kind() == kind && matches!(link.key.kind, LinkKind::Reads | LinkKind::Writes);
        if count(kind) >= ENOUGH && count("table") > 0 && !graph.links.iter().any(uses) {
            found.push(Suggestion {
                rule: Rule {
                    name: format!("{name} never use the database directly"),
                    from: kind.to_owned(),
                    never: "table".to_owned(),
                    except: Vec::new(),
                },
                why: format!("None of the {} {} does.", count(kind), name.to_lowercase()),
            });
        }
    }
    let mut uses: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for link in &analysis.modules.links {
        let (from, to) = (link.key.from.label(), link.key.to.label());
        if is_test(from) || is_test(to) {
            continue;
        }
        if let Some(folders) = apart(from, to) {
            uses.entry(folders).or_default().insert(from);
        }
    }
    let mut folders: Vec<_> =
        uses.iter().filter(|((from, to), files)| files.len() >= ENOUGH && !uses.contains_key(&(*to, *from))).collect();
    folders.sort_by_key(|(_, files)| std::cmp::Reverse(files.len()));
    found.extend(folders.into_iter().map(|((from, to), files)| Suggestion {
        rule: Rule {
            name: format!("{to} never uses {from}"),
            from: (*to).to_owned(),
            never: (*from).to_owned(),
            except: Vec::new(),
        },
        why: format!("{} files in {from} use {to}, and none the other way round.", files.len()),
    }));
    let is_known =
        |rule: &Rule| known.rules.iter().any(|other| (&other.from, &other.never) == (&rule.from, &rule.never));
    found.retain(|suggestion| !is_known(&suggestion.rule));
    found.truncate(SUGGESTIONS);
    found
}

/// The folders in which two files part, such as `app/api` and `app/models`. `None` when one lies right in the other's.
fn apart<'a>(one: &'a str, other: &'a str) -> Option<(&'a str, &'a str)> {
    let shared = one.bytes().zip(other.bytes()).take_while(|(a, b)| a == b).count();
    let start = one.get(..shared)?.rfind('/').map_or(0, |slash| slash + 1);
    let folder = |file: &'a str| file[start..].find('/').map(|slash| &file[..start + slash]);
    folder(one).zip(folder(other))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Certainty, Graph, Hop, LinkKey, Node, NodeKind};

    fn node(kind: NodeKind, label: &str, file: &str) -> Node {
        let location = Location { file: file.to_owned(), line: 1 };
        Node {
            id: NodeId::new(kind, label),
            kind,
            label: label.to_owned(),
            language: String::new(),
            location,
            end: 1,
            parts: Vec::new(),
        }
    }

    fn link(from: NodeId, kind: LinkKind, to: NodeId, file: &str) -> Link {
        let hop = Hop { symbol: String::new(), location: Location { file: file.to_owned(), line: 7 } };
        let key = LinkKey { from, to, kind };
        Link { key, certainty: Certainty::Proven, evidence: vec![hop], shared: None, in_dialog: false }
    }

    /// Three pages. `/a` and `/c` read a table, and `/c` leaves the query to `db/`.
    fn analysis() -> Analysis {
        let [a, b, c] =
            ["a", "b", "c"].map(|name| node(NodeKind::Page, &format!("/{name}"), &format!("app/{name}.tsx")));
        let table = node(NodeKind::Table, "users", "db/schema.sql");
        let reads = |page: &Node, file: &str| link(page.id.clone(), LinkKind::Reads, table.id.clone(), file);
        let links = vec![reads(&a, "app/a.tsx"), reads(&c, "db/users.ts")];
        let module = |file: &str| NodeId::new(NodeKind::Module, file);
        let imports = |from: &str, to: &str| link(module(from), LinkKind::Imports, module(to), from);
        let modules = ["a", "b", "c"].map(|name| imports(&format!("app/{name}.tsx"), "db/users.ts"));
        Analysis {
            architecture: Graph { nodes: vec![a, b, c, table], links, unresolved: Vec::new() },
            modules: Graph { nodes: Vec::new(), links: modules.into(), unresolved: Vec::new() },
        }
    }

    fn breaks(from: &str, never: &str, except: &[&str]) -> Vec<String> {
        let except = except.iter().map(|text| (*text).to_owned()).collect();
        let rule = Rule { name: "Rule".to_owned(), from: from.to_owned(), never: never.to_owned(), except };
        let found = Rules { rules: vec![rule] }.breaks(&analysis()).unwrap();
        found.into_iter().map(|found| format!("{} {}", found.from, found.to)).collect()
    }

    #[test]
    fn a_rule_can_name_blocks_and_folders() {
        assert_eq!(breaks("page", "table", &[]), ["page:/a table:users", "page:/c table:users"]);
        assert_eq!(breaks("page:/a*", "table", &[]), ["page:/a table:users"]);
        // What counts is where the query is.
        assert_eq!(breaks("**", "table:users", &["db"]), ["app/a.tsx table:users"]);
        assert_eq!(breaks("page", "db", &["app/a.tsx", "page:/b"]), ["app/c.tsx db/users.ts"]);
        assert_eq!(breaks("ap", "db", &[]), [""; 0]);
        assert_eq!(breaks("db", "app", &[]), [""; 0]);
    }

    #[test]
    fn suggests_what_the_code_already_does() {
        let names = |known: &Rules| -> Vec<_> {
            suggest(&analysis(), known).into_iter().map(|suggestion| suggestion.rule.name).collect()
        };
        assert_eq!(names(&Rules::default()), ["db never uses app"]);
        let known = Rules::parse("[[rules]]\nname = 'Layers'\nfrom = 'db'\nnever = 'app'").unwrap();
        assert!(names(&known).is_empty());
    }

    #[test]
    fn only_rules_that_make_sense_are_saved() {
        for text in ["name = ' '", "name = 'x'\nfrom = 'page'", "name = 'x'\nfrom = 'page'\nnever = '/etc'"] {
            assert!(Rules::parse(&format!("[[rules]]\n{text}")).is_err(), "{text}");
        }
        assert!(Rules::parse("[[rules]]\nname = 'Write short functions'").is_ok());
    }
}
