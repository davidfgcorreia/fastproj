//! One agent building one design in its own worktree.
//!
//! Everything about a run lives in its folder, and the agent writes its output to a file there.
//! The server can therefore stop at any moment and pick the run up again later.

mod activity;
mod attempt;
mod claude;
pub mod hooks;
mod promised;
mod proof;
mod rounds;
pub mod worktree;

use std::{
    collections::BTreeSet,
    fs::{self, File, Permissions},
    hash::{DefaultHasher, Hash, Hasher},
    io::ErrorKind,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, PoisonError},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub use self::activity::{Activity, ActivityPage, Effort};
pub use self::attempt::{Attempt, Measure, Measured};
use self::claude::Process;
pub use self::promised::Proven;
pub use self::rounds::Rounds;
use self::worktree::{Conflict, Traces, Unsettled};
use crate::{
    analyze::{Analysis, analyze},
    browser::Browser,
    checks::{self, CheckResult, Outcome, Package, Place, Round},
    config::{BrowserTest, Config},
    demo::{self, Demo, Recording},
    design::Design,
    findings::{self, Finding, Findings, Severity, Status, Subject},
    git::IGNORED,
    git::{git, worktree_of, write_inside},
    github::{self, OpenRequest, Order, Plan, PullRequest},
    graph::Graph,
    installed,
    learn::Remark,
    local::{self, MergePlan},
    preview::Preview,
    progress::{Progress, Step},
    report::{self, App, Loaded, Look as PageLook, PageSpeed, Report, Shot, Side, Speed},
    review::{self, News, Review},
    rules::{self, Break, BreakKey, Rule, Rules},
    sandbox::{DOWNLOADS, Purpose},
    surroundings::Surroundings,
};

/// The files the agent wrote itself, one per line.
const WRITTEN: &str = "written.txt";
const FINDINGS: &str = "findings.json";
/// What the last checks asked a person, see `RunDir::question`.
const ASKED: &str = "asked.json";
const BASE_GRAPH: &str = "base-graph.json";
/// Where the code from before the run breaks the rules.
const OLD_BREAKS: &str = "old-breaks.json";
/// More than this at once is hard to compare, and keeps the computer busy.
const MOST_ATTEMPTS: usize = 4;
/// What was written to in the installed packages, in words.
const REWRITTEN: &str = "rewritten.json";
/// The version of fastproj that made the base graph.
const ANALYZER: &str = "analyzer.json";
/// What the review of an earlier turn said.
const EARLIER_FINDINGS: &str = "earlier-findings.json";
const PULL_REQUEST: &str = "pull-request.json";
const BUILD: &str = "Build the feature described in your brief.";
const FINISH: &str = "The tickets of this feature are built, and their work is joined in your folder. \
    Read it as a whole against your brief. Connect what is missing, fix what does not fit together, and write the demo. \
    Do not build again what is there.";
const PROGRESS: &str = "progress.json";
const REPORT: &str = "report.json";
/// The steps that get into the app. It lies next to the runs.
const WAY_IN: &str = "way-in.json";
/// The conflicts from the last time the user's branch was brought in.
const CONFLICTS: &str = "conflicts.json";
/// The folder with the pictures of the blocks that changed.
const LOOKS: &str = "looks";
/// The versions of the code that the user has looked at, see `Seen`.
const SEEN: &str = "seen.json";
const RECORDING: &str = "recording.json";
const POLL: Duration = Duration::from_millis(300);
const SAVE_LIMIT: Duration = Duration::from_secs(5);
/// Checks that are stopped end their programs and containers first.
const STOP_LIMIT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum State {
    Queued,
    Working {
        /// Absent while the agent is being started.
        process: Option<Process>,
        /// Where the output of this turn begins in the event file.
        from: u64,
    },
    Checking,
    Ready,
    NeedsYou {
        reason: String,
    },
    Cancelled,
}

fn is_waiting(state: &State) -> bool {
    matches!(state, State::Ready | State::NeedsYou { .. } | State::Cancelled)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Options {
    /// Uses the account's default model when absent.
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "default_budget")]
    pub budget_usd: f64,
    /// Whether each part of the design gets its own agent. A design with one part does not need that.
    #[serde(default)]
    pub team: bool,
    /// Whether another agent reads the change once its checks pass.
    #[serde(default = "yes")]
    pub review: bool,
    /// Files that the agent only writes tests for.
    #[serde(default)]
    pub tests_for: Vec<String>,
    /// Sentences that have to be true for every input, and that the agent has to prove.
    #[serde(default)]
    pub promises: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            model: None,
            budget_usd: default_budget(),
            team: false,
            review: yes(),
            tests_for: Vec::new(),
            promises: Vec::new(),
        }
    }
}

fn yes() -> bool {
    true
}

fn default_budget() -> f64 {
    30.0
}

/// Where code that was already finished came from.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Source {
    PullRequest(OpenRequest),
    /// A branch of the user, or what they have not committed.
    Local {
        branch: Option<String>,
        /// The one commit that this is about. It is on the user's branch already.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        commit: Option<String>,
    },
}

/// The feature that a run belongs to, and the ticket it builds. Without a ticket it finishes the whole feature.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartOf {
    pub feature: String,
    pub ticket: Option<u32>,
}

/// How one of several attempts is done.
#[derive(Debug, Clone, Deserialize)]
pub struct Way {
    pub text: String,
    /// Another model than the rest.
    #[serde(default)]
    pub model: Option<String>,
}

/// Work on a feature that several agents build.
pub struct Assignment {
    pub design: Design,
    pub options: Options,
    pub part: PartOf,
    /// The commit it starts from.
    pub commit: String,
    /// The commit it is compared with.
    pub base: String,
    /// File names and pages that show how the result has to look.
    pub mockups: Vec<(String, String)>,
}

/// Where a new run starts.
#[derive(Default)]
struct Origin {
    commit: String,
    base: Option<String>,
    source: Option<Source>,
    part: Option<PartOf>,
    attempt: Option<Attempt>,
}

/// Finished code to check and review. Its commits are in the user's repository.
pub struct TakenIn {
    pub title: String,
    pub goal: String,
    pub head: String,
    /// The commit it is compared with.
    pub base: String,
    pub source: Source,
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
    /// Where finished code came from. `None` when an agent builds a design.
    #[serde(default)]
    pub source: Option<Source>,
    #[serde(default)]
    pub part: Option<PartOf>,
    /// When several agents try the same.
    #[serde(default)]
    pub attempt: Option<Attempt>,
    /// What its agent still has to be told. Kept until an agent has started with it.
    #[serde(default)]
    pub unheard: Vec<String>,
    /// What its agent was started with, until it has answered.
    #[serde(default)]
    pub telling: Vec<String>,
    /// Whether its work was on the branch of the user when they last looked at it.
    #[serde(default)]
    pub is_merged: bool,
    /// What the user told the agent after the design, in their own words.
    #[serde(default)]
    pub messages: Vec<String>,
    #[serde(default)]
    pub effort: Effort,
    /// What the agents that read the change have cost.
    #[serde(default)]
    pub review_usd: f64,
    /// Work of others that still has to be merged into the worktree. Until then, nothing else may happen to the run.
    #[serde(default)]
    pub incoming: Option<Incoming>,
    /// The last commit of others that was merged into the worktree.
    #[serde(default)]
    pub taken_in: Option<String>,
    /// What a person has looked at and found right, although a check asks about it. See `RunDir::question`.
    #[serde(default)]
    pub accepted: BTreeSet<String>,
    pub checks: Vec<CheckResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Incoming {
    commit: String,
    /// The name of the branch that the commit is from.
    from: String,
    /// The commit of the run before the merge, from when it begins. As long as this is here, the worktree can be half
    /// merged.
    #[serde(default)]
    start: Option<String>,
}

const NOTHING_LOST: &str = "nothing of your branch is lost";
/// The parts of the results that decide what to think of a run.
#[derive(Debug, Serialize)]
pub struct Digest {
    /// Nobody read the change, although somebody should have.
    pub is_unread: bool,
    /// What the change does, in the words of the reviewer.
    pub summary: String,
    pub bugs: usize,
    pub risks: usize,
    pub suggestions: usize,
    /// The title of the most serious finding.
    pub worst: Option<String>,
    /// The place in the report of the page that shows the change best.
    pub cover: Option<usize>,
    pub has_before: bool,
    /// Pages with the change that could not be opened, so nobody knows how they look.
    pub unseen: Vec<String>,
    /// Those pages lead to where people sign in.
    pub is_locked: bool,
}

impl Digest {
    fn new(findings: Option<Findings>, report: Option<Report>) -> Self {
        let is_unread = findings.as_ref().is_some_and(|findings| findings.problem.is_some());
        let findings = findings.unwrap_or_default();
        let open: Vec<_> = findings.items.iter().filter(|item| item.status == Status::Open).collect();
        let count = |severity| open.iter().filter(|item| item.severity == severity).count();
        let pages = report.map(|report| report.pages).unwrap_or_default();
        let is_shown = |loaded: &Loaded| matches!(loaded, Loaded::Shown(_));
        let find =
            |is_good: &dyn Fn(&PageSpeed) -> bool| pages.iter().position(|it| is_shown(&it.after) && is_good(it));
        let cover = find(&|it| it.look == PageLook::Different)
            .or_else(|| find(&|it| it.before == Loaded::Absent))
            .or_else(|| find(&|it| it.filled_look == PageLook::Different || it.phone_look == PageLook::Different));
        // A page to sign in sends away who is signed in already. That is how it should be.
        let is_way_in = |page: &PageSpeed| {
            matches!(&page.after, Loaded::Failed { problem } if problem.starts_with("It leads to ") && !asks_to_sign_in(problem))
                && is_for_strangers(&page.path)
        };
        let is_unseen =
            |page: &&PageSpeed| matches!(page.after, Loaded::Failed { .. } | Loaded::Unknown) && !is_way_in(page);
        let is_sign_in =
            |page: &PageSpeed| matches!(&page.after, Loaded::Failed { problem } if asks_to_sign_in(problem));
        Self {
            is_unread,
            is_locked: pages.iter().any(is_sign_in),
            unseen: pages.iter().filter(is_unseen).map(|page| page.path.clone()).collect(),
            summary: findings.summary,
            bugs: count(Severity::Bug),
            risks: count(Severity::Risk),
            suggestions: count(Severity::Suggestion),
            worst: open.iter().min_by_key(|item| item.severity).map(|item| item.title.clone()),
            has_before: cover.is_some_and(|index| pages[index].look == PageLook::Different),
            cover,
        }
    }
}

/// The app sent the browser to another page instead, whose address says what it is for.
fn asks_to_sign_in(problem: &str) -> bool {
    problem.strip_prefix("It leads to ").is_some_and(is_for_strangers)
}

/// The address of a page for people who are not signed in.
fn is_for_strangers(path: &str) -> bool {
    let path = path.to_lowercase();
    ["login", "signin", "sign-in", "signup", "sign-up", "register", "password", "auth"]
        .iter()
        .any(|word| path.contains(word))
}

const NOT_WEAKENED: &str = "nothing weakened the checks";
const BUILT: &str = "something was built";
const NUMBER: &str = "the measured number is better";
/// Checks that ask something only a person can answer.
const QUESTIONS: [&str; 3] = [NOTHING_LOST, NOT_WEAKENED, BUILT];

impl Run {
    /// Keeps a message for the agent. One that it already has to hear is not added again.
    fn tell(&mut self, message: &str) {
        let message = message.trim();
        if !message.is_empty() && !self.unheard.iter().any(|known| known == message) {
            self.unheard.push(message.to_owned());
        }
    }

