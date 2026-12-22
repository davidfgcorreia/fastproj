//! Finds the commands that check a repo, so neither the user nor an agent has to know them.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
    thread,
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{analyze::list_files, sandbox};

/// Keeps the end of long output, where compilers and test runners put the summary.
const OUTPUT_LIMIT: usize = 3_000;

/// A test that hangs must not keep a run busy forever.
const TIME_LIMIT_SECONDS: &str = "900";
const TIMED_OUT: i32 = 124;

/// One package of the repo, such as a crate or a web app.
#[derive(Serialize, Deserialize)]
pub struct Package {
    /// Relative to the repo. Empty for the repo itself.
    dir: String,
    extensions: Vec<String>,
    setup: Option<Vec<String>>,
    format: Option<Format>,
    /// What the scripts behind the commands do.
    scripts: BTreeMap<String, String>,
    /// Quick commands that run after every edit.
    on_edit: Vec<Vec<String>>,
    /// Commands that must pass before the work counts as done. They run in order.
    on_finish: Vec<Vec<String>>,
}

#[derive(Serialize, Deserialize)]
struct Format {
    check: Vec<String>,
    apply: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckResult {
    pub name: String,
    pub passed: bool,
    /// It failed before the agent changed anything, so it does not hold the work back.
    pub failed_before: bool,
    pub output: String,
}

impl CheckResult {
    pub fn is_blocking(&self) -> bool {
        !self.passed && !self.failed_before
    }
}

pub fn detect(root: &Path) -> Result<Vec<Package>> {
    let files: BTreeSet<String> = list_files(root)?.into_iter().collect();
    let mut packages = Vec::new();
    for file in &files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        let read = || fs::read_to_string(root.join(file)).with_context(|| format!("read {file}"));
        packages.push(match name {
            "Cargo.toml" => rust(dir),
            "pyproject.toml" => python(dir, &read()?),
            "package.json" => {
                let Some((manager, lockfile_dir)) = package_manager(&files, dir) else { continue };
                let manifest = serde_json::from_str(&read()?).with_context(|| format!("parse {file}"))?;
                javascript(dir, &manifest, manager, lockfile_dir == dir)
            }
            _ => continue,
        });
    }
    Ok(packages)
}

/// Members of a workspace share the lockfile of a parent folder.
fn package_manager<'a>(files: &BTreeSet<String>, dir: &'a str) -> Option<(&'static str, &'a str)> {
    let lockfiles = [
        ("pnpm-lock.yaml", "pnpm"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
        ("yarn.lock", "yarn"),
        ("package-lock.json", "npm"),
    ];
    let mut folder = dir;
    loop {
        let path = |name: &str| if folder.is_empty() { name.to_owned() } else { format!("{folder}/{name}") };
        if let Some((_, manager)) = lockfiles.iter().find(|(name, _)| files.contains(&path(name))) {
            return Some((manager, folder));
        }
        if folder.is_empty() {
            return None;
        }
        folder = folder.rsplit_once('/').map_or("", |(parent, _)| parent);
    }
}

fn words(command: &str) -> Vec<String> {
    command.split_whitespace().map(str::to_owned).collect()
}

fn rust(dir: &str) -> Package {
    Package {
        dir: dir.to_owned(),
        extensions: words("rs toml"),
        setup: Some(words("cargo fetch --quiet")),
        format: Some(Format { check: words("cargo fmt --check"), apply: words("cargo fmt") }),
        scripts: BTreeMap::new(),
        on_edit: vec![words("cargo check --quiet --message-format short")],
        on_finish: vec![words("cargo clippy --quiet --all-targets -- -D warnings"), words("cargo test --quiet")],
    }
}

fn python(dir: &str, manifest: &str) -> Package {
    let mut package = Package {
        dir: dir.to_owned(),
        extensions: words("py"),
        setup: Some(words("uv sync --quiet")),
        format: None,
        scripts: BTreeMap::new(),
        on_edit: Vec::new(),
        on_finish: Vec::new(),
    };
    if manifest.contains("\"ruff") {
        package.on_edit.push(words("uv run ruff check --quiet"));
        package.on_finish.push(words("uv run ruff check --quiet"));
        package.format = Some(Format {
            check: words("uv run ruff format --quiet --check"),
            apply: words("uv run ruff format --quiet"),
        });
    }
    if manifest.contains("\"pytest") {
        package.on_finish.push(words("uv run pytest --quiet"));
    }
    package
}

fn javascript(dir: &str, manifest: &Value, manager: &str, owns_lockfile: bool) -> Package {
    const CHECKS: [&str; 4] = ["lint", "typecheck", "test", "build"];
    let scripts: BTreeMap<String, String> = CHECKS
        .iter()
        .filter_map(|name| Some(((*name).to_owned(), manifest["scripts"][*name].as_str()?.to_owned())))
        .collect();
    let commands = |names: &[&str]| {
        names
            .iter()
            .filter(|name| scripts.contains_key(**name))
            .map(|name| words(&format!("{manager} run {name}")))
            .collect()
    };
    let setup = if manager == "npm" { "npm ci".to_owned() } else { format!("{manager} install --frozen-lockfile") };
    Package {
        dir: dir.to_owned(),
        extensions: words("ts tsx js jsx mjs css"),
        setup: owns_lockfile.then(|| words(&setup)),
        format: None,
        scripts: scripts.clone(),
        on_edit: commands(&["typecheck"]),
        on_finish: commands(&CHECKS),
    }
}

impl Package {
    fn owns(&self, file: &str) -> bool {
        let is_inside = self.dir.is_empty() || file.strip_prefix(&self.dir).is_some_and(|rest| rest.starts_with('/'));
        is_inside && self.extensions.iter().any(|extension| file.ends_with(&format!(".{extension}")))
    }

    fn name(&self, command: &[String]) -> String {
        let place = if self.dir.is_empty() { String::new() } else { format!(" ({})", self.dir) };
        format!("{}{place}", command.join(" "))
    }

    /// Runs a command on code an agent may have written.
    fn run(&self, root: &Path, command: &[String]) -> CheckResult {
        let process = sandbox::command("timeout", &root.join(&self.dir), &[]).map(|mut process| {
            process.args(["--kill-after=5", TIME_LIMIT_SECONDS]).arg(&command[0]);
            process
        });
        self.report(command, process)
    }

    /// Runs a command on the user's own code, so that downloads reach the shared caches.
    fn run_trusted(&self, root: &Path, command: &[String]) -> CheckResult {
        let mut process = Command::new(&command[0]);
        process.current_dir(root.join(&self.dir));
        self.report(command, Ok(process))
    }

    fn report(&self, command: &[String], process: Result<Command>) -> CheckResult {
        let name = self.name(command);
        let output = process
            .and_then(|mut process| Ok(process.args(&command[1..]).envs([("NO_COLOR", "1"), ("CI", "1")]).output()?));
        match output {
            Ok(output) => {
                // pytest exits with 5 when a project has no tests yet.
                let has_no_tests = output.status.code() == Some(5) && command.iter().any(|word| word == "pytest");
                let text = [output.stdout, output.stderr].concat();
                let text = String::from_utf8_lossy(&text);
                let skipped = text.chars().count().saturating_sub(OUTPUT_LIMIT);
                let note = if output.status.code() == Some(TIMED_OUT) { "Stopped after 15 minutes.\n" } else { "" };
                let output_end = text.chars().skip(skipped).collect::<String>().trim().to_owned();
                CheckResult {
                    name,
                    failed_before: false,
                    passed: output.status.success() || has_no_tests,
                    output: format!("{note}{output_end}"),
                }
            }
            Err(error) => {
                CheckResult { name, failed_before: false, passed: false, output: format!("could not start: {error:#}") }
            }
        }
    }
}

/// Works through each package in order, and through different packages at the same time.
fn for_each_package(
    packages: &[Package],
    work: impl Fn(&Package) -> Vec<CheckResult> + Copy + Send,
) -> Vec<CheckResult> {
    thread::scope(|scope| {
        let workers: Vec<_> = packages.iter().map(|package| scope.spawn(move || work(package))).collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("a check thread does not panic")).collect()
    })
}

