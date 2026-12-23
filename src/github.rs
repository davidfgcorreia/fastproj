//! Puts a finished run on GitHub as a pull request, with the findings as review comments. Uses the `gh` command.

use std::{
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    demo::{Action, Recording},
    findings::{Finding, Findings, Severity, Status},
    git::git,
    run::{Run, Source, TakenIn},
};

/// Everything that would become visible to others. The user reads it first.
#[derive(Debug, Serialize)]
pub struct Plan {
    /// Owner and name on GitHub.
    pub repo: String,
    pub is_private: bool,
    /// The branch the pull request asks to merge into.
    pub into: String,
    pub branch: String,
    pub title: String,
    pub body: String,
    pub comments: usize,
    /// Commits of the user that GitHub does not have yet. The pull request would show them too.
    pub unpublished: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Order {
    pub title: String,
    pub body: String,
    pub is_draft: bool,
    /// Whether the open findings become review comments.
    pub with_findings: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PullRequest {
    pub url: String,
}

fn gh(repo: &Path, arguments: &[&str], input: Option<&str>) -> Result<String> {
    let mut child = Command::new("gh")
        .args(arguments)
        .current_dir(repo)
        .env("GH_PROMPT_DISABLED", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("start `gh`, the command of GitHub")?;
    child.stdin.take().context("write to gh")?.write_all(input.unwrap_or_default().as_bytes())?;
    let output = child.wait_with_output()?;
    let errors = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), "gh {}: {}", arguments[..2.min(arguments.len())].join(" "), errors.trim());
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

pub fn plan(repo: &Path, run: &Run, findings: Option<&Findings>, recording: Option<&Recording>) -> Result<Plan> {
    let info: Value = serde_json::from_str(&gh(
        repo,
        &["repo", "view", "--json", "nameWithOwner,isPrivate,defaultBranchRef"],
        None,
    )?)?;
    let into = info["defaultBranchRef"]["name"].as_str().context("the GitHub repository is empty")?;
    // What this computer last saw of GitHub is close enough to warn.
    let known = format!("refs/remotes/{}/{into}", remote(repo)?);
    let unpublished = git(repo, &["log", "--format=%h %s", &format!("{known}..{}", run.base)]).unwrap_or_default();
    Ok(Plan {
        repo: info["nameWithOwner"].as_str().unwrap_or_default().to_owned(),
        is_private: info["isPrivate"] == true,
        into: into.to_owned(),
        branch: run.branch.clone(),
        title: run.design.title.clone(),
        body: body(run, findings, recording),
        comments: open(findings).count(),
        unpublished: unpublished.lines().map(str::to_owned).collect(),
    })
}

/// Pushes the branch of the run and opens the pull request, or updates the one that `known` names.
pub fn publish(
    repo: &Path,
    run: &Run,
    plan: &Plan,
    order: &Order,
    findings: Option<&Findings>,
    known: Option<PullRequest>,
) -> Result<PullRequest> {
    ensure!(!order.title.trim().is_empty(), "the pull request needs a title");
    git(repo, &["push", "--quiet", &remote(repo)?, &format!("refs/heads/{0}:refs/heads/{0}", run.branch)])?;
    let request = match known {
        Some(request) => request,
        None => {
            let mut arguments = vec!["pr", "create", "--repo", &plan.repo, "--base", &plan.into, "--head", &run.branch];
            arguments.extend(["--title", &order.title, "--body-file", "-"]);
            if order.is_draft {
                arguments.push("--draft");
            }
            let answer = gh(repo, &arguments, Some(&order.body))?;
            PullRequest { url: answer.lines().last().context("gh did not name the pull request")?.to_owned() }
        }
    };
    if order.with_findings && open(findings).next().is_some() {
        let sent = findings.map_or(Ok(()), |findings| comment_on(repo, &request.url, findings));
        sent.with_context(|| format!("{} is there, but without the findings", request.url))?;
    }
    Ok(request)
}

/// The remote that the repo pushes to.
fn remote(repo: &Path) -> Result<String> {
    let remotes = git(repo, &["remote"])?;
    let origin = remotes.lines().find(|name| *name == "origin").or_else(|| remotes.lines().next());
    Ok(origin.context("this repo has no remote, so it is not on GitHub")?.to_owned())
}

/// Where to fetch a pull request from. In a clone of a fork, that is not where the user pushes to.
fn remote_of(repo: &Path, request: &str) -> Result<String> {
    let address = request.split("/pull/").next().unwrap_or(request);
    let project = address.rsplitn(3, '/').take(2).collect::<Vec<_>>();
    let [name, owner] = project.as_slice() else { bail!("{request} is not the address of a pull request") };
    let end = format!("{owner}/{name}").to_lowercase();
    let host = address.split("://").last().and_then(|address| address.split('/').next()).unwrap_or_default();
    let remotes = git(repo, &["remote"])?;
    let mut found = Vec::new();
    for remote in remotes.lines() {
        let url = git(repo, &["remote", "get-url", remote])?.to_lowercase();
        let url = url.trim_end_matches('/').trim_end_matches(".git");
        if url.strip_suffix(&end).is_some_and(|rest| rest.ends_with(['/', ':'])) {
            // The address can use another name for the host, but a copy on another server can lag behind.
            found.push((!url.contains(host), remote != "origin", remote));
        }
    }
    if let Some((_, _, remote)) = found.into_iter().min() {
        return Ok(remote.to_owned());
    }
    // The only remote can have an old name of the project, which GitHub still accepts.
    Ok(if remotes.lines().count() == 1 { remotes } else { address.to_owned() })
}

fn open(findings: Option<&Findings>) -> impl Iterator<Item = &Finding> {
    findings.into_iter().flat_map(|findings| &findings.items).filter(|finding| finding.status == Status::Open)
}

/// `prefix` is the folder of the project in its git repository. GitHub counts paths from the top.
fn comment(finding: &Finding, prefix: &str) -> Value {
    let severity = match finding.severity {
        Severity::Bug => "Bug",
        Severity::Risk => "Risk",
        Severity::Suggestion => "Suggestion",
    };
    let body = format!("**{severity}: {}**\n\n{}\n\n**Fix:** {}", finding.title, finding.why, finding.fix);
    json!({ "path": format!("{prefix}{}", finding.file), "line": finding.line, "side": "RIGHT", "body": body })
}

fn body(run: &Run, findings: Option<&Findings>, recording: Option<&Recording>) -> String {
    let mut text = format!("{}\n", run.design.goal);
    if let Some(findings) = findings.filter(|findings| !findings.summary.is_empty()) {
        text += &format!("\n{}\n", findings.summary);
    }
    if let Some(recording) = recording.filter(|recording| recording.problem().is_none()) {
        text += "\n## How to check\n\n";
        for (index, played) in recording.steps.iter().enumerate() {
            let step = match &played.step.action {
                Action::Visit { path } => format!("Open `{path}`"),
                // The value can be a password.
                Action::Fill { field, .. } => format!("Fill in {field}"),
                Action::Click { text } => format!("Click \"{text}\""),
                Action::See { text } => format!("See \"{text}\""),
            };
            let why = if played.step.why.is_empty() { String::new() } else { format!(". {}", played.step.why) };
            text += &format!("{}. {step}{why}\n", index + 1);
        }
    }
    text += "\n## Checks\n\n";
    for check in &run.checks {
        let word = match (check.passed, check.failed_before) {
            (true, _) => "passed",
            (_, true) => "failed before this change too",
            _ => "**failed**",
        };
        text += &format!("- {}: {word}\n", check.name);
    }
    text
}

/// An open pull request of the repo.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRequest {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub url: String,
    pub is_draft: bool,
    pub base_ref_name: String,
    pub author: Author,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Author {
    pub login: String,
}

const FIELDS: &str = "number,title,body,url,isDraft,baseRefName,author";

pub fn list(repo: &Path) -> Result<Vec<OpenRequest>> {
    remote(repo)?;
    Ok(serde_json::from_str(&gh(repo, &["pr", "list", "--limit", "50", "--json", FIELDS], None)?)?)
}

/// Fetches the commits of a pull request into the local repository.
pub fn fetch(repo: &Path, number: u64) -> Result<TakenIn> {
    let request: OpenRequest =
        serde_json::from_str(&gh(repo, &["pr", "view", &number.to_string(), "--json", FIELDS], None)?)?;
    let remote = remote_of(repo, &request.url)?;
    let fetch = |what: &str| -> Result<String> {
        git(repo, &["fetch", "--quiet", "--no-tags", "--no-recurse-submodules", &remote, what])?;
        git(repo, &["rev-parse", "--verify", "FETCH_HEAD^{commit}"])
    };
    let target = fetch(&format!("refs/heads/{}", request.base_ref_name))?;
    let head = fetch(&format!("refs/pull/{number}/head"))?;
    let base =
        git(repo, &["merge-base", &target, &head]).context("the pull request shares no history with its target")?;
    let (title, goal) = (request.title.clone(), request.body.clone());
    Ok(TakenIn { title, goal, head, base, source: Source::PullRequest(request) })
}

/// Adds the open findings to a pull request as one review.
pub fn comment_on(repo: &Path, url: &str, findings: &Findings) -> Result<()> {
    let mut parts = url.trim_end_matches('/').rsplit('/');
    let (Some(number), Some("pull"), Some(name), Some(owner)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        bail!("{url} is not the address of a pull request");
    };
    ensure!(number.parse::<u64>().is_ok(), "{url} is not the address of a pull request");
    let prefix = git(repo, &["rev-parse", "--show-prefix"])?;
    let comments: Vec<_> = open(Some(findings)).map(|finding| comment(finding, &prefix)).collect();
    ensure!(!comments.is_empty(), "there are no open findings");
    let review = json!({ "event": "COMMENT", "body": "", "comments": comments });
    let path = format!("repos/{owner}/{name}/pulls/{number}/reviews");
    gh(repo, &["api", "--method", "POST", &path, "--input", "-"], Some(&review.to_string())).map(drop)
}
