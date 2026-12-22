//! Takes features from a sentence to joined code with a fake agent. It runs the title of its ticket as a script.

use std::{
    env, fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Once},
    time::Duration,
};

use fastproj::{
    design::{Block, Design},
    feature::{Features, Mockup, Stage, Ticket, drive_run},
    graph::{NodeId, NodeKind},
    run::{Run, Runs, State},
};
use serde_json::{Value, json};
use tempfile::TempDir;

const AGENT: &str = r#"#!/bin/sh
case "$*" in
  *--json-schema*)
    asked=$(cat)
    case "$*" in
      *'"agreements"'*) cat ../split.json;;
      *'"html"'*) echo '{"structured_output":{"html":"<p>Look</p>","width":300,"height":90},"total_cost_usd":0.1}';;
      *'"redraw"'*) echo "$asked" > ../asked.md; cat ../talk.json;;
      *) cat "../../../../review.json" 2>/dev/null || echo '{"structured_output":{"summary":"","findings":[]},"total_cost_usd":0.1}';;
    esac
    exit;;
esac
for prompt; do :; done
title=$(sed -n 's/^    "title": "\(.*\)",$/\1/p' ../run.json | head -1)
echo '{"type":"system","subtype":"init"}'
case "$prompt" in
  Build*) sh -c "$title";;
  "The tickets"*) echo whole > whole.txt;;
  "The branch"*) echo both > shared.txt;;
  Continue*) echo continued > continued.txt;;
  sh:*) sh -c "${prompt#sh:}";;
  *) echo fixed > fixed.txt;;
esac
echo '{"type":"result","subtype":"success","is_error":false,"total_cost_usd":0.5,"num_turns":2}'
"#;

struct Lab {
    features: Arc<Features>,
    runs: Arc<Runs>,
    repo: PathBuf,
    dir: TempDir,
}

