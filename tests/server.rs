use std::{fs, path::Path, process::Command};

use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use fastproj::server::{Project, router};
use tower::ServiceExt;

async fn status(uri: &str, headers: &[(&str, &str)]) -> StatusCode {
    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/shop");
    let data = tempfile::tempdir().unwrap();
    let mut request = Request::get(uri);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let router = router(Project::open(&shop, data.path()).unwrap(), "secret".into());
    router.oneshot(request.body(Body::empty()).unwrap()).await.unwrap().status()
}

const LOCAL: (&str, &str) = ("host", "127.0.0.1:7700");
const KEY: (&str, &str) = ("x-fastproj-key", "secret");

#[tokio::test]
async fn serves_source_from_inside_the_repo_only() {
    assert_eq!(status("/api/source?file=web/src/api.ts&line=3", &[LOCAL, KEY]).await, StatusCode::OK);
    assert_eq!(status("/api/source?file=../../Cargo.toml&line=1", &[LOCAL, KEY]).await, StatusCode::FORBIDDEN);
    assert_eq!(status("/api/source?file=/etc/passwd&line=1", &[LOCAL, KEY]).await, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn refuses_other_websites() {
    let uri = "/api/source?file=web/src/api.ts&line=3";
    assert_eq!(status(uri, &[("host", "evil.example"), KEY]).await, StatusCode::FORBIDDEN);
    assert_eq!(status(uri, &[LOCAL, KEY, ("origin", "http://evil.example")]).await, StatusCode::FORBIDDEN);
    assert_eq!(status(uri, &[LOCAL, KEY, ("origin", "http://127.0.0.1:7700")]).await, StatusCode::OK);
}

#[tokio::test]
async fn refuses_local_programs_that_lack_the_key() {
    assert_eq!(status("/api/runs", &[LOCAL]).await, StatusCode::UNAUTHORIZED);
    assert_eq!(status("/api/runs", &[LOCAL, ("x-fastproj-key", "wrong")]).await, StatusCode::UNAUTHORIZED);
    assert_eq!(status("/api/runs", &[LOCAL, KEY]).await, StatusCode::OK);
}

#[test]
fn one_repo_is_open_once() {
    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/shop");
    let data = tempfile::tempdir().unwrap();
    let first = Project::open(&shop, data.path()).unwrap();
    assert!(Project::open(&shop, data.path()).is_err());
    drop(first);
    assert!(Project::open(&shop, data.path()).is_ok());
}

#[tokio::test]
async fn the_safety_net_knows_the_checks_of_each_part() {
    let shop = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/shop");
    let data = tempfile::tempdir().unwrap();
    let router = router(Project::open(&shop, data.path()).unwrap(), "secret".into());
    let request = Request::get("/api/net").header(LOCAL.0, LOCAL.1).header(KEY.0, KEY.1).body(Body::empty()).unwrap();
    let body = axum::body::to_bytes(router.oneshot(request).await.unwrap().into_body(), usize::MAX).await.unwrap();
    let net: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let parts = net["parts"].as_array().unwrap();
    assert!(
        parts.iter().any(|part| part["checks"][0]["name"].is_string() && part["files"].as_u64() > Some(0)),
        "{net}"
    );
    assert_eq!(net["stops"], serde_json::json!([]));
}

#[tokio::test]
async fn setup_opens_when_the_file_is_broken_and_says_what_it_can_do_when_it_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir(&repo).unwrap();
    let commit = "git init -q && git -c user.name=t -c user.email=t@t commit -q --allow-empty -m first";
    assert!(Command::new("sh").args(["-c", commit]).current_dir(&repo).status().unwrap().success());
    let router = router(Project::open(&repo, &dir.path().join("data")).unwrap(), "secret".into());
    let setup = async |toml: &str| -> serde_json::Value {
        fs::write(repo.join("fastproj.toml"), toml).unwrap();
        let request = Request::get("/api/setup").header(LOCAL.0, LOCAL.1).header(KEY.0, KEY.1);
        let reply = router.clone().oneshot(request.body(Body::empty()).unwrap()).await.unwrap();
        serde_json::from_slice(&axum::body::to_bytes(reply.into_body(), usize::MAX).await.unwrap()).unwrap()
    };
    let broken = setup("[[service]]").await;
    assert!(broken["problem"].as_str().unwrap().contains("unknown field"), "{broken}");
    let service = "[[services]]\nname = \"web\"\ncommand = \"true\"\n";
    let known = setup(&format!("{service}[[sign_in]]\ndo = \"visit\"\npath = \"/login\"\n")).await;
    assert_eq!(
        (&known["services"], &known["way_in"], &known["is_committed"]),
        (&serde_json::json!(["web"]), &"file".into(), &false.into())
    );
    assert_eq!(setup(service).await["way_in"], "unknown");
}
