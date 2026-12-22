//! Gives tickets to agents, and joins what they finish.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use super::{AGENTS, Feature, Features, Stage, Ticket, check_plan, store::lock};
use crate::{
    git::git,
    local::RUN_BRANCHES,
    run::{Assignment, Options, PartOf, RunDir, State},
};

const POLL: Duration = Duration::from_millis(700);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    ToDo,
    Working,
    /// Its checks run, another agent reads it, or its work is being joined.
    Review,
    NeedsYou,
    Paused,
    Done,
}

#[derive(Debug, Serialize)]
pub struct TicketView {
    pub number: u32,
    pub status: Status,
    /// Why it needs the user.
    pub reason: Option<String>,
    pub cost_usd: f64,
}

fn is_active(state: &State) -> bool {
    matches!(state, State::Queued | State::Working { .. } | State::Checking)
}

impl Features {
    pub(super) fn look_at(&self, feature: &Feature, ticket: &Ticket) -> TicketView {
        let run = ticket.run.as_ref().and_then(|run| self.runs.get(run).and_then(|run| run.run()).ok());
        let is_paused = ticket.is_paused || matches!(feature.stage, Stage::Building { paused: true, .. });
        let (status, reason) = match run.as_ref().map(|run| &run.state) {
            _ if ticket.is_joined => (Status::Done, None),
            _ if ticket.problem.is_some() => (Status::NeedsYou, ticket.problem.clone()),
            None if ticket.run.is_some() => {
                (Status::NeedsYou, Some("The folder of its agent is gone. Start it again.".to_owned()))
            }
            None if is_paused && feature.stage != Stage::Planned => (Status::Paused, None),
            None => (Status::ToDo, None),
            Some(State::Working { .. } | State::Queued) => (Status::Working, None),
            Some(State::Checking | State::Ready) => (Status::Review, None),
            Some(State::NeedsYou { reason }) => (Status::NeedsYou, Some(reason.clone())),
            Some(State::Cancelled) if is_paused => (Status::Paused, None),
            Some(State::Cancelled) => (Status::NeedsYou, Some("It was stopped.".to_owned())),
        };
        let cost_usd = run.map_or(0.0, |run| run.effort.cost_usd);
        TicketView { number: ticket.number, status, reason, cost_usd }
    }

    /// The user approves the tickets. `drive` has to follow.
    pub fn build(&self, id: &str) -> Result<()> {
        let repo = self.runs.repo();
        self.update(id, |feature| {
            ensure!(feature.stage == Stage::Planned, "there are no tickets to start");
            check_plan(&feature.design, &feature.tickets)?;
            let base = git(repo, &["rev-parse", "--verify", "HEAD"]).context("the repo needs at least one commit")?;
            let branch = format!("{RUN_BRANCHES}feature-{}", feature.id);
            git(repo, &["update-ref", &format!("refs/heads/{branch}"), &base])?;
            feature.stage = Stage::Building { base, branch, whole: None, paused: false };
            Ok(())
        })
    }

    /// Gives out tickets until all of them are joined and the whole feature has its own run.
    pub async fn drive(self: Arc<Self>, id: String) {
        if !lock(&self.driven).insert(id.clone()) {
            return;
        }
        loop {
            let (features, feature) = (self.clone(), id.clone());
            let step = tokio::task::spawn_blocking(move || features.step(&feature)).await;
            match step.map_err(anyhow::Error::from).flatten() {
                Ok(Some(runs)) => runs.into_iter().for_each(drive_run),
                Ok(None) => break,
                Err(error) => {
                    let text = format!("{error:#}");
                    let save = self.update(&id, |feature| {
                        feature.problem = Some(text);
                        Ok(())
                    });
                    // The feature was deleted, or cannot be saved.
                    if save.is_err() {
                        break;
                    }
                }
            }
            tokio::time::sleep(POLL).await;
        }
        lock(&self.driven).remove(&id);
    }

