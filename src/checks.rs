//! Finds the commands that check a repo, so neither the user nor an agent has to know them.

use std::{fs, path::Path, process::Command, thread};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::analyze::list_files;

/// Keeps the end of long output, where compilers and test runners put the summary.
const OUTPUT_LIMIT: usize = 3_000;

/// One package of the repo, such as a crate or a web app.
pub struct Package {
    /// Relative to the repo. Empty for the repo itself.
    dir: String,
    extensions: &'static [&'static str],
    setup: Option<Vec<String>>,
    /// Quick commands that run after every edit.
    on_edit: Vec<Vec<String>>,
    /// Commands that must pass before the work counts as done. They run in order.
    on_finish: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub name: String,
    pub passed: bool,
    pub output: String,
}

pub fn detect(root: &Path) -> Result<Vec<Package>> {
    let files = list_files(root)?;
    let mut packages = Vec::new();
    for file in &files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        let has = |sibling: &str| root.join(dir).join(sibling).exists();
        let read = || fs::read_to_string(root.join(file)).with_context(|| format!("read {file}"));
        packages.push(match name {
            "Cargo.toml" => rust(dir),
            "pyproject.toml" => python(dir, &read()?),
            "package.json" => {
                let manager = if has("pnpm-lock.yaml") {
                    "pnpm"
                } else if has("bun.lock") {
                    "bun"
                } else if has("package-lock.json") {
                    "npm"
                } else {
                    continue;
                };
                javascript(dir, &serde_json::from_str(&read()?).with_context(|| format!("parse {file}"))?, manager)
            }
            _ => continue,
        });
    }
    Ok(packages)
}

fn words(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_owned).collect()
}

fn rust(dir: &str) -> Package {
    Package {
        dir: dir.to_owned(),
        extensions: &["rs", "toml"],
        setup: Some(words("cargo fetch --quiet")),
        on_edit: vec![words("cargo check --quiet --message-format short")],
        on_finish: vec![
            words("cargo fmt"),
            words("cargo clippy --quiet --all-targets -- -D warnings"),
            words("cargo test --quiet"),
        ],
    }
}

fn python(dir: &str, manifest: &str) -> Package {
    let mut package = Package {
        dir: dir.to_owned(),
        extensions: &["py"],
        setup: Some(words("uv sync --quiet")),
        on_edit: Vec::new(),
        on_finish: Vec::new(),
    };
    if manifest.contains("\"ruff") {
        package.on_edit.push(words("uv run ruff check --quiet"));
        package.on_finish.extend([words("uv run ruff format --quiet"), words("uv run ruff check --quiet")]);
    }
    if manifest.contains("\"pytest") {
        package.on_finish.push(words("uv run pytest --quiet"));
    }
    package
}

fn javascript(dir: &str, manifest: &Value, manager: &str) -> Package {
    let script = |name: &&str| manifest["scripts"][*name].is_string();
    let commands = |names: &[&str]| {
        names.iter().filter(|name| script(name)).map(|name| words(&format!("{manager} run {name}"))).collect()
    };
    let setup = if manager == "npm" { "npm ci".to_owned() } else { format!("{manager} install --frozen-lockfile") };
    Package {
        dir: dir.to_owned(),
        extensions: &["ts", "tsx", "js", "jsx", "mjs", "css"],
        setup: Some(words(&setup)),
        on_edit: commands(&["typecheck"]),
        on_finish: commands(&["lint", "typecheck", "test", "build"]),
    }
}

impl Package {
    fn owns(&self, file: &str) -> bool {
        let is_inside = self.dir.is_empty() || file.strip_prefix(&self.dir).is_some_and(|rest| rest.starts_with('/'));
        is_inside && self.extensions.iter().any(|extension| file.ends_with(&format!(".{extension}")))
    }

    fn run(&self, root: &Path, command: &[String]) -> CheckResult {
        let place = if self.dir.is_empty() { String::new() } else { format!(" ({})", self.dir) };
        let name = format!("{}{place}", command.join(" "));
        let output = Command::new(&command[0])
            .args(&command[1..])
            .current_dir(root.join(&self.dir))
            .envs([("NO_COLOR", "1"), ("CI", "1")])
            .output();
        match output {
            Ok(output) => {
                // pytest exits with 5 when a project has no tests yet.
                let has_no_tests = output.status.code() == Some(5) && command.iter().any(|word| word == "pytest");
                let text = [output.stdout, output.stderr].concat();
                let text = String::from_utf8_lossy(&text);
                let skipped = text.chars().count().saturating_sub(OUTPUT_LIMIT);
                let output_end = text.chars().skip(skipped).collect::<String>().trim().to_owned();
                CheckResult { name, passed: output.status.success() || has_no_tests, output: output_end }
            }
            Err(error) => CheckResult { name, passed: false, output: format!("could not start: {error}") },
        }
    }
}

/// Runs the commands of each package in order, and different packages at the same time.
fn run_all(root: &Path, packages: &[Package], commands: fn(&Package) -> Vec<&Vec<String>>) -> Vec<CheckResult> {
    thread::scope(|scope| {
        let workers: Vec<_> = packages
            .iter()
            .map(|package| {
                scope.spawn(move || {
                    commands(package).into_iter().map(|command| package.run(root, command)).collect::<Vec<_>>()
                })
            })
            .collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("a check thread does not panic")).collect()
    })
}

pub fn set_up(root: &Path, packages: &[Package]) -> Vec<CheckResult> {
    run_all(root, packages, |package| package.setup.iter().collect())
}

pub fn after_edit(root: &Path, packages: &[Package], file: &str) -> Vec<CheckResult> {
    packages
        .iter()
        .filter(|package| package.owns(file))
        .flat_map(|package| package.on_edit.iter().map(|command| package.run(root, command)))
        .collect()
}

pub fn before_finish(root: &Path, packages: &[Package]) -> Vec<CheckResult> {
    run_all(root, packages, |package| package.on_finish.iter().collect())
}
