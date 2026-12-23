//! Gives tickets to agents, and joins what they finish.

use std::{path::Path, sync::Arc, thread, time::Duration};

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
    /// Whether the user can say that it is right as it is.
    pub is_question: bool,
    pub is_over_limit: bool,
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
            Some(state) if ticket.next.is_some() && !is_active(state) => {
                (if is_paused { Status::Paused } else { Status::ToDo }, None)
            }
            Some(State::Ready) if is_paused => (Status::Paused, None),
            Some(State::Working { .. } | State::Queued) => (Status::Working, None),
            Some(State::Checking | State::Ready) => (Status::Review, None),
            Some(State::NeedsYou { reason }) => (Status::NeedsYou, Some(reason.clone())),
            Some(State::Cancelled) if is_paused => (Status::Paused, None),
            Some(State::Cancelled) => (Status::NeedsYou, Some("It was stopped.".to_owned())),
        };
        let is_question = status == Status::NeedsYou && run.as_ref().is_some_and(|run| run.is_question());
        TicketView {
            number: ticket.number,
            status,
            reason,
            is_question,
            is_over_limit: status == Status::NeedsYou && run.as_ref().is_some_and(|run| run.is_over_limit()),
            cost_usd: run.map_or(0.0, |run| run.cost_usd()),
        }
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
                Ok(Some(runs)) => {
                    runs.into_iter().for_each(drive_run);
                    if self.get(&id).is_ok_and(|feature| feature.problem.is_some()) {
                        let _ = self.update(&id, |feature| {
                            feature.problem = None;
                            Ok(())
                        });
                    }
                }
                Ok(None) => break,
                Err(error) => {
                    let text = format!("{error:#}");
                    if !self.exists(&id) {
                        break;
                    }
                    // When it cannot be saved, for example because the disk is full, the next round tries again.
                    if let Err(error) = self.update(&id, |feature| {
                        feature.problem = Some(text.clone());
                        Ok(())
                    }) {
                        eprintln!("could not save a feature: {text}: {error:#}");
                    }
                }
            }
            tokio::time::sleep(POLL).await;
        }
        lock(&self.driven).remove(&id);
    }

    /// Does what can be done now, and returns the runs that go on. `None` when there is nothing left to give out.
    fn step(&self, id: &str) -> Result<Option<Vec<RunDir>>> {
        let turn = self.turn(id);
        let _turn = lock(&turn);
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

        // Finished work keeps the place of its agent until it is joined, because that can need the agent again.
        let mut busy = 0;
        let mut going = Vec::new();
        let mut ready = Vec::new();
        let mut waiting = Vec::new();
        // Another ticket that already took in the newest work goes first.
        let mut is_joining = false;
        for ticket in feature.tickets.iter().filter(|ticket| !ticket.is_joined && ticket.problem.is_none()) {
            let Some(dir) = ticket.run.as_ref().and_then(|run| self.runs.get(run).ok()) else { continue };
            let run = dir.run()?;
            if is_active(&run.state) || !dir.is_still()? {
                busy += 1;
                // It was started, but that could not be noted.
                if !dir.is_driven() {
                    going.push(dir.clone());
                }
                is_joining |= run.incoming.is_some() || run.taken_in.as_ref() == Some(&tip);
            } else if ticket.is_paused {
            } else if let Some(next) = &ticket.next {
                waiting.push((ticket.number, dir, next));
            } else if run.state == State::Ready {
                ready.push((ticket, dir, run));
            }
        }
        ready.sort_by_key(|(_, _, run)| run.base != tip);

        for (ticket, dir, run) in ready {
            let is_free = busy < AGENTS;
            busy += 1;
            let mut work = || -> Result<Next> {
                let commit = self.runs.finished_commit(&run.id)?;
                // The branch can have moved without this being noted. Others can also have made the same change.
                if is_part_of(self.runs.repo(), &commit, &tip)? {
                    return Ok(Next::Joined);
                }
                if !run.unheard.is_empty() {
                    if !is_free {
                        return Ok(Next::Wait);
                    }
                    dir.go_on("")?;
                    return Ok(Next::Goes);
                }
                let serious = dir.serious_findings();
                if !ticket.is_corrected && !serious.is_empty() {
                    if !is_free {
                        return Ok(Next::Wait);
                    }
                    dir.fix(&serious, "")?;
                    self.change(id, ticket.number, |ticket| ticket.is_corrected = true)?;
                    return Ok(Next::Goes);
                }
                if run.base == tip {
                    self.ensure_not_open(branch)?;
                    // Names the old commit too, so that the branch only moves from where it was.
                    git(self.runs.repo(), &["update-ref", &format!("refs/heads/{branch}"), &commit, &tip])?;
                    return Ok(Next::Joined);
                }
                if is_joining || !is_free {
                    return Ok(Next::Wait);
                }
                self.runs.catch_up(&run.id, &tip)?;
                is_joining = true;
                Ok(Next::Goes)
            };
            match work() {
                Ok(Next::Goes) => going.push(dir),
                Ok(Next::Wait) => {}
                Ok(Next::Joined) => {
                    self.change(id, ticket.number, |ticket| ticket.is_joined = true)?;
                    // The branch has moved, so the others are looked at again.
                    return Ok(Some(going));
                }
                Err(error) => self.change(id, ticket.number, |ticket| ticket.problem = Some(format!("{error:#}")))?,
            }
        }

        for (number, dir, next) in waiting {
            if busy >= AGENTS {
                break;
            }
            let start = if next.is_empty() { dir.try_again() } else { dir.resume(next) };
            self.change(id, number, |ticket| {
                // What could not be said is said when the user tries again.
                if start.is_ok() {
                    ticket.next = None;
                }
                ticket.problem = start.as_ref().err().map(|error| format!("{error:#}"));
            })?;
            if start.is_ok() {
                going.push(dir);
                busy += 1;
            }
        }

        for ticket in &feature.tickets {
            let is_free = ticket.waits_for.iter().all(|other| feature.ticket(*other).is_ok_and(|it| it.is_joined));
            if busy < AGENTS && ticket.run.is_none() && !ticket.is_paused && ticket.problem.is_none() && is_free {
                match self.give_out(&feature, ticket, &tip) {
                    Ok(run) => going.push(run),
                    Err(error) => {
                        self.change(id, ticket.number, |ticket| ticket.problem = Some(format!("{error:#}")))?
                    }
                }
                busy += 1;
            }
        }
        Ok(Some(going))
    }

    fn change(&self, id: &str, number: u32, change: impl FnOnce(&mut Ticket)) -> Result<()> {
        self.update(id, |feature| {
            change(feature.ticket_mut(number)?);
            Ok(())
        })
    }

    /// Moving a branch that is open in a folder would make its files look changed there.
    fn ensure_not_open(&self, branch: &str) -> Result<()> {
        let folders = git(self.runs.repo(), &["worktree", "list", "--porcelain"])?;
        let is_this = |part: &&str| part.lines().any(|line| line == format!("branch refs/heads/{branch}"));
        let open = folders.split("\n\n").find(is_this).and_then(|part| part.lines().next());
        let folder = open.map(|line| line.trim_start_matches("worktree ")).unwrap_or_default();
        ensure!(
            open.is_none(),
            "the branch {branch} is open in {folder}. Switch to another branch there, then try again"
        );
        Ok(())
    }

    /// The run that already has this part of the feature, when fastproj stopped before that was noted.
    fn existing(&self, part: &PartOf) -> Result<Option<RunDir>> {
        let is_it = |dir: &RunDir| dir.run().is_ok_and(|run| run.part.as_ref() == Some(part));
        Ok(self.runs.list()?.into_iter().rfind(is_it))
    }

    fn give_out(&self, feature: &Feature, ticket: &Ticket, tip: &str) -> Result<RunDir> {
        let part = PartOf { feature: feature.id.clone(), ticket: Some(ticket.number) };
        let run = match self.existing(&part)? {
            Some(run) => run,
            None => self.runs.assign(Assignment {
                design: feature.brief(ticket),
                options: Options {
                    model: ticket.model.clone(),
                    budget_usd: ticket.budget_usd,
                    team: false,
                    review: true,
                    ..Options::default()
                },
                part,
                commit: tip.to_owned(),
                base: tip.to_owned(),
                mockups: self.pages(feature, &ticket.blocks)?,
            })?,
        };
        let name = run.run()?.id;
        self.change(&feature.id, ticket.number, |ticket| ticket.run = Some(name))?;
        Ok(run)
    }

    fn pages(&self, feature: &Feature, blocks: &[crate::graph::NodeId]) -> Result<Vec<(String, String)>> {
        let drawn = feature.drawn(blocks).into_iter();
        drawn.map(|(_, name, file)| Ok((name, self.mockup(&feature.id, file)?))).collect()
    }

    /// One agent reads everything together, and the whole feature is tested, shown and measured.
    fn finish(&self, feature: &Feature, base: &str, tip: &str) -> Result<RunDir> {
        let part = PartOf { feature: feature.id.clone(), ticket: None };
        let run = match self.existing(&part)? {
            Some(run) => run,
            None => self.runs.assign(Assignment {
                design: feature.design.clone(),
                options: Options::default(),
                part,
                commit: tip.to_owned(),
                base: base.to_owned(),
                mockups: Vec::new(),
            })?,
        };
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
        let turn = self.turn(id);
        let _turn = lock(&turn);
        self.set_paused(id, number, true)?;
        let feature = self.get(id)?;
        let whole = match &feature.stage {
            Stage::Building { whole, .. } if number.is_none() => whole.clone(),
            _ => None,
        };
        let tickets =
            feature.tickets.iter().filter(|ticket| !ticket.is_joined && number.is_none_or(|it| it == ticket.number));
        for run in tickets.filter_map(|ticket| ticket.run.clone()).chain(whole) {
            // One whose folder is gone has nothing to stop.
            if let Ok(run) = self.runs.get(&run) {
                run.cancel()?;
            }
        }
        Ok(())
    }

    /// Stops agents that go on although their feature or ticket is paused, because fastproj ended in the middle of that.
    pub fn stop_paused(&self) -> Result<()> {
        let mut found = Vec::new();
        for feature in self.list()? {
            let Stage::Building { paused, whole, .. } = &feature.stage else { continue };
            let tickets = feature.tickets.iter().filter(|ticket| *paused || ticket.is_paused);
            let runs = tickets.filter_map(|ticket| ticket.run.as_ref()).chain(whole.iter().filter(|_| *paused));
            found.extend(runs.filter_map(|run| self.runs.get(run).ok()));
        }
        // One that does not listen takes some seconds.
        thread::scope(|scope| {
            let stops: Vec<_> = found.iter().map(|run| scope.spawn(|| run.cancel())).collect();
            stops.into_iter().try_for_each(|stop| stop.join().expect("stopping does not panic"))
        })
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

    /// Lets paused tickets go on, and tries again what went wrong. Tickets go on in `drive`, which has to follow.
    /// Returns the run of the whole feature when that goes on.
    pub fn resume(&self, id: &str, number: Option<u32>) -> Result<Option<RunDir>> {
        let turn = self.turn(id);
        let _turn = lock(&turn);
        self.set_paused(id, number, false)?;
        self.update(id, |feature| {
            let is_meant = |ticket: &&mut Ticket| {
                !ticket.is_joined && number.map_or(!ticket.is_paused, |number| number == ticket.number)
            };
            for ticket in feature.tickets.iter_mut().filter(is_meant) {
                let run = ticket.run.as_ref().and_then(|run| self.runs.get(run).and_then(|run| run.run()).ok());
                match run {
                    None => (ticket.run, ticket.is_corrected) = (None, false),
                    // Work that is finished only has to be joined. All together, only what was stopped goes on.
                    Some(run) if run.state != State::Ready && (number.is_some() || run.state == State::Cancelled) => {
                        ticket.next.get_or_insert_default();
                    }
                    Some(_) => {}
                }
                ticket.problem = None;
            }
            Ok(())
        })?;
        let feature = self.get(id)?;
        let (Stage::Building { whole: Some(run), .. }, None) = (&feature.stage, number) else { return Ok(None) };
        let Ok(run) = self.runs.get(run) else {
            // Without it, `drive` makes another one.
            self.update(id, |feature| {
                if let Stage::Building { whole, .. } = &mut feature.stage {
                    *whole = None;
                }
                Ok(())
            })?;
            return Ok(None);
        };
        if run.run()?.state != State::Cancelled {
            return Ok(None);
        }
        run.try_again()?;
        Ok(Some(run))
    }

    /// Tells the agent of a ticket something. One that works stops and reads it. Another hears it when it may work again,
    /// and a ticket without an agent keeps it for later. Returns the run when it goes on right away.
    pub fn tell(&self, id: &str, number: u32, message: &str) -> Result<Option<RunDir>> {
        let message = message.trim();
        ensure!(!message.is_empty(), "write a message first");
        let turn = self.turn(id);
        let _turn = lock(&turn);
        let feature = self.get(id)?;
        let ticket = feature.ticket(number)?;
        ensure!(!ticket.is_joined, "this ticket is done. Add a ticket, or tell the agent that finishes the feature");
        let run = ticket.run.as_ref().map(|run| self.runs.get(run)).transpose()?;
        let working = match run.clone() {
            Some(run) if is_active(&run.run()?.state) => Some(run),
            _ => None,
        };
        self.change(id, number, |ticket| {
            ticket.problem = None;
            if run.is_none() {
                ticket.description += &format!("\n\n{message}");
                return;
            }
            ticket.is_paused = false;
            if working.is_none() {
                let earlier = ticket.next.take().filter(|text| !text.is_empty());
                ticket.next = Some(earlier.map_or(message.to_owned(), |text| format!("{text}\n\n{message}")));
            }
        })?;
        if let Some(run) = &working {
            run.interrupt(message)?;
        }
        Ok(working)
    }

    /// The user says that a ticket is right as it is. It is checked again when it may go on, in `drive`.
    pub fn accept(&self, id: &str, number: u32) -> Result<()> {
        let turn = self.turn(id);
        let _turn = lock(&turn);
        let feature = self.get(id)?;
        let ticket = feature.ticket(number)?;
        ensure!(!ticket.is_joined, "this ticket is done");
        let run = self.runs.get(ticket.run.as_ref().context("nobody works on this ticket yet")?)?;
        ensure!(run.is_still()?, "wait until its agent has stopped");
        run.accept()?;
        self.change(id, number, |ticket| {
            ticket.next.get_or_insert_default();
        })
    }

    /// Removes the runs and the branch of a feature.
    pub(super) fn clean_up(&self, feature: &Feature) -> Result<()> {
        let Stage::Building { branch, .. } = &feature.stage else { return Ok(()) };
        self.ensure_not_open(branch)?;
        let is_own = |dir: &RunDir| dir.run().is_ok_and(|run| run.part.is_some_and(|part| part.feature == feature.id));
        let runs: Vec<_> = self.runs.list()?.into_iter().filter(is_own).collect();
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

enum Next {
    /// Its work is on the branch of the feature.
    Joined,
    /// Its run goes on.
    Goes,
    /// Another ticket goes first.
    Wait,
}

fn is_part_of(repo: &Path, commit: &str, tip: &str) -> Result<bool> {
    Ok(git(repo, &["rev-list", "--count", &format!("{tip}..{commit}")])? == "0")
}

/// Moves a run forward in the background.
pub fn drive_run(run: RunDir) {
    tokio::spawn(async move {
        if let Err(error) = run.drive().await {
            eprintln!("could not save a run: {error:#}");
        }
    });
}
