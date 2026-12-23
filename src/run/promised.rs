//! Whether what was promised about the code is proven.

use std::{fs, path::Path};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{CheckResult, Run, RunDir, State, worktree};
use crate::{
    analyze::Analysis,
    progress::Progress,
    promises::{self, Bench, Code, Promise, Proof, Provers, Verdict, find},
};

/// The promises in the code from before the run.
const OLD: &str = "old-promises.json";
const PROVEN: &str = "proven.json";
const HAS_PROOF: &str = "every promise has a proof";
const HOLDS: &str = "the promises are proven";
const NOTICES: &str = "the proofs notice mistakes";

/// A promise that the run made, or whose code it changed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proven {
    pub promise: Promise,
    pub proof: Proof,
    /// The code did not have it before.
    pub is_new: bool,
    /// It did not hold before either.
    pub was_broken: bool,
    /// What the proof says nothing about.
    pub limits: String,
}

impl Run {
    /// The sentences that the work has to prove.
    pub fn promised(&self) -> Vec<String> {
        let of_blocks = self.design.blocks.iter().flat_map(|block| &block.promises);
        self.options.promises.iter().chain(of_blocks).filter(|says| !says.trim().is_empty()).cloned().collect()
    }
}

impl RunDir {
    pub(super) fn note_promises(&self, code: &Path, before: &Analysis) -> Result<()> {
        self.write(OLD, &find(code, before)?)
    }

    pub fn proven(&self) -> Option<Vec<Proven>> {
        self.read(PROVEN).ok()
    }

    /// Promises that say less than before, or that believe something without a proof. A person decides about these.
    pub(super) fn weaker_promises(&self, now: &[Promise]) -> Vec<String> {
        let before: Vec<Promise> = self.read(OLD).unwrap_or_default();
        let mut found = promises::weakened(&before, now);
        for promise in now {
            let known =
                before.iter().find(|old| old.id == promise.id).map(|old| old.trusts.as_slice()).unwrap_or_default();
            let new = promise.trusts.iter().filter(|line| !known.contains(line));
            found.extend(
                new.map(|line| format!("The proof of \"{}\" believes this without a proof: {line}", promise.says)),
            );
        }
        found
    }

    pub(super) fn unproven(&self, run: &Run, now: &[Promise]) -> Option<CheckResult> {
        let wanted = run.promised();
        let missing = promises::missing(&wanted, now);
        let list = missing.iter().map(|says| format!("\n- {says}")).collect::<String>();
        let text = format!(
            "No proof in the code says these sentences word for word. Your brief shows how to write one:{list}"
        );
        (!wanted.is_empty()).then(|| result(HAS_PROOF, true, if missing.is_empty() { String::new() } else { text }))
    }