    /// One ticket of a feature cannot be shown or measured on its own yet.
    pub fn is_ticket(&self) -> bool {
        self.part.as_ref().is_some_and(|part| part.ticket.is_some())
    }

    pub fn cost_usd(&self) -> f64 {
        self.effort.cost_usd + self.review_usd
    }

    /// Whether its agent has nothing left to spend, so that only a higher limit lets it go on.
    pub fn is_over_limit(&self) -> bool {
        matches!(self.state, State::NeedsYou { .. }) && self.cost_usd() >= self.options.budget_usd
    }

    /// Whether everything that holds it back is for a person to judge.
    pub fn is_question(&self) -> bool {
        let mut failed = self.checks.iter().filter(|check| check.is_blocking()).peekable();
        matches!(self.state, State::NeedsYou { .. })
            && failed.peek().is_some()
            && failed.all(|check| QUESTIONS.contains(&check.name.as_str()))
    }

    /// Whether it finishes a feature that tickets have built.
    fn is_whole(&self) -> bool {
        self.part.as_ref().is_some_and(|part| part.ticket.is_none())
    }
}

/// What the user sees of a finished run, next to the review.
#[derive(Serialize)]
pub struct Results {
    report: Option<Report>,
    recording: Option<Recording>,
    findings: Option<Findings>,
    pull_request: Option<PullRequest>,
}

/// The folder that holds one run.
/// A version of the code that the user has looked at.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Look {
    /// In milliseconds since 1970.
    at: u64,
    /// As git keeps it. It is gone some weeks later, and then there is nothing to compare with.
    tree: String,
    /// The build of fastproj that made the graph.
    build: String,
    graph: Graph,
}

/// The newest version that the user has looked at, and the one before it.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Seen {
    latest: Option<Look>,
    before: Option<Look>,
}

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

    /// The graph of the code from before the run.
    ///
    /// It is only comparable with a graph from the same version of fastproj, so another version makes it again. So does
    /// another base.
    fn base_graph(&self, run: &Run) -> Result<Graph> {
        if self.read::<String>(ANALYZER).ok() != Some(basis(run)?) {
            self.save_base_graph(run, &worktree::base_code(run, &self.bases()?)?)?;
        }
        self.read(BASE_GRAPH)
    }

    /// Puts the worktree back when a merge that fastproj began there was cut short. A merge of the user is left alone.
    fn undo_merge(&self) -> Result<()> {
        let run = self.run()?;
        let Some(Incoming { commit, start: Some(start), .. }) = &run.incoming else { return Ok(()) };
        worktree::undo_merge(&run, start, commit)?;
        self.update(|run| {
            if let Some(incoming) = &mut run.incoming {
                incoming.start = None;
            }
        })
    }

    /// Merges what is incoming into the worktree. The agent goes on when it has something to settle, and otherwise the
    /// checks run again. When this is cut short, it starts from the beginning.
    fn take_in(&self) -> Result<()> {
        self.undo_merge()?;
        let run = self.run()?;
        let incoming = run.incoming.clone().context("nothing is incoming")?;
        // Also a merge that the user made here by hand.
        worktree::commit(&run)?;
        let start = git(&run.workspace, &["rev-parse", "HEAD"])?;
        self.update(|run| run.incoming = Some(Incoming { start: Some(start), ..incoming.clone() }))?;
        let is_done = self.merge(&run, &incoming);
        // Its agent has to hear about the conflicts, so a run that was stopped does all of this again when it goes on.
        if !matches!(is_done, Ok(true)) {
            self.undo_merge()?;
        }
        is_done.map(drop)
    }

    /// Returns whether everything was saved. It is not when the user stopped the run.
    fn merge(&self, run: &Run, Incoming { commit, from, .. }: &Incoming) -> Result<bool> {
        let run = Run { base: commit.clone(), ..run.clone() };
        let before = worktree::base_code(&run, &self.bases()?)?;
        let analysis = analyze(&before)?;
        let packages = checks::detect(&before)?;
        // What nobody decided the last time is still open.
        let earlier = self.conflicts()?.into_iter().filter(|conflict| conflict.is_undecided(&run)).collect::<Vec<_>>();
        let conflicts = worktree::bring_in(&run, commit)?;
        let is_known = |file: &str| conflicts.iter().any(|conflict| conflict.file == file);
        let earlier =
            earlier.into_iter().filter(|conflict| !is_known(&conflict.file)).map(|conflict| conflict.renewed(&run));
        let conflicts: Vec<_> = earlier.chain(conflicts.iter().cloned()).collect();
        let place = Place {
            root: &run.workspace,
            surroundings: &Surroundings::default(),
            is_cancelled: &|| self.run().is_ok_and(|run| run.state == State::Cancelled),
            progress: &Progress::default(),
        };
        // The other side can need new packages. When this goes wrong, for example because the lockfile has a conflict,
        // the checks tell the agent.
        if let Ok(packages) = checks::detect(&run.workspace) {
            checks::set_up_untrusted(&place, &packages);
        }
        if self.run()?.state == State::Cancelled {
            return Ok(false);
        }
        self.write(CONFLICTS, &conflicts)?;
        self.save_analysis(&run, &before, &analysis)?;
        self.write("packages.json", &packages)?;
        hooks::forget_checked(self)?;
        self.forget_results()?;
        self.update(|run| {
            run.base = commit.clone();
            run.taken_in = Some(commit.clone());
            run.incoming = None;
            run.is_merged = false;
            run.checks.clear();
            if !conflicts.is_empty() {
                run.tell(&describe_conflicts(&conflicts, commit, from));
            }
        })?;
        Ok(true)
    }

    fn unsettled(&self, run: &Run) -> Result<Unsettled> {
        worktree::unsettled(run, &self.conflicts()?)
    }

    fn conflicts(&self) -> Result<Vec<Conflict>> {
        if self.file(CONFLICTS).exists() { self.read(CONFLICTS) } else { Ok(Vec::new()) }
    }

    fn save_base_graph(&self, run: &Run, code: &Path) -> Result<()> {
        self.save_analysis(run, code, &analyze(code)?.analysis)
    }

    fn save_analysis(&self, run: &Run, code: &Path, before: &Analysis) -> Result<()> {
        self.note_promises(code, before)?;
        let breaks: BTreeSet<BreakKey> = self.rules()?.breaks(before)?.iter().map(Break::key).collect();
        self.write(OLD_BREAKS, &breaks)?;
        self.write(BASE_GRAPH, &before.architecture)?;
        self.write(ANALYZER, &basis(run)?)
    }

    /// The rules as they were in the folder of the user when the run began, so an agent has no say in them.
    pub fn rules(&self) -> Result<Rules> {
        Rules::read(&self.0)
    }

    /// Where the code from before the runs of this repo is.
    fn bases(&self) -> Result<PathBuf> {
        Ok(self.0.parent().context("a run lies in the folder of its repo")?.join("bases"))
    }

    pub fn review(&self) -> Result<Review> {
        let run = self.run()?;
        ensure!(self.file(BASE_GRAPH).exists(), "the run is still being set up");
        let after = analyze(&run.workspace)?.architecture.clone();
        Ok(review::compare(self.base_graph(&run)?, after, review::diff(&run.workspace, &run.base)?))
    }

    /// Remembers that the user looks at the run now, and says what changed since they looked at another version of it.
    pub fn look_at(&self) -> Result<Option<News>> {
        let run = self.run()?;
        if !is_waiting(&run.state) || Driver::is_active(&self.0) || !self.file(BASE_GRAPH).exists() {
            return Ok(None);
        }
        let mut seen: Seen = self.read(SEEN).unwrap_or_default();
        let tree = worktree::tree(&run)?;
        let graph = analyze(&run.workspace)?.architecture.clone();
        let build = &build()?.1;
        let look = Look { at: now()?, tree: tree.clone(), build: build.clone(), graph: graph.clone() };
        match seen.latest.take() {
            Some(latest) if latest.tree == tree => seen.latest = Some(Look { at: latest.at, ..look }),
            latest => seen = Seen { before: latest.or(seen.before), latest: Some(look) },
        }
        self.write(SEEN, &seen)?;
        let Some(before) = seen.before.filter(|before| before.tree != tree && before.build == *build) else {
            return Ok(None);
        };
        let Ok(files) = review::diff(&run.workspace, &before.tree) else { return Ok(None) };
        let whole = review::compare(self.base_graph(&run)?, graph.clone(), review::diff(&run.workspace, &run.base)?);
        Ok(Some(review::compare(before.graph, graph, files).into_news(before.at, &whole)))
    }

    pub fn preview(&self) -> Result<Preview> {
        let run = self.run()?;
        // The server's git commands must never run at the same time as agent code.
        ensure!(
            is_waiting(&run.state) && !Driver::is_active(&self.0),
            "the app can be shown when the agent has stopped"
        );
        let preview = self.fresh_app(&run.workspace, &run, "live-app")?;
        // Without a demo, or without Chrome, the pages open the way a new visitor sees them.
        if let Some(demo) = self.demo(&run)
            && let Ok(mut browser) = Browser::open()
        {
            demo.rush(&mut browser, &preview.url);
            let _ = preview.share_session(&mut browser);
        }
        Ok(preview)
    }

    pub fn activity(&self, after: u64) -> Result<ActivityPage> {
        activity::read(&self.file("events.jsonl"), after)
    }
}

