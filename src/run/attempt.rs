//! Several agents that try the same in different ways, and the number that says how good each one is.

use std::{
    path::Path,
    sync::{LazyLock, Mutex, PoisonError},
};

use anyhow::{Context, Result, ensure};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{Rounds, Run, RunDir, State};
use crate::{
    checks::{Outcome, Package, Place},
    config::Config,
    progress::Progress,
    sandbox::Purpose,
    surroundings::Surroundings,
};

const MEASURED: &str = "measured.json";
/// Times differ by chance, so one is not enough.
const TIMES: usize = 3;
/// Two that measure at the same time would slow each other down.
static TURN: Mutex<()> = Mutex::new(());

/// Which of several tries a run is.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Attempt {
    pub group: String,
    /// Counts from one.
    pub number: usize,
    /// How this one has to do it. Empty when the agent decides.
    pub way: String,
    pub measure: Option<Measure>,
    /// Whether the user kept another one.
    #[serde(default)]
    pub is_dropped: bool,
    /// The numbers of the attempts whose work it goes on from.
    #[serde(default)]
    pub builds_on: Vec<usize>,
    /// The commit with that work. Absent when it began at the code of the user.
    #[serde(default)]
    pub start: Option<String>,
    /// What its agent has to know about the others.
    #[serde(default)]
    pub told: String,
    /// When a number is improved round after round.
    #[serde(default)]
    pub rounds: Option<Rounds>,
}

impl Attempt {
    pub fn brief(&self) -> String {
        let mut text = self.told.clone();
        if self.told.is_empty() && !self.way.is_empty() {
            text += &format!(
                "\n## Your way\n\nOther agents build the same on their own, each in another way, and the user keeps one. \
                 Build it in this way, also if you would choose another one:\n\n{}\n",
                self.way
            );
        }
        text.extend(self.goal().as_ref().map(Measure::brief));
        if self.rounds.is_some() {
            text += "\nMake one improvement that you can explain, and measure before you change something. In your last \
                     message, say in two or three sentences what you changed and what did not help. The next round reads \
                     it.\n";
        }
        text
    }

    /// What this one has to reach. A round only has to be better than the one before.
    pub(super) fn goal(&self) -> Option<Measure> {
        let measure = self.measure.clone()?;
        Some(if self.rounds.is_some() { Measure { target: None, ..measure } } else { measure })
    }
}

/// A number that the agents have to improve.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Measure {
    /// Runs in the folder of the project. The last number that it prints counts.
    pub command: String,
    pub is_lower_better: bool,
    /// Good enough. Without one, it has to be clearly better than before.
    #[serde(default)]
    pub target: Option<f64>,
}

/// Several measurements of the same code, from the lowest to the highest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Numbers(Vec<f64>);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Measured {
    /// Absent when the command did not work on the code from before. For a round, that is the best code so far.
    pub before: Option<Numbers>,
    pub after: Numbers,
}

impl Numbers {
    fn of(mut all: Vec<f64>) -> Self {
        all.sort_by(f64::total_cmp);
        Self(all)
    }

    fn middle(&self) -> f64 {
        self.0[self.0.len() / 2]
    }

    pub(super) fn describe(&self) -> String {
        let (first, last) = (self.0[0], self.0[self.0.len() - 1]);
        if first == last { first.to_string() } else { format!("{} (between {first} and {last})", self.middle()) }
    }
}

impl Measure {
    pub fn brief(&self) -> String {
        let better = if self.is_lower_better { "Lower" } else { "Higher" };
        let target = self.target.map(|target| format!(" It is good enough at {target}.")).unwrap_or_default();
        format!(
            "\n## What is measured\n\nWhen you finish, this runs in a sandbox, and the last number that it prints counts:\n\n\
             ```sh\n{}\n```\n\n{better} is better.{target} You are told the number each time you finish. Improve what it \
             stands for. Do not change how it is measured, and do not do something special for the measurement.\n",
            self.command
        )
    }

    pub(super) fn is_reached(&self, measured: &Measured) -> bool {
        self.target.is_some_and(|target| {
            let now = measured.after.middle();
            if self.is_lower_better { now <= target } else { now >= target }
        })
    }

    /// Why the number is not good enough, if it is not.
    fn problem(&self, measured: &Measured) -> Option<String> {
        let Measured { before, after } = measured;
        let now = after.describe();
        if let Some(target) = self.target {
            let was = before.as_ref().map(|before| format!(" Before your change it was {}.", before.describe()));
            return (!self.is_reached(measured))
                .then(|| format!("It is {now}, and has to reach {target}.{}", was.unwrap_or_default()));
        }
        let before = before.as_ref()?;
        // The worst one now against the best one from before. Then it is not by chance.
        let ends = |numbers: &Numbers| (numbers.0[0], numbers.0[numbers.0.len() - 1]);
        let ((low, high), (old_low, old_high)) = (ends(after), ends(before));
        let is_clear = if self.is_lower_better { high < old_low } else { low > old_high };
        (!is_clear).then(|| format!("It is {now}, and was {} before. That is not clearly better.", before.describe()))
    }
}