    /// Does what can be done now, and returns the runs that go on. `None` when there is nothing left to give out.
    fn step(&self, id: &str) -> Result<Option<Vec<RunDir>>> {
        let feature = self.get(id)?;
        let Stage::Building { base, branch, whole, paused } = &feature.stage else { return Ok(None) };
        if whole.is_some() {
            return Ok(None);
        }
        if *paused {
            return Ok(Some(Vec::new()));
        }
        let tip = git(self.runs.repo(), &["rev-parse", "--verify", &format!("refs/heads/{branch}")])?;
        if feature.tickets.iter().all(|ticket| ticket.is_joined) {
            return self.finish(&feature, base, &tip).map(|run| Some(vec![run]));
        }

        let mut active = 0;
        let mut ready = Vec::new();
        // Another ticket that already took in the newest work goes first.
        let mut is_joining = false;
        for ticket in feature.tickets.iter().filter(|ticket| !ticket.is_joined && ticket.problem.is_none()) {
            let Some(dir) = ticket.run.as_ref().and_then(|run| self.runs.get(run).ok()) else { continue };
            let run = dir.run()?;
            if is_active(&run.state) || !dir.is_still()? {
                active += 1;
                is_joining |= run.base == tip && tip != *base;
            } else if run.state == State::Ready && !ticket.is_paused {
                ready.push((ticket, dir, run));
            }
        }

        let mut going = Vec::new();
        for (ticket, dir, run) in ready {
            let done = (|| -> Result<Option<RunDir>> {
                let serious = dir.serious_findings();
                if !ticket.is_corrected && !serious.is_empty() {
                    self.update(id, |feature| {
                        feature.ticket_mut(ticket.number)?.is_corrected = true;
                        Ok(())
                    })?;
                    dir.fix(&serious, "")?;
                    return Ok(Some(dir));
                }
                if run.base == tip {
                    let commit = self.runs.finished_commit(&run.id)?;
                    // Names the old commit too, so that the branch only moves from where it was.
                    git(self.runs.repo(), &["update-ref", &format!("refs/heads/{branch}"), &commit, &tip])?;
                    self.update(id, |feature| {
                        feature.ticket_mut(ticket.number)?.is_joined = true;
                        Ok(())
                    })?;
                    return Ok(None);
                }
                if is_joining {
                    return Ok(None);
                }
                self.runs.catch_up(&run.id, &tip)?;
                Ok(Some(dir))
            })();
            match done {
                Ok(Some(run)) => {
                    is_joining = true;
                    going.push(run);
                }
                Ok(None) if run.base == tip => return Ok(Some(going)),
                Ok(None) => {}
                Err(error) => self.update(id, |feature| {
                    feature.ticket_mut(ticket.number)?.problem = Some(format!("{error:#}"));
                    Ok(())
                })?,
            }
        }

        active += going.len();
        for ticket in &feature.tickets {
            let is_free = ticket.waits_for.iter().all(|other| feature.ticket(*other).is_ok_and(|it| it.is_joined));
            if active < AGENTS && ticket.run.is_none() && !ticket.is_paused && ticket.problem.is_none() && is_free {
                match self.give_out(&feature, ticket, &tip) {
                    Ok(run) => going.push(run),
                    Err(error) => self.update(id, |feature| {
                        feature.ticket_mut(ticket.number)?.problem = Some(format!("{error:#}"));
                        Ok(())
                    })?,
                }
                active += 1;
            }
        }
        Ok(Some(going))
    }

    fn give_out(&self, feature: &Feature, ticket: &Ticket, tip: &str) -> Result<RunDir> {
        let run = self.runs.assign(Assignment {
            design: feature.brief(ticket),
            options: Options { model: ticket.model.clone(), budget_usd: ticket.budget_usd, team: false, review: true },
            part: PartOf { feature: feature.id.clone(), ticket: Some(ticket.number) },
            commit: tip.to_owned(),
            base: tip.to_owned(),
            mockups: self.pages(feature, &ticket.blocks)?,
        })?;
        let name = run.run()?.id;
        self.update(&feature.id, |feature| {
            feature.ticket_mut(ticket.number)?.run = Some(name);
            Ok(())
        })?;
        Ok(run)
    }

    fn pages(&self, feature: &Feature, blocks: &[crate::graph::NodeId]) -> Result<Vec<(String, String)>> {
        let drawn = feature.drawn(blocks).into_iter();
        drawn.map(|(_, name, file)| Ok((name, self.mockup(&feature.id, file)?))).collect()
    }

    /// One agent reads everything together, and the whole feature is tested, shown and measured.
    fn finish(&self, feature: &Feature, base: &str, tip: &str) -> Result<RunDir> {
        let run = self.runs.assign(Assignment {
            design: feature.design.clone(),
            options: Options::default(),
            part: PartOf { feature: feature.id.clone(), ticket: None },
            commit: tip.to_owned(),
            base: base.to_owned(),
            mockups: Vec::new(),
        })?;
        let name = run.run()?.id;
        self.update(&feature.id, |feature| {
            if let Stage::Building { whole, .. } = &mut feature.stage {
                *whole = Some(name);
            }
            Ok(())
        })?;
        Ok(run)
    }

