//! Runs the provers in the sandbox, and reads what they say.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use regex::Regex;

use super::{Promise, Proof, Prover, Provers, Verdict, package};
use crate::{
    checks::finish,
    mistakes::think_of,
    sandbox::{Purpose, Sandbox},
};

/// For one file of proofs.
const TIME_LIMIT_SECONDS: &str = "300";
/// For one promise.
const PATIENCE_SECONDS: u32 = 30;
/// Mistakes for each function that something is promised about.
const MISTAKES: usize = 4;
/// Every mistake runs the provers again, and somebody waits for this.
const PATIENCE: Duration = Duration::from_secs(240);

/// Where code is proven.
pub struct Bench<'a> {
    /// The repo inside its worktree. Nothing is written there.
    pub root: &'a Path,
    pub provers: &'a Provers,
    /// A folder for what compilers keep between two runs.
    pub kept: &'a Path,
    pub is_stopped: &'a (dyn Fn() -> bool + Sync),
    pub say: &'a (dyn Fn(&str) + Sync),
}

type Proofs = BTreeMap<String, Proof>;

impl Bench<'_> {
    /// Proves the promises, and looks whether each one would notice a mistake.
    pub fn prove(&self, promises: &[&Promise]) -> Result<Proofs> {
        let mut proofs = self.prove_all(promises, None)?;
        self.try_mistakes(promises, &mut proofs)?;
        Ok(proofs)
    }

    /// Without looking for mistakes.
    pub fn prove_once(&self, promises: &[&Promise]) -> Result<Proofs> {
        self.prove_all(promises, None)
    }

    fn prove_all(&self, promises: &[&Promise], instead: Option<(&Path, &Path)>) -> Result<Proofs> {
        let mut groups: BTreeMap<(Prover, String), Vec<&Promise>> = BTreeMap::new();
        for promise in promises {
            // A crate is compiled once for all of its proofs.
            let place = match promise.prover {
                Prover::Kani | Prover::Rattle => package(self.root, &promise.location.file, promise.prover),
                Prover::Crosshair | Prover::Dafny => promise.location.file.clone(),
            };
            groups.entry((promise.prover, place)).or_default().push(promise);
        }
        let mut proofs = Proofs::new();
        for ((prover, _), promises) in groups {
            ensure!(!(self.is_stopped)(), "this was stopped");
            if !self.provers.is_ready(prover) {
                let text = format!("{} is not on this computer.", prover.name());
                proofs.extend(promises.iter().map(|it| (it.id.clone(), Proof::new(Verdict::NoProver, text.clone()))));
                continue;
            }
            if instead.is_none() {
                (self.say)(&format!("{} looks at {}", prover.name(), promises[0].location.file));
            }
            proofs.extend(match prover {
                Prover::Crosshair => self.crosshair(&promises, instead),
                Prover::Kani => self.kani(&promises, instead),
                Prover::Dafny => self.dafny(&promises, instead),
                Prover::Rattle => self.rattle(&promises, instead),
            }?);
        }
        Ok(proofs)
    }

    /// Makes small mistakes in the functions that something is promised about. The files stay as they are.
    fn try_mistakes(&self, promises: &[&Promise], proofs: &mut Proofs) -> Result<()> {
        let mut about: BTreeMap<&str, Vec<&Promise>> = BTreeMap::new();
        for promise in promises.iter().filter(|promise| proofs.get(&promise.id).is_some_and(Proof::is_proven)) {
            for part in &promise.about {
                let known = about.entry(&part.location.file).or_default();
                if !known.iter().any(|other| other.id == promise.id) {
                    known.push(promise);
                }
            }
        }
        let folder = tempfile::tempdir_in(self.kept)?;
        let started = Instant::now();
        for (file, promises) in about {
            let text = fs::read_to_string(self.root.join(file))?;
            let is_in = |promise: &Promise, line: u32| {
                let is_there = |part: &&super::About| {
                    part.location.file == file && (part.location.line..=part.end).contains(&line)
                };
                promise.about.iter().any(|part| is_there(&part))
            };
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for (mistake, wrong) in think_of(file, &text, usize::MAX) {
                let is_wanted = |promise: &&&Promise| {
                    is_in(promise, mistake.line) && counts.get(promise.id.as_str()).copied().unwrap_or(0) < MISTAKES
                };
                let concerned: Vec<_> = promises.iter().filter(is_wanted).copied().collect();
                if concerned.is_empty() {
                    continue;
                }
                if (self.is_stopped)() || started.elapsed() > PATIENCE {
                    return Ok(());
                }
                (self.say)(&format!("Making a mistake in {file}, line {}, to see who notices", mistake.line));
                let place = folder.path().join("wrong");
                fs::write(&place, &wrong)?;
                let real = self.root.join(file).canonicalize()?;
                let answers = self.prove_all(&concerned, Some((&place, &real)))?;
                for promise in concerned {
                    // Code that does not build says nothing about the promise.
                    let Some(answer) = answers.get(&promise.id).filter(|it| it.verdict != Verdict::Failed) else {
                        continue;
                    };
                    *counts.entry(&promise.id).or_default() += 1;
                    let mut mistake = mistake.clone();
                    mistake.is_noticed = !answer.is_proven();
                    proofs.get_mut(&promise.id).expect("it was proven").mistakes.push(mistake);
                }
            }
        }
        Ok(())
    }

    /// Runs a prover on the code. What it writes there is thrown away.
    fn run(
        &self,
        prover: Prover,
        folder: &str,
        command: &[OsString],
        instead: Option<(&Path, &Path)>,
    ) -> Result<(bool, String)> {
        let (mut variables, programs) = self.provers.surroundings(prover);
        let path = std::env::var_os("PATH").unwrap_or_default();
        let path = std::env::join_paths(programs.into_iter().chain(std::env::split_paths(&path)))?;
        for (name, value) in
            [("NO_COLOR", "1"), ("CARGO_NET_OFFLINE", "true"), ("UV_OFFLINE", "1"), ("CARGO_BUILD_JOBS", "4")]
        {
            variables.push((name.to_owned(), value.to_owned()));
        }
        variables.push(("PATH".to_owned(), path.into_string().ok().context("PATH is not valid text")?));
        let own = self.provers.folder(prover);
        let sandbox = Sandbox {
            purpose: Purpose::Check,
            workspace: self.root,
            directory: Path::new(folder),
            shared: vec![self.kept.to_owned()],
            readable: if own.is_dir() { vec![own] } else { Vec::new() },
            is_scratch: true,
            variables,
            instead,
        };
        let mut process = sandbox.command("timeout")?;
        process.args(["--kill-after=5", TIME_LIMIT_SECONDS]).args(command);
        let (status, text) = finish(process, self.is_stopped)?;
        ensure!(!(self.is_stopped)(), "this was stopped");
        Ok((status.success(), text))
    }

    fn crosshair(&self, promises: &[&Promise], instead: Option<(&Path, &Path)>) -> Result<Proofs> {
        let file = &promises[0].location.file;
        let folder = package(self.root, file, Prover::Crosshair);
        let python: &[&str] = if self.root.join(&folder).join("pyproject.toml").is_file() {
            &["uv", "run", "--frozen", "--no-sync", "python"]
        } else {
            &["uv", "run", "--no-project", "python"]
        };
        let command = |more: &[&str]| python.iter().chain(more).map(OsString::from).collect::<Vec<_>>();
        let ask = "import sys; print('version', '%d.%d' % sys.version_info[:2])";
        let (_, version) = self.run(Prover::Crosshair, &folder, &command(&["-c", ask]), None)?;
        let Some(version) = version.lines().find_map(|line| line.strip_prefix("version ")) else {
            return Ok(all(
                promises,
                &Proof::new(Verdict::Failed, format!("Python does not start here:\n{}", end(&version))),
            ));
        };
        let place = self.provers.crosshair(version, self.is_stopped)?;
        // At the end of the path, so that the packages of the project come first.
        let start = format!(
            "import sys; sys.path.append({:?}); from crosshair.main import main; main()",
            place.to_string_lossy()
        );
        let patience = PATIENCE_SECONDS.to_string();
        let inside = Path::new(file).strip_prefix(&folder).unwrap_or(Path::new(file)).to_string_lossy();
        let check = ["-c", &start, "check", "--report_all", "--per_condition_timeout", &patience, &inside];
        let (_, text) = self.run(Prover::Crosshair, &folder, &command(&check), instead)?;
        Ok(read_crosshair(&text, promises))
    }

    fn kani(&self, promises: &[&Promise], instead: Option<(&Path, &Path)>) -> Result<Proofs> {
        let folder = package(self.root, &promises[0].location.file, Prover::Kani);
        // The code with a mistake is kept apart, so that it is never taken for the real one. A file for each, because a
        // compiler goes by the time of a file, and the real one is older than the one with the mistake.
        let built = self.kept.join(match instead {
            None => "kani".to_owned(),
            Some((_, real)) => format!("kani-{}", real.to_string_lossy().replace('/', "-")),
        });
        fs::create_dir_all(&built)?;
        let patience = format!("{PATIENCE_SECONDS}s");
        let mut command: Vec<OsString> =
            ["cargo-kani", "kani", "--output-format", "terse", "-Z", "concrete-playback"].map(OsString::from).into();
        command.extend(
            ["--concrete-playback=print", "-Z", "unstable-options", "--harness-timeout", &patience, "--target-dir"]
                .map(OsString::from),
        );
        command.push(built.into());
        for promise in promises {
            command.extend(["--harness".into(), OsString::from(&promise.name)]);
        }
        let (_, text) = self.run(Prover::Kani, &folder, &command, instead)?;
        Ok(read_kani(&text, promises))
    }

    fn dafny(&self, promises: &[&Promise], instead: Option<(&Path, &Path)>) -> Result<Proofs> {
        let file = &promises[0].location.file;
        let folder = package(self.root, file, Prover::Dafny);
        let inside = Path::new(file).strip_prefix(&folder).unwrap_or(Path::new(file)).to_string_lossy().into_owned();
        let script = format!(
            r#"file=$1; proof="${{file%.*}}.dfy"
            lsc regen --backend=dafny "$file" > /tmp/out 2>&1
            [ -f "$proof" ] || {{ cat /tmp/out; exit 1; }}
            lsc check --backend=dafny "$file" > /tmp/out 2>&1; code=$?
            grep -E '^(warning|error|.*additions)' /tmp/out
            [ $code = 0 ] && echo "{HOLDS}"
            dafny verify --extract-counterexample --verification-time-limit {PATIENCE_SECONDS} "$proof"
            echo "{PROOF}"; cat "$proof""#
        );
        let command = ["sh", "-c", &script, "sh", &inside].map(OsString::from);
        let (_, text) = self.run(Prover::Dafny, &folder, &command, instead)?;
        Ok(read_dafny(&text, promises))
    }

    fn rattle(&self, promises: &[&Promise], instead: Option<(&Path, &Path)>) -> Result<Proofs> {
        let folder = package(self.root, &promises[0].location.file, Prover::Rattle);
        let output: PathBuf = self.kept.join("bazel");
        fs::create_dir_all(&output)?;
        let mut start = OsString::from("--output_user_root=");
        start.push(&output);
        let command = ["bazel".into(), start, "--batch".into(), "build".into(), ":all".into()];
        let (is_good, text) = self.run(Prover::Rattle, &folder, &command, instead)?;
        // A build is all or nothing, and does not say which of the contracts it is about.
        let proof = if is_good { Proof::new(Verdict::Proven, "") } else { Proof::new(Verdict::Open, end(&text)) };
        Ok(all(promises, &proof))
    }
}

