use std::{
    fs,
    fs::OpenOptions,
    io::{Seek, Write},
    os::unix::process::CommandExt,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use nix::{
    errno::Errno,
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Run, RunDir, hooks};
use crate::design::Part;

const TEAM: &str = "team.json";

/// No general shell: hooks run the checks, and they only let commands through that add a dependency.
const TOOLS: &str = "Read,Glob,Grep,Edit,Write,Bash";

const RULES: &str = "You are building one feature of an existing codebase, unattended. \
    Follow the conventions of the code around your change and keep the change small. \
    Write tests for the acceptance criteria when the package has a test setup. \
    Checks run on their own after each edit and when you finish, so do not try to run them. \
    The shell only accepts commands that add a dependency, such as `uv add`, `cargo add` or `pnpm add`, \
    and `rm` or `mv` on files of the repo.";

const LEAD: &str = "You lead a team. The members in your list of agents each know their own part of the brief. \
    First read the code around the change, and settle everything the parts share: paths, field names, types and errors. \
    Then start all members in one message, so that they work at the same time, and give each one the full agreement. \
    Do not build their parts yourself. \
    When all are done, read what they changed, connect it, and write what belongs to no part, such as the demo. \
    When checks send you back, fix small things yourself.";

const MEMBER: &str = "You are one member of a team. Others change other files in the same folder right now, so only touch files of your part. \
    Keep exactly to what the lead agreed for the parts. If that cannot work, stop and say why. \
    Errors about code that another member has not written yet are expected. \
    End with a short list of what you built and what the others have to know.";

/// A process id can be reused, so the start time is part of the identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Process {
    pid: i32,
    started: u64,
}

/// Linux takes at most 128 KiB in one argument. A longer message goes through the input.
const LONGEST_ARGUMENT: usize = 100_000;

pub enum Start<'a> {
    New(&'a str),
    Resume(&'a str),
}

pub fn start(dir: &RunDir, run: &Run, start: Start) -> Result<Process> {
    // Claude counts the limit from zero in every turn.
    let left = run.options.budget_usd - run.cost_usd();
    ensure!(left > 0.0, "It has spent its limit of ${}. Raise the limit to let it go on.", run.options.budget_usd);
    let append = |name| OpenOptions::new().create(true).append(true).open(dir.file(name));
    let mut command = tokio::process::Command::new("claude");
    command
        .args(["--print", "--verbose", "--output-format", "stream-json", "--restricted", "--strict-mcp-config"])
        .args(["--permission-mode", "acceptEdits", "--permission-prompts", "none"])
        .args(["--settings", &hooks::settings(dir)?.to_string()])
        .args(["--max-budget-usd", &left.to_string()]);
    let team = team(run, &dir.rules()?.brief());
    let (tools, rules) = match &team {
        Some(_) => (format!("{TOOLS},Agent"), format!("{RULES}\n\n{LEAD}")),
        None => (TOOLS.to_owned(), RULES.to_owned()),
    };
    command.args(["--tools", &tools, "--append-system-prompt", &rules]);
    if let Some(members) = &team {
        dir.write(TEAM, members)?;
        command.args(["--forward-subagent-text", "--agents"]).arg(dir.file(TEAM));
    }
    if let Some(model) = &run.options.model {
        command.args(["--model", model]);
    }
    let (conversation, message) = match start {
        Start::New(message) => ("--session-id", message),
        Start::Resume(message) => ("--resume", message),
    };
    command.args([conversation, &run.session]);
    let input = if message.len() < LONGEST_ARGUMENT {
        command.arg(message);
        Stdio::null()
    } else {
        let mut file = tempfile::tempfile()?;
        file.write_all(message.as_bytes())?;
        file.rewind()?;
        file.into()
    };
    command
        .current_dir(&run.workspace)
        .stdin(input)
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

/// The members of a team in the form Claude Code takes. `None` when one agent does everything.
fn team(run: &Run, project_rules: &str) -> Option<Value> {
    let parts = run.design.parts();
    if !run.options.team || parts.len() < 2 {
        return None;
    }
    let member = |part: &Part| {
        let blocks: String = part.blocks.iter().map(|block| block.brief()).collect();
        let prompt = format!(
            "{RULES}\n\n{MEMBER}\n\n# {}\n\n{}\n\n## Your part: {}\n{blocks}\n{project_rules}",
            run.design.title, run.design.goal, part.name
        );
        let labels: Vec<_> = part.blocks.iter().map(|block| block.label.as_str()).collect();
        let tools: Vec<_> = TOOLS.split(',').collect();
        let description = format!("Builds the {} part: {}", part.name, labels.join(", "));
        (part.name.to_owned(), json!({ "description": description, "prompt": prompt, "tools": tools }))
    };
    Some(Value::Object(parts.iter().map(member).collect()))
}

/// When a running process started, in clock ticks since boot. `None` once it has ended.
fn started(pid: i32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // The program name is in parentheses and may contain spaces.
    let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    if fields[0] == "Z" { None } else { fields.get(19)?.parse().ok() }
}

/// Finds the agent of a session that was started just before the server stopped.
pub fn find(session: &str) -> Option<Process> {
    let is_agent = |pid: &i32| {
        fs::read(format!("/proc/{pid}/cmdline")).is_ok_and(|line| {
            let mut words = line.split(|byte| *byte == 0);
            words.any(|word| matches!(word, b"--session-id" | b"--resume")) && words.next() == Some(session.as_bytes())
        })
    };
    let pids = fs::read_dir("/proc").ok()?.filter_map(|entry| entry.ok()?.file_name().to_str()?.parse().ok());
    let pid = pids.into_iter().find(is_agent)?;
    Some(Process { pid, started: started(pid)? })
}

impl Process {
    pub fn is_alive(&self) -> bool {
        started(self.pid) == Some(self.started)
    }

    /// Asks the agent to stop, and forces it when it does not.
    pub fn stop(&self) -> Result<()> {
        for (signal, patience) in [(Signal::SIGTERM, Duration::from_secs(5)), (Signal::SIGKILL, Duration::from_secs(2))]
        {
            if !self.is_alive() {
                return Ok(());
            }
            match killpg(Pid::from_raw(self.pid), signal) {
                Ok(()) | Err(Errno::ESRCH) => {}
                Err(error) => return Err(error).context("stop the agent"),
            }
            let deadline = Instant::now() + patience;
            while self.is_alive() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(50));
            }
        }
        ensure!(!self.is_alive(), "the agent did not stop");
        Ok(())
    }
}
