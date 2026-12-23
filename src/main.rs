use std::{
    env, io,
    os::unix::process::CommandExt,
    path::{self, Path, PathBuf},
    process,
};

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use fastproj::{
    analyze::analyze,
    run::{
        RunDir,
        hooks::{self, Event},
    },
    sandbox::{Purpose, Sandbox},
    server::{Project, serve},
};

/// See your code as a graph, draw features on it, and review what agents build.
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show a repo in the browser.
    Open {
        #[arg(default_value = ".")]
        repo: PathBuf,
        #[arg(long, default_value_t = 7700)]
        port: u16,
        /// How much of the processor fastproj and its agents may use together, in percent.
        #[arg(long, default_value_t = 75, value_parser = clap::value_parser!(u32).range(5..=100))]
        cpu: u32,
    },
    /// Print the graph of a repo as JSON.
    Analyze {
        #[arg(default_value = ".")]
        repo: PathBuf,
    },
    /// Answer a Claude Code hook. Agents started by fastproj call this.
    #[command(hide = true)]
    Hook { event: Event, run: PathBuf },
    /// Run a shell command in the sandbox for agent code.
    #[command(hide = true)]
    Sandbox { workspace: PathBuf, command: String },
}

/// Where runs and their worktrees are kept. `FASTPROJ_DATA` moves it.
fn data_dir() -> Result<PathBuf> {
    if let Some(path) = env::var_os("FASTPROJ_DATA") {
        return Ok(path::absolute(path)?);
    }
    Ok(dirs::data_local_dir().context("find your data folder")?.join("fastproj"))
}

/// Starts this program again with a limit from systemd, which also counts for everything it starts.
fn limit_cpu(percent: u32) -> Result<()> {
    const IS_LIMITED: &str = "FASTPROJ_LIMITED";
    if percent == 100 || env::var_os(IS_LIMITED).is_some() {
        return Ok(());
    }
    let quota = std::thread::available_parallelism()?.get() as u32 * percent;
    let limited = |program: &Path| {
        let mut command = process::Command::new("systemd-run");
        command.args(["--user", "--scope", "--quiet", "--collect", "-p", &format!("CPUQuota={quota}%"), "--"]);
        command.arg(program);
        command
    };
    let trial = limited(Path::new("true")).output().context("run systemd-run")?;
    ensure!(trial.status.success(), "{}", String::from_utf8_lossy(&trial.stderr).trim());
    let error = limited(&env::current_exe()?).args(env::args_os().skip(1)).env(IS_LIMITED, "1").exec();
    Err(error).context("run systemd-run")
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Open { repo, port, cpu } => {
            if let Err(error) = limit_cpu(cpu) {
                eprintln!("The processor is not limited: {error:#}");
            }
            serve(Project::open(&repo, &data_dir()?)?, port).await?;
            // Leaves running checks behind, which end with this process. The next start runs them again.
            process::exit(0);
        }
        Command::Analyze { repo } => {
            println!("{}", serde_json::to_string_pretty(&*analyze(&repo)?.analysis)?);
            Ok(())
        }
        Command::Sandbox { workspace, command } => {
            let status = Sandbox {
                purpose: Purpose::AddDependency,
                workspace: &workspace,
                directory: Path::new(""),
                shared: Vec::new(),
                readable: Vec::new(),
                is_scratch: false,
                instead: None,
                variables: Vec::new(),
            }
            .command("sh")?
            .args(["-c", &command])
            .status()?;
            process::exit(status.code().unwrap_or(1));
        }
        Command::Hook { event, run } => {
            let input = serde_json::from_reader(io::stdin())?;
            if let Some(answer) = hooks::handle(event, &RunDir::new(run), &input)? {
                println!("{answer}");
            }
            Ok(())
        }
    }
}
