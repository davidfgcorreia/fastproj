//! The safety net: what is checked on every change, what it has stopped so far, and where it has holes.

use std::{collections::BTreeMap, path::Path};

use anyhow::Result;
use serde::Serialize;

use crate::{
    analyze::analyze,
    checks::{self, Package},
    config::Config,
    findings::Severity,
    run::Runs,
};

/// Enough of what a check said to see what was wrong.
const SAID: usize = 1_200;

#[derive(Serialize)]
pub struct Net {
    parts: Vec<Part>,
    /// The newest first.
    stops: Vec<Stop>,
    /// How many tasks were checked.
    tasks: usize,
}

/// One package of the project.
#[derive(Serialize)]
struct Part {
    dir: String,
    /// Source files that belong to it and to no package inside of it.
    files: usize,
    checks: Vec<Check>,
}

#[derive(Serialize)]
struct Check {
    name: String,
    is_after_every_edit: bool,
}

/// Something that was wrong and was stopped before the user had to find it.
#[derive(Debug, Serialize)]
struct Stop {
    /// The run it happened in, with its title.
    run: String,
    title: String,
    at: u64,
    by: By,
    /// How often the same check stopped the same task.
    times: usize,
    said: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "name", rename_all = "kebab-case")]
enum By {
    Check(String),
    /// The agent that reads every change.
    Review(String),
}

pub fn read(root: &Path, runs: &Runs) -> Result<Net> {
    let mut stops = Vec::new();
    let mut tasks = 0;
    for dir in runs.list()? {
        let run = dir.run()?;
        tasks += usize::from(!run.checks.is_empty());
        let mut own: Vec<Stop> = Vec::new();
        for (name, said) in dir.sent_back()?.iter().flat_map(|text| failed_checks(text)) {
            match own.iter_mut().find(|stop| stop.by == By::Check(name.to_owned())) {
                Some(stop) => stop.times += 1,
                None => own.push(Stop {
                    run: run.id.clone(),
                    title: run.design.title.clone(),
                    at: run.created_at,
                    by: By::Check(name.to_owned()),
                    times: 1,
                    said: said.chars().take(SAID).collect(),
                }),
            }
        }
        let bugs = dir.found()?.into_iter().filter(|finding| finding.severity == Severity::Bug);
        own.extend(bugs.map(|bug| Stop {
            run: run.id.clone(),
            title: run.design.title.clone(),
            at: run.created_at,
            by: By::Review(bug.title),
            times: 1,
            said: bug.why,
        }));
        stops.extend(own);
    }
    stops.sort_by_key(|stop| std::cmp::Reverse(stop.at));
    Ok(Net { parts: parts(root)?, stops, tasks })
}

/// Each check that a message to an agent is about, with what it said. The message is made by `hooks::failures`.
fn failed_checks(text: &str) -> Vec<(&str, &str)> {
    let mut found: Vec<(&str, &str)> = Vec::new();
    for part in text.split("\n\n") {
        let Some((head, said)) = part.split_once('\n') else { continue };
        if let Some(name) = head.strip_suffix(" failed:").filter(|name| !name.trim().is_empty() && name.len() < 200) {
            found.push((name, said.trim()));
        }
    }
    found
}

fn parts(root: &Path) -> Result<Vec<Part>> {
    let packages = checks::detect(root)?;
    let browser_tests = Config::read(root)?.map(|config| config.browser_tests).unwrap_or_default();
    let modules = &analyze(root)?.modules;
    let mut files: BTreeMap<&str, usize> = BTreeMap::new();
    for file in modules.nodes.iter().map(|node| node.location.file.as_str()) {
        let owner =
            packages.iter().map(Package::dir).filter(|dir| checks::is_inside(file, dir)).max_by_key(|dir| dir.len());
        *files.entry(owner.unwrap_or_default()).or_default() += 1;
    }
    let single: Vec<_> = packages
        .iter()
        .map(|package| {
            let quick = package.on_edit();
            let of = |command: &Vec<String>| Check {
                name: package.name(command),
                is_after_every_edit: quick.contains(command),
            };
            let only_quick = quick.iter().filter(|command| !package.on_finish().contains(command));
            let mut own: Vec<_> = package.on_finish().iter().chain(only_quick).map(of).collect();
            for test in browser_tests.iter().filter(|test| test.dir == package.dir()) {
                let alone = Package::of_command(&test.dir, &test.command);
                let name = alone.name(&alone.on_finish()[0]);
                if !own.iter().any(|check| check.name == name) {
                    own.push(Check { name, is_after_every_edit: false });
                }
            }
            Part { dir: package.dir().to_owned(), files: files.get(package.dir()).copied().unwrap_or(0), checks: own }
        })
        .filter(|part| part.files > 0 || !part.checks.is_empty())
        .collect();
    // One folder can hold a package of two languages.
    let mut parts: Vec<Part> = Vec::new();
    for part in single {
        match parts.iter_mut().find(|known| known.dir == part.dir) {
            Some(known) => known.checks.extend(part.checks),
            None => parts.push(part),
        }
    }
    parts.sort_by_key(|part| std::cmp::Reverse(part.files));
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_to_an_agent_names_the_checks_that_failed() {
        let text = "Stop hook feedback:\nThe work is not done yet.\n\nbun run build (web) failed:\nsrc/a.ts(1,2): no\n\n\
                    more words\n\ncode matches the design failed:\nThe design has a block.";
        assert_eq!(
            failed_checks(text),
            [("bun run build (web)", "src/a.ts(1,2): no"), ("code matches the design", "The design has a block.")]
        );
        assert!(failed_checks("Stop hook feedback:\nThe work is not done yet.\n\n2 tests failed: a, b").is_empty());
    }
}
