//! Finds the commands that check a repo, so neither the user nor an agent has to know them.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Seek},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::LazyLock,
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    analyze::list_files,
    progress::Progress,
    sandbox::{Purpose, Sandbox},
    surroundings::Surroundings,
};

/// Kept from the start of long output, where tools such as npm say what is wrong before they explain how to use them.
const START_LIMIT: usize = 600;
/// Kept from the end, where compilers and test runners put the summary.
const END_LIMIT: usize = 2_400;

/// The scripts of a `package.json` that check something, in the order they run in.
const CHECK_SCRIPTS: [&str; 6] = ["lint", "typecheck", "type-check", "check-types", "test", "build"];
/// The names that projects give to the script that checks the types.
const TYPE_SCRIPTS: [&str; 3] = ["typecheck", "type-check", "check-types"];

/// A test that hangs must not keep a run busy forever.
const TIME_LIMIT_SECONDS: &str = "900";
const TIMED_OUT: i32 = 124;
const POLL: Duration = Duration::from_millis(50);

/// One package of the repo, such as a crate or a web app.
#[derive(Serialize, Deserialize)]
pub struct Package {
    /// Relative to the repo. Empty for the repo itself.
    dir: String,
    /// The agent added it, so nothing in it can have failed before.
    #[serde(default)]
    is_new: bool,
    /// The folders of other packages in the repo that this one uses.
    uses: Vec<String>,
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
    /// It failed in the same way before the agent changed anything, so it does not hold the work back.
    pub failed_before: bool,
    /// Whether the agent can settle it. Otherwise a person has to look.
    pub is_for_agent: bool,
    pub output: String,
}

/// What a check said, and the lines to compare with another run of it.
#[derive(Serialize, Deserialize)]
pub struct Outcome {
    pub result: CheckResult,
    lines: BTreeMap<String, usize>,
    /// The tests that failed, when the report names them.
    #[serde(default)]
    failures: BTreeSet<String>,
}

/// Where checks run.
pub struct Place<'a> {
    /// The repo inside the worktree.
    pub root: &'a Path,
    pub surroundings: &'a Surroundings,
    /// Ends running checks early.
    pub is_cancelled: &'a (dyn Fn() -> bool + Sync),
    pub progress: &'a Progress,
}

/// One round of checks on the work of an agent.
pub struct Round<'a> {
    pub place: Place<'a>,
    /// `Check`, or `Serve` for tests that open the app.
    pub purpose: Purpose,
    /// Whether the formatter may change the code. A person only hears that it would.
    pub formats: bool,
    /// Puts back code that the checks changed, so that none of them can decide what another one says.
    pub tidy: &'a (dyn Fn() -> Result<()> + Sync),
    /// Runs a check on the untouched code. Only needed when it fails now, to know whether the failure is new.
    pub before: &'a (dyn Fn(&Package, &[String]) -> Result<Outcome> + Sync),
}

impl CheckResult {
    pub fn is_blocking(&self) -> bool {
        !self.passed && !self.failed_before
    }
}

pub fn detect(root: &Path) -> Result<Vec<Package>> {
    let files: BTreeSet<String> = list_files(root)?.into_iter().collect();
    let mut packages = Vec::new();
    let mut manifests = Vec::new();
    for file in &files {
        let (dir, name) = file.rsplit_once('/').unwrap_or(("", file));
        if !matches!(name, "Cargo.toml" | "pyproject.toml" | "package.json") {
            continue;
        }
        let text = fs::read_to_string(root.join(file)).with_context(|| format!("read {file}"))?;
        packages.push(match name {
            "Cargo.toml" => rust(dir),
            "pyproject.toml" => python(dir, &text),
            _ => {
                let Some((manager, lockfile_dir)) = package_manager(&files, dir) else { continue };
                let manifest = serde_json::from_str(&text).with_context(|| format!("parse {file}"))?;
                javascript(dir, &manifest, manager, lockfile_dir == dir)
            }
        });
        manifests.push(text);
    }
    let known: Vec<_> =
        packages.iter().zip(&manifests).map(|(package, text)| (package.dir.clone(), package_name(text))).collect();
    for (package, manifest) in packages.iter_mut().zip(&manifests) {
        let is_used = |(dir, name): &&(String, Option<String>)| {
            *dir != package.dir && name.as_ref().is_some_and(|name| mentions(manifest, name))
        };
        package.uses = known.iter().filter(is_used).map(|(dir, _)| dir.clone()).collect();
    }
    leave_to_members(&mut packages);
    Ok(packages)
}

