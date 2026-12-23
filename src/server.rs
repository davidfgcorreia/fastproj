use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, OpenOptions},
    io::Write,
    net::{Ipv4Addr, SocketAddr},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, atomic::Ordering},
};

use anyhow::{Context, Result, anyhow, ensure};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path as UrlPath, Query, Request, State},
    http::{HeaderMap, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use rust_embed::Embed;
use serde::{Deserialize, Serialize};
use tokio::signal::unix::{SignalKind, signal};

use crate::{
    analyze::{
        analyze,
        memory::{self, Known},
    },
    assistant::{self, Answer},
    config::{self, Config},
    design::{Block, Design},
    feature::{Features, Ticket, View},
    findings::Status,
    front::BLANK,
    gallery::{self, Pictures},
    git::git,
    github::{self, OpenRequest, Order, Plan, PullRequest},
    graph::{Certainty, Graph, LinkKey, Node, NodeId},
    health::{Health, examine},
    history::{self, Commit, Compared, History, Point},
    inquiry::{self, Inquiry},
    job::Job,
    learn::{self, Learned, Lesson},
    local::{self, MergePlan, Work},
    mistakes::Mistake,
    net::{self, Net},
    point::{self, Page, Picture},
    preview::Preview,
    progress::Step,
    promises::suggest::{self, Candidate},
    reach::{Reached, reached},
    report::{Shot, Side, Speed},
    review::{News, Review},
    rules::{self, Break, Rule, Rules, Suggestion},
    run::{
        ActivityPage, Digest, Measure, Measured, Options, Proven, Results, Run, RunDir, Runs, State as RunState, Way,
    },
    setup::{self, Trial},
    tour,
};

mod promises;

/// How much of a long file is shown before and after a line.
const LINES_AROUND: usize = 3000;

#[derive(Embed)]
#[folder = "canvas/dist"]
struct Canvas;

pub struct Project {
    root: PathBuf,
    data: PathBuf,
    runs: Arc<Runs>,
    features: Arc<Features>,
    /// By run id. Starting one holds that run's lock, so a run never gets two.
    previews: Mutex<HashMap<String, Arc<Mutex<Option<Preview>>>>>,
    /// Only one trial at a time, because they share a checkout.
    setup: Mutex<()>,
    /// The last answer about the health of the code, and which code and history it is about.
    health: Mutex<Option<(String, Health)>>,
    gallery: Mutex<Tour>,
    speed: Job,
    tour: Job,
    inquiry: Job,
    promises: Job,
    /// The functions that are worth a promise, and which code they are in.
    candidates: Mutex<Option<(String, Vec<Candidate>)>>,
}

/// What became of the last try to take pictures.
#[derive(Default)]
enum Tour {
    #[default]
    Idle,
    Running,
    Failed(String),
}

impl Project {
    /// Reads all files, and the page about proofs asks for this again and again.
    fn candidates(&self, known: &Known) -> Vec<Candidate> {
        let mut last = self.candidates.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, found)) = last.as_ref().filter(|(mark, _)| *mark == known.mark) {
            return found.clone();
        }
        let found = suggest::candidates(&self.root, &known.analysis);
        *last = Some((known.mark.clone(), found.clone()));
        found
    }

    pub fn open(root: &Path, data: &Path) -> Result<Self> {
        let root = root.canonicalize().with_context(|| format!("open {}", root.display()))?;
        let runs = Arc::new(Runs::open(&root, data)?);
        Ok(Self {
            features: Arc::new(Features::open(&root, runs.clone())?),
            runs,
            previews: Mutex::default(),
            setup: Mutex::default(),
            health: Mutex::default(),
            gallery: Mutex::default(),
            speed: Job::default(),
            tour: Job::default(),
            inquiry: Job::default(),
            promises: Job::default(),
            candidates: Mutex::default(),
            root,
            data: data.to_owned(),
        })
    }

    /// Stays the same, so that an open tab keeps working after a restart. Agent code cannot see the data folder.
    fn key(&self) -> Result<String> {
        let path = self.data.join("key");
        if let Ok(key) = fs::read_to_string(&path) {
            return Ok(key);
        }
        let key = uuid::Uuid::new_v4().to_string();
        OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(key.as_bytes())?;
        Ok(key)
    }
}

/// Moves a run forward in the background, and starts what follows from it.
fn drive(project: &Project, run: RunDir) {
    let runs = project.runs.clone();
    tokio::spawn(async move {
        if let Err(error) = runs.drive(run).await {
            eprintln!("could not go on with a run: {error:#}");
        }
    });
}

pub async fn serve(project: Project, port: u16) -> Result<()> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let listener = tokio::net::TcpListener::bind(address).await.with_context(|| format!("listen on {address}"))?;
    if let Err(error) = local::recover(&project.root) {
        eprintln!("{error:#}");
    }
    let features = project.features.clone();
    tokio::task::spawn_blocking(move || features.stop_paused()).await??;
    for run in project.runs.list()? {
        drive(&project, run);
    }
    for feature in project.features.list()? {
        tokio::spawn(project.features.clone().drive(feature.id));
    }
    if let Err(error) = memory::remember_in(project.data.join("known")) {
        eprintln!("Starts will be slower: {error:#}");
    }
    // Before the page asks for it.
    let (root, runs) = (project.root.clone(), project.runs.clone());
    tokio::task::spawn_blocking(move || {
        analyze(&root)?;
        // The newest that wait for the user are what they open next.
        let is_open = |run: &RunDir| run.run().is_ok_and(|run| run.state == RunState::Ready && !run.is_merged);
        runs.list()?.iter().filter(|run| is_open(run)).take(4).try_for_each(|run| run.review().map(drop))
    });
    let key = project.key()?;
    println!("Open http://{}/#key={key}", listener.local_addr()?);
    axum::serve(listener, router(project, key)).with_graceful_shutdown(stop_signal()).await?;
    Ok(())
}

/// Resolves when the server is asked to stop. Dropping the project then ends its previews.
async fn stop_signal() {
    let mut terminate = signal(SignalKind::terminate()).expect("listen for SIGTERM");
    let mut hang_up = signal(SignalKind::hangup()).expect("listen for SIGHUP");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
        _ = hang_up.recv() => {}
    }
    gallery::STOPS.store(true, Ordering::Relaxed);
}