/// Where the running program is, and what tells this build of fastproj from another.
///
/// Both are looked up once. When the program is updated while it runs, its file is gone, and another one takes its place.
fn build() -> Result<&'static (PathBuf, String)> {
    static BUILD: OnceLock<(PathBuf, String)> = OnceLock::new();
    if let Some(build) = BUILD.get() {
        return Ok(build);
    }
    let program = std::env::current_exe()?;
    let info = fs::metadata(&program)?;
    let changed = info.modified()?.duration_since(UNIX_EPOCH)?.as_nanos();
    Ok(BUILD.get_or_init(|| (program, format!("{}-{changed}", info.len()))))
}

/// In milliseconds since 1970.
fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64)
}

fn basis(run: &Run) -> Result<String> {
    Ok(format!("{} {}", build()?.1, run.base))
}

/// All runs of one repo.
pub struct Runs {
    repo: PathBuf,
    dir: PathBuf,
    /// Held while the server lives. Two servers would both drive the same runs.
    lock: File,
    /// Two rounds that end at the same time must not both start the next one.
    rounds: Mutex<()>,
}

/// Closing the file is not enough. A program that is being started at that moment still has it open.
impl Drop for Runs {
    fn drop(&mut self) {
        let _ = self.lock.unlock();
    }
}

impl Runs {
    pub fn open(repo: &Path, data: &Path) -> Result<Self> {
        let name = repo.to_string_lossy().replace(['/', '\\'], "-");
        let dir = data.join(name.trim_start_matches('-'));
        fs::create_dir_all(&dir)?;
        let lock = File::create(dir.join("lock"))?;
        lock.try_lock().context("fastproj is already open for this repo")?;
        build()?;
        Ok(Self { repo: repo.to_owned(), dir, lock, rounds: Mutex::new(()) })
    }

    /// The demo of the newest finished run. Without one, only the way into the app, as far as a run found it.
    pub fn demo(&self) -> Option<Demo> {
        let runs = self.list().unwrap_or_default();
        let demo = runs.iter().find_map(|dir| {
            let run = dir.run().ok().filter(|run| run.state == State::Ready)?;
            dir.demo(&run)
        });
        demo.or_else(|| {
            let start = serde_json::from_slice(&fs::read(self.dir.join(WAY_IN)).ok()?).ok()?;
            Some(Demo { start, steps: Vec::new() })
        })
    }

    pub fn repo(&self) -> &Path {
        &self.repo
    }

    /// Where everything about the repo is kept.
    pub fn folder(&self) -> &Path {
        &self.dir
    }

