//! Plays a feature in a real browser, and keeps a picture of every step.
//!
//! The agent writes the steps. They prove that the feature works, and tell the user how to check it by hand.

use std::{
    fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::browser::Browser;

/// Where the agent writes the steps, relative to the workspace. Git leaves the folder out.
pub const FOLDER: &str = ".fastproj";
pub const FILE: &str = ".fastproj/demo.json";

const STEP_LIMIT: Duration = Duration::from_secs(10);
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
    match action {
        Action::Visit { path } => {
            ensure!(path.starts_with('/') && !path.starts_with("//"), "a path starts with a single /");
            browser.visit(&format!("{url}{path}"))?;
            Ok(None)
        }
        Action::Click { text } => {
            let (x, y) = locate(browser, "click", text)?;
            browser.click(x, y)?;
            Ok(Some((x, y)))
        }
        Action::Fill { field, value } => {
            let (x, y) = locate(browser, "fill", field)?;
            browser.click(x, y)?;
            // Selects what is there, so that the new text replaces it. A list or a date takes the value itself.
            if browser.run(TAKE_VALUE, &[json!(value)])? != true {
                browser.write(value)?;
            }
            Ok(Some((x, y)))
        }
        Action::See { text } => {
            locate(browser, "see", text)?;
            Ok(None)
        }
    }
}

/// Waits until the page shows something that fits, scrolls to it, and returns its middle.
fn locate(browser: &mut Browser, purpose: &str, text: &str) -> Result<(f64, f64)> {
    let deadline = Instant::now() + STEP_LIMIT;
    loop {
        // A page that is just being replaced cannot answer.
        let found = browser.run(LOCATE, &[json!(purpose), json!(text)]).unwrap_or(Value::Null);
        if let (Some(x), Some(y)) = (found["x"].as_f64(), found["y"].as_f64()) {
            return Ok((x, y));
        }
        if Instant::now() > deadline {
            let page = browser.run(DESCRIBE, &[]).context("read the page")?;
            let page = page.as_str().unwrap_or_default();
            return Err(anyhow!("Nothing on the page fits after 10 seconds. {page}"));
        }
        thread::sleep(Duration::from_millis(100));
    }
}

const LOCATE: &str = r#"(purpose, wanted) => {
  const clean = (text) => (text ?? "").replace(/\s+/g, " ").trim().toLowerCase();
  const target = clean(wanted);
  const isShown = (element) => {
    const { width, height } = element.getBoundingClientRect();
    return width > 0 && height > 0 && getComputedStyle(element).visibility !== "hidden";
  };
  const names = {
    click: (e) => [e.getAttribute("aria-label"), e.innerText, e.title, e.dataset.testid, e.type === "submit" ? e.value : ""],
    fill: (e) => [...[...(e.labels ?? [])].map((l) => l.innerText), e.getAttribute("aria-label"), e.placeholder, e.name, e.id, e.dataset.testid],
    see: (e) => [e.innerText, e.value],
  }[purpose];
  const selector = {
    click: "button, a, summary, label, option, input, [role], [data-testid], [onclick]",
    fill: "input, textarea, select, [contenteditable=true]",
    see: "body *",
  }[purpose];
  const all = [...document.querySelectorAll(selector)].filter(isShown);
  const fits = (test) => all.filter((element) => names(element).some((name) => name && test(clean(name))));
  const exact = fits((name) => name === target);
  // Of nested elements that all contain the text, the last one is the innermost.
  const found = purpose === "see" ? fits((name) => name.includes(target)).pop() : exact[0] ?? fits((name) => name.includes(target)).pop();
  if (!found || (purpose === "click" && found.disabled)) return null;
  found.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
  const box = found.getBoundingClientRect();
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
}"#;

const TAKE_VALUE: &str = r#"(value) => {
  const field = document.activeElement;
  const isChosen = field.tagName === "SELECT" || ["date", "time", "datetime-local", "month", "week", "color", "range"].includes(field.type);
  if (!isChosen) { field.select?.(); return false; }
  const option = [...(field.options ?? [])].find((option) => option.text.trim() === value);
  const set = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), "value").set;
  set.call(field, option?.value ?? value);
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new Event("change", { bubbles: true }));
  return true;
}"#;

const DESCRIBE: &str = r#"() => {
  const shown = (selector, name) => [...document.querySelectorAll(selector)].filter((e) => e.getClientRects().length).map(name).filter(Boolean).slice(0, 40);
  const buttons = shown("button, a, [role=button]", (e) => (e.getAttribute("aria-label") || e.innerText).trim().replace(/\s+/g, " ").slice(0, 60));
  const fields = shown("input, textarea, select", (e) => e.labels?.[0]?.innerText || e.placeholder || e.name || e.id);
  return `The page is ${location.pathname}.\nButtons and links: ${buttons.join(" | ")}\nFields: ${fields.join(" | ")}\nText:\n${document.body.innerText.slice(0, 1200)}`;
}"#;