/// The first `name` in a manifest is the one of the package.
fn package_name(manifest: &str) -> Option<String> {
    static NAME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?m)(?:^|[{,])\s*"?name"?\s*[=:]\s*"([^"]+)""#).expect("valid pattern"));
    Some(NAME.captures(manifest)?[1].to_owned())
}

fn mentions(manifest: &str, name: &str) -> bool {
    manifest.match_indices(name).any(|(start, _)| {
        let is_edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | '@')));
        is_edge(manifest[..start].chars().next_back()) && is_edge(manifest[start + name.len()..].chars().next())
    })
}

/// A script at the top that only starts the same script of its members would run every check twice.
fn leave_to_members(packages: &mut [Package]) {
    const STARTS_MEMBERS: [&str; 7] = ["--filter", "-F ", " -r ", "--recursive", "--workspace", "turbo ", "nx "];
    let scripts: Vec<_> = packages.iter().map(|package| (package.dir.clone(), package.scripts.clone())).collect();
    for package in packages {
        let is_left = |name: &str| {
            let starts_members = STARTS_MEMBERS.iter().any(|flag| package.scripts[name].contains(flag));
            let is_member = |dir: &str| dir != package.dir && is_inside(dir, &package.dir);
            starts_members && scripts.iter().any(|(dir, scripts)| is_member(dir) && scripts.contains_key(name))
        };
        let left: Vec<_> = package.scripts.keys().filter(|name| is_left(name)).cloned().collect();
        let is_kept = |command: &Vec<String>| !command.last().is_some_and(|name| left.contains(name));
        package.on_edit.retain(is_kept);
        package.on_finish.retain(is_kept);
    }
}

pub fn is_inside(path: &str, dir: &str) -> bool {
    dir.is_empty() || path == dir || path.strip_prefix(dir).is_some_and(|rest| rest.starts_with('/'))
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
        is_new: false,
        uses: Vec::new(),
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
        is_new: false,
        uses: Vec::new(),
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
    let scripts: BTreeMap<String, String> = CHECK_SCRIPTS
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
        is_new: false,
        uses: Vec::new(),
        extensions: words("ts tsx js jsx mjs css"),
        setup: owns_lockfile.then(|| words(&setup)),
        format: None,
        scripts: scripts.clone(),
        on_edit: commands(&TYPE_SCRIPTS),
        on_finish: commands(&CHECK_SCRIPTS),
    }
}

impl Package {
    /// Stands for a single shell command in a folder.
    pub fn of_command(dir: &str, command: &str) -> Self {
        Self {
            dir: dir.to_owned(),
            is_new: false,
            uses: Vec::new(),
            extensions: Vec::new(),
            setup: None,
            format: None,
            scripts: BTreeMap::new(),
            on_edit: Vec::new(),
            on_finish: vec![["sh", "-c", command].map(str::to_owned).to_vec()],
        }
    }

    /// The checks that leave something the app can need, such as a bundle.
    pub fn builds(&self) -> impl Iterator<Item = &Vec<String>> {
        self.on_finish.iter().filter(|command| command.ends_with(&["run".to_owned(), "build".to_owned()]))
    }

    pub fn dir(&self) -> &str {
        &self.dir
    }

    pub fn on_edit(&self) -> &[Vec<String>] {
        &self.on_edit
    }

    pub fn on_finish(&self) -> &[Vec<String>] {
        &self.on_finish
    }

    /// Takes out a check that runs elsewhere.
    pub fn leave_out(&mut self, dir: &str, command: &str) {
        if self.dir == dir {
            self.on_finish.retain(|known| *known != words(command));
        }
    }

    fn owns(&self, file: &str) -> bool {
        is_inside(file, &self.dir) && self.extensions.iter().any(|extension| file.ends_with(&format!(".{extension}")))
    }

    pub fn name(&self, command: &[String]) -> String {
        let place = if self.dir.is_empty() { String::new() } else { format!(" ({})", self.dir) };
        let command = match command {
            [shell, flag, script] if shell == "sh" && flag == "-c" => script.clone(),
            words => words.join(" "),
        };
        format!("{command}{place}")
    }

