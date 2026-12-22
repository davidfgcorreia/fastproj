use std::{path::Path, process::Command};

use anyhow::{Context, Result, ensure};

pub fn git(directory: &Path, arguments: &[&str]) -> Result<String> {
    let output = Command::new("git").args(arguments).current_dir(directory).output().context("run git")?;
    let errors = String::from_utf8_lossy(&output.stderr);
    ensure!(output.status.success(), "git {}: {}", arguments.first().unwrap_or(&""), errors.trim());
    Ok(String::from_utf8(output.stdout)?.trim_end().to_owned())
}
