//! What a run is busy with right now, for the screen.
//!
//! Checks run in the hook's process as well as in the server, so this has its own file.

use std::{
    fs,
    path::PathBuf,
    sync::{Mutex, PoisonError},
    time::{Duration, Instant, SystemTime},
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub name: String,
    /// Milliseconds since 1970, so that the screen can count on by itself.
    pub started: u64,
    /// Absent while the step runs.
    pub done: Option<Done>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Done {
    pub seconds: f64,
    pub passed: bool,
}

/// Follows the steps of one round of checks. The file goes away with it.
#[derive(Default)]
pub struct Progress {
    file: Option<PathBuf>,
    steps: Mutex<Vec<Step>>,
}

impl Progress {
    pub fn new(file: PathBuf) -> Self {
        Self { file: Some(file), steps: Mutex::default() }
    }

    pub fn follow<T>(&self, name: &str, work: impl FnOnce() -> T, passed: impl FnOnce(&T) -> bool) -> T {
        let started = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or(Duration::ZERO);
        let clock = Instant::now();
        let index = self.change(|steps| {
            steps.push(Step { name: name.to_owned(), started: started.as_millis() as u64, done: None });
            steps.len() - 1
        });
        let result = work();
        let done = Done { seconds: clock.elapsed().as_secs_f64(), passed: passed(&result) };
        self.change(|steps| steps[index].done = Some(done));
        result
    }

    fn change<T>(&self, change: impl FnOnce(&mut Vec<Step>) -> T) -> T {
        let mut steps = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
        let result = change(&mut steps);
        // The checks matter more than the news about them.
        if let (Some(file), Ok(text)) = (&self.file, serde_json::to_vec(&*steps)) {
            let draft = file.with_extension("tmp");
            let _ = fs::write(&draft, text).and_then(|()| fs::rename(&draft, file));
        }
        result
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if let Some(file) = &self.file {
            let _ = fs::remove_file(file);
        }
    }
}