    /// Runs a command on code an agent may have written.
    pub fn run(&self, place: &Place, command: &[String]) -> Outcome {
        self.run_for(Purpose::Check, place, command)
    }

    pub fn run_for(&self, purpose: Purpose, place: &Place, command: &[String]) -> Outcome {
        self.run_in(purpose, place, command, None)
    }

    /// Runs it with the first file in the place of the second.
    pub fn run_with(&self, place: &Place, command: &[String], instead: (&Path, &Path)) -> Outcome {
        self.run_in(Purpose::Check, place, command, Some(instead))
    }

    fn run_in(&self, purpose: Purpose, place: &Place, command: &[String], instead: Option<(&Path, &Path)>) -> Outcome {
        let is_offline = if purpose == Purpose::Check { "true" } else { "false" };
        let sandbox = Sandbox {
            purpose,
            workspace: place.root,
            directory: Path::new(&self.dir),
            shared: place.surroundings.shared().collect(),
            readable: Vec::new(),
            is_scratch: false,
            variables: [("NO_COLOR", "1"), ("CI", "1"), ("CARGO_NET_OFFLINE", is_offline)]
                .map(|(name, value)| (name.to_owned(), value.to_owned()))
                .into_iter()
                .chain(place.surroundings.variables.clone())
                .collect(),
            instead,
        };
        let process = sandbox.command("timeout").map(|mut process| {
            process.args(["--kill-after=5", TIME_LIMIT_SECONDS]).args(command);
            process
        });
        let run = || self.report(command, process, place.is_cancelled);
        let mut outcome = place.progress.follow(&self.name(command), run, |outcome| outcome.result.passed);
        // The old and the new code are in different folders.
        let root = comparable(&place.root.to_string_lossy());
        outcome.lines = outcome.lines.into_iter().map(|(line, count)| (line.replace(&root, ""), count)).collect();
        outcome
    }

    /// Runs a command on the user's own code, so that downloads reach the shared caches.
    fn run_trusted(&self, root: &Path, command: &[String]) -> Outcome {
        let mut process = Command::new(&command[0]);
        process.args(&command[1..]).current_dir(root.join(&self.dir)).envs([("NO_COLOR", "1"), ("CI", "1")]);
        self.report(command, Ok(process), &|| false)
    }

    fn report(&self, command: &[String], process: Result<Command>, is_cancelled: &dyn Fn() -> bool) -> Outcome {
        let name = self.name(command);
        let failed =
            |output: String| CheckResult { name, passed: false, failed_before: false, is_for_agent: true, output };
        let run = |mut process: Command| {
            process.stdin(Stdio::null());
            finish(process, is_cancelled)
        };
        match process.and_then(run) {
            Ok((status, text)) => {
                // pytest exits with 5 when a project has no tests yet.
                let has_no_tests = status.code() == Some(5) && command.iter().any(|word| word == "pytest");
                let note = if status.code() == Some(TIMED_OUT) { "Stopped after 15 minutes.\n" } else { "" };
                let result = failed(format!("{note}{}", shorten(&text)));
                Outcome {
                    result: CheckResult { passed: status.success() || has_no_tests, ..result },
                    lines: comparable_lines(&text),
                    failures: failed_browser_tests(&text),
                }
            }
            Err(error) => Outcome {
                result: failed(format!("could not start: {error:#}")),
                lines: BTreeMap::new(),
                failures: BTreeSet::new(),
            },
        }
    }
}

/// Waits for a command, and returns what it printed in the order it was printed.
pub fn finish(mut process: Command, is_cancelled: &dyn Fn() -> bool) -> Result<(ExitStatus, String)> {
    let mut output = tempfile::tempfile()?;
    let mut child = process.stdout(output.try_clone()?).stderr(output.try_clone()?).spawn()?;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if is_cancelled() {
            child.kill()?;
            break child.wait()?;
        }
        thread::sleep(POLL);
    };
    let mut text = Vec::new();
    output.rewind()?;
    output.read_to_end(&mut text)?;
    Ok((status, String::from_utf8_lossy(&text).into_owned()))
}