    /// Proves everything that the change can have an effect on.
    pub(super) fn prove(
        &self,
        run: &Run,
        changed: &[String],
        now: &[Promise],
        analysis: &Analysis,
        progress: &Progress,
    ) -> Result<Vec<CheckResult>> {
        let before: Vec<Promise> = self.read(OLD).unwrap_or_default();
        let code = Code::new(&run.workspace, analysis)?;
        let is_new = |promise: &Promise| !before.iter().any(|old| old.id == promise.id);
        let wanted = run.promised();
        // A proof that the agent wrote or changed has to show that it says something.
        let is_written = |promise: &Promise| {
            promises::is_among(&wanted, promise)
                || !before.iter().any(|old| old.id == promise.id && old.statement == promise.statement)
        };
        let is_concerned = |promise: &&Promise| {
            is_written(promise) || code.files(promise).iter().any(|file| changed.iter().any(|it| it == file))
        };
        let concerned: Vec<&Promise> = now.iter().filter(is_concerned).collect();
        if concerned.is_empty() {
            self.write::<[Proven; 0]>(PROVEN, &[])?;
            return Ok(Vec::new());
        }
        let provers = Provers::new(self.0.ancestors().nth(2).context("a run lies in the data folder")?);
        let is_stopped = || self.run().is_ok_and(|run| run.state == State::Cancelled);
        let bench = |root, kept| Bench { root, provers: &provers, kept, is_stopped: &is_stopped, say: &|_| {} };
        let kept = self.0.join("proofs");
        fs::create_dir_all(&kept)?;
        let (new, old): (Vec<_>, Vec<_>) = concerned.iter().copied().partition(|promise| is_written(promise));
        let work = || -> Result<_> {
            let mut proofs = bench(&run.workspace, &kept).prove(&new)?;
            proofs.extend(bench(&run.workspace, &kept).prove_once(&old)?);
            Ok(proofs)
        };
        let proofs = progress.follow("prove the promises", work, |proofs| {
            proofs.as_ref().is_ok_and(|proofs| proofs.values().all(Proof::is_proven))
        })?;
        // What does not hold now can be old.
        let lost: Vec<_> = concerned.iter().copied().filter(|it| !is_new(it) && !proofs[&it.id].is_proven()).collect();
        let earlier = if lost.is_empty() {
            Default::default()
        } else {
            let was: Vec<_> = before.iter().filter(|old| lost.iter().any(|new| new.id == old.id)).collect();
            let base = worktree::base_code(run, &self.bases()?)?;
            let kept = self.0.join("proofs-before");
            fs::create_dir_all(&kept)?;
            bench(&base, &kept).prove_once(&was)?
        };
        let list: Vec<_> = concerned
            .iter()
            .map(|promise| Proven {
                promise: (*promise).clone(),
                proof: proofs[&promise.id].clone(),
                is_new: is_new(promise),
                was_broken: earlier.get(&promise.id).is_some_and(|proof| !proof.is_proven()),
                limits: promise.prover.limits().to_owned(),
            })
            .collect();
        self.write(PROVEN, &list)?;

        let describe = |it: &&Proven| {
            let place = format!("{}:{}", it.promise.location.file, it.promise.location.line);
            format!("\"{}\" ({place})\n{}", it.promise.says, it.proof.describe())
        };
        let texts = |is_wanted: &dyn Fn(&Proven) -> bool| {
            list.iter().filter(|it| is_wanted(it)).map(|it| describe(&it)).collect::<Vec<_>>().join("\n\n")
        };
        let is_lost = |it: &Proven| !it.proof.is_proven() && it.proof.verdict != Verdict::NoProver;
        // What the user asked for has to hold, however long it has been broken.
        let is_excused = |it: &Proven| it.was_broken && !promises::is_among(&wanted, &it.promise);
        let new = texts(&|it| is_lost(it) && !is_excused(it));
        let old = texts(&|it| is_lost(it) && is_excused(it));
        let mut results = vec![if new.is_empty() && !old.is_empty() {
            CheckResult { failed_before: true, ..result(HOLDS, true, old) }
        } else {
            result(HOLDS, true, new)
        }];
        let unread: Vec<_> = list.iter().filter(|it| it.proof.verdict == Verdict::NoProver).collect();
        if !unread.is_empty() {
            let mut names: Vec<_> = unread.iter().map(|it| it.promise.prover.name()).collect();
            names.dedup();
            let text = format!(
                "{} is not on this computer, so nobody knows whether these hold. Get it on the Promises page, then run the checks again.\n{}",
                names.join(" and "),
                unread.iter().map(|it| format!("- {}", it.promise.says)).collect::<Vec<_>>().join("\n")
            );
            let is_old = unread.iter().all(|it| !it.is_new);
            results.push(CheckResult { failed_before: is_old, ..result("the provers are there", false, text) });
        }
        let weak = list.iter().filter(|it| it.proof.is_weak()).map(|it| {
            let made = it
                .proof
                .mistakes
                .iter()
                .map(|it| format!("\n- {}:{}: `{}` instead of `{}`", it.file, it.line, it.now, it.was));
            format!(
                "\"{}\" was still proven after each of these mistakes, so it says too little:{}",
                it.promise.says,
                made.collect::<String>()
            )
        });
        let weak: Vec<_> = weak.collect();
        if list.iter().any(|it| !it.proof.mistakes.is_empty()) {
            results.push(result(NOTICES, true, weak.join("\n\n")));
        }
        Ok(results)
    }
}

fn result(name: &str, is_for_agent: bool, output: String) -> CheckResult {
    CheckResult { name: name.to_owned(), passed: output.is_empty(), failed_before: false, is_for_agent, output }
}
