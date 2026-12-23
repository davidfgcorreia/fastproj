//! Whether tests that an agent wrote for some files are worth something.

use std::{
    fs::{self, File},
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context, Result, ensure};

use super::{Run, RunDir, State};
use crate::{
    analyze::Analysis,
    checks::{self, Package, Place, is_test},
    config::Config,
    git::git,
    health,
    mistakes::{Mistake, OWN_TESTS, think_of},
    progress::Progress,
    sandbox::Purpose,
    surroundings::Surroundings,
};

const MISTAKES: &str = "mistakes.json";
/// For each file.
const MOST: usize = 5;
pub const MOST_FILES: usize = 5;
/// The tests run once for every mistake, and somebody waits for this.
const PATIENCE: Duration = Duration::from_secs(300);
pub(super) const ONLY_TESTS: &str = "only tests were changed";
pub(super) const REACHED: &str = "a test reaches every file";
pub(super) const NOTICED: &str = "the tests notice mistakes";

/// What the agent has to know when it only writes tests.
pub(super) fn brief(files: &[String]) -> String {
    format!(
        "\n## The tests are checked\n\nYou write tests for these files, and change nothing else:\n\n{}\n\nWhen you finish, \
         fastproj makes small mistakes in them, such as `===` for `!==`, and runs the tests each time. The tests have to \
         notice at least half of the mistakes in each file. So check what the code returns and does, not only that it runs.\n",
        files.iter().map(|file| format!("- {file}")).collect::<Vec<_>>().join("\n")
    )
}

/// Refuses files that no test command could ever reach.
pub(super) fn can_test(root: &std::path::Path, files: &[String]) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    ensure!(files.len() <= MOST_FILES, "choose at most {MOST_FILES} files for one agent");
    let packages = checks::detect(root)?;
    for file in files {
        checks::test_command(&packages, file).with_context(|| {
            format!("fastproj does not know how to run tests for {file}. Its package needs a `test` script or pytest")
        })?;
    }
    Ok(())
}

impl RunDir {
    /// The mistakes that were made on purpose, and which ones the tests noticed.
    pub fn mistakes(&self) -> Option<Vec<Mistake>> {
        self.read(MISTAKES).ok()
    }

    /// What was changed besides tests.
    pub(super) fn besides_tests(&self, run: &Run, changed: &[String]) -> Result<Vec<String>> {
        let is_other = |file: &String| -> Result<bool> {
            if is_test(file) {
                return Ok(false);
            }
            let now = fs::read_to_string(run.workspace.join(file)).unwrap_or_default();
            // Rust keeps tests in the file that they are for.
            let Some((code, _)) = now.split_once(OWN_TESTS).filter(|_| file.ends_with(".rs")) else { return Ok(true) };
            let before = git(&run.workspace, &["show", &format!("{}:./{file}", run.base)]).unwrap_or_default();
            let before = before.split_once(OWN_TESTS).map_or(before.as_str(), |(code, _)| code);
            Ok(before.trim_end() != code.trim_end())
        };
        let mut others = Vec::new();
        for file in changed {
            if is_other(file)? {
                others.push(file.clone());
            }
        }
        Ok(others)
    }

    /// Says what no test loads.
    pub(super) fn unreached(&self, run: &Run, analysis: &Analysis) -> Result<String> {
        let tested = health::tested(&run.workspace, analysis)?;
        let left: Vec<_> = run.options.tests_for.iter().filter(|file| !tested.contains(*file)).cloned().collect();
        Ok(if left.is_empty() { String::new() } else { format!("No test loads these files:\n{}", left.join("\n")) })
    }

    /// Makes mistakes in the files, and says when the tests do not notice enough of them.
    ///
    /// The files stay as they are. Only the sandbox shows the ones with the mistakes.
    pub(super) fn try_mistakes(&self, run: &Run, packages: &[Package]) -> Result<String> {
        let config = Config::read_at(&run.workspace, &run.base)?;
        let surroundings = Surroundings::start(&config)?;
        surroundings.prepare(&config, &run.workspace, Purpose::Check, None)?;
        let is_cancelled = || self.run().is_ok_and(|run| run.state == State::Cancelled);
        let place = Place {
            root: &run.workspace,
            surroundings: &surroundings,
            is_cancelled: &is_cancelled,
            progress: &Progress::default(),
        };
        let folder = tempfile::tempdir_in(&self.0)?;
        let mut left = Vec::new();
        for file in &run.options.tests_for {
            left.push(think_of(file, &fs::read_to_string(run.workspace.join(file))?, MOST).into_iter());
        }
        let started = Instant::now();
        let mut made = Vec::new();
        // One of each file in turn, so that every file has some when the time is up.
        'all: for _ in 0..MOST {
            for next in &mut left {
                let Some((mut mistake, text)) = next.next() else { continue };
                if started.elapsed() > PATIENCE || is_cancelled() {
                    break 'all;
                }
                let (package, command) =
                    checks::test_command(packages, &mistake.file).context("no command for tests")?;
                let wrong = folder.path().join("wrong");
                fs::write(&wrong, text)?;
                let real = run.workspace.join(&mistake.file);
                let result = package.run_with(&place, command, (&wrong, &real)).result;
                // Compilers only look at the time of a file to know whether it changed.
                File::options().write(true).open(&real)?.set_modified(SystemTime::now())?;
                // What does not even compile says nothing about the tests.
                if !result.output.contains("could not compile") {
                    mistake.is_noticed = !result.passed;
                    made.push(mistake);
                }
            }
        }
        made.sort_by(|a, b| (&a.file, a.line).cmp(&(&b.file, b.line)));
        self.write(MISTAKES, &made)?;
        Ok(problem(&made))
    }
}

fn problem(made: &[Mistake]) -> String {
    let of_files = made.chunk_by(|a, b| a.file == b.file);
    let weak = of_files.filter(|made| made.iter().filter(|it| it.is_noticed).count() * 2 < made.len());
    let texts = weak.map(|made| {
        let missed: Vec<_> = made.iter().filter(|it| !it.is_noticed).collect();
        let list = missed.iter().map(|it| format!("\n- line {}: `{}` instead of `{}`", it.line, it.now, it.was));
        let (count, all) = (missed.len(), made.len());
        format!("In {}, no test failed after {count} of {all} mistakes:{}", made[0].file, list.collect::<String>())
    });
    texts.collect::<Vec<_>>().join("\n\n")
}