/// The names in a report of Playwright. What such a test prints differs on every run, for example made-up users.
fn failed_browser_tests(text: &str) -> BTreeSet<String> {
    static FAILED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?m)^\s*\d+\) (\[[^\]]+\] › )?(\S+):\d+:\d+ › (.+?)[\s─]*$").expect("valid pattern")
    });
    let name =
        |found: regex::Captures| format!("{}{} › {}", found.get(1).map_or("", |it| it.as_str()), &found[2], &found[3]);
    let mut found: BTreeSet<_> = FAILED.captures_iter(text).map(name).collect();
    // The numbered list also has tests that passed when they ran again. The end of the report names those.
    static ENTRY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^    (\[[^\]]+\] › )?(\S+):\d+:\d+ › (.+?)[\s─]*$").expect("valid pattern"));
    static FLAKY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^  \d+ flaky\s*$").expect("valid pattern"));
    let after_heading = text.lines().skip_while(|line| !FLAKY.is_match(line)).skip(1);
    for entry in after_heading.map_while(|line| ENTRY.captures(line)) {
        found.remove(&name(entry));
    }
    found
}

/// How often a report says each line, without what differs between two runs of the same code.
fn comparable_lines(text: &str) -> BTreeMap<String, usize> {
    let mut lines = BTreeMap::new();
    for line in text.lines().map(comparable).filter(|line| line.chars().any(char::is_alphabetic)) {
        *lines.entry(line).or_default() += 1;
    }
    lines
}

/// Other numbers stay, because they can tell one test from another, or one failure from five.
fn comparable(line: &str) -> String {
    static CHANGING: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?xi) 0x[0-9a-f]+
              | \b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b
              | \b\d{4}-\d\d-\d\d([T\ ]\d\d:\d\d(:\d\d(\.\d+)?)?(Z|[+-]\d\d:?\d\d)?)?
              | \b\d\d:\d\d:\d\d(\.\d+)?
              | \b\d+(\.\d+)?\s*(ms|s|m|secs?|seconds?|minutes?|[km]i?b|bytes|%)\b | \d+%
              | \b\d+\s+(passed|passing|did\snot\srun|not\srun|todo|flaky|skipped|ignored|filtered|deselected|pending|total|tests?|items?|files?|suites?|modules)\b
              | (?-x::\d+)(:\d+)?\b | \(\d+,\s?\d+\) | \bline\s\d+
              | '\s\(\d+\)\spanicked
              | /tmp/[^\s:'\x22)]+",
        )
        .expect("valid pattern")
    });
    // Progress marks grow with every test that is added.
    static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[.sxFE\s\[\]%\d]+$").expect("valid pattern"));
    let line = line.trim();
    if MARKS.is_match(line) { String::new() } else { CHANGING.replace_all(line, "#").into_owned() }
}

/// Works through each package in order, and through different packages at the same time.
fn for_each_package<'a>(
    packages: impl IntoIterator<Item = &'a Package>,
    work: impl Fn(&Package) -> Vec<Outcome> + Copy + Send,
) -> Vec<Outcome> {
    thread::scope(|scope| {
        let workers: Vec<_> = packages.into_iter().map(|package| scope.spawn(move || work(package))).collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("a check thread does not panic")).collect()
    })
}

/// Installs the dependencies the repo already had. Only call this before an agent has changed the worktree.
pub fn set_up(root: &Path, packages: &[Package]) -> Vec<CheckResult> {
    for_each_package(packages, |package| {
        package.setup.iter().map(|command| package.run_trusted(root, command)).collect()
    })
    .into_iter()
    .map(|outcome| outcome.result)
    .collect()
}

/// Installs the dependencies of code that somebody else wrote, which can run their scripts.
///
/// One at a time: package managers lock what packages share with files in `/tmp`, and each sandbox has its own.
pub fn set_up_untrusted(place: &Place, packages: &[Package]) -> Vec<CheckResult> {
    let commands = packages.iter().flat_map(|package| package.setup.iter().map(move |command| (package, command)));
    commands.map(|(package, command)| package.run_for(Purpose::AddDependency, place, command).result).collect()
}

pub fn after_edit(root: &Path, packages: &[Package], file: &str) -> Vec<CheckResult> {
    let place =
        Place { root, surroundings: &Surroundings::default(), is_cancelled: &|| false, progress: &Progress::default() };
    packages
        .iter()
        .filter(|package| package.owns(file))
        .flat_map(|package| package.on_edit.iter().map(|command| package.run(&place, command).result))
        .collect()
}

