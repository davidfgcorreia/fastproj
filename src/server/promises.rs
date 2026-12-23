//! What is promised about the code of the user, and what the provers say about it.

use std::{fs, sync::Arc};

use axum::{
    Json, Router,
    extract::{Path as UrlPath, State},
    http::StatusCode,
    routing::{get, post},
};
use serde::{Deserialize, Serialize};

use super::{Failure, Project};
use crate::{
    analyze::analyze,
    promises::{self, Answers, Bench, Code, Promise, Proof, Prover, Provers, ToolState, suggest},
};

pub fn routes() -> Router<Arc<Project>> {
    Router::new()
        .route("/api/promises", get(show))
        .route("/api/promises/prove", post(prove))
        .route("/api/promises/stop", post(stop))
        .route("/api/promises/provers/{prover}", post(install))
        .route("/api/promises/ideas", post(think))
        .route("/api/promises/ideas/decline", post(decline))
}

#[derive(Serialize)]
struct Known {
    #[serde(flatten)]
    promise: Promise,
    proof: Option<Proof>,
    /// Whether the proof is about the code as it is now.
    is_current: bool,
    limits: &'static str,
}

#[derive(Serialize)]
struct Reply {
    /// What happens now, while something does.
    doing: Option<String>,
    problem: Option<String>,
    promises: Vec<Known>,
    provers: Vec<ToolState>,
    ideas: Vec<suggest::Idea>,
    /// Functions that are worth a promise by their names. Finding them is free.
    candidates: Vec<suggest::Candidate>,
    /// What the last look for ideas cost. Zero before the first one.
    ideas_usd: f64,
}

async fn show(State(project): State<Arc<Project>>) -> Result<Json<Reply>, Failure> {
    let work = move || -> anyhow::Result<Reply> {
        let known = analyze(&project.root)?;
        let promises = promises::find(&project.root, &known.analysis)?;
        let code = Code::new(&project.root, &known.analysis)?;
        let folder = project.runs.folder();
        let (answers, ideas) = (Answers::read(folder), suggest::read(folder));
        let (doing, problem) = project.promises.state();
        Ok(Reply {
            doing,
            problem,
            provers: Provers::new(&project.data).states(),
            ideas: suggest::open(&ideas, &promises),
            candidates: project.candidates(&known),
            ideas_usd: ideas.cost_usd,
            promises: promises
                .into_iter()
                .map(|promise| {
                    let answer = answers.get(&promise, &code).map(|(proof, is_current)| (proof.clone(), is_current));
                    let limits = promise.prover.limits();
                    let (proof, is_current) =
                        answer.map_or((None, false), |(proof, is_current)| (Some(proof), is_current));
                    Known { promise, proof, is_current, limits }
                })
                .collect(),
        })
    };
    Ok(Json(tokio::task::spawn_blocking(work).await??))
}

/// Does something in the background, unless something else is being done.
fn begin(project: Arc<Project>, work: impl FnOnce(&Project) -> anyhow::Result<()> + Send + 'static) -> StatusCode {
    if !project.promises.begin() {
        return StatusCode::CONFLICT;
    }
    tokio::task::spawn_blocking(move || project.promises.run(|| work(&project)));
    StatusCode::ACCEPTED
}

#[derive(Deserialize)]
struct Chosen {
    /// Without any, all those that have no answer about the code as it is now.
    #[serde(default)]
    ids: Vec<String>,
}

async fn prove(State(project): State<Arc<Project>>, Json(Chosen { ids }): Json<Chosen>) -> StatusCode {
    begin(project, move |project| {
        let known = analyze(&project.root)?;
        let promises = promises::find(&project.root, &known.analysis)?;
        let code = Code::new(&project.root, &known.analysis)?;
        let folder = project.runs.folder();
        let mut answers = Answers::read(folder);
        answers.retain(&promises);
        let is_chosen = |promise: &&Promise| match ids.is_empty() {
            true => !answers.get(promise, &code).is_some_and(|(_, is_current)| is_current),
            false => ids.contains(&promise.id),
        };
        let chosen: Vec<&Promise> = promises.iter().filter(is_chosen).collect();
        let kept = folder.join("proofs");
        fs::create_dir_all(&kept)?;
        let bench = Bench {
            root: &project.root,
            provers: &Provers::new(&project.data),
            kept: &kept,
            is_stopped: &|| project.promises.is_stopped(),
            say: &|text| project.promises.say(text.to_owned()),
        };
        // One file after the other, so that what is known stays when this is stopped.
        let mut files: Vec<_> = chosen.iter().map(|promise| (promise.prover, &promise.location.file)).collect();
        files.sort();
        files.dedup();
        for file in files {
            let own: Vec<_> = chosen.iter().copied().filter(|it| (it.prover, &it.location.file) == file).collect();
            let proofs = bench.prove(&own)?;
            for promise in own {
                answers.set(promise, &code, proofs[&promise.id].clone());
            }
            answers.save(folder)?;
        }
        Ok(())
    })
}

async fn stop(State(project): State<Arc<Project>>) -> StatusCode {
    project.promises.stop();
    StatusCode::ACCEPTED
}

async fn install(State(project): State<Arc<Project>>, UrlPath(prover): UrlPath<Prover>) -> StatusCode {
    begin(project, move |project| {
        let say = |text: &str| project.promises.say(text.to_owned());
        Provers::new(&project.data).install(prover, &|| project.promises.is_stopped(), &say)
    })
}

async fn think(State(project): State<Arc<Project>>) -> StatusCode {
    begin(project, |project| {
        project.promises.say("Claude reads the code and looks for what has to be true".to_owned());
        let known = analyze(&project.root)?;
        let promises = promises::find(&project.root, &known.analysis)?;
        let is_stopped = || project.promises.is_stopped();
        suggest::think(&project.root, project.runs.folder(), &known.analysis, &promises, &is_stopped)
    })
}

#[derive(Deserialize)]
struct Declined {
    says: String,
}

async fn decline(State(project): State<Arc<Project>>, Json(it): Json<Declined>) -> Result<StatusCode, Failure> {
    suggest::decline(project.runs.folder(), &it.says)?;
    Ok(StatusCode::NO_CONTENT)
}
