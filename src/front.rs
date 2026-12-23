//! The address where the pages of a running app are shown. It passes everything on to the app,
//! and has one page of its own that lets the user's browser take over a session, so that live pages open signed in.

use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::browser::Browser;

const ENTRY: &str = "/__fastproj/enter";
/// Shows a page of the app in a frame, and lets the user choose something in it. It has the origin of the app, so that
/// it can look into the page. Add `?to=` and the path, and `&for=` and the origin that gets to know what was chosen.
const POINT: &str = "/__fastproj/point";
const POINT_PAGE: &str = include_str!("point.html");
/// An empty page with the origin of the app.
pub const BLANK: &str = "/__fastproj/blank";
/// No request line that leads to a page of the front is longer.
const CHUNK: usize = 16 * 1024;

/// What a browser keeps about the user of an app.
#[derive(Debug, Clone)]
pub struct Session {
    cookies: Vec<String>,
    /// The JSON of the page's local and session storage.
    storage: String,
}

/// Dropping this closes the address. Connections end when the app does.
pub struct Front {
    pub port: u16,
    /// Where the app itself listens.
    pub app: u16,
    session: Arc<OnceLock<Session>>,
    is_closed: Arc<AtomicBool>,
}

impl Front {
    pub fn open(app: u16) -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let front =
            Self { port: listener.local_addr()?.port(), app, session: Arc::default(), is_closed: Arc::default() };
        let (session, is_closed) = (front.session.clone(), front.is_closed.clone());
        thread::spawn(move || {
            for client in listener.incoming() {
                if is_closed.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(client) = client else { continue };
                let session = session.clone();
                // A connection that breaks concerns only the browser that made it.
                thread::spawn(move || relay(client, app, &session));
            }
        });
        Ok(front)
    }

    /// Hands this session to every browser that opens `entry`.
    pub fn share(&self, session: Session) {
        let _ = self.session.set(session);
    }

    /// Where a browser takes over the session. `None` when there is none. Add `?to=` and the path to go to.
    pub fn entry(&self) -> Option<String> {
        self.session.get().map(|_| format!("http://127.0.0.1:{}{ENTRY}", self.port))
    }
}

impl Drop for Front {
    fn drop(&mut self) {
        self.is_closed.store(true, Ordering::Relaxed);
        // Wakes the thread that waits for the next connection.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

fn relay(mut client: TcpStream, app: u16, session: &OnceLock<Session>) -> io::Result<()> {
    let mut app = TcpStream::connect((Ipv4Addr::LOCALHOST, app))?;
    let (mut answers, mut back) = (app.try_clone()?, client.try_clone()?);
    let answering = thread::spawn(move || {
        let _ = io::copy(&mut answers, &mut back);
        let _ = back.shutdown(Shutdown::Both);
    });
    let mut chunk = vec![0; CHUNK];
    loop {
        let length = client.read(&mut chunk).unwrap_or(0);
        if length == 0 {
            break;
        }
        // A browser sends a request only after the last answer, so each request starts a chunk.
        if let Some(page) = own_page(&chunk[..length], session.get()) {
            client.write_all(&page)?;
            break;
        }
        if app.write_all(&chunk[..length]).is_err() {
            break;
        }
    }
    let _ = app.shutdown(Shutdown::Write);
    let _ = answering.join();
    Ok(())
}

/// The answer to a request for a page that is not of the app.
fn own_page(request: &[u8], session: Option<&Session>) -> Option<Vec<u8>> {
    let asked = request.strip_prefix(b"GET ")?;
    let is =
        |path: &str| asked.strip_prefix(path.as_bytes()).is_some_and(|rest| matches!(rest.first(), Some(b'?' | b' ')));
    if is(POINT) {
        return Some(answer("", POINT_PAGE));
    }
    if is(BLANK) {
        return Some(answer("", "<!doctype html>"));
    }
    session.filter(|_| is(ENTRY)).map(enter)
}

fn enter(session: &Session) -> Vec<u8> {
    // The page only goes to a path of the app itself.
    let page = format!(
        "<!doctype html><meta charset=utf-8><script>
const saved = {};
for (const [name, entries] of Object.entries(saved)) for (const [key, value] of entries) window[name].setItem(key, value);
const to = new URLSearchParams(location.search).get('to') ?? '/';
const url = new URL(to, location.origin);
location.replace(url.origin === location.origin ? url.href : '/');
</script>",
        session.storage.replace('<', "\\u003c")
    );
    let cookies: String = session.cookies.iter().map(|cookie| format!("Set-Cookie: {cookie}\r\n")).collect();
    answer(&cookies, &page)
}

fn answer(headers: &str, page: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\n{headers}Content-Length: {}\r\n\
         Connection: close\r\n\r\n{page}",
        page.len()
    )
    .into_bytes()
}

impl Session {
    /// Copies the session from a browser that is in the app.
    pub fn of(browser: &mut Browser, url: &str) -> Result<Self> {
        let cookies = browser.call("Network.getCookies", json!({ "urls": [url] }))?;
        let cookies = cookies["cookies"].as_array().context("read the cookies")?.iter().filter_map(cookie).collect();
        let storage = browser.run(
            "() => JSON.stringify({ localStorage: Object.entries(localStorage), sessionStorage: Object.entries(sessionStorage) })",
            &[],
        )?;
        Ok(Self { cookies, storage: storage.as_str().context("read the storage of the page")?.to_owned() })
    }
}

/// The value of a `Set-Cookie` header. The cookie then lasts until the browser is closed.
fn cookie(cookie: &Value) -> Option<String> {
    let text = |name: &str| cookie[name].as_str();
    let mut header = format!("{}={}; Path={}", text("name")?, text("value")?, text("path")?);
    if let Some(same_site) = text("sameSite") {
        header += &format!("; SameSite={same_site}");
    }
    for (name, attribute) in [("httpOnly", "; HttpOnly"), ("secure", "; Secure")] {
        if cookie[name] == true {
            header += attribute;
        }
    }
    (!header.contains(|c: char| c.is_control())).then_some(header)
}