fn sh(directory: &Path, script: &str) -> String {
    let output = Command::new("sh").args(["-ec", script]).current_dir(directory).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

/// A repo whose only check fails while there is a `bad.txt`, or both an `x.txt` and a `y.txt`.
fn lab() -> Lab {
    static FAKE_AGENT: Once = Once::new();
    FAKE_AGENT.call_once(|| {
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("feature-bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("claude"), AGENT).unwrap();
        fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
        let path = env::join_paths([bin].into_iter().chain(env::split_paths(&env::var_os("PATH").unwrap()))).unwrap();
        // SAFETY: every test calls this before it does anything else, and nothing changes the environment later.
        unsafe { env::set_var("PATH", path) };
    });
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let repo = dir.path().join("repo");
    fs::create_dir(&repo).unwrap();
    fs::write(repo.join("package.json"), r#"{"scripts":{"test":"sh test.sh"}}"#).unwrap();
    fs::write(repo.join("test.sh"), "test ! -f bad.txt && ! { test -f x.txt && test -f y.txt; }").unwrap();
    fs::write(repo.join("schema.sql"), "CREATE TABLE things (id INT);\n").unwrap();
    fs::write(repo.join("package-lock.json"), r#"{"lockfileVersion":3,"packages":{}}"#).unwrap();
    sh(&repo, "git init -q; git config user.name t; git config user.email t@t; git add -A; git commit -qm start");
    let runs = Arc::new(Runs::open(&repo, &dir.path().join("data")).unwrap());
    Lab { features: Arc::new(Features::open(&repo, runs.clone()).unwrap()), runs, repo, dir }
}

fn ticket(number: u32, title: &str, waits_for: &[u32]) -> Value {
    json!({ "number": number, "title": title, "description": "Text", "blocks": [], "files": [], "done_when": [],
            "waits_for": waits_for, "model": "haiku" })
}

impl Lab {
    /// A feature that is split into `tickets`. The first one also builds the only block, which is there already.
    fn planned(&self, mut tickets: Vec<Value>) -> String {
        tickets[0]["blocks"] = json!(["table:things"]);
        let answer = json!({ "structured_output": { "tickets": tickets, "agreements": [
            { "name": "row", "format": "id: number", "tickets": [1] },
        ] }, "total_cost_usd": 0.1 });
        fs::write(self.dir.path().join("split.json"), answer.to_string()).unwrap();
        let id = self.features.create().unwrap().id;
        self.features.redesign(&id, design("Whole", &["things"])).unwrap();
        self.features.start_split(&id).unwrap();
        self.features.split(&id).unwrap();
        assert_eq!(self.features.get(&id).unwrap().problem, None);
        id
    }

    fn build(&self, id: &str) {
        self.features.build(id).unwrap();
        tokio::spawn(self.features.clone().drive(id.to_owned()));
    }

    fn view(&self, id: &str) -> Value {
        serde_json::to_value(self.features.view(id).unwrap()).unwrap()
    }

    fn statuses(&self, id: &str) -> Vec<Value> {
        self.view(id)["progress"].as_array().unwrap().iter().map(|ticket| ticket["status"].clone()).collect()
    }

    async fn until(&self, id: &str, is_reached: impl Fn(&Value) -> bool) {
        for _ in 0..600 {
            if is_reached(&self.view(id)) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("stuck: {:#}", self.view(id));
    }

    async fn until_whole(&self, id: &str) -> Run {
        self.until(id, |view| {
            let whole = view["stage"]["whole"].as_str();
            whole.is_some_and(|run| {
                matches!(self.runs.get(run).unwrap().run().unwrap().state, State::Ready | State::NeedsYou { .. })
            })
        })
        .await;
        let Stage::Building { whole: Some(run), .. } = self.features.get(id).unwrap().stage else { panic!() };
        self.runs.get(&run).unwrap().run().unwrap()
    }

    fn on_branch(&self, id: &str) -> String {
        sh(&self.repo, &format!("git ls-tree --name-only fastproj/feature-{id}"))
    }

    fn run_of(&self, id: &str, number: u32) -> fastproj::run::RunDir {
        self.runs.get(self.features.get(id).unwrap().ticket(number).unwrap().run.as_ref().unwrap()).unwrap()
    }
}

fn design(title: &str, tables: &[&str]) -> Design {
    let block = |label: &&str| Block {
        kind: NodeKind::Table,
        label: (*label).to_owned(),
        purpose: String::new(),
        inputs: String::new(),
        outputs: String::new(),
        rules: Vec::new(),
        acceptance: Vec::new(),
        flow: String::new(),
    };
    Design { title: title.into(), goal: String::new(), blocks: tables.iter().map(block).collect(), links: Vec::new() }
}

#[tokio::test(flavor = "multi_thread")]
async fn tickets_are_joined_and_the_whole_is_ready() {
    let lab = lab();
    let id = lab.planned(vec![
        ticket(1, "echo a > a.txt", &[]),
        ticket(2, "echo b > b.txt", &[]),
        ticket(3, "cat a.txt b.txt > c.txt", &[1, 2]),
    ]);
    assert!(lab.view(&id)["progress"].as_array().unwrap().iter().all(|ticket| ticket["status"] == "to-do"));
    lab.build(&id);
    let whole = lab.until_whole(&id).await;
    assert_eq!(whole.state, State::Ready);
    assert_eq!(sh(&whole.workspace, "cat c.txt whole.txt"), "a\nb\nwhole\n");
    assert_eq!(lab.statuses(&id), ["done", "done", "done"]);
    // The user reviews everything at once, compared with the code from before the feature.
    let review = lab.runs.get(&whole.id).unwrap().review().unwrap();
    let files: Vec<_> = review.files.iter().map(|file| file.file.as_str()).collect();
    assert_eq!(files, ["a.txt", "b.txt", "c.txt", "whole.txt"]);
    assert_eq!(sh(&lab.repo, "git status --short; git log --oneline | wc -l").trim(), "1");
    assert!(lab.runs.merge(&lab.run_of(&id, 1).run().unwrap().id).is_err());
    lab.runs.merge(&whole.id).unwrap();
    assert_eq!(sh(&lab.repo, "cat c.txt"), "a\nb\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn tickets_that_change_the_same_file_are_settled_by_an_agent() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo one > shared.txt", &[]), ticket(2, "echo two > shared.txt", &[])]);
    lab.build(&id);
    let whole = lab.until_whole(&id).await;
    assert_eq!(whole.state, State::Ready);
    assert_eq!(sh(&whole.workspace, "cat shared.txt"), "both\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_that_fails_holds_back_only_those_that_wait_for_it() {
    let lab = lab();
    let id = lab.planned(vec![
        ticket(1, "touch bad.txt", &[]),
        ticket(2, "echo b > b.txt", &[]),
        ticket(3, "echo c > c.txt", &[1]),
    ]);
    lab.build(&id);
    lab.until(&id, |view| view["progress"][0]["status"] == "needs-you" && view["progress"][1]["status"] == "done")
        .await;
    assert_eq!(lab.statuses(&id), ["needs-you", "done", "to-do"]);
    assert!(lab.view(&id)["progress"][0]["reason"].as_str().unwrap().contains("npm run test"));
    assert!(!lab.on_branch(&id).contains("bad.txt"));

    let run = lab.features.tell(&id, 1, "sh:rm bad.txt; echo a > a.txt").unwrap();
    run.into_iter().for_each(drive_run);
    assert_eq!(lab.until_whole(&id).await.state, State::Ready);
    assert_eq!(lab.statuses(&id), ["done", "done", "done"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn work_that_only_fails_together_never_reaches_the_branch() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo x > x.txt", &[]), ticket(2, "echo y > y.txt", &[])]);
    lab.build(&id);
    lab.until(&id, |view| {
        let all = view["progress"].as_array().unwrap();
        ["done", "needs-you"].iter().all(|status| all.iter().any(|ticket| ticket["status"] == *status))
    })
    .await;
    let files = lab.on_branch(&id);
    assert_ne!(files.contains("x.txt"), files.contains("y.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn at_most_three_agents_work_and_a_pause_stops_them() {
    let lab = lab();
    let slow = |number| ticket(number, &format!("sleep 1; echo {number} > {number}.txt"), &[]);
    let id = lab.planned((1..=5).map(slow).collect());
    lab.build(&id);
    lab.until(&id, |view| view["progress"].as_array().unwrap().iter().any(|ticket| ticket["status"] == "working"))
        .await;
    let given_out = || lab.features.get(&id).unwrap().tickets.iter().filter(|ticket| ticket.run.is_some()).count();
    for _ in 0..10 {
        assert!(given_out() <= 3 + lab.statuses(&id).iter().filter(|status| *status == "done").count());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    lab.features.pause(&id, None).unwrap();
    let before = given_out();
    let statuses = lab.statuses(&id);
    assert!(statuses.iter().all(|status| status == "paused" || status == "done"), "{statuses:?}");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!((given_out(), lab.statuses(&id)), (before, statuses));

    lab.features.resume(&id, None).unwrap().into_iter().for_each(drive_run);
    assert_eq!(lab.until_whole(&id).await.state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paused_ticket_stays_paused_when_the_others_go_on() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[]), ticket(2, "echo b > b.txt", &[])]);
    lab.features.pause(&id, Some(2)).unwrap();
    lab.build(&id);
    lab.until(&id, |view| view["progress"][0]["status"] == "done").await;
    tokio::time::sleep(Duration::from_millis(1000)).await;
    assert_eq!(lab.statuses(&id), ["done", "paused"]);
    // A ticket that the user adds meanwhile gets a number of its own.
    let extra: Ticket = serde_json::from_value(ticket(0, "echo c > c.txt", &[2])).unwrap();
    lab.features.write_ticket(&id, extra).unwrap();
    lab.features.resume(&id, Some(2)).unwrap().into_iter().for_each(drive_run);
    let whole = lab.until_whole(&id).await;
    assert_eq!(sh(&whole.workspace, "cat a.txt b.txt c.txt"), "a\nb\nc\n");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_review_finds_is_fixed_once() {
    let lab = lab();
    let finding =
        json!({ "file": "a.txt", "line": 1, "severity": "bug", "title": "Wrong", "why": "It is", "fix": "Do" });
    let review = json!({ "structured_output": { "summary": "", "findings": [finding] }, "total_cost_usd": 0.1 });
    fs::write(lab.dir.path().join("review.json"), review.to_string()).unwrap();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.build(&id);
    lab.until(&id, |view| view["progress"][0]["status"] == "done").await;
    assert!(lab.on_branch(&id).contains("fixed.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_asks_before_it_draws_and_the_agent_gets_the_mockup() {
    let lab = lab();
    let say = |id: &str, text: &str, reply: Value| {
        let reply = json!({ "structured_output": reply, "total_cost_usd": 0.1 });
        fs::write(lab.dir.path().join("talk.json"), reply.to_string()).unwrap();
        lab.features.say(id, text, Some("the row Things".to_owned())).unwrap();
        assert!(lab.features.redesign(id, design("Other", &[])).is_err(), "Claude is thinking");
        lab.features.think(id).unwrap();
        lab.features.get(id).unwrap()
    };
    let id = lab.features.create().unwrap().id;
    let question = json!({ "text": "Who may see it?", "options": [{ "label": "All" }, { "label": "Admins" }], "takes_several": false });
    let block = json!({ "kind": "component", "label": "Totals", "purpose": "Shows totals", "flow": "Things" });
    let drawn = json!({ "title": "Totals", "goal": "See totals", "blocks": [block], "links": [] });

    let asked = say(
        &id,
        "Show totals",
        json!({ "reply": "One thing", "questions": [question], "design": drawn, "redraw": [] }),
    );
    assert_eq!(asked.chat[1].questions[0].options.len(), 2);
    assert!(asked.design.blocks.is_empty(), "it drew before it had the answer");

    let done = say(&id, "Admins", json!({ "reply": "Done", "questions": [], "design": drawn, "redraw": [] }));
    let prompt = fs::read_to_string(lab.dir.path().join("asked.md")).unwrap();
    assert!(prompt.contains("about the row Things: Admins") && prompt.contains("Who may see it? (All / Admins)"));
    let component = NodeId::new(NodeKind::Component, "Totals");
    let Mockup::Ready { file } = done.mockups[&component] else { panic!("{:?}", done.mockups) };
    let page = lab.features.mockup(&id, file).unwrap();
    assert!(page.contains("<p>Look</p>") && page.contains("default-src 'none'"));

    // The user gives the block another name, and it keeps its picture.
    let mut renamed = done.design.clone();
    renamed.blocks[0].label = "Sums".to_owned();
    lab.features.redesign(&id, renamed).unwrap();
    let mut only = ticket(1, "cat .fastproj/mockups/* > a.txt", &[]);
    only["blocks"] = json!(["component:Sums"]);
    let split = json!({ "structured_output": { "tickets": [only], "agreements": [] }, "total_cost_usd": 0.1 });
    fs::write(lab.dir.path().join("split.json"), split.to_string()).unwrap();
    lab.features.start_split(&id).unwrap();
    lab.features.split(&id).unwrap();
    lab.build(&id);
    lab.until(&id, |view| view["progress"][0]["status"] == "needs-you").await;
    let run = lab.run_of(&id, 1).run().unwrap();
    assert!(run.design.goal.contains(".fastproj/mockups/component-Sums"));
    assert!(sh(&run.workspace, "cat a.txt").contains("<p>Look</p>"));
    assert!(!sh(&run.workspace, "git ls-files").contains("mockups"));
}

#[tokio::test(flavor = "multi_thread")]
async fn plans_that_cannot_work_are_refused() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[]), ticket(2, "echo b > b.txt", &[1])]);
    let first = |waits_for: &[u32], blocks: Value| -> Ticket {
        let mut ticket = ticket(1, "echo a > a.txt", waits_for);
        ticket["blocks"] = blocks;
        serde_json::from_value(ticket).unwrap()
    };
    for bad in [first(&[2], json!(["table:things"])), first(&[9], json!(["table:things"])), first(&[], json!([]))] {
        assert!(lab.features.write_ticket(&id, bad).is_err());
    }
    lab.features.write_ticket(&id, first(&[], json!(["table:things"]))).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_feature_leaves_nothing_behind() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.build(&id);
    lab.until_whole(&id).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    lab.features.delete(&id).unwrap();
    assert_eq!(sh(&lab.repo, "git branch --list 'fastproj/*'"), "");
    assert!(lab.runs.list().unwrap().is_empty() && lab.features.list().unwrap().is_empty());
}
