//! What the user points at in a live page, and a picture of it for the agent.

use std::{
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{browser::Browser, demo};

/// Development servers put all styles into the page, which makes it large.
pub const LARGEST_PAGE: usize = 32 * 1024 * 1024;
/// How long images may take. Without them the picture still shows what is meant.
const PATIENCE: Duration = Duration::from_secs(5);

/// A page as it is in the browser of the user, for example with an open dialog. `point.html` makes it.
#[derive(Deserialize)]
pub struct Page {
    html: String,
    width: u32,
    height: u32,
}

/// A JPEG in base64.
#[derive(Serialize, Deserialize)]
pub struct Picture(String);

impl Picture {
    pub fn read(&self) -> Result<Vec<u8>> {
        let picture = BASE64_STANDARD.decode(&self.0).context("read the picture")?;
        ensure!(picture.starts_with(&[0xff, 0xd8, 0xff]), "the picture is not a JPEG");
        Ok(picture)
    }
}

/// Writes the page into an empty one that has the same origin, and scrolls to where the user was.
const SHOW: &str = r#"(html) => {
  document.open();
  document.write(html);
  document.close();
  for (const element of document.querySelectorAll("[data-fastproj-scroll]")) {
    const [left, top] = element.dataset.fastprojScroll.split(" ").map(Number);
    element.scrollTo({ left, top, behavior: "instant" });
  }
}"#;

const IS_DRAWN: &str = r#"() => document.readyState === "complete" && document.fonts.status === "loaded"
  && [...document.images].every((image) => image.complete || image.loading === "lazy")"#;

/// `address` leads to an empty page with the origin and the session of the app. No script of the page runs again.
pub fn draw(address: &str, page: &Page) -> Result<Picture> {
    let mut browser = Browser::open()?;
    browser.visit(address)?;
    // The entry goes on to the empty page by itself.
    let is_there = |browser: &mut Browser| {
        browser.run("() => location.pathname", &[]).is_ok_and(|path| path == crate::front::BLANK)
    };
    wait(&mut browser, is_there);
    browser.resize(page.width.clamp(320, 2560), page.height.clamp(320, 1600))?;
    browser.call("Emulation.setScriptExecutionDisabled", json!({ "value": true }))?;
    browser.run(SHOW, &[Value::from(page.html.as_str())])?;
    wait(&mut browser, |browser| browser.run(IS_DRAWN, &[]).is_ok_and(|is_drawn| is_drawn == true));
    Ok(Picture(BASE64_STANDARD.encode(browser.picture()?)))
}

fn wait(browser: &mut Browser, is_done: impl Fn(&mut Browser) -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !is_done(browser) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(30));
    }
}

/// Where the next picture goes in the worktree of an agent. Git ignores it there.
pub fn file() -> Result<String> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    Ok(format!("{}/pointed/{time}.jpg", demo::FOLDER))
}

pub fn with_picture(message: &str, file: &str) -> String {
    format!(
        "{}\n\nRead the picture `{file}`. It shows the page as the user saw it, with a pink frame around what they mean.",
        message.trim()
    )
}