/// The checks of the untouched code, plus those of packages the agent added.
///
/// The agent can edit the files that define its checks, so the original definitions decide.
/// Also returns the scripts it edited.
pub fn combine(original: Vec<Package>, current: Vec<Package>) -> (Vec<Package>, Vec<String>) {
    let mut edited = Vec::new();
    for package in &original {
        let now = current.iter().find(|other| other.dir == package.dir);
        for (name, script) in &package.scripts {
            if now.and_then(|now| now.scripts.get(name)) != Some(script) {
                let place = if package.dir.is_empty() { String::new() } else { format!("{}/", package.dir) };
                edited.push(format!("The `{name}` script in {place}package.json was `{script}`."));
            }
        }
    }
    let is_new = |package: &Package| !original.iter().any(|known| known.dir == package.dir);
    let added: Vec<_> = current.into_iter().filter(is_new).map(|package| Package { is_new: true, ..package }).collect();
    (original.into_iter().chain(added).collect(), edited)
}

/// The packages with changed files, and those that use them.
///
/// A file outside every package can be read by any of them.
fn affected<'a>(packages: &'a [Package], changed: &[String]) -> Vec<&'a Package> {
    let is_text = |file: &str| file.ends_with(".md") || file.starts_with("LICENSE");
    let has_owner = |file: &str| packages.iter().any(|package| is_inside(file, &package.dir));
    if changed.iter().any(|file| !has_owner(file) && !is_text(file)) {
        return packages.iter().collect();
    }
    let mut dirs: BTreeSet<&str> = packages
        .iter()
        .map(|package| package.dir.as_str())
        .filter(|dir| changed.iter().any(|file| is_inside(file, dir)))
        .collect();
    loop {
        let known = dirs.len();
        let users = packages.iter().filter(|package| package.uses.iter().any(|used| dirs.contains(used.as_str())));
        dirs.extend(users.map(|package| package.dir.as_str()).collect::<Vec<_>>());
        if dirs.len() == known {
            return packages.iter().filter(|package| dirs.contains(package.dir.as_str())).collect();
        }
    }
}

pub fn before_finish(round: &Round, packages: &[Package], changed: &[String]) -> Vec<CheckResult> {
    let run = |package: &Package, command: &[String]| package.run(&round.place, command);
    let affected = affected(packages, changed);
    let formatted: Vec<_> = affected
        .iter()
        .filter(|package| changed.iter().any(|file| package.owns(file)))
        .filter_map(|package| {
            let format = package.format.as_ref()?;
            let now = run(package, &format.check).result;
            if now.passed {
                return None;
            }
            // Code that never followed the formatter would drown the change in unrelated edits.
            let was_followed = (round.before)(package, &format.check).is_ok_and(|before| before.result.passed);
            was_followed.then(|| if round.formats { run(package, &format.apply).result } else { now })
        })
        .collect();
    formatted.into_iter().chain(finish_checks(round, &affected)).collect()
}

/// Runs the finish checks of these packages, whether they changed or not.
pub fn finish_checks(round: &Round, packages: &[&Package]) -> Vec<CheckResult> {
    let run = |package: &Package, command: &[String]| package.run_for(round.purpose, &round.place, command);
    let results = for_each_package(packages.iter().copied(), |package| {
        let commands = package.on_finish.iter();
        commands.map(|command| excuse_old_failure(round, package, command, run(package, command))).collect()
    });
    let is_tidy = LazyLock::new(|| (round.tidy)().is_ok());
    // One package can need what another one builds, and some tests fail by chance. Now everything is built.
    let commands = packages.iter().flat_map(|package| package.on_finish.iter().map(move |command| (package, command)));
    let settled = commands.zip(results).map(|((package, command), outcome)| {
        // Browser tests repeat what fails by themselves, and the app is not fresh any more.
        let is_final = round.purpose == Purpose::Serve;
        if !outcome.result.is_blocking() || is_final || (round.place.is_cancelled)() || !*is_tidy {
            return outcome.result;
        }
        let again = run(package, command).result;
        if again.passed { again } else { outcome.result }
    });
    settled.collect()
}

