//! Work in the background that takes minutes. Only one of a kind runs at a time, and the user can leave the page.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use anyhow::{Result, anyhow};

use crate::gallery;

/// What runs now, or what became of the last time.
#[derive(Default)]
pub struct Job {
    doing: Mutex<Option<String>>,
    problem: Mutex<Option<String>>,
    stops: AtomicBool,
}

impl Job {
    /// Whether nothing else is running, so that the caller has to do the work with `run`.
    pub fn begin(&self) -> bool {
        let mut doing = self.doing.lock().unwrap_or_else(PoisonError::into_inner);
        if doing.is_some() {
            return false;
        }
        *doing = Some("Getting ready".to_owned());
        *self.problem.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.stops.store(false, Ordering::Relaxed);
        true
    }

    /// Does the work after `begin`. What panics must not look as if it went on forever.
    pub fn run(&self, work: impl FnOnce() -> Result<()>) {
        let result = catch_unwind(AssertUnwindSafe(work));
        self.end(result.unwrap_or_else(|_| Err(anyhow!("this stopped because of a mistake in fastproj"))));
    }

    fn end(&self, result: Result<()>) {
        *self.problem.lock().unwrap_or_else(PoisonError::into_inner) = result.err().map(|error| format!("{error:#}"));
        *self.doing.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    pub fn stop(&self) {
        self.stops.store(true, Ordering::Relaxed);
    }

    pub fn state(&self) -> (Option<String>, Option<String>) {
        let read = |text: &Mutex<Option<String>>| text.lock().unwrap_or_else(PoisonError::into_inner).clone();
        (read(&self.doing), read(&self.problem))
    }

    pub fn is_stopped(&self) -> bool {
        self.stops.load(Ordering::Relaxed) || gallery::STOPS.load(Ordering::Relaxed)
    }

    pub fn say(&self, text: String) {
        *self.doing.lock().unwrap_or_else(PoisonError::into_inner) = Some(text);
    }
}