/// `key` is known to the user's browser only. An app in a preview can reach this server too, but must not use it.
pub fn router(project: Project, key: String) -> Router {
    let api = Router::new()
        .route("/api/architecture", get(architecture))
        .route("/api/modules", get(modules))
        .route("/api/source", get(source))
        .route("/api/reach", get(reach))
        .route("/api/gallery", get(show_gallery).post(make_gallery))
        .route("/api/gallery/{file}", get(gallery_picture))
        .route("/api/preview", post(repo_preview))
        .route("/api/preview/picture", post(picture_of_page).layer(DefaultBodyLimit::max(point::LARGEST_PAGE)))
        .route("/api/runs", get(list_runs).post(start_task))
        .route("/api/runs/{id}", get(show_run))
        .route("/api/runs/{id}/activity", get(activity))
        .route("/api/runs/{id}/review", get(review))
        .route("/api/runs/{id}/seen", post(look_at_run))
        .route("/api/runs/{id}/report", get(report))
        .route("/api/runs/{id}/demo/{step}", get(picture))
        .route("/api/runs/{id}/pages/{page}/{shot}", get(page_picture))
        .route("/api/runs/{id}/looks/{side}/{file}", get(look))
        .route("/api/runs/{id}/preview", post(preview))
        .route("/api/runs/{id}/cancel", post(cancel_run))
        .route("/api/runs/{id}/resume", post(resume_run))
        .route("/api/runs/{id}/pull-request", get(pull_request_plan).post(publish))
        .route("/api/runs/{id}/keep", post(keep_run))
        .route("/api/attempts", post(start_attempts))
        .route("/api/attempts/ways", post(find_ways))
        .route("/api/attempts/combine", post(combine))
        .route("/api/optimise", post(optimise))
        .route("/api/tour", get(show_tour).post(make_tour))
        .route("/api/ask", get(show_inquiries).post(inquire))
        .route("/api/ask/stop", post(stop_inquiry))
        .merge(promises::routes())
        .route("/api/health", get(health))
        .route("/api/speed", get(show_speed).post(measure_speed))
        .route("/api/speed/stop", post(stop_speed))
        .route("/api/net", get(show_net))
        .route("/api/rules", get(show_rules).post(save_rules))
        .route("/api/rules/learn", post(learn_rules))
        .route("/api/rules/decline", post(decline_rule))
        .route("/api/setup", get(read_setup).post(save_setup))
        .route("/api/setup/draft", post(draft_setup))
        .route("/api/setup/trial", post(try_setup))
        .route("/api/features", get(list_features).post(create_feature))
        .route("/api/features/{id}", get(show_feature).put(redesign).delete(delete_feature))
        .route("/api/features/{id}/chat", post(say))
        .route("/api/features/{id}/retry", post(retry))
        .route("/api/features/{id}/stop", post(stop_thinking))
        .route("/api/features/{id}/mockups", post(draw_mockup))
        .route("/api/features/{id}/mockups/{file}", get(mockup))
        .route("/api/features/{id}/tickets", post(create_tickets).put(write_ticket).delete(unplan))
        .route("/api/features/{id}/tickets/{number}/message", post(tell))
        .route("/api/features/{id}/tickets/{number}/accept", post(accept_ticket))
        .route("/api/features/{id}/build", post(build))
        .route("/api/features/{id}/pause", post(pause))
        .route("/api/features/{id}/resume", post(resume_feature))
        .route("/api/work", get(work).post(take_in_work))
        .route("/api/pull-requests", get(pull_requests))
        .route("/api/pull-requests/{number}", post(take_in))
        .route("/api/runs/{id}/comment", post(comment))
        .route("/api/runs/{id}/merge", get(merge_plan).post(merge))
        .route("/api/runs/{id}/resolve", post(resolve))
        .route("/api/runs/{id}/delete", post(delete_run))
        .route("/api/runs/{id}/limit", post(raise_limit))
        .route("/api/runs/{id}/fix", post(fix_findings))
        .route("/api/runs/{id}/findings/{index}", post(mark_finding))
        .route("/api/runs/{id}/check", post(check_run))
        .route_layer(middleware::from_fn_with_state(Arc::<str>::from(key), only_with_key));
    api.fallback(canvas).layer(middleware::from_fn(only_local)).with_state(Arc::new(project))
}

/// Rejects requests that another website makes through the user's browser.
async fn only_local(request: Request, next: Next) -> Response {
    if is_local(request.headers()) { next.run(request).await } else { StatusCode::FORBIDDEN.into_response() }
}

async fn only_with_key(State(key): State<Arc<str>>, request: Request, next: Next) -> Response {
    if request.headers().get("x-fastproj-key").is_some_and(|given| given.as_bytes() == key.as_bytes()) {
        next.run(request).await
    } else {
        (StatusCode::UNAUTHORIZED, "Open the full address that fastproj printed when it started.").into_response()
    }
}

fn is_local(headers: &HeaderMap) -> bool {
    let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let host = header(header::HOST).unwrap_or_default();
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "127.0.0.1" | "localhost")
        && header(header::ORIGIN).is_none_or(|origin| origin == format!("http://{host}"))
}

/// Asks for the graph of the user's code.
#[derive(Deserialize)]
struct Asked {
    /// The `mark` of what the page shows. The answer is empty when that is still right.
    after: Option<String>,
}

#[derive(Serialize)]
struct GraphReply<'a, G> {
    repo: &'a str,
    mark: &'a str,
    graph: G,
}

/// A graph of files without where in them each link is. That is most of its size, and nothing shows it.
#[derive(Serialize)]
struct Outline<'a> {
    nodes: &'a [Node],
    links: Vec<OutlineLink<'a>>,
    unresolved: [(); 0],
}

#[derive(Serialize)]
struct OutlineLink<'a> {
    #[serde(flatten)]
    key: &'a LinkKey,
    certainty: Certainty,
    evidence: [(); 0],
}

impl<'a> Outline<'a> {
    fn of(graph: &'a Graph) -> Self {
        let links = graph.links.iter();
        let links = links.map(|link| OutlineLink { key: &link.key, certainty: link.certainty, evidence: [] }).collect();
        Self { nodes: &graph.nodes, links, unresolved: [] }
    }
}

