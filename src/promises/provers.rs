//! Gets the provers. They lie in a folder of fastproj, so that nothing else on the computer changes.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use super::Prover;
use crate::checks::finish;

const CROSSHAIR: &str = "0.0.118";
const KANI: &str = "0.69.0";
const LEMMASCRIPT: &str = "0.6.24";
const DAFNY: &str = "4.11.0";
const DAFNY_SUM: &str = "a46a9ff7cdd720f7955854c78e95df13f4cfe6b80691b05f8654fe19e8267179";
const RUSTUP: &str = "1.29.0";
const RUSTUP_SUM: &str = "4acc9acc76d5079515b46346a485974457b5a79893cfb01112423c89aeb5aa10";
/// Is written last, so a prover that was only half installed does not count.
const READY: &str = "ready";

pub fn version(prover: Prover) -> &'static str {
    match prover {
        Prover::Crosshair => CROSSHAIR,
        Prover::Kani => KANI,
        Prover::Dafny => "0.6.24+4.11.0",
        Prover::Rattle => "",
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolState {
    pub prover: Prover,
    pub name: &'static str,
    pub language: &'static str,
    pub is_ready: bool,
    /// How much it takes on the disk. `None` when fastproj cannot get it.
    pub megabytes: Option<u32>,
}

/// Where the provers are.
#[derive(Debug, Clone)]
pub struct Provers(PathBuf);

impl Provers {
    /// `data` is the folder of fastproj. All repos share the provers.
    pub fn new(data: &Path) -> Self {
        let folder = data.join("provers");
        // Kani names its parts by their real place, and the sandbox only shows what it was given.
        Self(folder.canonicalize().unwrap_or(folder))
    }

    pub fn folder(&self, prover: Prover) -> PathBuf {
        let name = serde_json::to_value(prover).expect("a prover has a name");
        self.0.join(format!("{}-{}", name.as_str().unwrap_or_default(), version(prover)))
    }

    pub fn is_ready(&self, prover: Prover) -> bool {
        match prover {
            // It takes hours to build, so fastproj only uses one that is there.
            Prover::Rattle => is_found("bazel"),
            _ => self.folder(prover).join(READY).exists(),
        }
    }

    pub fn states(&self) -> Vec<ToolState> {
        let state = |prover: Prover| {
            let (language, megabytes) = match prover {
                Prover::Crosshair => ("Python", Some(100)),
                Prover::Kani => ("Rust", Some(1_100)),
                Prover::Dafny => ("TypeScript", Some(280)),
                Prover::Rattle => ("Rattle", None),
            };
            ToolState { prover, name: prover.name(), language, is_ready: self.is_ready(prover), megabytes }
        };
        Prover::ALL.map(state).into()
    }

    pub fn install(&self, prover: Prover, is_stopped: &dyn Fn() -> bool, say: &dyn Fn(&str)) -> Result<()> {
        if self.is_ready(prover) {
            return Ok(());
        }
        let folder = self.folder(prover);
        // What is left of an install that was stopped.
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        fs::create_dir_all(&folder)?;
        let run = |command: &mut Command| run(command, &folder, is_stopped);
        say(&format!("Getting {}", prover.name()));
        match prover {
            Prover::Rattle => bail!(
                "Rattle has to be built from its source, which takes hours. fastproj uses it once `bazel` is installed"
            ),
            Prover::Crosshair => self.crosshair("3.13", is_stopped).map(drop)?,
            Prover::Kani => {
                let archive = format!("https://static.rust-lang.org/rustup/archive/{RUSTUP}/x86_64-unknown-linux-gnu");
                let installer = folder.join("rustup-init");
                run(Command::new("curl").args(["-sSfL", &format!("{archive}/rustup-init"), "-o"]).arg(&installer))?;
                check_sum(&installer, RUSTUP_SUM)?;
                run(Command::new("chmod").arg("+x").arg(&installer))?;
                let arguments = ["-y", "--no-modify-path", "--profile", "minimal", "--default-toolchain", "none"];
                run(Command::new(&installer).args(arguments))?;
                say("Building Kani");
                // The one of the user, because this rustup has no toolchain yet.
                let install = ["install", "--locked", "kani-verifier", "--version", KANI, "--root"];
                run(Command::new("cargo").args(install).arg(folder.join("tool")).env("CARGO_BUILD_JOBS", "4"))?;
                say("Getting the parts of Kani, about 1 GB");
                run(Command::new(folder.join("tool/bin/cargo-kani")).arg("setup"))?;
                for left in ["rustup-init", "cargo/registry"] {
                    let left = folder.join(left);
                    if left.is_dir() { fs::remove_dir_all(left)? } else { fs::remove_file(left)? }
                }
            }
            Prover::Dafny => {
                let package = format!("lemmascript@{LEMMASCRIPT}");
                fs::write(folder.join("package.json"), "{\"private\":true}")?;
                run(Command::new("npm").args(["install", "--ignore-scripts", "--no-audit", "--no-fund", &package]))?;
                say("Getting Dafny");
                let zip = folder.join("dafny.zip");
                let address = format!(
                    "https://github.com/dafny-lang/dafny/releases/download/v{DAFNY}/dafny-{DAFNY}-x64-ubuntu-22.04.zip"
                );
                run(Command::new("curl").args(["-sSfL", &address, "-o"]).arg(&zip))?;
                check_sum(&zip, DAFNY_SUM)?;
                run(Command::new("python3").args(["-I", "-m", "zipfile", "-e"]).arg(&zip).arg(&folder))?;
                run(Command::new("chmod").args(["-R", "+x", "dafny/dafny", "dafny/z3/bin"]))?;
                fs::remove_file(zip)?;
            }
        }
        fs::write(folder.join(READY), "")?;
        Ok(())
    }

    /// CrossHair for one version of Python, because a part of it is compiled.
    pub(super) fn crosshair(&self, python: &str, is_stopped: &dyn Fn() -> bool) -> Result<PathBuf> {
        let folder = self.folder(Prover::Crosshair);
        let place = folder.join(python);
        if !place.exists() {
            let made = tempfile::tempdir_in(&folder)?;
            let package = format!("crosshair-tool=={CROSSHAIR}");
            let arguments = ["pip", "install", "--quiet", "--no-config", "--only-binary", ":all:", "--python-version"];
            run(
                Command::new("uv").args(arguments).args([python, &package, "--target"]).arg(made.path()),
                &folder,
                is_stopped,
            )
            .with_context(|| format!("get CrossHair for Python {python}"))?;
            // Another check can have been faster.
            if fs::rename(made.path(), &place).is_ok() {
                drop(made.keep());
            }
        }
        Ok(place)
    }

    /// Variables that the programs of a prover need, and the folders with its programs.
    pub(super) fn surroundings(&self, prover: Prover) -> (Vec<(String, String)>, Vec<PathBuf>) {
        let folder = self.folder(prover);
        let homes = |names: &[(&str, &str)]| {
            names
                .iter()
                .map(|(name, part)| ((*name).to_owned(), folder.join(part).to_string_lossy().into_owned()))
                .collect()
        };
        match prover {
            Prover::Crosshair | Prover::Rattle => (Vec::new(), Vec::new()),
            Prover::Kani => (homes(&[("RUSTUP_HOME", "rustup"), ("KANI_HOME", "kani")]), vec![folder.join("tool/bin")]),
            Prover::Dafny => (Vec::new(), vec![folder.join("dafny"), folder.join("node_modules/.bin")]),
        }
    }
}

fn is_found(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
}

/// Runs a step of an install, away from the settings of any repo.
fn run(command: &mut Command, folder: &Path, is_stopped: &dyn Fn() -> bool) -> Result<()> {
    let name = command.get_program().to_string_lossy().into_owned();
    let mut path = vec![folder.join("cargo/bin")];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
    // The program of the user comes first when it is called `cargo`, because the other one has nothing to run yet.
    let mut own = Command::new(command.get_program());
    own.args(command.get_args()).current_dir(folder);
    for (name, part) in [("RUSTUP_HOME", "rustup"), ("CARGO_HOME", "cargo"), ("KANI_HOME", "kani")] {
        own.env(name, folder.join(part));
    }
    if name != "cargo" {
        own.env("PATH", std::env::join_paths(path)?);
    }
    for (name, value) in command.get_envs() {
        own.env(name, value.unwrap_or_default());
    }
    let (status, text) = finish(own, is_stopped).with_context(|| format!("run {name}"))?;
    ensure!(!is_stopped(), "this was stopped");
    let end: String = text.chars().skip(text.chars().count().saturating_sub(800)).collect();
    ensure!(status.success(), "{name} failed: {}", end.trim());
    Ok(())
}

fn check_sum(file: &Path, expected: &str) -> Result<()> {
    let found = Command::new("sha256sum").arg(file).output().context("run sha256sum")?;
    let found = String::from_utf8_lossy(&found.stdout);
    ensure!(found.starts_with(expected), "{} is not the file that was expected", file.display());
    Ok(())
}
