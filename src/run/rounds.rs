//! Attempts that go on from what others have made: one that takes over a part of another, and rounds that improve a
//! number again and again.

use std::sync::PoisonError;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::{
    BUILT, Design, Measure, NUMBER, Options, Origin, Run, RunDir, Runs, State, activity,
    attempt::{Attempt, Measured},
    is_waiting,
};
use crate::git::git;

/// More would cost a lot before anybody has looked at one.
const MOST_ROUNDS: usize = 10;
/// After this many without a better number, there is probably nothing easy left.
const MOST_IN_VAIN: usize = 2;
/// Enough to know what an earlier round did, without filling the brief of the next one.
const SUMMARY: usize = 700;

/// How far an attempt may go on by itself. All rounds of a group have the same `most`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rounds {
    pub most: usize,
    /// Why no other round follows.
    #[serde(default)]
    pub ended: Option<String>,
}

impl Runs {
    /// Starts the first of several rounds that improve a number. The others follow from [`Runs::next_round`].
    pub fn optimise(&self, design: Design, options: Options, measure: Measure, most: usize) -> Result<RunDir> {
        ensure!((1..=MOST_ROUNDS).contains(&most), "choose one to {MOST_ROUNDS} rounds");
        ensure!(!measure.command.trim().is_empty(), "say which command prints the number");
        let attempt = Attempt {
            group: uuid::Uuid::new_v4().to_string(),
            number: 1,
            measure: Some(measure),
            rounds: Some(Rounds { most, ended: None }),
            ..Attempt::default()
        };
        self.add(design, options, Origin { commit: "HEAD".to_owned(), attempt: Some(attempt), ..Origin::default() })
    }

    /// Every attempt of a group, from the first to the last.
    fn group(&self, group: &str) -> Result<Vec<(RunDir, Run, Attempt)>> {
        let mut all = Vec::new();
        for dir in self.list()? {
            let run = dir.run()?;
            if let Some(attempt) = run.attempt.clone().filter(|attempt| attempt.group == group) {
                all.push((dir, run, attempt));
            }
        }
        all.sort_by_key(|(_, _, attempt)| attempt.number);
        Ok(all)
    }

    /// Starts the round after `dir`, when it is done and another one makes sense. Safe to call at any time.
    pub fn next_round(&self, dir: &RunDir) -> Result<Option<RunDir>> {
        let _turn = self.rounds.lock().unwrap_or_else(PoisonError::into_inner);
        let run = dir.run()?;
        let Some(attempt @ Attempt { rounds: Some(rounds), .. }) = &run.attempt else { return Ok(None) };
        // One that was stopped, or that needs somebody, goes on when that is over.
        if rounds.ended.is_some() || !dir.is_still()? || !is_round_over(&run) {
            return Ok(None);
        }
        let group = self.group(&attempt.group)?;
        if group.iter().any(|(_, _, other)| other.number > attempt.number || other.is_dropped) {
            return Ok(None);
        }
        // Each one that is ready is better than the one it began with, so the last of them is the best.
        let best = group.iter().rfind(|(_, run, _)| run.state == State::Ready);
        let in_vain = attempt.number - best.map_or(0, |(_, _, best)| best.number);
        let is_reached = best
            .and_then(|(dir, ..)| dir.measured())
            .is_some_and(|measured| attempt.measure.as_ref().is_some_and(|measure| measure.is_reached(&measured)));
        let ended = if is_reached {
            Some("The goal is reached.".to_owned())
        } else if in_vain >= MOST_IN_VAIN {
            Some(format!("The last {in_vain} rounds found nothing better."))
        } else {
            (attempt.number >= rounds.most).then(|| "All rounds are done.".to_owned())
        };
        if ended.is_some() {
            end(dir, ended)?;
            return Ok(None);
        }
        let start = best.map(|(_, run, _)| self.finished_commit(&run.id)).transpose()?;
        let next = Attempt {
            number: attempt.number + 1,
            told: history(&group),
            builds_on: best.map(|(_, _, best)| best.number).into_iter().collect(),
            start: start.clone(),
            ..attempt.clone()
        };
        let origin = Origin {
            commit: start.unwrap_or_else(|| run.base.clone()),
            base: Some(run.base.clone()),
            attempt: Some(next),
            ..Origin::default()
        };
        let made = self.add(run.design.clone(), run.options.clone(), origin)?;
        // What the user has already found right is still in the code.
        if let Some((_, best, _)) = best {
            made.update(|run| run.accepted.clone_from(&best.accepted))?;
        }
        Ok(Some(made))
    }