/// The last number in what a command printed.
fn number_in(text: &str) -> Option<f64> {
    static NUMBER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?").expect("valid pattern"));
    NUMBER.find_iter(text).last()?.as_str().parse().ok()
}

fn read(outcome: &Outcome) -> Result<f64> {
    let output = &outcome.result.output;
    ensure!(outcome.result.passed, "The command failed:\n{output}");
    number_in(output).with_context(|| format!("The command printed no number:\n{output}"))
}

impl RunDir {
    /// Measures the code, and says why the number is not good enough.
    pub(super) fn try_number(&self, run: &Run, measure: &Measure) -> Option<String> {
        let measured = match self.measure_number(run, measure) {
            Ok(measured) => measured,
            Err(error) => return Some(format!("{error:#}")),
        };
        let saved = self.write(MEASURED, &measured);
        measure.problem(&measured).or_else(|| saved.err().map(|error| format!("{error:#}")))
    }

    fn measure_number(&self, run: &Run, measure: &Measure) -> Result<Measured> {
        let package = Package::of_command("", &measure.command);
        let [command] = package.on_finish() else { unreachable!("a package of one command has one") };
        let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        // The name has the number of the time in it, because answers about old code are kept.
        let start = run.attempt.as_ref().filter(|it| it.rounds.is_some()).and_then(|it| it.start.clone());
        let from = Run { base: start.unwrap_or_else(|| run.base.clone()), ..run.clone() };
        let old = |time| {
            self.answer_before(&from, &format!("measure {} {time}", measure.command), |workspace| {
                measure_once(workspace, run, &package, command, &|| false)
            })
        };
        let before: Result<Vec<_>> = (0..TIMES).map(|time| read(&old(time)?)).collect();
        let is_cancelled = || self.run().is_ok_and(|run| run.state == State::Cancelled);
        let new = |_| read(&measure_once(&run.workspace, run, &package, command, &is_cancelled)?);
        let after = (0..TIMES).map(new).collect::<Result<Vec<_>>>()?;
        Ok(Measured { before: before.ok().map(Numbers::of), after: Numbers::of(after) })
    }

    pub fn measured(&self) -> Option<Measured> {
        self.read(MEASURED).ok()
    }
}

fn measure_once(
    root: &Path,
    run: &Run,
    package: &Package,
    command: &[String],
    is_cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Outcome> {
    let config = Config::read_at(root, &run.base)?;
    let surroundings = Surroundings::start(&config)?;
    surroundings.prepare(&config, root, Purpose::Check, None)?;
    let place = Place { root, surroundings: &surroundings, is_cancelled, progress: &Progress::default() };
    Ok(package.run(&place, command))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_only_counts_as_better_when_that_is_not_by_chance() {
        assert_eq!(number_in("ran 3 tests\ntook 12.5 ms\n"), Some(12.5));
        assert_eq!(number_in("size: -4e2"), Some(-400.0));
        assert_eq!(number_in("nothing"), None);
        let numbers = |all: [f64; 3]| Numbers::of(all.to_vec());
        let measured = |before, after| Measured { before: Some(numbers(before)), after: numbers(after) };
        let mut measure = Measure { command: String::new(), is_lower_better: true, target: None };
        assert_eq!(measure.problem(&measured([10.0, 11.0, 12.0], [9.0, 8.0, 7.0])), None);
        assert!(measure.problem(&measured([10.0, 11.0, 12.0], [9.0, 8.0, 10.5])).is_some());
        assert!(measure.problem(&measured([5.0; 3], [5.0; 3])).is_some());
        assert_eq!(measure.problem(&Measured { before: None, after: numbers([5.0; 3]) }), None);
        measure.target = Some(8.0);
        assert_eq!(measure.problem(&measured([10.0; 3], [7.0, 8.0, 30.0])), None);
        assert!(measure.problem(&measured([10.0; 3], [9.0; 3])).unwrap().contains("reach 8"));
        let more = Measure { command: String::new(), is_lower_better: false, target: None };
        assert!(more.problem(&measured([10.0; 3], [9.0; 3])).is_some());
        assert_eq!(more.problem(&measured([10.0; 3], [11.0; 3])), None);
    }
}
