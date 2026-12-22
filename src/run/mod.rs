//! One agent building one design in its own worktree.
//!
//! Everything about a run lives in its folder, and the agent writes its output to a file there.
//! The server can therefore stop at any moment and pick the run up again later.

mod activity;
mod claude;
pub mod hooks;
mod worktree;

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use self::activity::{Activity, ActivityPage};
use self::claude::Process;
use crate::{
    analyze::analyze,
    checks::{self, CheckResult},
    design::Design,
    graph::Graph,
    preview::Preview,
    review::{self, Review},
};

const POLL: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum State {
    Queued,
    Working { process: Process },
    Checking,
    Ready,
    NeedsYou { reason: String },
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    /// Uses the account's default model when absent.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "default_budget")]
    pub budget_usd: f64,
}

fn default_budget() -> f64 {
    30.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub design: Design,
    pub options: Options,
    pub state: State,
    pub created_at: u64,
    /// The repo inside the worktree. This is a subfolder when the repo is part of a larger git repository.
    pub workspace: PathBuf,
    pub branch: String,
    pub base: String,
    pub session: String,
    pub cost_usd: f64,
    pub turns: u64,
    pub checks: Vec<CheckResult>,
}

/// The folder that holds one run.
#[derive(Debug, Clone)]
pub struct RunDir(PathBuf);

impl RunDir {
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        // A rename is atomic, so a reader never sees half a file.
        let draft = self.file(&format!("{name}.{}.tmp", std::process::id()));
        fs::write(&draft, serde_json::to_vec_pretty(value)?)?;
        fs::rename(draft, self.file(name))?;
        Ok(())
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> Result<T> {
        let path = self.file(name);
        let text = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
        serde_json::from_slice(&text).with_context(|| format!("parse {}", path.display()))
    }

    pub fn run(&self) -> Result<Run> {
        self.read("run.json")
    }

    fn save(&self, run: &Run) -> Result<()> {
        self.write("run.json", run)
    }

    fn base_graph(&self) -> Result<Graph> {
        self.read("base-graph.json")
    }

    pub fn review(&self) -> Result<Review> {
        let run = self.run()?;
        ensure!(self.file("base-graph.json").exists(), "the run is still being set up");
        let after = analyze(&run.workspace)?.architecture;
        Ok(review::compare(self.base_graph()?, after, review::diff(&run.workspace, &run.base)?))
    }

    pub fn preview(&self) -> Result<Preview> {
        Preview::start(&self.run()?.workspace, &self.file("preview"))
    }

    pub fn activity(&self, after: u64) -> Result<ActivityPage> {
        activity::read(&self.file("events.jsonl"), after)
    }
}

/// All runs of one repo.
pub struct Runs {
    repo: PathBuf,
    dir: PathBuf,
}

impl Runs {
    pub fn open(repo: &Path, data: &Path) -> Result<Self> {
        let name = repo.to_string_lossy().replace(['/', '\\'], "-");
        let dir = data.join(name.trim_start_matches('-'));
        fs::create_dir_all(&dir)?;
        Ok(Self { repo: repo.to_owned(), dir })
    }

    pub fn list(&self) -> Result<Vec<Run>> {
        let mut runs = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let run = RunDir(entry?.path());
            if run.file("run.json").exists() {
                runs.push(run.run()?);
            }
        }
        runs.sort_by_key(|run| std::cmp::Reverse(run.created_at));
        Ok(runs)
    }

    pub fn get(&self, id: &str) -> Result<RunDir> {
        ensure!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "invalid run id");
        let run = RunDir(self.dir.join(id));
        ensure!(run.file("run.json").exists(), "there is no run {id}");
        Ok(run)
    }

    pub fn create(&self, design: Design, options: Options) -> Result<RunDir> {
        ensure!(options.budget_usd > 0.0, "the spending limit must be above zero");
        let created_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
        let id = format!("{}-{created_at}", slug(&design.title));
        let dir = RunDir(self.dir.join(&id));
        fs::create_dir(&dir.0)?;
        let branch = format!("fastproj/{id}");
        let worktree = worktree::create(&self.repo, &dir.file("worktree"), &branch)?;
        dir.save(&Run {
            id,
            design,
            options,
            state: State::Queued,
            created_at,
            workspace: worktree.workspace,
            branch,
            base: worktree.base,
            session: uuid::Uuid::new_v4().to_string(),
            cost_usd: 0.0,
            turns: 0,
            checks: Vec::new(),
        })?;
        Ok(dir)
    }
}

fn slug(title: &str) -> String {
    let words: Vec<_> = title
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(5)
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() { "feature".to_owned() } else { words.join("-") }
}