    /// Every run, the newest first.
    pub fn list(&self) -> Result<Vec<RunDir>> {
        let mut runs = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let run = RunDir(entry?.path());
            if run.file("run.json").exists() {
                runs.push((run.run()?.created_at, run));
            }
        }
        runs.sort_by_key(|(created_at, _)| std::cmp::Reverse(*created_at));
        Ok(runs.into_iter().map(|(_, run)| run).collect())
    }

    pub fn get(&self, id: &str) -> Result<RunDir> {
        ensure!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "invalid run id");
        let run = RunDir(self.dir.join(id));
        ensure!(run.file("run.json").exists(), "there is no run {id}");
        Ok(run)
    }

    /// Removes a run, its worktree and its branch. What the agent built is gone unless it was merged or published.
    pub fn delete(&self, id: &str) -> Result<()> {
        let dir = self.get(id)?;
        let driver = Driver::take(&dir.0);
        let run = dir.run()?;
        ensure!(driver.is_some() && is_waiting(&run.state), "stop the run before you delete it");
        // Another one would take its place.
        if let Some(attempt) = &run.attempt {
            self.end_rounds(&attempt.group, "You deleted a round.")?;
        }
        worktree::remove(&self.repo, &dir.file("worktree"), &run.branch)?;
        // The kernel makes folders in here that nobody may read.
        let layers = fs::read_dir(dir.file("cargo")).into_iter().flatten().flatten().map(|layer| layer.path());
        // Older runs have a single layer, which is the folder itself.
        let layers = layers.chain([dir.file("cargo")]);
        let scratch = layers.map(|layer| layer.join("scratch"));
        let locked = scratch.flat_map(|scratch| {
            let parts = DOWNLOADS.map(|name| scratch.join(name).join("work"));
            parts.into_iter().chain([scratch.join("work")])
        });
        for locked in locked.filter(|folder| folder.exists()) {
            fs::set_permissions(locked, Permissions::from_mode(0o700))?;
        }
        fs::remove_dir_all(&dir.0).with_context(|| format!("remove {}", dir.0.display()))
    }

    /// What merging a run into the branch the user is on would do.
    pub fn plan_merge(&self, id: &str) -> Result<MergePlan> {
        let run = self.mergeable(id)?;
        let dir = self.get(id)?;
        let undecided = dir.unsettled(&run)?.undecided;
        let plan = MergePlan { undecided, ..local::plan_merge(&self.repo, &run.branch, &run.base)? };
        dir.note_merge(&run, &plan)?;
        Ok(plan)
    }

    pub fn merge(&self, id: &str) -> Result<MergePlan> {
        let run = self.mergeable(id)?;
        let plan = local::merge(&self.repo, &run.branch, &run.base, &run.design.title)?;
        self.get(id)?.note_merge(&run, &plan)?;
        Ok(plan)
    }

    /// Brings what changed on the user's branch into a run. Its agent settles the conflicts, and the checks run again.
    pub fn resolve(&self, id: &str) -> Result<()> {
        let run = self.mergeable(id)?;
        let into = local::plan_merge(&self.repo, &run.branch, &run.base)?.into;
        let commit = git(&self.repo, &["rev-parse", "--verify", "HEAD"])?;
        let dir = self.get(id)?;
        let _driver = Driver::take(&dir.0).context("the last turn is still stopping, try again in a moment")?;
        dir.expect(&commit, &into)?;
        dir.take_in().inspect_err(|_| {
            let _ = dir.update(|now| {
                now.state = run.state;
                // One that could not be undone yet is still noted, so that it is undone before anything else happens.
                now.incoming.take_if(|incoming| incoming.start.is_none());
            });
        })
    }

    /// What the user said about the work of agents, the newest run first.
    pub fn remarks(&self) -> Result<Vec<Remark>> {
        let mut all = Vec::new();
        for dir in self.list()? {
            let run = dir.run()?;
            // Attempts at one thing and tickets of one feature are one task.
            let group = run.attempt.as_ref().map(|attempt| &attempt.group);
            let subject = group.or(run.part.as_ref().map(|part| &part.feature)).unwrap_or(&run.id);
            let remark = |text: String, is_dismissed| Remark {
                subject: subject.clone(),
                task: run.design.title.clone(),
                text,
                is_dismissed,
            };
            all.extend(run.messages.iter().map(|message| remark(message.clone(), false)));
            for file in [FINDINGS, EARLIER_FINDINGS] {
                let findings: Findings = dir.read(file).unwrap_or_default();
                let judged = findings.items.into_iter().filter(|finding| finding.status != Status::Open);
                all.extend(judged.map(|finding| {
                    let is_dismissed = finding.status == Status::Dismissed;
                    let start = if is_dismissed { "" } else { "Fix this: " };
                    remark(format!("{start}{}. {}", finding.title.trim_end_matches('.'), finding.why), is_dismissed)
                }));
            }
        }
        Ok(all)
    }

    /// A run that the user can steer on its own. Tickets share their agents and are steered through their feature.
    pub fn steerable(&self, id: &str) -> Result<RunDir> {
        let run = self.get(id)?;
        ensure!(!run.run()?.is_ticket(), "this is one ticket of a feature. Steer it on the page of the feature");
        Ok(run)
    }

    /// A run that stands still, with all of its work on its branch.
    fn mergeable(&self, id: &str) -> Result<Run> {
        ensure!(!self.get(id)?.run()?.is_ticket(), "this is one ticket of a feature. Merge the whole feature instead");
        self.standing_still(id)
    }

    fn standing_still(&self, id: &str) -> Result<Run> {
        let dir = self.get(id)?;
        let run = dir.run()?;
        ensure!(is_waiting(&run.state) && !Driver::is_active(&dir.0), "wait until the run has stopped");
        let is_whole =
            !matches!(run.source, Some(Source::PullRequest(_) | Source::Local { branch: None, commit: None }));
        ensure!(is_whole, "this run is a copy of work that lives elsewhere");
        dir.undo_merge()?;
        let marked = dir.unsettled(&run)?.marked.join(", ");
        ensure!(marked.is_empty(), "Conflicts are not settled yet in {marked}. Tell the agent to continue.");
        worktree::commit(&run)?;
        Ok(run)
    }

    pub fn create(&self, design: Design, options: Options) -> Result<RunDir> {
        self.add(design, options, Origin { commit: "HEAD".to_owned(), ..Origin::default() })
    }

    /// Starts several runs from the same commit. `ways` says how each one has to do it, and with which model.
    pub fn attempt(
        &self,
        design: &Design,
        options: &Options,
        ways: Vec<Way>,
        measure: Option<&Measure>,
    ) -> Result<Vec<RunDir>> {
        ensure!((2..=MOST_ATTEMPTS).contains(&ways.len()), "try it in two to {MOST_ATTEMPTS} ways");
        ensure!(measure.is_none_or(|it| !it.command.trim().is_empty()), "say which command prints the number");
        // The user can commit while these are made, and all have to begin at the same code.
        let commit = git(&self.repo, &["rev-parse", "--verify", "HEAD"]).context("the repo needs a commit")?;
        let group = uuid::Uuid::new_v4().to_string();
        let mut made: Vec<RunDir> = Vec::new();
        for (index, Way { text, model }) in ways.into_iter().enumerate() {
            let attempt = Attempt {
                group: group.clone(),
                number: index + 1,
                way: text.trim().to_owned(),
                measure: measure.cloned(),
                ..Attempt::default()
            };
            let origin = Origin { commit: commit.clone(), attempt: Some(attempt), ..Origin::default() };
            let options = Options { model: model.or_else(|| options.model.clone()), ..options.clone() };
            match self.add(design.clone(), options, origin) {
                Ok(run) => made.push(run),
                Err(error) => {
                    // Fewer than were asked for would look like a finished comparison.
                    for run in &made {
                        run.cancel()?;
                        self.delete(&run.run()?.id)?;
                    }
                    return Err(error);
                }
            }
        }
        Ok(made)
    }

    /// Keeps one of several attempts. The others stop, and stay where they are until the user deletes them.
    pub fn keep(&self, id: &str) -> Result<()> {
        let attempt = self.get(id)?.run()?.attempt.context("this is not one of several attempts")?;
        self.end_rounds(&attempt.group, "You kept one.")?;
        for other in self.list()? {
            let run = other.run()?;
            if run.attempt.as_ref().is_none_or(|it| it.group != attempt.group) {
                continue;
            }
            let is_dropped = run.id != id;
            other.update(|run| run.attempt.iter_mut().for_each(|attempt| attempt.is_dropped = is_dropped))?;
            if is_dropped {
                other.cancel()?;
            }
        }
        Ok(())
    }

    pub fn assign(&self, assignment: Assignment) -> Result<RunDir> {
        let Assignment { design, options, part, commit, base, mockups } = assignment;
        let dir =
            self.add(design, options, Origin { commit, base: Some(base), part: Some(part), ..Origin::default() })?;
        if !mockups.is_empty() {
            let workspace = dir.run()?.workspace;
            let folder = workspace.join(demo::FOLDER);
            // An agent can have committed a link in its place.
            if folder.is_symlink() {
                fs::remove_file(folder)?;
            }
            for (name, page) in mockups {
                write_inside(&workspace, &format!("{}/mockups/{name}", demo::FOLDER), page.as_bytes())?;
            }
        }
        Ok(dir)
    }

    /// Brings what other tickets made into the run of a ticket. `drive` does the work.
    pub fn catch_up(&self, id: &str, commit: &str) -> Result<()> {
        self.standing_still(id)?;
        self.get(id)?.expect(commit, "of the feature")
    }

    /// The commit with all work of a run that is ready.
    pub fn finished_commit(&self, id: &str) -> Result<String> {
        let run = self.standing_still(id)?;
        ensure!(run.state == State::Ready, "the run is not ready");
        git(&run.workspace, &["rev-parse", "HEAD"])
    }

    /// Checks and reviews finished code like the work of an agent.
    pub fn take_in(&self, taken: TakenIn, options: Options) -> Result<RunDir> {
        let (title, goal) = (taken.title.clone(), taken.goal.clone());
        let origin =
            Origin { commit: taken.head, base: Some(taken.base), source: Some(taken.source), ..Origin::default() };
        self.add(Design { title, goal, blocks: Vec::new(), links: Vec::new() }, options, origin)
    }

    fn add(&self, design: Design, options: Options, origin: Origin) -> Result<RunDir> {
        ensure!(options.budget_usd > 0.0, "the spending limit must be above zero");
        proof::can_test(&self.repo, &options.tests_for)?;
        let rules = Rules::read(&self.repo)?;
        let created_at = now()?;
        let id = format!("{}-{created_at}", slug(&design.title));
        let dir = RunDir(self.dir.join(&id));
        fs::create_dir(&dir.0)?;
        let branch = format!("fastproj/{id}");
        fs::write(dir.file(IGNORED), format!("{}\n{}/\n", worktree::ignored_everywhere(&self.repo), demo::FOLDER))?;
        rules.save(&dir.0)?;
        let worktree = worktree::create(&self.repo, &dir.file("worktree"), &branch, &origin.commit)?;
        dir.save(&Run {
            id,
            design,
            options,
            state: State::Queued,
            created_at,
            workspace: worktree.workspace,
            branch,
            base: origin.base.unwrap_or(worktree.base),
            source: origin.source,
            part: origin.part,
            attempt: origin.attempt,
            session: uuid::Uuid::new_v4().to_string(),
            messages: Vec::new(),
            effort: Effort::default(),
            review_usd: 0.0,
            incoming: None,
            unheard: Vec::new(),
            telling: Vec::new(),
            is_merged: false,
            taken_in: None,
            accepted: BTreeSet::new(),
            checks: Vec::new(),
        })?;
        Ok(dir)
    }
}

fn describe_conflicts(conflicts: &[Conflict], commit: &str, from: &str) -> String {
    let list = |is_marked| {
        let files = conflicts.iter().filter(|conflict| conflict.is_marked == is_marked);
        files.map(|conflict| format!("\n- {}", conflict.file)).collect::<String>()
    };
    let mut text = format!("The branch {from} has moved on, and its changes are now merged into your worktree.");
    let (marked, unmarked) = (list(true), list(false));
    if !marked.is_empty() {
        text += &format!(
            " Both sides changed the same places in these files:\n{marked}\n\nEach place is marked with <<<<<<<, \
             ======= and >>>>>>>. The first part is your work and the second is from {from}. Settle every one so that \
             both changes keep doing what they were made for, and remove the marks."
        );
    }
    if !unmarked.is_empty() {
        text += &format!(
            "\n\nThese files have no marks, because one side deleted them or they are not text:\n{unmarked}\n\n`git \
             show {commit}:./<file>` prints the version of {from}. Decide what each file should be."
        );
    }
    format!("{text}\n\nThen look for code elsewhere that {from} changed and your work relies on.")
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

/// Marks a run as being driven, so that two loops never work on the same run.
struct Driver<'a>(&'a Path);

static DRIVEN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

impl<'a> Driver<'a> {
    /// Only makes one when nobody has it, because dropping it frees the run.
    fn take(run: &'a Path) -> Option<Self> {
        DRIVEN.lock().unwrap_or_else(PoisonError::into_inner).insert(run.to_owned()).then(|| Self(run))
    }

    fn is_active(run: &Path) -> bool {
        DRIVEN.lock().unwrap_or_else(PoisonError::into_inner).contains(run)
    }
}

impl Drop for Driver<'_> {
    fn drop(&mut self) {
        DRIVEN.lock().unwrap_or_else(PoisonError::into_inner).remove(self.0);
    }
}

impl RunDir {
    /// Drives a run until it needs a person. Safe to call again after the server restarts.
    pub async fn drive(&self) -> Result<()> {
        let Some(_driver) = Driver::take(&self.0) else { return Ok(()) };
        if let Err(error) = self.advance().await {
            self.update(|run| {
                if run.state != State::Cancelled {
                    run.state = State::NeedsYou { reason: format!("{error:#}") };
                }
            })?;
        }
        Ok(())
    }