/// Installs the dependencies the repo already had. Only call this before an agent has changed the worktree.
pub fn set_up(root: &Path, packages: &[Package]) -> Vec<CheckResult> {
    for_each_package(packages, |package| {
        package.setup.iter().map(|command| package.run_trusted(root, command)).collect()
    })
}

pub fn after_edit(root: &Path, packages: &[Package], file: &str) -> Vec<CheckResult> {
    packages
        .iter()
        .filter(|package| package.owns(file))
        .flat_map(|package| package.on_edit.iter().map(|command| package.run(root, command)))
        .collect()
}

/// Runs every finish check on the untouched code, to know later which failures are new.
pub fn baseline(root: &Path, packages: &[Package]) -> Vec<CheckResult> {
    for_each_package(packages, |package| {
        let commands = package.format.iter().map(|format| &format.check).chain(&package.on_finish);
        commands.map(|command| package.run(root, command)).collect()
    })
}

/// The checks of the untouched code, plus those of packages the agent added.
///
/// The agent can edit the files that define its checks, so the original definitions decide.
pub fn combine(original: Vec<Package>, current: Vec<Package>) -> (Vec<Package>, CheckResult) {
    let mut edited = Vec::new();
    for package in &original {
        let now = current.iter().find(|other| other.dir == package.dir);
        for (name, script) in &package.scripts {
            if now.and_then(|now| now.scripts.get(name)) != Some(script) {
                edited.push(format!("The `{name}` script in {}/package.json was `{script}`.", package.dir));
            }
        }
    }
    let unchanged = CheckResult {
        name: "check scripts are unchanged".to_owned(),
        passed: edited.is_empty(),
        failed_before: false,
        output: edited.join("\n"),
    };
    let added = current.into_iter().filter(|package| !original.iter().any(|known| known.dir == package.dir));
    let added: Vec<_> = added.collect();
    (original.into_iter().chain(added).collect(), unchanged)
}

pub fn before_finish(
    root: &Path,
    packages: &[Package],
    changed: &[String],
    baseline: &[CheckResult],
) -> Vec<CheckResult> {
    let failed_before = |name: &str| baseline.iter().any(|result| result.name == name && !result.passed);
    let formatted: Vec<_> = packages
        .iter()
        .filter(|package| changed.iter().any(|file| package.owns(file)))
        .filter_map(|package| {
            let format = package.format.as_ref()?;
            // Code that never followed the formatter would drown the change in unrelated edits.
            (!failed_before(&package.name(&format.check))).then(|| package.run(root, &format.apply))
        })
        .collect();
    let mut results = for_each_package(packages, |package| {
        package.on_finish.iter().map(|command| package.run(root, command)).collect()
    });
    for result in &mut results {
        result.failed_before = !result.passed && failed_before(&result.name);
    }
    formatted.into_iter().chain(results).collect()
}