const HOLDS: &str = "== every promise holds";
const PROOF: &str = "== the proof";

fn all(promises: &[&Promise], proof: &Proof) -> Proofs {
    promises.iter().map(|promise| (promise.id.clone(), proof.clone())).collect()
}

/// The last lines, where programs say what went wrong.
fn end(text: &str) -> String {
    let lines: Vec<_> = text.trim().lines().collect();
    lines[lines.len().saturating_sub(25)..].join("\n")
}

fn read_crosshair(text: &str, promises: &[&Promise]) -> Proofs {
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.+?):(\d+): (error|warning|info): (.*)$").expect("valid pattern"));
    static CALL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"when calling (.+?)(?: \(which returns (.+)\))?$").expect("valid pattern"));
    let mut proofs = Proofs::new();
    for line in text.lines() {
        let Some(found) = LINE.captures(line) else { continue };
        let at: u32 = found[2].parse().unwrap_or(0);
        let Some(promise) = promises.iter().find(|it| (it.location.line..=it.end).contains(&at)) else { continue };
        let said = found[4].trim();
        let proof = if &found[3] == "error" {
            let call = CALL.captures(said);
            let returned = call.as_ref().and_then(|call| call.get(2)).map(|it| format!(" It returns {}.", it.as_str()));
            let problem = said.split("when calling").next().unwrap_or("").trim().trim_end_matches(':');
            let problem = if problem == "false" { String::new() } else { format!("It ends with {problem}.") };
            let mut proof = Proof::new(Verdict::Broken, format!("{problem}{}", returned.unwrap_or_default()).trim());
            proof.example = call.map(|call| call[1].to_owned());
            if proof.example.is_none() {
                proof.detail = said.to_owned();
            }
            proof
        } else if said.starts_with("Confirmed") {
            Proof::new(Verdict::Proven, "")
        } else if said.starts_with("Unable to meet precondition") {
            Proof::new(Verdict::Open, "No input was found that meets the conditions, so the promise says nothing.")
        } else {
            Proof::new(
                Verdict::Open,
                "No input was found that breaks it, but there were too many ways through the code to follow them all.",
            )
        };
        // A promise can have several conditions, and holds when all of them do.
        let is_worse =
            |old: &Proof| old.is_proven() || proof.verdict == Verdict::Broken && old.verdict != Verdict::Broken;
        if proofs.get(&promise.id).is_none_or(is_worse) {
            proofs.insert(promise.id.clone(), proof);
        }
    }
    let silent = Proof::new(Verdict::Failed, end(text));
    for promise in promises {
        proofs.entry(promise.id.clone()).or_insert_with(|| silent.clone());
    }
    proofs
}