    async fn advance(&self) -> Result<()> {
        loop {
            let run = self.run()?;
            match run.state {
                State::Queued => {
                    let dir = self.clone();
                    let is_taken_in = run.source.is_some();
                    tokio::task::spawn_blocking(move || dir.prepare(&run)).await?.context("The setup failed")?;
                    if is_taken_in {
                        self.update(|run| {
                            if run.state == State::Queued {
                                run.state = State::Checking;
                            }
                        })?;
                        continue;
                    }
                    let task = if self.run()?.is_whole() { FINISH } else { BUILD };
                    self.begin(Some(task), |state| *state == State::Queued)?;
                }
                State::Working { process, from } => {
                    // Without a process, the server stopped while it was starting the agent.
                    if let Some(process) = process.or_else(|| claude::find(&run.session)) {
                        while process.is_alive() {
                            tokio::time::sleep(POLL).await;
                        }
                    }
                    // Also when the agent was cut short, so that the review shows everything it did.
                    worktree::commit(&run)?;
                    let outcome = activity::outcome(&self.file("events.jsonl"), from)?;
                    let effort = activity::effort(&self.file("events.jsonl"))?;
                    let is_heard = activity::has_answered(&self.file("events.jsonl"), from)?;
                    self.update(|run| {
                        run.effort = effort;
                        let told = std::mem::take(&mut run.telling);
                        if !is_heard {
                            let later = std::mem::replace(&mut run.unheard, told);
                            later.iter().for_each(|message| run.tell(message));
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
                State::Checking if run.incoming.is_some() => {
                    let dir = self.clone();
                    tokio::task::spawn_blocking(move || dir.take_in()).await??;
                }
                State::Checking if !run.unheard.is_empty() => {
                    self.begin(None, |state| *state == State::Checking)?;
                }
                State::Checking => {
                    let dir = self.clone();
                    let checks = tokio::task::spawn_blocking(move || {
                        let checks = match hooks::take_checked(&dir, &run)? {
                            Some(checks) => checks,
                            None => dir.check(&run)?,
                        };
                        // The formatter may have changed files, and the numbers count what is saved.
                        worktree::commit(&run)?;
                        if !run.is_ticket() {
                            let measure = || dir.measure(&run);
                            let report =
                                Progress::new(dir.file(PROGRESS)).follow("measure the app", measure, Result::is_ok)?;
                            dir.write(REPORT, &report)?;
                        }
                        // An agent is sent back when a check fails, but a person wants to hear everything at once.
                        let is_worth_reading = run.source.is_some() || !checks.iter().any(CheckResult::is_blocking);
                        if run.options.review && is_worth_reading {
                            let findings = dir.look_for_findings(&run, &checks);
                            dir.update(|run| run.review_usd += findings.cost_usd)?;
                            dir.write(FINDINGS, &findings)?;
                        }
                        anyhow::Ok(checks)
                    })
                    .await??;
                    self.update(|run| {
                        run.checks = checks.clone();
                        if run.state != State::Checking {
                            return;
                        }
                        let failed: Vec<_> =
                            checks.iter().filter(|check| check.is_blocking()).map(|c| c.name.as_str()).collect();
                        run.state = if failed.is_empty() {
                            State::Ready
                        } else {
                            State::NeedsYou { reason: format!("Look at these checks: {}", failed.join(", ")) }
                        };
                    })?;
                }
                State::Ready | State::NeedsYou { .. } | State::Cancelled => return Ok(()),
            }
        }
    }

    fn prepare(&self, run: &Run) -> Result<()> {
        if run.source.is_some() {
            return self.prepare_untrusted(run);
        }
        // Others have already changed the code of a whole feature, and of an attempt that goes on from another one.
        let is_ahead = run.is_whole() || run.attempt.as_ref().is_some_and(|attempt| attempt.start.is_some());
        let before = if is_ahead { worktree::base_code(run, &self.bases()?)? } else { run.workspace.clone() };
        self.save_base_graph(run, &before)?;
        let packages = checks::detect(&before)?;
        self.install(run)?;
        self.write("packages.json", &packages)
    }

    /// The code is already changed, so what it was before comes from a checkout of its own.
    fn prepare_untrusted(&self, run: &Run) -> Result<()> {
        let bases = self.bases()?;
        let before = worktree::base_code(run, &bases)?;
        self.save_base_graph(run, &before)?;
        self.write("packages.json", &checks::detect(&before)?)?;
        self.install(run)
    }

    /// Installs the dependencies of the code that is in the worktree now.
    fn install(&self, run: &Run) -> Result<()> {
        let place = Place {
            root: &run.workspace,
            surroundings: &Surroundings::default(),
            is_cancelled: &|| self.run().is_ok_and(|run| run.state == State::Cancelled),
            progress: &Progress::new(self.file(PROGRESS)),
        };
        // A pull request can be on a branch of the user without being read.
        let commit = git(&run.workspace, &["rev-parse", "HEAD"])?;
        let is_of_user = run.source.is_none() && worktree::is_of_user(&run.workspace, &commit)?;
        worktree::install(&place, is_of_user)
    }

    /// Runs every finish check and compares the code with the design.
    fn check(&self, run: &Run) -> Result<Vec<CheckResult>> {
        let (mut packages, mut edited) = checks::combine(self.read("packages.json")?, checks::detect(&run.workspace)?);
        let changed = worktree::changed_files(run)?;
        let config = Config::read_at(&run.workspace, &run.base)?;
        for test in &config.browser_tests {
            packages.iter_mut().for_each(|package| package.leave_out(&test.dir, &test.command));
        }
        let progress = Progress::new(self.file(PROGRESS));
        let surroundings = progress.follow("start the containers", || Surroundings::start(&config), Result::is_ok)?;
        let checking = |traces: &Traces| {
            let round = Round {
                place: Place {
                    root: &run.workspace,
                    surroundings: &surroundings,
                    is_cancelled: &|| self.run().is_ok_and(|run| run.state == State::Cancelled),
                    progress: &progress,
                },
                purpose: Purpose::Check,
                formats: run.source.is_none(),
                tidy: &|| traces.restore().map(drop),
                before: &|package, command| self.check_before(run, package, command),
            };
            let prepare = || surroundings.prepare(&config, &run.workspace, Purpose::Check, None);
            match progress.follow("prepare", prepare, Result::is_ok) {
                Ok(()) => checks::before_finish(&round, &packages, &changed),
                Err(error) => vec![CheckResult {
                    name: "the prepare commands work".to_owned(),
                    passed: false,
                    failed_before: false,
                    is_for_agent: true,
                    output: format!("{error:#}"),
                }],
            }
        };
        let worktree = worktree_of(&run.workspace)?;
        let installed = installed::settle(&worktree)?;
        let mut results = worktree::without_traces(run, &self.file(IGNORED), true, checking)?;
        self.note_rewritten(&installed::rewritten(&installed, &installed::settle(&worktree)?))?;
        edited.extend(self.rewritten());
        drop(surroundings);
        let mut result = |name: &str, is_for_agent, output: String| {
            results.push(CheckResult {
                name: name.to_owned(),
                passed: output.is_empty(),
                failed_before: false,
                is_for_agent,
                output,
            })
        };
        // Other tickets can have made the same change first. Then nothing is left of this one, and that is fine.
        let is_built = !changed.is_empty() || run.is_ticket() && worktree::made_the_same(run)?;
        let nothing = if is_built { "" } else { "No file was changed. Read what the agent says about it." };
        let mut asked = Vec::new();
        let mut open = |questions: Vec<String>| {
            let is_open = |question: &String| {
                let name = self.question(run, &changed, question);
                let is_open = !question.is_empty() && !run.accepted.contains(&name);
                asked.extend(is_open.then_some(name));
                is_open
            };
            questions.into_iter().filter(is_open).collect::<Vec<_>>()
        };
        // Often everything was there already. Pushing the agent on only makes it change something for the sake of it.
        result(BUILT, false, open(vec![nothing.to_owned()]).concat());
        let left_out = worktree::left_out(run, &self.file(WRITTEN));
        if !left_out.is_empty() {
            let files = left_out.join("\n");
            let text = format!(
                "Git ignores these files, so they would be missing from the branch. Put them elsewhere:\n{files}"
            );
            result("everything is on the branch", true, text);
        }
        let unsettled = self.unsettled(run)?;
        if !unsettled.marked.is_empty() {
            result("every conflict is settled", true, unsettled.marked.join("\n"));
        }
        let is_for_tests = !run.options.tests_for.is_empty();
        if is_for_tests {
            let others = open(self.besides_tests(run, &changed)?);
            let text = format!("These are not tests. Put them back as they were:\n{}", others.join("\n"));
            result(proof::ONLY_TESTS, true, if others.is_empty() { String::new() } else { text });
        }
        let undecided = open(unsettled.undecided);
        if !undecided.is_empty() {
            let files = undecided.join("\n");
            let text = format!("Both sides changed these files, and git could not show both versions in one:\n{files}");
            result(NOTHING_LOST, false, text);
        }
        let analysis = analyze(&run.workspace)?;
        if is_for_tests {
            result(proof::REACHED, true, self.unreached(run, &analysis)?);
        }
        let problems = run.design.problems(&self.base_graph(run)?, &analysis.architecture);
        let rules = self.rules()?;
        if rules.rules.iter().any(Rule::is_checked) {
            let before = self.read(OLD_BREAKS).unwrap_or_default();
            result("the rules of the project are kept", true, rules::describe_new(&rules.breaks(&analysis)?, &before));
        }
        edited.extend(worktree::check_setting_changes(run, &changed));
        let promises = crate::promises::find(&run.workspace, &analysis)?;
        edited.extend(self.weaker_promises(&promises));
        let goal = run.attempt.as_ref().and_then(Attempt::goal);
        let measure = goal.as_ref();
        if let Some(measure) = measure {
            let used = changed.iter().filter(|file| measure.command.contains(file.as_str()));
            edited.extend(used.map(|file| format!("The number is measured with {file}, which was changed.")));
        }
        result(NOT_WEAKENED, false, open(edited).join("\n"));
        self.write(ASKED, &asked)?;
        // A pull request has no design, and may take things away on purpose. The graph shows them.
        if run.source.is_none() {
            result("code matches the design", true, problems.join("\n"));
        }
        results.extend(self.unproven(run, &promises));
        // An app that does not build has nothing to show yet.
        let is_broken = results.iter().any(|result| result.is_blocking() && result.is_for_agent);
        if !is_broken && !changed.is_empty() {
            results.extend(self.prove(run, &changed, &promises, &analysis, &progress)?);
        }
        // One ticket is only a part of the app, so the whole feature is what these open.
        if !is_broken && !changed.is_empty() && !run.is_ticket() {
            for test in &config.browser_tests {
                let work = |_: &Traces| self.browser_test(run, test, &progress);
                results.extend(worktree::without_traces(run, &self.file(IGNORED), false, work)?);
            }
        }
        if let Some(measure) = measure.filter(|_| !is_broken && !changed.is_empty()) {
            let work = |_: &Traces| progress.follow("measure", || self.try_number(run, measure), Option::is_none);
            let problem = worktree::without_traces(run, &self.file(IGNORED), false, work)?;
            results.push(CheckResult {
                name: NUMBER.to_owned(),
                passed: problem.is_none(),
                failed_before: false,
                is_for_agent: true,
                output: problem.unwrap_or_default(),
            });
        }
        if is_for_tests && !is_broken && !changed.is_empty() {
            let work = |_: &Traces| self.try_mistakes(run, &packages).unwrap_or_else(|error| format!("{error:#}"));
            let work = |traces: &Traces| progress.follow(proof::NOTICED, || work(traces), String::is_empty);
            let output = worktree::without_traces(run, &self.file(IGNORED), false, work)?;
            results.push(CheckResult {
                name: proof::NOTICED.to_owned(),
                passed: output.is_empty(),
                failed_before: false,
                is_for_agent: true,
                output,
            });
        }
        if !is_broken && hooks::needs_demo(run)? {
            let show = || self.show(run).unwrap_or_else(|error| Some(format!("{error:#}")));
            let problem = progress.follow("play the demo", show, Option::is_none);
            results.push(CheckResult {
                name: "the demo works".to_owned(),
                passed: problem.is_none(),
                failed_before: false,
                is_for_agent: true,
                output: problem.unwrap_or_default(),
            });
        }
        Ok(results)
    }

    /// Remembers installed packages that the checks wrote to. Later checks run what is there now.
    fn note_rewritten(&self, files: &[PathBuf]) -> Result<()> {
        if files.is_empty() {
            return Ok(());
        }
        let first = files[0].display();
        let others = if files.len() > 1 { format!(" and {} more files", files.len() - 1) } else { String::new() };
        let mut known = self.rewritten();
        known.insert(format!("Something changed installed packages while the checks ran: {first}{others}."));
        self.write(REWRITTEN, &known)
    }

    fn rewritten(&self) -> BTreeSet<String> {
        self.read(REWRITTEN).unwrap_or_default()
    }

    /// Names a question together with what the files in it say now, so that an answer only counts for that.
    fn question(&self, run: &Run, changed: &[String], text: &str) -> String {
        let files = changed.iter().filter(|file| text.contains(file.as_str()));
        let mut content = DefaultHasher::new();
        files.for_each(|file| (file, fs::read(run.workspace.join(file)).ok()).hash(&mut content));
        format!("{text} {:x}", content.finish())
    }

    /// A person says that what only a person can judge is right. `try_again` has to follow.
    pub fn accept(&self) -> Result<()> {
        let run = self.run()?;
        ensure!(run.is_question(), "there is more to fix here than you can accept");
        ensure!(
            self.file(ASKED).exists(),
            "try it again first, because it was checked by an older version of fastproj"
        );
        // What the files said when it was asked. A change since then has to be asked about again.
        let asked: Vec<String> = self.read(ASKED)?;
        self.update(|run| run.accepted.extend(asked))
    }

    /// Runs tests that need the whole app against one that nobody has used yet.
    fn browser_test(&self, run: &Run, test: &BrowserTest, progress: &Progress) -> Vec<CheckResult> {
        let package = Package::of_command(&test.dir, &test.command);
        let start = || self.fresh_app(&run.workspace, run, "test-app");
        let app = match progress.follow("start the app for the browser tests", start, Result::is_ok) {
            Ok(app) => app,
            Err(error) => {
                return vec![CheckResult {
                    name: "the app starts for the browser tests".to_owned(),
                    passed: false,
                    failed_before: false,
                    is_for_agent: true,
                    output: format!("{error:#}"),
                }];
            }
        };
        let round = Round {
            place: Place {
                root: &run.workspace,
                surroundings: &app.surroundings.lend(&app.surroundings.values, &test.env),
                is_cancelled: &|| self.run().is_ok_and(|run| run.state == State::Cancelled),
                progress,
            },
            purpose: Purpose::Serve,
            formats: false,
            tidy: &|| Ok(()),
            before: &|package, command| {
                // Two tests can have the same command with other variables.
                let name = format!("{} with the app {:?}", package.name(command), test.env);
                self.answer_before(run, &name, |workspace| {
                    let app = self.old_app(run, "old-test-app")?;
                    let place = Place {
                        root: workspace,
                        surroundings: &app.surroundings.lend(&app.surroundings.values, &test.env),
                        is_cancelled: &|| false,
                        progress: &Progress::default(),
                    };
                    Ok(package.run_for(Purpose::Serve, &place, command))
                })
            },
        };
        checks::finish_checks(&round, &[&package])
    }

    /// Plays the demo on a fresh copy of the app, and returns what went wrong.
    fn show(&self, run: &Run) -> Result<Option<String>> {
        // What an earlier round recorded says nothing about the work as it is now.
        let _ = fs::remove_file(self.file(RECORDING));
        let demo = Demo::read(&run.workspace)?;
        let app = self.fresh_app(&run.workspace, run, "demo-app")?;
        let recording = demo.play(&mut Browser::open()?, &app.url, &self.file("demo"))?;
        self.write(RECORDING, &recording)?;
        let problem = recording.problem();
        if problem.is_none() && !demo.start.is_empty() {
            fs::write(self.way_in()?, serde_json::to_vec(&demo.start)?)?;
        }
        Ok(problem)
    }

    /// Where the runs of this repo keep the steps that get into the app, such as signing in.
    fn way_in(&self) -> Result<PathBuf> {
        Ok(self.0.parent().context("a run lies in the folder of its repo")?.join(WAY_IN))
    }

    /// The demo of this run. Without one, only the way in that worked for an earlier run.
    fn demo(&self, run: &Run) -> Option<Demo> {
        Demo::read(&run.workspace).ok().or_else(|| {
            let start = serde_json::from_slice(&fs::read(self.way_in().ok()?).ok()?).ok()?;
            Some(Demo { start, steps: Vec::new() })
        })
    }

    /// Starts the app from before the run.
    fn old_app(&self, run: &Run, folder: &str) -> Result<Preview> {
        let workspace = worktree::base(run, &self.bases()?)?;
        let mut app = self.fresh_app(&workspace, run, folder);
        // The new code was built by its checks. The old code can need that too, and what is built stays there.
        let packages: Vec<Package> = self.read("packages.json")?;
        for (package, build) in packages.iter().flat_map(|package| package.builds().map(move |build| (package, build)))
        {
            // Most apps need only one of them, and the others can take long.
            if app.is_ok() {
                break;
            }
            if self.check_before(run, package, build)?.result.passed {
                app = self.fresh_app(&workspace, run, folder);
            }
        }
        app
    }

    /// Starts an app that nobody has used yet. `folder` holds its data.
    fn fresh_app(&self, workspace: &Path, run: &Run, folder: &str) -> Result<Preview> {
        let folder = self.file(folder);
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        let containers = Config::read_at(workspace, &run.base)?.containers;
        Preview::start(workspace, &folder.join("data"), &folder.join("logs"), containers)
    }

    /// Compares the app from before the run with the one the agent made.
    fn measure(&self, run: &Run) -> Result<Report> {
        let code = report::code_size(&run.workspace, &run.base)?;
        let speed = self.measure_app(run);
        let report = speed.unwrap_or_else(|error| Report { note: Some(format!("{error:#}")), ..Report::default() });
        Ok(Report { code, ..report })
    }

    /// Everything but the size of the code.
    fn measure_app(&self, run: &Run) -> Result<Report> {
        let runs = Config::read(&run.workspace)?.is_some_and(|config| !config.services.is_empty());
        ensure!(runs, "Add a fastproj.toml that says how to run the app, to measure its speed.");
        let review = self.review()?;
        let paths = report::choose_pages(&review);
        ensure!(!paths.is_empty(), "There is no page that opens without a value in its address.");
        let demo = self.demo(run);
        let new = self.fresh_app(&run.workspace, run, "new-app")?;
        let mut new_app = App::enter(&new.url, demo.as_ref())?;
        let old = || -> Result<(Preview, App)> {
            let preview = self.old_app(run, "old-app")?;
            let app = App::enter(&preview.url, demo.as_ref())?;
            Ok((preview, app))
        };
        // The preview has to stay until the measuring is over.
        let (_old, mut old_app, note) = match old() {
            Ok((preview, app)) => (Some(preview), Some(app), None),
            Err(error) => (None, None, Some(format!("The app from before could not be measured: {error:#}"))),
        };
        let pages = report::measure(&paths, old_app.as_mut(), &mut new_app, demo.as_ref(), &self.file("pages"))?;
        // Both apps went through the demo by now, so they show the same data.
        let folder = self.file(LOOKS);
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        let stops = || self.run().is_ok_and(|run| run.state == State::Cancelled);
        let photograph = |app: App, side: Side| {
            app.photograph(&report::blocks_to_photograph(&review, side), &folder.join(side.folder()), &stops)
        };
        let before = old_app.map(|app| photograph(app, Side::Before)).transpose()?.unwrap_or_default();
        let after = photograph(new_app, Side::After)?;
        Ok(Report { pages, note, before, after, ..Report::default() })
    }

    /// A review that goes wrong does not hold the work back. The user sees why it is missing.
    fn look_for_findings(&self, run: &Run, checks: &[CheckResult]) -> Findings {
        let review = || -> Result<Findings> {
            let files = review::diff(&run.workspace, &run.base)?;
            let earlier: Findings = self.read(EARLIER_FINDINGS).unwrap_or_default();
            let checks: Vec<_> = checks.iter().filter(|check| check.passed).map(|check| check.name.clone()).collect();
            let subject = Subject {
                workspace: &run.workspace,
                design: &run.design,
                messages: &run.messages,
                files: &files,
                checks: &checks,
                earlier: &earlier.items,
                rules: &self.rules()?.brief(),
                model: run.options.model.as_deref(),
            };
            let is_cancelled = || self.run().is_ok_and(|run| run.state == State::Cancelled);
            findings::review(&subject, &is_cancelled)
        };
        let progress = Progress::new(self.file(PROGRESS));
        let found = progress.follow("review the code", review, Result::is_ok);
        found.unwrap_or_else(|error| Findings { problem: Some(format!("{error:#}")), ..Findings::default() })
    }

    pub fn pull_request_plan(&self) -> Result<Plan> {
        let run = self.run()?;
        ensure!(is_waiting(&run.state), "this run is still in progress");
        let results = self.report()?;
        github::plan(&self.repo_of(&run)?, &run, results.findings.as_ref(), results.recording.as_ref())
    }

    /// Makes the work visible to others. Only call this after the user has seen the plan.
    pub fn publish(&self, order: &Order) -> Result<PullRequest> {
        let plan = self.pull_request_plan()?;
        let run = self.run()?;
        worktree::commit(&run)?;
        let results = self.report()?;
        let repo = self.repo_of(&run)?;
        let request = github::publish(&repo, &run, &plan, order, results.findings.as_ref(), results.pull_request)?;
        self.write(PULL_REQUEST, &request)?;
        Ok(request)
    }

    /// Adds the open findings to the pull request this run is about.
    pub fn comment(&self) -> Result<()> {
        let run = self.run()?;
        let Some(Source::PullRequest(source)) = &run.source else { bail!("this run is not about a pull request") };
        let findings = self.report()?.findings.context("there is no review yet")?;
        github::comment_on(&self.repo_of(&run)?, &source.url, &findings)
    }

    /// The user's own repository, whose settings say where to push.
    fn repo_of(&self, run: &Run) -> Result<PathBuf> {
        let shared = git(&run.workspace, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        let top = Path::new(&shared).parent().context("the repo has no folder")?;
        Ok(top.join(git(&run.workspace, &["rev-parse", "--show-prefix"])?))
    }

    pub fn mark_finding(&self, index: usize, status: Status) -> Result<()> {
        self.locked(|_| {
            let mut findings: Findings = self.read(FINDINGS)?;
            findings.items.get_mut(index).context("there is no such finding")?.status = status;
            self.write(FINDINGS, &findings)
        })
    }

    /// Sends the agent back with the chosen findings.
    pub fn fix(&self, chosen: &[usize], note: &str) -> Result<()> {
        let findings: Findings = self.read(FINDINGS)?;
        let instruction = findings.instruction(chosen, note)?;
        // Kept first, so that nothing is marked as sent that the agent never hears.
        self.update(|run| run.tell(&instruction))?;
        for index in chosen {
            self.mark_finding(*index, Status::Sent)?;
        }
        self.carry_on("")?;
        self.remember(note)
    }

    fn forget_results(&self) -> Result<()> {
        if self.file(FINDINGS).exists() {
            fs::rename(self.file(FINDINGS), self.file(EARLIER_FINDINGS))?;
        }
        for name in [REPORT, RECORDING, PROGRESS] {
            match fs::remove_file(self.file(name)) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(error.into()),
                _ => {}
            }
        }
        Ok(())
    }

    pub fn report(&self) -> Result<Results> {
        let read = |name| self.file(name).exists().then_some(name);
        Ok(Results {
            report: read(REPORT).map(|name| self.read(name)).transpose()?,
            pull_request: read(PULL_REQUEST).map(|name| self.read(name)).transpose()?,
            findings: read(FINDINGS).map(|name| self.read(name)).transpose()?,
            recording: read(RECORDING).map(|name| self.read(name)).transpose()?,
        })
    }

    /// What the checks said each time they sent the agent back to work.
    pub fn sent_back(&self) -> Result<Vec<String>> {
        activity::sent_back(&self.file("events.jsonl"))
    }

    /// What the agent that read the change found.
    pub fn found(&self) -> Result<Vec<Finding>> {
        if !self.file(FINDINGS).exists() {
            return Ok(Vec::new());
        }
        Ok(self.read::<Findings>(FINDINGS)?.items)
    }

    /// How fast the pages were in the code from before the run, when they were measured then.
    pub fn speeds_before(&self) -> Vec<(String, Speed)> {
        let Ok(report) = self.read::<Report>(REPORT) else { return Vec::new() };
        let shown = |page: PageSpeed| match page.before {
            Loaded::Shown(speed) => Some((page.path, speed)),
            _ => None,
        };
        report.pages.into_iter().filter_map(shown).collect()
    }

    /// What has to be known about a run before it is opened.
    pub fn digest(&self) -> Result<Option<Digest>> {
        if !self.file(FINDINGS).exists() && !self.file(REPORT).exists() {
            return Ok(None);
        }
        let findings: Option<Findings> = self.file(FINDINGS).exists().then(|| self.read(FINDINGS)).transpose()?;
        let report: Option<Report> = self.file(REPORT).exists().then(|| self.read(REPORT)).transpose()?;
        Ok(Some(Digest::new(findings, report)))
    }

    /// What a changed block looks like.
    pub fn look(&self, side: Side, file: usize) -> Result<Vec<u8>> {
        Ok(fs::read(self.file(LOOKS).join(side.folder()).join(format!("{file}.jpg")))?)
    }

    /// The picture of a page in the report.
    pub fn page_picture(&self, page: usize, shot: Shot) -> Result<Vec<u8>> {
        Ok(fs::read(self.file("pages").join(report::picture_name(page, shot)))?)
    }

    /// The picture of one step of the demo.
    pub fn picture(&self, step: usize) -> Result<Vec<u8>> {
        Ok(fs::read(self.file("demo").join(format!("{step}.jpg")))?)
    }

    /// The steps of the checks that run right now.
    pub fn progress(&self) -> Vec<Step> {
        self.read(PROGRESS).unwrap_or_default()
    }

    /// Runs a check on the code from before the run.
    fn check_before(&self, run: &Run, package: &Package, command: &[String]) -> Result<Outcome> {
        self.answer_before(run, &package.name(command), |workspace| {
            // The work of the agent can have changed what is in the containers, so the old code gets its own.
            let config = Config::read_at(workspace, &run.base)?;
            let surroundings = Surroundings::start(&config)?;
            surroundings.prepare(&config, workspace, Purpose::Check, None)?;
            let place = Place {
                root: workspace,
                surroundings: &surroundings,
                is_cancelled: &|| false,
                progress: &Progress::default(),
            };
            Ok(package.run(&place, command))
        })
    }

    /// What a check says about the code from before the run. The answer is kept for every run from the same commit.
    fn answer_before(&self, run: &Run, check: &str, work: impl FnOnce(&Path) -> Result<Outcome>) -> Result<Outcome> {
        let bases = self.bases()?;
        let name: String = check.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(80).collect();
        let answer = RunDir(bases.join(&run.base));
        // Different names can become the same after replacing characters.
        let mut hash = DefaultHasher::new();
        check.hash(&mut hash);
        let file = format!("{name}-{:x}.json", hash.finish());
        if let Ok(known) = answer.read(&file) {
            return Ok(known);
        }
        let outcome = work(&worktree::base(run, &bases)?)?;
        answer.write(&file, &outcome)?;
        Ok(outcome)
    }

    pub fn cancel(&self) -> Result<()> {
        let mut stopped = None;
        self.update(|run| {
            if matches!(run.state, State::Queued | State::Working { .. } | State::Checking) {
                stopped = Some(std::mem::replace(&mut run.state, State::Cancelled));
            }
        })?;
        let Some(State::Working { process, .. }) = stopped else { return Ok(()) };
        if let Some(process) = process.or_else(|| claude::find(&self.run().ok()?.session)) {
            process.stop()?;
        }
        // The driver now saves what the agent did, and the review needs that.
        self.wait_for_driver(SAVE_LIMIT);
        Ok(())
    }

    fn wait_for_driver(&self, patience: Duration) {
        let deadline = Instant::now() + patience;
        while Driver::is_active(&self.0) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Goes on after a stop, also when that stop is not completely over yet.
    pub fn go_on(&self, message: &str) -> Result<()> {
        self.wait_for_driver(STOP_LIMIT);
        self.carry_on(message)
    }

    /// Tries again what went wrong, or goes on after a stop.
    pub fn try_again(&self) -> Result<()> {
        self.wait_for_driver(STOP_LIMIT);
        let run = self.run()?;
        if run.state == State::Ready {
            return Ok(());
        }
        if run.incoming.is_some() || (run.unheard.is_empty() && run.is_question()) {
            return self.check_again();
        }
        if !run.unheard.is_empty() {
            return self.carry_on("");
        }
        let failed: Vec<_> = run.checks.iter().filter(|check| check.is_blocking()).map(|c| c.name.as_str()).collect();
        if failed.is_empty() {
            return self.carry_on("Continue where you stopped.");
        }
        self.carry_on(&format!("Continue. These checks still fail:\n- {}", failed.join("\n- ")))
    }

    /// Gives the agent more to spend than it was allowed at first.
    pub fn raise_limit(&self, budget_usd: f64) -> Result<()> {
        self.locked(|run| {
            ensure!(budget_usd > run.options.budget_usd, "the new limit must be above the old one");
            run.options.budget_usd = budget_usd;
            self.save(run)
        })
    }

    /// Notes that `commit` has to be merged into the worktree, before anything is touched.
    fn expect(&self, commit: &str, from: &str) -> Result<()> {
        self.locked(|run| {
            ensure!(is_waiting(&run.state), "this run is still in progress");
            run.incoming = Some(Incoming { commit: commit.to_owned(), from: from.to_owned(), start: None });
            run.state = State::Checking;
            self.save(run)
        })
    }

    /// Runs the checks again, for example after the user changed something in the worktree.
    pub fn check_again(&self) -> Result<()> {
        ensure!(!Driver::is_active(&self.0), "the last turn is still stopping, try again in a moment");
        self.locked(|run| {
            ensure!(is_waiting(&run.state), "this run is still in progress");
            hooks::forget_checked(self)?;
            self.forget_results()?;
            run.checks.clear();
            // The last file of the setup. Without it the setup failed, so it runs again first.
            run.state = if self.file("packages.json").exists() { State::Checking } else { State::Queued };
            self.save(run)
        })
    }

    /// Tells the agent something in the words of the user.
    pub fn resume(&self, message: &str) -> Result<()> {
        self.carry_on(message)?;
        self.remember(message)
    }

    /// Puts a picture where the agent can read it. `file` comes from [`crate::point::file`].
    pub fn show_agent(&self, file: &str, picture: &[u8]) -> Result<()> {
        let workspace = self.run()?.workspace;
        let folder = workspace.join(demo::FOLDER);
        if folder.is_symlink() {
            fs::remove_file(folder)?;
        }
        write_inside(&workspace, file, picture)
    }

    /// Tells the agent something right away. What it was doing is stopped, and it knows how far it got.
    pub fn interrupt(&self, message: &str) -> Result<()> {
        ensure!(!message.trim().is_empty(), "write a message first");
        // Saved first, so that it is not lost when stopping takes too long.
        self.update(|run| run.tell(message))?;
        self.remember(message)?;
        self.cancel()?;
        self.go_on("")
    }

    /// Whether it waits, and nothing works on it any more.
    pub fn is_still(&self) -> Result<bool> {
        Ok(is_waiting(&self.run()?.state) && !Driver::is_active(&self.0))
    }

    /// The findings that say the code does the wrong thing, or can.
    pub fn serious_findings(&self) -> Vec<usize> {
        let findings: Findings = self.read(FINDINGS).unwrap_or_default();
        let is_serious = |finding: &findings::Finding| {
            finding.status == Status::Open && finding.severity != findings::Severity::Suggestion
        };
        (0..).zip(&findings.items).filter(|(_, finding)| is_serious(finding)).map(|(index, _)| index).collect()
    }

    /// The review judges the work by everything the user asked for, not only by the design.
    fn remember(&self, message: &str) -> Result<()> {
        let message = message.trim();
        if message.is_empty() { Ok(()) } else { self.update(|run| run.messages.push(message.to_owned())) }
    }

    /// Continues the same agent conversation with a new instruction, and with what it did not hear before.
    fn carry_on(&self, message: &str) -> Result<()> {
        ensure!(!Driver::is_active(&self.0), "the last turn is still stopping, try again in a moment");
        let is_next = self.locked(|run| {
            ensure!(is_waiting(&run.state), "this run is still in progress");
            run.tell(message);
            // The driver starts the agent when these are done.
            let first = if run.incoming.is_some() {
                Some(State::Checking)
            } else {
                (!self.has_conversation() && run.source.is_none()).then_some(State::Queued)
            };
            let is_next = first.is_none();
            run.state = first.unwrap_or(run.state.clone());
            self.save(run)?;
            Ok(is_next)
        })?;
        ensure!(!is_next || self.begin(None, is_waiting)?, "this run is still in progress");
        Ok(())
    }

    fn has_conversation(&self) -> bool {
        fs::metadata(self.file("events.jsonl")).is_ok_and(|info| info.len() > 0)
    }

    /// Starts the agent with `task` and what it did not hear yet, if the run is in a state that allows it. Returns
    /// whether it did, or tried to.
    fn begin(&self, task: Option<&str>, is_allowed: impl Fn(&State) -> bool) -> Result<bool> {
        self.locked(|run| {
            if !is_allowed(&run.state) {
                return Ok(false);
            }
            hooks::forget_attempts(self)?;
            hooks::forget_checked(self)?;
            // They are about the code from before this turn.
            self.forget_results()?;
            let checks = std::mem::take(&mut run.checks);
            let from = fs::metadata(self.file("events.jsonl")).map_or(0, |info| info.len());
            // Saved before the agent exists, so a server that stops here looks for it when it returns.
            run.state = State::Working { process: None, from };
            run.is_merged = false;
            self.save(run)?;
            let mut message =
                task.into_iter().chain(run.unheard.iter().map(String::as_str)).collect::<Vec<_>>().join("\n\n");
            if message.is_empty() {
                message = "Continue where you stopped.".to_owned();
            }
            if let Err(error) = worktree::remove_agent_settings(run) {
                run.state = State::NeedsYou { reason: format!("{error:#}") };
                self.save(run)?;
                return Ok(true);
            }
            // An agent that never got going has no conversation to continue.
            let start =
                if self.has_conversation() { claude::Start::Resume(&message) } else { claude::Start::New(&message) };
            match claude::start(self, run, start) {
                Ok(process) => {
                    run.state = State::Working { process: Some(process), from };
                    run.telling = std::mem::take(&mut run.unheard);
                }
                Err(error) => {
                    run.state = State::NeedsYou { reason: format!("{error:#}") };
                    run.checks = checks;
                }
            }
            self.save(run)?;
            Ok(true)
        })
    }

    /// Remembers whether the user has the work, for the list of runs.
    fn note_merge(&self, run: &Run, plan: &MergePlan) -> Result<()> {
        let is_merged = matches!(plan.outcome, local::Outcome::Merged);
        if run.is_merged == is_merged { Ok(()) } else { self.update(|run| run.is_merged = is_merged) }
    }

    /// Whether something waits for its turn or watches over it.
    pub fn is_driven(&self) -> bool {
        Driver::is_active(&self.0)
    }

    fn update(&self, change: impl FnOnce(&mut Run)) -> Result<()> {
        self.locked(|run| {
            change(run);
            self.save(run)
        })
    }

    /// The server is the only writer, but its request handlers and drivers run at the same time.
    fn locked<T>(&self, work: impl FnOnce(&mut Run) -> Result<T>) -> Result<T> {
        static WRITER: Mutex<()> = Mutex::new(());
        let _guard = WRITER.lock().unwrap_or_else(PoisonError::into_inner);
        work(&mut self.run()?)
    }

    fn agent_errors(&self) -> String {
        fs::read_to_string(self.file("agent-errors.txt")).unwrap_or_default().trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_digest_names_the_pages_that_nobody_has_seen() {
        let page = |path: &str, problem: &str| {
            serde_json::from_value::<PageSpeed>(serde_json::json!({
                "path": path, "before": { "result": "absent" }, "after": { "result": "failed", "problem": problem },
            }))
            .unwrap()
        };
        let of =
            |problem| Digest::new(None, Some(Report { pages: vec![page("/items", problem)], ..Report::default() }));
        let locked = of("It leads to /login instead.");
        assert_eq!((locked.unseen, locked.is_locked), (vec!["/items".to_owned()], true));
        assert!(!of("It leads to /start instead.").is_locked);
        let way_in = Report { pages: vec![page("/login", "It leads to / instead.")], ..Report::default() };
        assert!(Digest::new(None, Some(way_in)).unseen.is_empty());
    }
}