/// Marks a failure that the untouched code has as well, so that it does not hold the work back.
fn excuse_old_failure(round: &Round, package: &Package, command: &[String], mut now: Outcome) -> Outcome {
    if now.result.passed || (round.place.is_cancelled)() || package.is_new {
        return now;
    }
    let name = format!("{} on the original code", package.name(command));
    let before = || (round.before)(package, command);
    let passed = |before: &Result<Outcome>| before.as_ref().is_ok_and(|before| before.result.passed);
    let before = match round.place.progress.follow(&name, before, passed) {
        Ok(before) => before,
        Err(error) => {
            let output = &now.result.output;
            now.result.output = format!("Could not check whether this failed before: {error:#}\n\n{output}");
            return now;
        }
    };
    if !before.result.passed && !now.failures.is_empty() && !before.failures.is_empty() {
        let new: Vec<_> = now.failures.difference(&before.failures).map(String::as_str).collect();
        now.result.failed_before = new.is_empty();
        if !new.is_empty() {
            let old = now.failures.len() - new.len();
            let old = if old > 0 { format!("\n\nThe other {old} failed before as well.") } else { String::new() };
            now.result.output = format!("These tests passed before:\n{}{old}\n\n{}", new.join("\n"), now.result.output);
        }
    } else if !before.result.passed {
        let is_new = |(line, count): &(&String, &usize)| **count > before.lines.get(*line).copied().unwrap_or(0);
        let new: Vec<_> = now.lines.iter().filter(is_new).map(|(line, _)| line.as_str()).collect();
        now.result.failed_before = new.is_empty();
        // The old failure is not the agent's to fix, and it hides whether the new lines matter.
        now.result.is_for_agent = false;
        if !new.is_empty() {
            let new = new.join("\n");
            now.result.output = format!("This failed before, but now it also says:\n{new}\n\n{}", now.result.output);
        }
    }
    now
}

/// Whether a file decides what the checks look at, or how strict they are.
pub fn is_check_setting(file: &str) -> bool {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?x)(^|/)(\.npmrc|\.yarnrc.*|\.pnpmfile\.c?js|bunfig\.toml|pytest\.ini|tox\.ini|setup\.cfg|conftest\.py
              |\.?ruff\.toml|\.?clippy\.toml|\.?rustfmt\.toml|rust-toolchain.*|build\.rs|\.cargo/config.*
              |biome\.jsonc?|\.flake8|\.?mypy\.ini|\.prettierrc.*|\.oxlintrc.*|deno\.jsonc?|nx\.json|turbo\.json|fastproj(-rules)?\.toml
              |tsconfig.*\.json|\.eslintrc.*|\.mocharc.*|(vite|vitest|jest|eslint|playwright|babel|prettier|cypress)\.config\..*|vitest\.workspace\..*)$",
        )
        .expect("valid pattern")
    });
    NAME.is_match(file)
}

/// How to run the tests that can reach a file. The nearest package that has some knows best.
pub fn test_command<'a>(packages: &'a [Package], file: &str) -> Option<(&'a Package, &'a [String])> {
    let near = packages.iter().filter(|package| is_inside(file, &package.dir));
    let of_package = |package: &'a Package| {
        let is_test = |command: &&Vec<String>| command.iter().any(|word| word == "test" || word == "pytest");
        Some((package, package.on_finish.iter().find(is_test)?.as_slice()))
    };
    near.filter_map(of_package).max_by_key(|(package, _)| package.dir.len())
}

pub fn is_test(file: &str) -> bool {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(^|/)(tests?|__tests__)/|[._-](test|spec)\.\w+$|(^|/)test_[^/]*\.py$").expect("valid pattern")
    });
    NAME.is_match(file)
}

/// The parts of a `package.json` that set up tools. The scripts of checks are compared on their own.
pub fn package_settings(text: &str) -> Option<Value> {
    const PLAIN: [&str; 17] = [
        "name",
        "version",
        "description",
        "keywords",
        "author",
        "license",
        "private",
        "repository",
        "homepage",
        "bugs",
        "scripts",
        "dependencies",
        "devDependencies",
        "peerDependencies",
        "optionalDependencies",
        "packageManager",
        "trustedDependencies",
    ];
    let mut manifest: Value = serde_json::from_str(text).ok()?;
    manifest.as_object_mut()?.retain(|name, _| !PLAIN.contains(&name.as_str()));
    Some(manifest)
}