/// The first answer is what is remembered, so that the page has something to show at once. Then the page asks again with
/// `after`, and that answer is always about the code as it is now.
async fn graph(project: Arc<Project>, asked: Asked, is_files: bool) -> Result<Response, Failure> {
    let work = move || -> Result<Response> {
        let known = match &asked.after {
            None => memory::latest(&project.root).map_or_else(|| analyze(&project.root), Ok)?,
            Some(shown) => {
                let known = analyze(&project.root)?;
                if known.mark == *shown {
                    return Ok(StatusCode::NO_CONTENT.into_response());
                }
                known
            }
        };
        let repo = &*project.root.file_name().unwrap_or_default().to_string_lossy();
        let mark = &known.mark;
        Ok(if is_files {
            Json(GraphReply { repo, mark, graph: Outline::of(&known.modules) }).into_response()
        } else {
            Json(GraphReply { repo, mark, graph: &known.architecture }).into_response()
        })
    };
    Ok(tokio::task::spawn_blocking(work).await.context("analysis stopped")??)
}

async fn architecture(State(project): State<Arc<Project>>, Query(asked): Query<Asked>) -> Result<Response, Failure> {
    graph(project, asked, false).await
}

async fn modules(State(project): State<Arc<Project>>, Query(asked): Query<Asked>) -> Result<Response, Failure> {
    graph(project, asked, true).await
}

#[derive(Deserialize)]
struct ReachQuery {
    block: NodeId,
}

/// The pages that can notice a change of a block in the graph the user looks at.
async fn reach(
    State(project): State<Arc<Project>>,
    Query(query): Query<ReachQuery>,
) -> Result<Json<Vec<Reached>>, Failure> {
    let work = move || -> anyhow::Result<Vec<Reached>> {
        let known = memory::latest(&project.root).map_or_else(|| analyze(&project.root), Ok)?;
        Ok(reached(known.architecture.links.iter(), &[query.block]))
    };
    Ok(Json(tokio::task::spawn_blocking(work).await.context("analysis stopped")??))
}

#[derive(Deserialize)]
struct SourceQuery {
    file: PathBuf,
    line: usize,
}

#[derive(Serialize)]
struct Excerpt {
    start: usize,
    lines: Vec<String>,
}

async fn source(State(project): State<Arc<Project>>, Query(query): Query<SourceQuery>) -> Result<Response, Failure> {
    let path = project.root.join(&query.file).canonicalize().context("find the file")?;
    if !path.starts_with(&project.root) {
        return Ok(StatusCode::FORBIDDEN.into_response());
    }
    let text = fs::read_to_string(path).context("read the file")?;
    let start = query.line.saturating_sub(LINES_AROUND).max(1);
    let lines = text.lines().skip(start - 1).take(query.line + LINES_AROUND + 1 - start).map(str::to_owned).collect();
    Ok(Json(Excerpt { start, lines }).into_response())
}

#[derive(Serialize)]
struct Gallery {
    is_running: bool,
    problem: Option<String>,
    /// Whether the repo says how its app runs. Without that there is nothing to photograph.
    can_run: bool,
    /// Absent until they are taken for the last commit.
    pictures: Option<Pictures>,
}

async fn show_gallery(State(project): State<Arc<Project>>) -> Result<Json<Gallery>, Failure> {
    let (is_running, problem) = match &*project.gallery.lock().unwrap_or_else(PoisonError::into_inner) {
        Tour::Idle => (false, None),
        Tour::Running => (true, None),
        Tour::Failed(problem) => (false, Some(problem.clone())),
    };
    // A repo without commits has no pictures, which is nothing to complain about.
    let pictures = gallery::read(&project.root, project.runs.folder()).unwrap_or_default();
    let can_run = Config::read(&project.root).ok().flatten().is_some_and(|config| !config.services.is_empty());
    Ok(Json(Gallery { is_running, problem, can_run, pictures }))
}

/// Takes the pictures in the background.
async fn make_gallery(State(project): State<Arc<Project>>) -> StatusCode {
    let set = |project: &Project, tour| *project.gallery.lock().unwrap_or_else(PoisonError::into_inner) = tour;
    {
        let mut tour = project.gallery.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*tour, Tour::Running) {
            return StatusCode::ACCEPTED;
        }
        *tour = Tour::Running;
    }
    tokio::task::spawn_blocking(move || {
        let work = || -> Result<()> {
            let known = analyze(&project.root)?;
            let folder = gallery::folder(&project.root, project.runs.folder())?;
            let demo = project.runs.demo();
            let (app, browser) = {
                let _turn = project.setup.lock().unwrap_or_else(PoisonError::into_inner);
                gallery::start(&project.root, project.runs.folder(), "gallery", demo.as_ref())?
            };
            let browser = browser.context("install Chrome or Chromium to see the components")?;
            gallery::make(&app, browser, &known.architecture, &folder).map(drop)
        };
        let done = work();
        set(&project, done.map_or_else(|error| Tour::Failed(format!("{error:#}")), |()| Tour::Idle));
    });
    StatusCode::ACCEPTED
}

#[derive(Serialize)]
struct TourReply {
    is_running: bool,
    problem: Option<String>,
    tour: Option<tour::Tour>,
}