impl RunDir {
    /// Drives a run until it needs a person. Safe to call again after the server restarts.
    pub async fn drive(&self) -> Result<()> {
        if let Err(error) = self.advance().await {
            self.update(|run| run.state = State::NeedsYou { reason: format!("{error:#}") })?;
        }
        Ok(())
    }

    async fn advance(&self) -> Result<()> {
        loop {
            let run = self.run()?;
            match run.state {
                State::Queued => {
                    let dir = self.clone();
                    tokio::task::spawn_blocking(move || dir.prepare(&run)).await??;
                    // The user may have cancelled during a long setup.
                    if self.run()?.state == State::Queued {
                        let process = claude::start(self, &self.run()?, claude::Start::New)?;
                        self.update(|run| run.state = State::Working { process })?;
                    }
                }
                State::Working { process } => {
                    while process.is_alive() {
                        tokio::time::sleep(POLL).await;
                    }
                    let outcome = activity::outcome(&self.file("events.jsonl"))?;
                    self.update(|run| {
                        if let Some(outcome) = &outcome {
                            run.cost_usd = outcome.cost_usd;
                            run.turns = outcome.turns;
                        }
                        // A cancelled run also ends its process, and must stay cancelled.
                        if matches!(run.state, State::Working { .. }) {
                            run.state = match &outcome {
                                Some(outcome) if outcome.succeeded => State::Checking,
                                Some(outcome) => State::NeedsYou { reason: outcome.message.clone() },
                                None => State::NeedsYou {
                                    reason: format!("The agent stopped early. {}", self.agent_errors()),
                                },
                            };
                        }
                    })?;
                }
                State::Checking => {
                    let dir = self.clone();
                    let checks = tokio::task::spawn_blocking(move || dir.check(&run)).await??;
                    worktree::commit(&self.run()?)?;
                    self.update(|run| {
                        let failed: Vec<_> =
                            checks.iter().filter(|check| !check.passed).map(|c| c.name.as_str()).collect();
                        run.state = if failed.is_empty() {
                            State::Ready
                        } else {
                            State::NeedsYou { reason: format!("These checks fail: {}", failed.join(", ")) }
                        };
                        run.checks = checks;
                    })?;
                }
                State::Ready | State::NeedsYou { .. } | State::Cancelled => return Ok(()),
            }
        }
    }

    fn prepare(&self, run: &Run) -> Result<()> {
        self.write("base-graph.json", &analyze(&run.workspace)?.architecture)?;
        let packages = checks::detect(&run.workspace)?;
        for step in checks::set_up(&run.workspace, &packages) {
            ensure!(step.passed, "{} failed: {}", step.name, step.output);
        }
        Ok(())
    }

    /// Runs every finish check and compares the code with the design.
    fn check(&self, run: &Run) -> Result<Vec<CheckResult>> {
        let mut results = checks::before_finish(&run.workspace, &checks::detect(&run.workspace)?);
        let problems = run.design.problems(&self.base_graph()?, &analyze(&run.workspace)?.architecture);
        results.push(CheckResult {
            name: "code matches the design".to_owned(),
            passed: problems.is_empty(),
            output: problems.join("\n"),
        });
        Ok(results)
    }

    pub fn cancel(&self) -> Result<()> {
        let before = self.run()?.state;
        self.update(|run| {
            if matches!(run.state, State::Queued | State::Working { .. }) {
                run.state = State::Cancelled;
            }
        })?;
        if let State::Working { process } = before {
            process.stop()?;
        }
        Ok(())
    }

    /// Continues the same agent conversation with a new instruction.
    pub fn resume(&self, message: &str) -> Result<()> {
        let run = self.run()?;
        ensure!(
            matches!(run.state, State::Ready | State::NeedsYou { .. } | State::Cancelled),
            "this run is still in progress"
        );
        // An agent that never got going has no conversation to continue.
        let state = if self.file("events.jsonl").exists() {
            hooks::forget_attempts(self)?;
            State::Working { process: claude::start(self, &run, claude::Start::Resume(message))? }
        } else {
            State::Queued
        };
        self.update(|run| run.state = state)
    }

    fn update(&self, change: impl FnOnce(&mut Run)) -> Result<()> {
        // The server is the only writer, but its request handlers and drivers run at the same time.
        static WRITER: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = WRITER.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut run = self.run()?;
        change(&mut run);
        self.save(&run)
    }

    fn agent_errors(&self) -> String {
        fs::read_to_string(self.file("agent-errors.txt")).unwrap_or_default().trim().to_owned()
    }
}