/// Scripts that other scripts can call and that say something else now, and new ones that run by themselves. The scripts
/// of the checks are compared in `combine`.
pub fn changed_scripts(before: &str, now: &str) -> Vec<String> {
    static BY_ITSELF: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^((pre|post).+|install|prepare|dependencies)$").expect("valid pattern"));
    let scripts = |text: &str| -> BTreeMap<String, Value> {
        let manifest: Value = serde_json::from_str(text).unwrap_or_default();
        let scripts = manifest["scripts"].as_object().cloned().unwrap_or_default();
        scripts.into_iter().filter(|(name, _)| !CHECK_SCRIPTS.contains(&name.as_str())).collect()
    };
    let (before, now) = (scripts(before), scripts(now));
    let edited = before.iter().filter(|(name, script)| now.get(*name) != Some(script)).map(|(name, _)| name);
    let new = now.keys().filter(|name| !before.contains_key(*name) && BY_ITSELF.is_match(name));
    edited.chain(new).cloned().collect()
}

/// The parts of a `Cargo.toml` or `pyproject.toml` that set up checks. Dependencies are not among them.
pub fn manifest_settings(text: &str) -> Option<toml::Table> {
    let mut manifest: toml::Table = text.parse().ok()?;
    let mut settings = toml::Table::new();
    for name in ["tool", "lints", "profile", "test", "lib", "bin"] {
        settings.extend(manifest.remove(name).map(|value| (name.to_owned(), value)));
    }
    // Which files are tests, and which program builds them. The rest is about the package itself.
    let decides = |name: &str| name.starts_with("auto") || matches!(name, "build" | "lints" | "exclude" | "metadata");
    for name in ["package", "workspace"] {
        if let Some(toml::Value::Table(mut table)) = manifest.remove(name) {
            table.retain(|name, _| decides(name));
            settings.insert(name.to_owned(), table.into());
        }
    }
    if let Some(tools) = settings.get_mut("tool").and_then(toml::Value::as_table_mut) {
        // `uv add` keeps its own notes here.
        tools.remove("uv");
    }
    settings.retain(|_, value| value.as_table().is_none_or(|table| !table.is_empty()));
    Some(settings)
}

/// Leaves out the middle of long output.
fn shorten(text: &str) -> String {
    let text = text.trim();
    let count = text.chars().count();
    if count <= START_LIMIT + END_LIMIT {
        return text.to_owned();
    }
    let start: String = text.chars().take(START_LIMIT).collect();
    let end: String = text.chars().skip(count - END_LIMIT).collect();
    format!("{}\n[…]\n{}", start.trim_end(), end.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_output_keeps_its_start_and_its_end() {
        assert_eq!(shorten(" short é\n"), "short é");
        let long = shorten(&format!("the lock file is broken\n{}3 failed\n", "how to use it é\n".repeat(500)));
        assert!(
            long.starts_with("the lock file is broken\n") && long.ends_with("3 failed") && long.contains("\n[…]\n")
        );
        assert!(long.chars().count() < 3_010);
    }

    #[test]
    fn names_the_browser_tests_that_failed() {
        let report = "  1) [chromium] › tests/items.spec.ts:69:3 › Items › Title is required ─────────\n\n    Error: x\n\n\
                      \x20 2) tests/a.spec.ts:7:1 › Mail ──\n  3 failed\n    [chromium] › tests/items.spec.ts:69:3 › Items\n";
        let expected = ["[chromium] › tests/items.spec.ts › Items › Title is required", "tests/a.spec.ts › Mail"];
        assert_eq!(failed_browser_tests(report), expected.map(str::to_owned).into());
    }

    #[test]
    fn the_script_for_the_types_has_several_names() {
        for script in TYPE_SCRIPTS {
            let package =
                javascript("ui", &serde_json::json!({ "scripts": { script: "tsc --noEmit" } }), "pnpm", false);
            let name = |command: &Vec<String>| package.name(command);
            let expected = format!("pnpm run {script} (ui)");
            assert_eq!(package.on_finish().iter().map(name).collect::<Vec<_>>(), std::slice::from_ref(&expected));
            assert_eq!(package.on_edit().iter().map(name).collect::<Vec<_>>(), [expected]);
        }
    }
}