    /// A new attempt that begins with all of `keep`, and brings over `what` from another one of its group.
    pub fn combine(&self, keep: &str, take: &str, what: &str) -> Result<RunDir> {
        let what = what.trim();
        ensure!(!what.is_empty(), "say what to take from the other one");
        ensure!(keep != take, "choose two different attempts");
        let (first, second) = (self.standing_still(keep)?, self.standing_still(take)?);
        let (Some(own), Some(other)) = (&first.attempt, &second.attempt) else {
            anyhow::bail!("only attempts can be combined")
        };
        ensure!(own.group == other.group, "these are attempts at different things");
        ensure!(own.rounds.is_none(), "each round already goes on from the best one");
        let _turn = self.rounds.lock().unwrap_or_else(PoisonError::into_inner);
        let commit = |run: &Run| git(&run.workspace, &["rev-parse", "HEAD"]);
        let (start, source) = (commit(&first)?, commit(&second)?);
        let group = self.group(&own.group)?;
        let way = |attempt: &Attempt| {
            if attempt.way.is_empty() { String::new() } else { format!(" It was made like this: {}", attempt.way) }
        };
        let told = format!(
            "\n## Combine two results\n\nTwo agents have built this on their own. Your folder has the result of the \
             first one.{} The user keeps it, and wants this from the second one:\n\n{what}\n\nThe second result is commit \
             {source}.{} `git diff {base} {source}` shows everything it changed, and `git show {source}:./<file>` \
             prints one of its files. Bring over only what the user wants from it, and make it fit. Everything else in \
             your folder stays as it is and keeps working.\n",
            way(own),
            way(other),
            base = first.base,
        );
        let attempt = Attempt {
            number: group.last().map_or(0, |(_, _, last)| last.number) + 1,
            way: format!("Way {}, with this from way {}: {what}", own.number, other.number),
            builds_on: vec![own.number, other.number],
            start: Some(start.clone()),
            told,
            is_dropped: false,
            ..own.clone()
        };
        let origin =
            Origin { commit: start, base: Some(first.base.clone()), attempt: Some(attempt), ..Origin::default() };
        let made = self.add(first.design.clone(), first.options.clone(), origin)?;
        made.update(|run| run.accepted.clone_from(&first.accepted))?;
        // The choice is open again.
        for (dir, ..) in group {
            dir.update(|run| run.attempt.iter_mut().for_each(|attempt| attempt.is_dropped = false))?;
        }
        Ok(made)
    }

    /// No round follows any more, whatever happens to the ones that are there.
    pub(super) fn end_rounds(&self, group: &str, why: &str) -> Result<()> {
        let _turn = self.rounds.lock().unwrap_or_else(PoisonError::into_inner);
        self.group(group)?.iter().try_for_each(|(dir, ..)| end(dir, Some(why.to_owned())))
    }
}

fn end(dir: &RunDir, why: Option<String>) -> Result<()> {
    dir.update(|run| {
        if let Some(Attempt { rounds: Some(rounds), .. }) = &mut run.attempt {
            rounds.ended = rounds.ended.take().or(why);
        }
    })
}

/// Whether a round has a better number, or has shown that it cannot find one. Everything else is for the user.
fn is_round_over(run: &Run) -> bool {
    let mut failed = run.checks.iter().filter(|check| check.is_blocking()).peekable();
    run.state == State::Ready
        || matches!(run.state, State::NeedsYou { .. })
            && failed.peek().is_some()
            && failed.all(|check| [NUMBER, BUILT].contains(&check.name.as_str()))
}

fn history(group: &[(RunDir, Run, Attempt)]) -> String {
    let mut text = "\n## Earlier rounds\n\nThe number is improved in rounds. Your folder has the best result so far, \
                    and you go on from there. Do not try again what did not help.\n"
        .to_owned();
    for (dir, run, attempt) in group {
        let numbers = dir.measured().map(|measured| measured.describe()).unwrap_or_default();
        let result = if run.state == State::Ready { "was better, and is in your folder" } else { "was not better" };
        text += &format!("\n- Round {} {result}.{numbers}", attempt.number);
        if let Some(words) = dir.last_words() {
            text += &format!(" Its agent said: {}", words.replace('\n', " "));
        }
    }
    text + "\n"
}

impl RunDir {
    /// What the agent said at the end.
    fn last_words(&self) -> Option<String> {
        let outcome = activity::outcome(&self.file("events.jsonl"), 0).ok()??;
        outcome.succeeded.then(|| outcome.message.chars().take(SUMMARY).collect())
    }
}

/// Used by the driver: a run on its own, or round after round.
impl Runs {
    pub async fn drive(self: std::sync::Arc<Self>, run: RunDir) -> Result<()> {
        let mut next = Some(run);
        while let Some(run) = next.take() {
            run.drive().await?;
            let runs = self.clone();
            next = tokio::task::spawn_blocking(move || {
                // It can have been deleted meanwhile.
                if !run.file("run.json").exists() || !is_waiting(&run.run()?.state) {
                    return Ok(None);
                }
                runs.next_round(&run)
            })
            .await?
            .context("start the next round")?;
        }
        Ok(())
    }
}

impl Measured {
    fn describe(&self) -> String {
        let before = self.before.as_ref().map(|before| format!(" from {}", before.describe())).unwrap_or_default();
        format!(" The number went{before} to {}.", self.after.describe())
    }
}