async fn show_tour(State(project): State<Arc<Project>>) -> Result<Json<TourReply>, Failure> {
    let work = move || -> Result<_> {
        let (doing, problem) = project.tour.state();
        let tour = tour::read(&project.root, project.runs.folder(), &analyze(&project.root)?.architecture);
        Ok(TourReply { is_running: doing.is_some(), problem, tour })
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

async fn make_tour(State(project): State<Arc<Project>>) -> StatusCode {
    if project.tour.begin() {
        tokio::task::spawn_blocking(move || {
            let work = || {
                let known = analyze(&project.root)?;
                tour::make(&project.root, project.runs.folder(), &known.architecture)
            };
            project.tour.run(work);
        });
    }
    StatusCode::ACCEPTED
}

#[derive(Serialize)]
struct Inquiries {
    /// The question that Claude looks into now.
    asking: Option<String>,
    problem: Option<String>,
    answered: Vec<Inquiry>,
}

async fn show_inquiries(State(project): State<Arc<Project>>) -> Json<Inquiries> {
    let (asking, problem) = project.inquiry.state();
    Json(Inquiries { asking, problem, answered: inquiry::read(project.runs.folder()) })
}

#[derive(Deserialize)]
struct NewInquiry {
    question: String,
}

async fn inquire(State(project): State<Arc<Project>>, Json(asked): Json<NewInquiry>) -> Result<StatusCode, Failure> {
    let question = inquiry::check(&asked.question)?;
    if !project.inquiry.begin() {
        return Err(anyhow!("Claude still looks into your last question").into());
    }
    project.inquiry.say(question.clone());
    tokio::task::spawn_blocking(move || {
        let work = || {
            let known = analyze(&project.root)?;
            let is_stopped = || project.inquiry.is_stopped();
            inquiry::answer(&project.root, project.runs.folder(), &known.architecture, &question, &is_stopped)
        };
        project.inquiry.run(work);
    });
    Ok(StatusCode::ACCEPTED)
}

async fn stop_inquiry(State(project): State<Arc<Project>>) -> StatusCode {
    project.inquiry.stop();
    StatusCode::NO_CONTENT
}

#[derive(Serialize)]
struct SpeedReply {
    /// Whether the repo says how its app runs.
    can_run: bool,
    /// What the search is doing, while there is one.
    doing: Option<String>,
    problem: Option<String>,
    pages: Vec<String>,
    /// The oldest first.
    commits: Vec<Commit>,
    points: BTreeMap<String, Point>,
    compared: Vec<Compared>,
    /// How fast pages were in the code of the user when a task was checked, by path. Only the last time counts.
    seen: BTreeMap<String, Seen>,
}

#[derive(Serialize)]
struct Seen {
    speed: Speed,
    at: u64,
    /// The task that was checked.
    title: String,
}

/// The newest numbers that checking tasks has left behind.
fn seen_speeds(runs: &Runs) -> Result<BTreeMap<String, Seen>> {
    let mut seen: BTreeMap<String, Seen> = BTreeMap::new();
    for dir in runs.list()? {
        let run = dir.run()?;
        for (path, speed) in dir.speeds_before() {
            if seen.get(&path).is_none_or(|known| known.at < run.created_at) {
                seen.insert(path, Seen { speed, at: run.created_at, title: run.design.title.clone() });
            }
        }
    }
    Ok(seen)
}

async fn show_speed(State(project): State<Arc<Project>>) -> Result<Json<SpeedReply>, Failure> {
    let work = move || -> Result<SpeedReply> {
        let (doing, problem) = project.speed.state();
        let can_run = Config::read(&project.root)?.is_some_and(|config| !config.services.is_empty());
        let commits = history::commits(&project.root, history::MOST_COMMITS).unwrap_or_default();
        let known = |id: &str| commits.iter().any(|commit| commit.id == id);
        let History { mut points, mut compared } = History::read(project.runs.folder());
        points.retain(|id, _| known(id));
        compared.retain(|it| known(&it.from) && known(&it.to));
        let pages = history::pages(&analyze(&project.root)?.architecture);
        let seen = seen_speeds(&project.runs)?;
        Ok(SpeedReply { can_run, doing, problem, pages, commits, points, compared, seen })
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

#[derive(Deserialize)]
struct SpeedSearch {
    pages: Vec<String>,
    commits: usize,
}

/// Measures in the background, because it takes minutes.
async fn measure_speed(
    State(project): State<Arc<Project>>,
    Json(SpeedSearch { pages, commits }): Json<SpeedSearch>,
) -> StatusCode {
    if project.speed.begin() {
        tokio::task::spawn_blocking(move || {
            let demo = project.runs.demo();
            let folder = project.runs.folder();
            let work = || history::search(&project.root, folder, demo.as_ref(), &pages, commits, &project.speed);
            project.speed.run(work);
        });
    }
    StatusCode::ACCEPTED
}

async fn stop_speed(State(project): State<Arc<Project>>) -> StatusCode {
    project.speed.stop();
    StatusCode::ACCEPTED
}

async fn gallery_picture(
    State(project): State<Arc<Project>>,
    UrlPath(file): UrlPath<usize>,
) -> Result<Response, Failure> {
    let folder = gallery::folder(&project.root, project.runs.folder())?;
    let picture = fs::read(folder.join(format!("{file}.jpg"))).context("there is no such picture")?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], picture).into_response())
}

#[derive(Serialize)]
struct RunView {
    #[serde(flatten)]
    run: Run,
    is_over_limit: bool,
    progress: Vec<Step>,
    measured: Option<Measured>,
    mistakes: Option<Vec<Mistake>>,
    proven: Option<Vec<Proven>>,
    digest: Option<Digest>,
}

impl RunView {
    fn of(run: &RunDir) -> Result<Self> {
        let (progress, measured, mistakes, proven) = (run.progress(), run.measured(), run.mistakes(), run.proven());
        let digest = run.digest()?;
        let run = run.run()?;
        Ok(Self { is_over_limit: run.is_over_limit(), run, progress, measured, mistakes, proven, digest })
    }
}

async fn list_runs(State(project): State<Arc<Project>>) -> Result<Json<Vec<RunView>>, Failure> {
    Ok(Json(project.runs.list()?.iter().map(RunView::of).collect::<Result<_>>()?))
}

async fn show_run(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<RunView>, Failure> {
    Ok(Json(RunView::of(&project.runs.get(&id)?)?))
}

#[derive(Deserialize)]
struct ActivityQuery {
    #[serde(default)]
    after: u64,
}

async fn activity(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<ActivityQuery>,
) -> Result<Json<ActivityPage>, Failure> {
    Ok(Json(project.runs.get(&id)?.activity(query.after)?))
}

async fn review(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<Review>, Failure> {
    let run = project.runs.get(&id)?;
    Ok(Json(tokio::task::spawn_blocking(move || run.review()).await??))
}

async fn look_at_run(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<Option<News>>, Failure> {
    let run = project.runs.get(&id)?;
    Ok(Json(tokio::task::spawn_blocking(move || run.look_at()).await??))
}

async fn report(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<Results>, Failure> {
    Ok(Json(project.runs.get(&id)?.report()?))
}

async fn picture(
    State(project): State<Arc<Project>>,
    UrlPath((id, step)): UrlPath<(String, usize)>,
) -> Result<Response, Failure> {
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], project.runs.get(&id)?.picture(step)?).into_response())
}

async fn page_picture(
    State(project): State<Arc<Project>>,
    UrlPath((id, page, shot)): UrlPath<(String, usize, Shot)>,
) -> Result<Response, Failure> {
    let picture = project.runs.get(&id)?.page_picture(page, shot)?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], picture).into_response())
}