fn read_kani(text: &str, promises: &[&Promise]) -> Proofs {
    static VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^\s+// (.+)\n\s+vec!\[").expect("valid pattern"));
    static FAILED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^Failed Checks: (.+)$").expect("valid pattern"));
    let parts: Vec<_> = text.split("Checking harness ").skip(1).collect();
    let read = |promise: &&&Promise| {
        let part = parts.iter().find(|part| {
            let name = part.split("...").next().unwrap_or("");
            name.rsplit("::").next() == Some(promise.name.as_str())
        });
        let Some(part) = part else { return Proof::new(Verdict::Failed, end(text)) };
        if part.contains("VERIFICATION:- SUCCESSFUL") {
            return Proof::new(Verdict::Proven, "");
        }
        let failed: Vec<_> = FAILED.captures_iter(part).map(|it| it[1].trim().to_owned()).collect();
        // These say that Kani had to stop, and not that the promise is wrong.
        let is_stop =
            |said: &String| said.starts_with("unwinding assertion") || said.contains("is not currently supported");
        let real: Vec<_> = failed.iter().filter(|said| !is_stop(said)).cloned().collect();
        if real.is_empty() {
            let why = if failed.iter().any(|said| said.starts_with("unwinding")) {
                "A loop runs more often than the proof looks at. Raise the number in #[kani::unwind].".to_owned()
            } else if failed.is_empty() {
                format!("Kani did not finish within {PATIENCE_SECONDS} seconds.")
            } else {
                failed.join("\n")
            };
            return Proof::new(Verdict::Open, why);
        }
        let mut proof = Proof::new(Verdict::Broken, real.join("\n"));
        let values: Vec<_> = VALUE.captures_iter(part).map(|it| it[1].to_owned()).collect();
        proof.example = (!values.is_empty()).then(|| values.join(", "));
        proof
    };
    promises.iter().map(|promise| (promise.id.clone(), read(&promise))).collect()
}

