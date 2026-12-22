//! Plays a feature in a real browser, and keeps a picture of every step.
//!
//! The agent writes the steps. They prove that the feature works, and tell the user how to check it by hand.

use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browser::Browser;

/// Where the agent writes the steps, relative to the workspace. Git leaves the folder out.
pub const FOLDER: &str = ".fastproj";
pub const FILE: &str = ".fastproj/demo.json";

pub const STEP_LIMIT: Duration = Duration::from_secs(10);
const LOOSE_AFTER: Duration = Duration::from_secs(2);
/// Lets the page finish what a step set off, so that the picture shows the result.
const SETTLE: Duration = Duration::from_millis(400);

pub const FORMAT: &str = r#"{
  "start": [
    { "do": "visit", "path": "/login", "why": "Log in as the administrator" },
    { "do": "fill", "field": "Email", "value": "admin@example.com" },
    { "do": "click", "text": "Log in" },
    { "do": "see", "text": "Welcome back" }
  ],
  "steps": [
    { "do": "click", "text": "Stats", "why": "Open the new page from the menu" },
    { "do": "see", "text": "3 items", "why": "Every user is listed with the number of their items" }
  ]
}
`start` holds what it takes to get in, and has to work without your change too. It can be empty. `steps` shows the feature.
A field is found by its label, placeholder, name or test id, and a button or link by its text.
`see` waits for text on the page. Every demo starts with a fresh database, so create the data you want to show."#;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Demo {
    #[serde(default)]
    pub start: Vec<Step>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    #[serde(flatten)]
    pub action: Action,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
pub enum Action {
    Visit { path: String },
    Fill { field: String, value: String },
    Click { text: String },
    See { text: String },
}

/// What happened when a demo was played.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recording {
    pub steps: Vec<Played>,
    /// Errors in the pages that nothing caught.
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Played {
    #[serde(flatten)]
    pub step: Step,
    /// Whether the step only gets the demo started.
    pub is_start: bool,
    /// Where the step clicked or wrote, in the picture.
    pub at: Option<(f64, f64)>,
    pub problem: Option<String>,
}

impl Demo {
    pub fn read(workspace: &Path) -> Result<Self> {
        let text = fs::read_to_string(workspace.join(FILE))
            .map_err(|_| anyhow!("There is no demo yet. Write {FILE} in this format:\n{FORMAT}"))?;
        let demo: Self = serde_json::from_str(&text)
            .map_err(|error| anyhow!("{FILE} cannot be read: {error}. The format is:\n{FORMAT}"))?;
        let shows = demo.steps.iter().any(|step| matches!(step.action, Action::See { .. }));
        ensure!(shows, "The steps of the demo have no `see`, so they prove nothing.");
        Ok(demo)
    }

    /// Does all steps without looking at the result, as far as they work. The app then holds what the demo created.
    pub fn rush(&self, browser: &mut Browser, url: &str) {
        let _ = self.start.iter().chain(&self.steps).try_for_each(|step| perform(browser, url, &step.action).map(drop));
    }

    /// Does the steps after the start as far as this version of the app can. What an old version does not have is skipped.
    ///
    /// Both versions then hold data that is as similar as it can be. Returns the address after each step. With those of
    /// the new version as `route`, an old one goes on at the same page when the way there is new.
    pub fn fill(&self, browser: &mut Browser, url: &str, patience: Duration, route: &[String]) -> Vec<String> {
        let mut places = Vec::new();
        for (index, step) in self.steps.iter().enumerate() {
            let is_done = perform_within(browser, url, &step.action, patience).is_ok();
            thread::sleep(SETTLE);
            let place = browser.run("() => location.pathname + location.search", &[]).unwrap_or_default();
            let place = place.as_str().unwrap_or_default().to_owned();
            if let Some(wanted) = route.get(index).filter(|wanted| !is_done && **wanted != place) {
                let _ = browser.visit(&format!("{url}{wanted}"));
            }
            places.push(place);
        }
        places
    }

