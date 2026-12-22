use std::{fs, fs::OpenOptions, os::unix::process::CommandExt, process::Stdio};

use anyhow::{Context, Result};
use nix::{
    errno::Errno,
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use serde::{Deserialize, Serialize};

use super::{Run, RunDir, hooks};

/// No general shell: hooks run the checks, and they only let commands through that add a dependency.
const TOOLS: &str = "Read,Glob,Grep,Edit,Write,Bash";

const RULES: &str = "You are building one feature of an existing codebase, unattended. \
    Follow the conventions of the code around your change and keep the change small. \
    Write tests for the acceptance criteria when the package has a test setup. \
    Checks run on their own after each edit and when you finish, so do not try to run them. \
    The shell only accepts commands that add a dependency, such as `uv add`, `cargo add` or `pnpm add`.";

/// A process id can be reused, so the start time is part of the identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pid: i32,
    started: u64,
}

pub enum Start<'a> {
    New,
    Resume(&'a str),
}

pub fn start(dir: &RunDir, run: &Run, start: Start) -> Result<Process> {
    let append = |name| OpenOptions::new().create(true).append(true).open(dir.file(name));
    let mut command = tokio::process::Command::new("claude");
    command
        .args(["--print", "--verbose", "--output-format", "stream-json", "--restricted", "--strict-mcp-config"])
        .args(["--permission-mode", "acceptEdits", "--permission-prompts", "none"])
        .args(["--tools", TOOLS, "--append-system-prompt", RULES])
        .args(["--settings", &hooks::settings(dir)?.to_string()])
        .args(["--max-budget-usd", &run.options.budget_usd.to_string()]);
    if let Some(model) = &run.options.model {
        command.args(["--model", model]);
    }
    match start {
        Start::New => command.args(["--session-id", &run.session, "Build the feature described in your brief."]),
        Start::Resume(message) => command.args(["--resume", &run.session, message]),
    };
    command
        .current_dir(&run.workspace)
        .stdin(Stdio::null())
        .stdout(append("events.jsonl")?)
        .stderr(append("agent-errors.txt")?);
    // Its own group: Ctrl+C on the server leaves the agent alone, and stopping the agent stops its children.
    command.as_std_mut().process_group(0);

    let mut child = command.spawn().context("start claude")?;
    let pid = child.id().context("claude exited at once")? as i32;
    let process = Process { pid, started: started(pid).context("claude exited at once")? };
    tokio::spawn(async move { child.wait().await });
    Ok(process)
}

/// When a running process started, in clock ticks since boot. `None` once it has ended.
fn started(pid: i32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The program name is in parentheses and may contain spaces.
    let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    if fields[0] == "Z" { None } else { fields.get(19)?.parse().ok() }
}

impl Process {
    pub fn is_alive(&self) -> bool {
        started(self.pid) == Some(self.started)
    }

    pub fn stop(&self) -> Result<()> {
        if !self.is_alive() {
            return Ok(());
        }
        match killpg(Pid::from_raw(self.pid), Signal::SIGTERM) {
            Ok(()) | Err(Errno::ESRCH) => Ok(()),
            Err(error) => Err(error).context("stop the agent"),
        }
    }
}