    /// Stops one ticket, or all of them, until `resume`.
    pub fn pause(&self, id: &str, number: Option<u32>) -> Result<()> {
        self.set_paused(id, number, true)?;
        let feature = self.get(id)?;
        let whole = match &feature.stage {
            Stage::Building { whole, .. } if number.is_none() => whole.clone(),
            _ => None,
        };
        let tickets =
            feature.tickets.iter().filter(|ticket| !ticket.is_joined && number.is_none_or(|it| it == ticket.number));
        for run in tickets.filter_map(|ticket| ticket.run.clone()).chain(whole) {
            self.runs.get(&run)?.cancel()?;
        }
        Ok(())
    }

    fn set_paused(&self, id: &str, number: Option<u32>, value: bool) -> Result<()> {
        self.update(id, |feature| {
            match number {
                Some(number) => feature.ticket_mut(number)?.is_paused = value,
                None => match &mut feature.stage {
                    Stage::Building { paused, .. } => *paused = value,
                    _ => anyhow::bail!("the agents have not started"),
                },
            }
            Ok(())
        })
    }

    /// Lets paused tickets go on, and tries again what went wrong. Returns the runs that go on.
    pub fn resume(&self, id: &str, number: Option<u32>) -> Result<Vec<RunDir>> {
        self.set_paused(id, number, false)?;
        let feature = self.get(id)?;
        let is_meant =
            |ticket: &&Ticket| !ticket.is_joined && number.map_or(!ticket.is_paused, |number| number == ticket.number);
        let mut started = Vec::new();
        for ticket in feature.tickets.iter().filter(is_meant) {
            let dir = ticket.run.as_ref().and_then(|run| self.runs.get(run).ok());
            let going = dir.as_ref().map_or(Ok(false), go_on);
            self.update(id, |feature| {
                let ticket = feature.ticket_mut(ticket.number)?;
                // One that cannot go on must not hold back the others.
                ticket.problem = going.as_ref().err().map(|error| format!("{error:#}"));
                if dir.is_none() {
                    ticket.run = None;
                }
                Ok(())
            })?;
            started.extend(dir.filter(|_| going.is_ok_and(|going| going)));
        }
        if let (Stage::Building { whole: Some(run), .. }, None) = (&feature.stage, number) {
            let dir = self.runs.get(run)?;
            if go_on(&dir)? {
                started.push(dir);
            }
        }
        Ok(started)
    }

    /// Tells the agent of a ticket something. A ticket without an agent keeps it for later.
    pub fn tell(&self, id: &str, number: u32, message: &str) -> Result<Option<RunDir>> {
        ensure!(!message.trim().is_empty(), "write a message first");
        let feature = self.get(id)?;
        let ticket = feature.ticket(number)?;
        ensure!(!ticket.is_joined, "this ticket is done. Add a ticket, or tell the agent that finishes the feature");
        let run = ticket.run.as_ref().map(|run| self.runs.get(run)).transpose()?;
        self.update(id, |feature| {
            let ticket = feature.ticket_mut(number)?;
            ticket.problem = None;
            match &run {
                Some(_) => ticket.is_paused = false,
                None => ticket.description += &format!("\n\n{}", message.trim()),
            }
            Ok(())
        })?;
        if let Some(run) = &run {
            run.interrupt(message)?;
        }
        Ok(run)
    }

    /// Removes the runs and the branch of a feature.
    pub(super) fn clean_up(&self, feature: &Feature) -> Result<()> {
        let Stage::Building { branch, whole, .. } = &feature.stage else { return Ok(()) };
        let runs = feature.tickets.iter().filter_map(|ticket| ticket.run.as_ref()).chain(whole);
        let runs: Vec<_> = runs.filter_map(|run| self.runs.get(run).ok()).collect();
        for run in &runs {
            ensure!(run.is_still()?, "pause the feature before you delete it");
        }
        for run in runs {
            self.runs.delete(&run.run()?.id)?;
        }
        let name = format!("refs/heads/{branch}");
        if git(self.runs.repo(), &["rev-parse", "--verify", "--quiet", &name]).is_ok() {
            git(self.runs.repo(), &["update-ref", "-d", &name])?;
        }
        Ok(())
    }
}

/// Continues a run that was stopped. Returns whether it was.
fn go_on(run: &RunDir) -> Result<bool> {
    let is_stopped = run.run()?.state == State::Cancelled;
    if is_stopped {
        run.go_on("Continue where you stopped.")?;
    }
    Ok(is_stopped)
}

/// Moves a run forward in the background.
pub fn drive_run(run: RunDir) {
    tokio::spawn(async move {
        if let Err(error) = run.drive().await {
            eprintln!("could not save a run: {error:#}");
        }
    });
}