    /// Plays the steps against the app at `url`. Stops at the first step that fails.
    ///
    /// The picture of step 0 goes to `pictures/0.jpg`, and so on.
    pub fn play(&self, browser: &mut Browser, url: &str, pictures: &Path) -> Result<Recording> {
        fs::create_dir_all(pictures)?;
        browser.take_errors();
        let mut played = Vec::new();
        let steps = self.start.iter().map(|step| (step, true)).chain(self.steps.iter().map(|step| (step, false)));
        for (index, (step, is_start)) in steps.enumerate() {
            let result = perform(browser, url, &step.action);
            thread::sleep(SETTLE);
            fs::write(pictures.join(format!("{index}.jpg")), browser.picture()?)?;
            let (at, problem) = match result {
                Ok(at) => (at, None),
                Err(error) => (None, Some(format!("{error:#}"))),
            };
            let is_over = problem.is_some();
            played.push(Played { step: step.clone(), is_start, at, problem });
            if is_over {
                break;
            }
        }
        Ok(Recording { steps: played, errors: browser.take_errors() })
    }
}

impl Recording {
    /// The step that failed, in words an agent can act on.
    pub fn problem(&self) -> Option<String> {
        let (index, played) = self.steps.iter().enumerate().find(|(_, played)| played.problem.is_some())?;
        let errors = if self.errors.is_empty() {
            String::new()
        } else {
            format!("\n\nErrors in the page:\n{}", self.errors.join("\n"))
        };
        let step = serde_json::to_string(&played.step).unwrap_or_default();
        Some(format!("Step {} failed: {step}\n{}{errors}", index + 1, played.problem.as_deref().unwrap_or_default()))
    }
}

pub fn perform(browser: &mut Browser, url: &str, action: &Action) -> Result<Option<(f64, f64)>> {
    perform_within(browser, url, action, STEP_LIMIT)
}

fn perform_within(browser: &mut Browser, url: &str, action: &Action, patience: Duration) -> Result<Option<(f64, f64)>> {
    match action {
        Action::Visit { path } => {
            ensure!(path.starts_with('/') && !path.starts_with("//"), "a path starts with a single /");
            browser.visit(&format!("{url}{path}"))?;
            Ok(None)
        }
        Action::Click { text } => {
            let (x, y) = locate(browser, "click", text, patience)?;
            browser.click(x, y)?;
            Ok(Some((x, y)))
        }
        Action::Fill { field, value } => {
            let (x, y) = locate(browser, "fill", field, patience)?;
            browser.click(x, y)?;
            let is_done = browser.run("(value) => __fastproj.startFilling(value)", &[json!(value)])?;
            if let Some(problem) = is_done["problem"].as_str() {
                bail!("{problem}");
            }
            if is_done != true {
                browser.write(value)?;
            }
            let is_filled = browser.run("(value) => __fastproj.isFilled(value)", &[json!(value)])?;
            ensure!(is_filled == true, "the field did not take the value");
            Ok(Some((x, y)))
        }
        Action::See { text } => {
            locate(browser, "see", text, patience)?;
            Ok(None)
        }
    }
}

/// Waits until the page shows something that fits, scrolls to it, and returns its middle.
fn locate(browser: &mut Browser, purpose: &str, text: &str, patience: Duration) -> Result<(f64, f64)> {
    ensure!(!text.trim().is_empty(), "the step does not say what to look for");
    let started = Instant::now();
    let mut last = None;
    loop {
        // The exact name may still be on its way, so a name that only contains the words has to wait.
        let is_loose = started.elapsed() > LOOSE_AFTER;
        let arguments = [json!(purpose), json!(text), json!(is_loose)];
        // A page that is just being replaced cannot answer.
        let found = browser.run(LOCATE, &arguments).unwrap_or(Value::Null);
        let place = found["x"].as_f64().zip(found["y"].as_f64());
        // Something that still moves would not be there any more when the click arrives.
        if place.is_some() && (place == last || purpose == "see") {
            return Ok(place.unwrap_or_default());
        }
        last = place;
        if started.elapsed() > patience {
            let page = browser.run("() => __fastproj.summary()", &[]).context("read the page")?;
            let problem = found["problem"].as_str().unwrap_or("Nothing on the page fits.");
            bail!("{problem} The demo waited {} seconds. {}", patience.as_secs(), page.as_str().unwrap_or_default());
        }
        thread::sleep(Duration::from_millis(60));
    }
}

const LOCATE: &str = "(purpose, text, isLoose) => \
    purpose === 'see' ? __fastproj.see(text) : __fastproj.reach(purpose, text, isLoose)";