async fn look(
    State(project): State<Arc<Project>>,
    UrlPath((id, side, file)): UrlPath<(String, Side, usize)>,
) -> Result<Response, Failure> {
    let picture = project.runs.get(&id)?.look(side, file)?;
    Ok(([(header::CONTENT_TYPE, "image/jpeg")], picture).into_response())
}

#[derive(Serialize)]
struct PreviewReply {
    url: String,
    /// Opens a page with the session of the demo. `?to=` says which one.
    entry: Option<String>,
}

/// Starts the app of a run, or returns the address of the one already running.
async fn preview(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<PreviewReply>, Failure> {
    let run = project.runs.get(&id)?;
    show_preview(project, id, move |_| run.preview()).await
}

/// Starts the app of the last commit. `/api/runs/{id}/preview` does it for a run.
async fn repo_preview(State(project): State<Arc<Project>>) -> Result<Json<PreviewReply>, Failure> {
    show_preview(project, String::new(), |project| {
        let demo = project.runs.demo();
        let _turn = project.setup.lock().unwrap_or_else(PoisonError::into_inner);
        let (preview, browser) = gallery::start(&project.root, project.runs.folder(), "live", demo.as_ref())?;
        if let Some(mut browser) = browser {
            let _ = preview.share_session(&mut browser);
        }
        Ok(preview)
    })
    .await
}

#[derive(Deserialize)]
struct Pointed {
    /// The run whose app it is. Without one it is the app of the last commit.
    run: Option<String>,
    page: Page,
}

/// Draws a page of a running app as the user sees it.
async fn picture_of_page(
    State(project): State<Arc<Project>>,
    Json(Pointed { run, page }): Json<Pointed>,
) -> Result<Json<Picture>, Failure> {
    let work = move || {
        let slot =
            project.previews.lock().unwrap_or_else(PoisonError::into_inner).get(&run.unwrap_or_default()).cloned();
        let slot = slot.context("the app is not running any more")?;
        // The app may be stopped while this draws. Then the picture lacks its images, and nothing else happens.
        let address = {
            let slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
            let preview = slot.as_ref().context("the app is not running any more")?;
            preview.entry().map_or(format!("{}{BLANK}", preview.url), |entry| format!("{entry}?to={BLANK}"))
        };
        point::draw(&address, &page)
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

async fn show_preview(
    project: Arc<Project>,
    id: String,
    start: impl FnOnce(&Project) -> Result<Preview> + Send + 'static,
) -> Result<Json<PreviewReply>, Failure> {
    let reply = tokio::task::spawn_blocking(move || -> Result<PreviewReply> {
        let reply = |preview: &Preview| PreviewReply { url: preview.url.clone(), entry: preview.entry() };
        let slot = {
            let mut previews = project.previews.lock().unwrap_or_else(PoisonError::into_inner);
            previews.entry(id).or_default().clone()
        };
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(preview) = slot.as_ref().filter(|preview| preview.is_running()) {
            return Ok(reply(preview));
        }
        // Stop what is left of the old one first, because both would use the same data folder.
        *slot = None;
        Ok(reply(slot.insert(start(&project)?)))
    })
    .await??;
    Ok(Json(reply))
}

async fn merge_plan(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<MergePlan>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || project.runs.plan_merge(&id)).await??))
}

async fn merge(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<MergePlan>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || project.runs.merge(&id)).await??))
}