fn read_dafny(text: &str, promises: &[&Promise]) -> Proofs {
    static ERROR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^.+\.dfy\((\d+),\d+\): (?:Error|Timed out|Verification out of resource)[^:]*:? ?(.*)$")
            .expect("valid pattern")
    });
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*(?:ghost |static |twostate )*(?:lemma|function|method|predicate)(?: by method)?\s+(?:\{:[^}]*\}\s*)*(\w+)").expect("valid pattern")
    });
    static VALUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"assume (.+);").expect("valid pattern"));
    let Some((said, proof)) = text.split_once(PROOF) else {
        return all(promises, &Proof::new(Verdict::Failed, end(text)));
    };
    if said.contains(HOLDS) {
        return all(promises, &Proof::new(Verdict::Proven, ""));
    }
    if !said.contains("Dafny program verifier finished") {
        return all(promises, &Proof::new(Verdict::Failed, end(said)));
    }
    let lines: Vec<_> = proof.lines().skip(1).collect();
    let mut problems: BTreeMap<String, (String, Option<String>)> = BTreeMap::new();
    let mut last = None;
    for line in said.lines() {
        if let Some(error) = ERROR.captures(line) {
            let at: usize = error[1].parse().unwrap_or(1);
            let name = lines[..at.min(lines.len())].iter().rev().find_map(|line| NAME.captures(line));
            let name = name.map(|name| name[1].trim_end_matches("_ensures").to_owned()).unwrap_or_default();
            let found = problems.entry(name.clone()).or_default();
            if found.0.is_empty() {
                found.0 = error[2].to_owned();
            }
            last = Some(name);
        } else if let (Some(value), Some(name)) = (VALUE.captures(line), &last)
            && let Some(found) = problems.get_mut(name)
            && found.1.is_none()
        {
            let values: Vec<_> = value[1].split(" && ").map(|part| part.split(" == ").collect::<Vec<_>>()).collect();
            let values = values
                .iter()
                .map(|part| if let [value, name] = part[..] { format!("{name} = {value}") } else { part.join(" == ") });
            found.1 = Some(values.collect::<Vec<_>>().join(", "));
        }
    }
    let is_known = |name: &String| promises.iter().any(|promise| promise.name == *name);
    // A helper that does not hold can be what the others build on.
    let of_helper =
        problems.iter().find(|(name, _)| !is_known(name)).map(|(name, (said, _))| format!("{name}: {said}"));
    let read = |promise: &&&Promise| match (problems.get(&promise.name), &of_helper) {
        // Dafny guesses the input, and the guess can be wrong. So this never counts as broken.
        (Some((said, guess)), _) => {
            let guess =
                guess.as_ref().map(|guess| format!("\nLook at {guess}. Dafny thinks that it is not true there."));
            Proof::new(Verdict::Open, format!("Dafny could not prove it: {said}.{}", guess.unwrap_or_default()))
        }
        (None, Some(helper)) => Proof::new(Verdict::Open, format!("Something it can build on is not proven. {helper}")),
        (None, None) if problems.is_empty() => Proof::new(Verdict::Failed, end(said)),
        (None, None) => Proof::new(Verdict::Proven, ""),
    };
    promises.iter().map(|promise| (promise.id.clone(), read(&promise))).collect()
}
