//! Needs Chrome, or a browser that Playwright downloaded.

use std::{
    io::{Read, Write},
    net::TcpListener,
    thread,
};

use fastproj::{browser::Browser, demo::Demo};

const PAGE: &str = r#"<!doctype html><title>Shop</title>
<label>Name <input id="name"></label>
<label for="size">Size</label><select id="size"><option value="s">Small</option><option value="l">Large</option></select>
<button onclick="setTimeout(() => { out.textContent = `${document.querySelector('#name').value} wants ${size.value}`; if (size.value === 's') throw Error('out of stock'); }, 200)">Order now</button>
<p id="out"></p>"#;

/// Serves the same page at every path.
fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            thread::spawn(move || {
                let _ = stream.read(&mut [0; 4096]);
                let head = "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\nconnection: close\r\ncontent-length:";
                let _ = write!(stream, "{head} {}\r\n\r\n{PAGE}", PAGE.len());
            });
        }
    });
    url
}

fn demo(size: &str, expected: &str) -> Demo {
    let steps = format!(
        r#"{{ "start": [{{ "do": "visit", "path": "/" }}], "steps": [
            {{ "do": "fill", "field": "Name", "value": "Ada" }},
            {{ "do": "fill", "field": "Name", "value": "Grace" }},
            {{ "do": "fill", "field": "Size", "value": "{size}" }},
            {{ "do": "click", "text": "order now", "why": "Send the order" }},
            {{ "do": "see", "text": "{expected}" }}
        ] }}"#
    );
    serde_json::from_str(&steps).unwrap()
}

#[test]
fn a_demo_uses_the_page_like_a_person_and_keeps_pictures() {
    let pictures = tempfile::tempdir().unwrap();
    let mut browser = Browser::open().unwrap();
    let recording = demo("Large", "Grace wants l").play(&mut browser, &serve(), pictures.path()).unwrap();
    assert_eq!(recording.problem(), None);
    assert_eq!((recording.steps.len(), recording.errors.len()), (6, 0));
    assert!(recording.steps[4].at.is_some());
    assert!(std::fs::read(pictures.path().join("5.jpg")).unwrap().starts_with(&[0xff, 0xd8]));
}

#[test]
fn a_demo_that_fails_says_what_the_page_shows() {
    let pictures = tempfile::tempdir().unwrap();
    let mut browser = Browser::open().unwrap();
    let recording = demo("Small", "Thank you").play(&mut browser, &serve(), pictures.path()).unwrap();
    let problem = recording.problem().unwrap();
    for part in ["Step 6 failed", "Thank you", "Order now", "Grace wants s", "out of stock"] {
        assert!(problem.contains(part), "{part} is missing from: {problem}");
    }
}