async fn resolve(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<RunView>, Failure> {
    let run = project.runs.get(&id)?;
    let own = project.clone();
    let work = move || {
        // The app would keep running the code from before.
        drop(own.previews.lock().unwrap_or_else(PoisonError::into_inner).remove(&id));
        own.runs.resolve(&id)
    };
    tokio::task::spawn_blocking(work).await??;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

async fn delete_run(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<()>, Failure> {
    let delete = move || {
        // The app of the run has to stop before its files go.
        drop(project.previews.lock().unwrap_or_else(PoisonError::into_inner).remove(&id));
        project.runs.delete(&id)
    };
    Ok(Json(tokio::task::spawn_blocking(delete).await??))
}

async fn cancel_run(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<RunView>, Failure> {
    let run = project.runs.steerable(&id)?;
    let stopping = run.clone();
    tokio::task::spawn_blocking(move || stopping.cancel()).await??;
    Ok(Json(RunView::of(&run)?))
}

#[derive(Deserialize)]
struct Resume {
    message: String,
    /// What the user pointed at.
    #[serde(default)]
    picture: Option<Picture>,
}

async fn check_run(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<RunView>, Failure> {
    let run = project.runs.steerable(&id)?;
    run.check_again()?;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

async fn resume_run(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(resume): Json<Resume>,
) -> Result<Json<RunView>, Failure> {
    let Resume { message, picture } = resume;
    continue_run(&project, &id, |run| {
        let Some(picture) = picture else { return run.resume(&message) };
        let file = point::file()?;
        run.show_agent(&file, &picture.read()?)?;
        run.resume(&point::with_picture(&message, &file))
    })
    .await
}

#[derive(Deserialize)]
struct Limit {
    budget_usd: f64,
}

async fn raise_limit(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(limit): Json<Limit>,
) -> Result<Json<RunView>, Failure> {
    let run = project.runs.get(&id)?;
    run.raise_limit(limit.budget_usd)?;
    Ok(Json(RunView::of(&run)?))
}

#[derive(Deserialize)]
struct Fix {
    findings: Vec<usize>,
    #[serde(default)]
    note: String,
}

async fn fix_findings(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(fix): Json<Fix>,
) -> Result<Json<RunView>, Failure> {
    continue_run(&project, &id, |run| run.fix(&fix.findings, &fix.note)).await
}

/// Starts the next turn of the agent.
async fn continue_run(
    project: &Project,
    id: &str,
    start: impl FnOnce(&RunDir) -> Result<()>,
) -> Result<Json<RunView>, Failure> {
    let run = project.runs.steerable(id)?;
    // The app would keep running the code from before this turn.
    let preview = project.previews.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    tokio::task::spawn_blocking(move || drop(preview)).await?;
    start(&run)?;
    drive(project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

async fn health(State(project): State<Arc<Project>>) -> Result<Response, Failure> {
    let work = move || -> Result<Response> {
        let mut last = project.health.lock().unwrap_or_else(PoisonError::into_inner);
        let known = analyze(&project.root)?;
        let commit = git(&project.root, &["rev-parse", "HEAD"]).unwrap_or_default();
        let about = format!("{} {commit}", known.mark);
        if let Some((_, health)) = last.as_ref().filter(|(was_about, _)| *was_about == about) {
            return Ok(Json(health).into_response());
        }
        let health = examine(&project.root, &known)?;
        let reply = Json(&health).into_response();
        *last = Some((about, health));
        Ok(reply)
    };
    Ok(tokio::task::spawn_blocking(work).await??)
}

/// Something small for one agent, without a design on the map.
#[derive(Deserialize)]
struct Task {
    title: String,
    goal: String,
    /// What it is about, when that is known.
    #[serde(default)]
    blocks: Vec<Block>,
    #[serde(default)]
    options: Options,
    /// What the user pointed at.
    #[serde(default)]
    picture: Option<Picture>,
}

/// Where it goes in the copy of the agent, and its bytes.
type Shown = (String, Vec<u8>);

impl Task {
    /// The picture comes with the name of the file that it goes to.
    fn read(self) -> Result<(Design, Options, Option<Shown>)> {
        let Self { title, goal, blocks, options, picture } = self;
        let picture = picture.map(|picture| anyhow::Ok((point::file()?, picture.read()?))).transpose()?;
        let goal = picture.as_ref().map_or(goal.clone(), |(file, _)| point::with_picture(&goal, file));
        let title = title.trim().to_owned();
        ensure!(!title.is_empty(), "the task needs a title");
        Ok((Design { title, goal, blocks, links: Vec::new() }, options, picture))
    }
}

/// The same task for several agents.
#[derive(Deserialize)]
struct Attempts {
    task: Task,
    ways: Vec<Way>,
    #[serde(default)]
    measure: Option<Measure>,
}

async fn start_attempts(
    State(project): State<Arc<Project>>,
    Json(Attempts { task, ways, measure }): Json<Attempts>,
) -> Result<Json<Vec<RunView>>, Failure> {
    let (design, options, picture) = task.read()?;
    let own = project.clone();
    let work = move || -> Result<Vec<RunDir>> {
        let runs = own.runs.attempt(&design, &options, ways, measure.as_ref())?;
        if let Some((file, picture)) = picture {
            runs.iter().try_for_each(|run| run.show_agent(&file, &picture))?;
        }
        Ok(runs)
    };
    let runs = tokio::task::spawn_blocking(work).await??;
    runs.iter().cloned().for_each(|run| drive(&project, run));
    Ok(Json(runs.iter().map(RunView::of).collect::<Result<_>>()?))
}

/// A number to improve in several rounds.
#[derive(Deserialize)]
struct Optimising {
    task: Task,
    measure: Measure,
    rounds: usize,
}

async fn optimise(
    State(project): State<Arc<Project>>,
    Json(Optimising { task, measure, rounds }): Json<Optimising>,
) -> Result<Json<RunView>, Failure> {
    let (design, options, _) = task.read()?;
    let runs = project.runs.clone();
    let run = tokio::task::spawn_blocking(move || runs.optimise(design, options, measure, rounds)).await??;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

/// Everything from one attempt, and something from another.
#[derive(Deserialize)]
struct Combining {
    keep: String,
    take: String,
    what: String,
}

async fn combine(
    State(project): State<Arc<Project>>,
    Json(Combining { keep, take, what }): Json<Combining>,
) -> Result<Json<RunView>, Failure> {
    let runs = project.runs.clone();
    let run = tokio::task::spawn_blocking(move || runs.combine(&keep, &take, &what)).await??;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

#[derive(Deserialize)]
struct WaysWanted {
    goal: String,
    measure: Option<String>,
    count: usize,
}

#[derive(Serialize)]
struct WaysReply {
    ways: Vec<String>,
    cost_usd: f64,
}

async fn find_ways(
    State(project): State<Arc<Project>>,
    Json(WaysWanted { goal, measure, count }): Json<WaysWanted>,
) -> Result<Json<WaysReply>, Failure> {
    let work = move || assistant::ways(&project.root, &goal, measure.as_deref(), count.clamp(2, 4));
    let (ways, cost_usd) = tokio::task::spawn_blocking(work).await??;
    Ok(Json(WaysReply { ways, cost_usd }))
}

async fn keep_run(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<RunView>, Failure> {
    let work = move || {
        project.runs.keep(&id)?;
        RunView::of(&project.runs.get(&id)?)
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

async fn start_task(State(project): State<Arc<Project>>, Json(task): Json<Task>) -> Result<Json<RunView>, Failure> {
    let (design, options, picture) = task.read()?;
    let own = project.clone();
    let work = move || -> Result<RunDir> {
        let run = own.runs.create(design, options)?;
        if let Some((file, picture)) = picture {
            run.show_agent(&file, &picture)?;
        }
        Ok(run)
    };
    let run = tokio::task::spawn_blocking(work).await??;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

#[derive(Serialize)]
struct RulesReply {
    rules: Vec<Rule>,
    breaks: Vec<Break>,
    suggestions: Vec<Suggestion>,
    lessons: Vec<Lesson>,
    /// How much the user has said about the work of agents, and about how many tasks.
    remarks: usize,
    tasks: usize,
    /// How much of it Claude has read.
    read: usize,
}

impl RulesReply {
    fn of(project: &Project) -> anyhow::Result<Self> {
        let root = &project.root;
        let rules = Rules::read(root)?;
        let analysis = analyze(root)?;
        let (breaks, suggestions) = (rules.breaks(&analysis)?, rules::suggest(&analysis, &rules));
        let remarks = project.runs.remarks()?;
        let tasks = remarks.iter().map(|remark| &remark.subject).collect::<BTreeSet<_>>().len();
        let learned = Learned::read(project.runs.folder());
        let (read, lessons) = (learned.read, learned.open(&rules));
        Ok(Self { rules: rules.rules, breaks, suggestions, lessons, remarks: remarks.len(), tasks, read })
    }
}

/// What is checked on every change, and what that has stopped.
async fn show_net(State(project): State<Arc<Project>>) -> Result<Json<Net>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || net::read(&project.root, &project.runs)).await??))
}

async fn show_rules(State(project): State<Arc<Project>>) -> Result<Json<RulesReply>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || RulesReply::of(&project)).await??))
}

async fn save_rules(
    State(project): State<Arc<Project>>,
    Json(rules): Json<Rules>,
) -> Result<Json<RulesReply>, Failure> {
    let work = move || {
        rules.save(&project.root)?;
        RulesReply::of(&project)
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

async fn learn_rules(State(project): State<Arc<Project>>) -> Result<Json<RulesReply>, Failure> {
    let work = move || {
        learn::learn(&project.root, project.runs.folder(), &project.runs.remarks()?)?;
        RulesReply::of(&project)
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

#[derive(Deserialize)]
struct Declined {
    name: String,
}

async fn decline_rule(
    State(project): State<Arc<Project>>,
    Json(Declined { name }): Json<Declined>,
) -> Result<Json<RulesReply>, Failure> {
    let work = move || {
        learn::decline(project.runs.folder(), &name)?;
        RulesReply::of(&project)
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

/// The text of `fastproj.toml`, which may not be saved yet.
#[derive(Serialize, Deserialize)]
struct SetupText {
    toml: String,
    /// What went wrong when it was tried.
    #[serde(default)]
    problem: String,
}

/// The saved `fastproj.toml`, and what fastproj can do with it.
#[derive(Serialize)]
struct SetupReply {
    toml: String,
    /// Why the file cannot be read.
    problem: Option<String>,
    services: Vec<String>,
    containers: Vec<String>,
    browser_tests: Vec<String>,
    way_in: WayIn,
    /// Whether the last commit has the same file. Agents begin with that commit.
    is_committed: bool,
}

/// How fastproj gets past a page that asks to sign in.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum WayIn {
    File,
    /// The steps with which the latest demo began.
    Demo,
    Unknown,
}

async fn read_setup(State(project): State<Arc<Project>>) -> Json<SetupReply> {
    let toml = setup::current(&project.root);
    // The user can have broken the file by hand. The page still has to open, so that they can repair it.
    let (config, problem) = match config::parse(&toml) {
        Ok(config) => (config, None),
        Err(error) => (Config::default(), Some(format!("{error:#}"))),
    };
    let way_in = if !config.sign_in.is_empty() {
        WayIn::File
    } else if project.runs.demo().is_some_and(|demo| !demo.start.is_empty()) {
        WayIn::Demo
    } else {
        WayIn::Unknown
    };
    let committed = git(&project.root, &["show", &format!("HEAD:./{}", config::FILE)]).unwrap_or_default();
    Json(SetupReply {
        problem,
        services: config.services.into_iter().map(|service| service.name).collect(),
        containers: config.containers.into_iter().map(|container| container.name).collect(),
        browser_tests: config.browser_tests.into_iter().map(|test| test.command).collect(),
        way_in,
        is_committed: committed.trim() == toml.trim(),
        toml,
    })
}

async fn save_setup(State(project): State<Arc<Project>>, Json(text): Json<SetupText>) -> Result<Json<()>, Failure> {
    Ok(Json(setup::save(&project.root, &text.toml)?))
}

async fn draft_setup(
    State(project): State<Arc<Project>>,
    Json(text): Json<SetupText>,
) -> Result<Json<serde_json::Value>, Failure> {
    let draft = move || setup::draft(&project.root, &text.toml, &text.problem);
    let Answer { mut value, cost_usd } = tokio::task::spawn_blocking(draft).await??;
    value["cost_usd"] = cost_usd.into();
    Ok(Json(value))
}

async fn try_setup(State(project): State<Arc<Project>>, Json(text): Json<SetupText>) -> Result<Json<Trial>, Failure> {
    let attempt = move || {
        let _turn = project.setup.lock().unwrap_or_else(PoisonError::into_inner);
        setup::attempt(&project.root, project.runs.folder(), &text.toml)
    };
    Ok(Json(tokio::task::spawn_blocking(attempt).await??))
}

async fn list_features(State(project): State<Arc<Project>>) -> Result<Json<Vec<View>>, Failure> {
    let features = &project.features;
    Ok(Json(features.list()?.iter().map(|feature| features.view(&feature.id)).collect::<Result<_>>()?))
}

async fn create_feature(State(project): State<Arc<Project>>) -> Result<Json<View>, Failure> {
    Ok(Json(project.features.view(&project.features.create()?.id)?))
}

async fn show_feature(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<View>, Failure> {
    Ok(Json(project.features.view(&id)?))
}

async fn redesign(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(design): Json<Design>,
) -> Result<Json<View>, Failure> {
    project.features.redesign(&id, design)?;
    Ok(Json(project.features.view(&id)?))
}

async fn delete_feature(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<()>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || project.features.delete(&id)).await??))
}

/// Does something slow for a feature. What goes wrong is kept in the feature, where the user sees it.
fn in_background(project: &Arc<Project>, work: impl FnOnce(&Features) -> Result<()> + Send + 'static) {
    let project = project.clone();
    tokio::task::spawn_blocking(move || {
        if let Err(error) = work(&project.features) {
            eprintln!("could not save a feature: {error:#}");
        }
    });
}

#[derive(Deserialize)]
struct Said {
    text: String,
    #[serde(default)]
    about: Option<String>,
}

async fn say(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(said): Json<Said>,
) -> Result<Json<View>, Failure> {
    project.features.say(&id, &said.text, said.about)?;
    let view = project.features.view(&id)?;
    in_background(&project, move |features| features.think(&id));
    Ok(Json(view))
}

async fn stop_thinking(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<View>, Failure> {
    project.features.stop(&id)?;
    Ok(Json(project.features.view(&id)?))
}

async fn retry(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<View>, Failure> {
    project.features.retry(&id)?;
    let view = project.features.view(&id)?;
    in_background(&project, move |features| features.think(&id));
    Ok(Json(view))
}

#[derive(Deserialize)]
struct Drawn {
    block: NodeId,
    #[serde(default)]
    wish: String,
}

async fn draw_mockup(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(Drawn { block, wish }): Json<Drawn>,
) -> StatusCode {
    in_background(&project, move |features| features.draw(&id, &[block], &wish));
    StatusCode::ACCEPTED
}

async fn mockup(
    State(project): State<Arc<Project>>,
    UrlPath((id, file)): UrlPath<(String, u64)>,
) -> Result<Response, Failure> {
    // As text, so that opening it by its address never runs it.
    Ok(([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], project.features.mockup(&id, file)?).into_response())
}

async fn create_tickets(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<View>, Failure> {
    project.features.start_split(&id)?;
    let view = project.features.view(&id)?;
    in_background(&project, move |features| features.split(&id));
    Ok(Json(view))
}

async fn write_ticket(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(ticket): Json<Ticket>,
) -> Result<Json<View>, Failure> {
    // It waits for its turn, which can take long.
    let (features, feature) = (project.features.clone(), id.clone());
    tokio::task::spawn_blocking(move || features.write_ticket(&feature, ticket)).await??;
    Ok(Json(project.features.view(&id)?))
}

async fn unplan(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<View>, Failure> {
    project.features.unplan(&id)?;
    Ok(Json(project.features.view(&id)?))
}

async fn build(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<View>, Failure> {
    project.features.build(&id)?;
    tokio::spawn(project.features.clone().drive(id.clone()));
    Ok(Json(project.features.view(&id)?))
}

#[derive(Deserialize)]
struct Which {
    /// All tickets when absent.
    ticket: Option<u32>,
}

async fn pause(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(which): Json<Which>,
) -> Result<Json<View>, Failure> {
    let work = move || {
        project.features.pause(&id, which.ticket)?;
        project.features.view(&id)
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

async fn resume_feature(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(which): Json<Which>,
) -> Result<Json<View>, Failure> {
    let (features, feature) = (project.features.clone(), id.clone());
    let runs = tokio::task::spawn_blocking(move || features.resume(&feature, which.ticket)).await??;
    runs.into_iter().for_each(|run| drive(&project, run));
    tokio::spawn(project.features.clone().drive(id.clone()));
    Ok(Json(project.features.view(&id)?))
}

async fn tell(
    State(project): State<Arc<Project>>,
    UrlPath((id, number)): UrlPath<(String, u32)>,
    Json(said): Json<Said>,
) -> Result<Json<View>, Failure> {
    let (features, feature) = (project.features.clone(), id.clone());
    let run = tokio::task::spawn_blocking(move || features.tell(&feature, number, &said.text)).await??;
    run.into_iter().for_each(|run| drive(&project, run));
    Ok(Json(project.features.view(&id)?))
}

async fn accept_ticket(
    State(project): State<Arc<Project>>,
    UrlPath((id, number)): UrlPath<(String, u32)>,
) -> Result<Json<View>, Failure> {
    let (features, feature) = (project.features.clone(), id.clone());
    tokio::task::spawn_blocking(move || features.accept(&feature, number)).await??;
    tokio::spawn(project.features.clone().drive(id.clone()));
    Ok(Json(project.features.view(&id)?))
}

async fn pull_requests(State(project): State<Arc<Project>>) -> Result<Json<Vec<OpenRequest>>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || github::list(&project.root)).await??))
}

async fn take_in(
    State(project): State<Arc<Project>>,
    UrlPath(number): UrlPath<u64>,
    Json(options): Json<Options>,
) -> Result<Json<RunView>, Failure> {
    let own = project.clone();
    let take_in = move || own.runs.take_in(github::fetch(&own.root, number)?, options);
    let run = tokio::task::spawn_blocking(take_in).await??;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

async fn work(State(project): State<Arc<Project>>) -> Result<Json<Work>, Failure> {
    Ok(Json(tokio::task::spawn_blocking(move || local::list(&project.root)).await??))
}

#[derive(Deserialize)]
struct TakeWork {
    /// `None` stands for what is not committed.
    branch: Option<String>,
    /// One commit, instead of a branch.
    #[serde(default)]
    commit: Option<String>,
    #[serde(default)]
    options: Options,
}

async fn take_in_work(
    State(project): State<Arc<Project>>,
    Json(TakeWork { branch, commit, options }): Json<TakeWork>,
) -> Result<Json<RunView>, Failure> {
    let own = project.clone();
    let take_in = move || {
        let taken = match &commit {
            Some(commit) => local::take_commit(&own.root, commit)?,
            None => local::take(&own.root, branch.as_deref())?,
        };
        own.runs.take_in(taken, options)
    };
    let run = tokio::task::spawn_blocking(take_in).await??;
    drive(&project, run.clone());
    Ok(Json(RunView::of(&run)?))
}

async fn comment(State(project): State<Arc<Project>>, UrlPath(id): UrlPath<String>) -> Result<Json<()>, Failure> {
    let run = project.runs.get(&id)?;
    Ok(Json(tokio::task::spawn_blocking(move || run.comment()).await??))
}

async fn pull_request_plan(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
) -> Result<Json<Plan>, Failure> {
    let run = project.runs.get(&id)?;
    Ok(Json(tokio::task::spawn_blocking(move || run.pull_request_plan()).await??))
}

async fn publish(
    State(project): State<Arc<Project>>,
    UrlPath(id): UrlPath<String>,
    Json(order): Json<Order>,
) -> Result<Json<PullRequest>, Failure> {
    let run = project.runs.get(&id)?;
    Ok(Json(tokio::task::spawn_blocking(move || run.publish(&order)).await??))
}

#[derive(Deserialize)]
struct Mark {
    status: Status,
}

async fn mark_finding(
    State(project): State<Arc<Project>>,
    UrlPath((id, index)): UrlPath<(String, usize)>,
    Json(mark): Json<Mark>,
) -> Result<Json<Results>, Failure> {
    let run = project.runs.get(&id)?;
    run.mark_finding(index, mark.status)?;
    Ok(Json(run.report()?))
}

async fn canvas(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    // The names of assets have a hash of their content in them.
    let keep = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
    match Canvas::get(path) {
        Some(file) => {
            let kind = file.metadata.mimetype().to_owned();
            ([(header::CONTENT_TYPE, kind), (header::CACHE_CONTROL, keep.to_owned())], file.data).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

struct Failure(anyhow::Error);

impl<E: Into<anyhow::Error>> From<E> for Failure {
    fn from(error: E) -> Self {
        Self(error.into())
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        (StatusCode::INTERNAL_SERVER_ERROR, format!("{:#}", self.0)).into_response()
    }
}
