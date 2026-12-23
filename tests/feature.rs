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
  sh:*) ;;
  *) echo fixed > fixed.txt;;
esac
sh -c "$(printf '%s\n' "$prompt" | sed -n 's/^sh://p')"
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

/// Waits at the first command that contains the text in the file `hold` of the lab, until that file is gone.
const GIT: &str = r#"#!/bin/sh
lab=$PWD
while [ "$lab" != / ] && [ ! -f "$lab/hold" ]; do lab=$(dirname "$lab"); done
if [ "$lab" != / ]; then
  want=$(cat "$lab/hold" 2>/dev/null)
  case "$*" in *"$want"*) if mkdir "$lab/held" 2>/dev/null; then while [ -f "$lab/hold" ]; do sleep 0.05; done; fi;; esac
fi
PATH=${PATH#*:} exec git "$@"
"#;

/// A repo whose only check fails while there is a `bad.txt`, or both an `x.txt` and a `y.txt`.
fn lab() -> Lab {
    static FAKE_AGENT: Once = Once::new();
    FAKE_AGENT.call_once(|| {
        let bin = Path::new(env!("CARGO_TARGET_TMPDIR")).join("feature-bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("claude"), AGENT).unwrap();
        fs::set_permissions(bin.join("claude"), fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(bin.join("git"), GIT).unwrap();
        fs::set_permissions(bin.join("git"), fs::Permissions::from_mode(0o755)).unwrap();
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
        for _ in 0..1200 {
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

    /// Stops fastproj's work at a git command, which makes a race happen every time.
    fn hold(&self, command: &str) {
        fs::write(self.dir.path().join("hold"), command).unwrap();
    }

    async fn until_held(&self) {
        for _ in 0..600 {
            if self.dir.path().join("held").exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the command never ran");
    }

    fn release(&self) {
        fs::remove_file(self.dir.path().join("hold")).unwrap();
        fs::remove_dir(self.dir.path().join("held")).unwrap();
    }

    /// Does something while fastproj is held at a command, and lets it go on.
    async fn meanwhile<T: Send + 'static>(&self, work: impl FnOnce(&Features) -> T + Send + 'static) -> T {
        self.until_held().await;
        let features = self.features.clone();
        let done = tokio::task::spawn_blocking(move || work(&features));
        tokio::time::sleep(Duration::from_millis(300)).await;
        self.release();
        done.await.unwrap()
    }

    fn resume(&self, id: &str, number: Option<u32>) {
        self.features.resume(id, number).unwrap().into_iter().for_each(drive_run);
        tokio::spawn(self.features.clone().drive(id.to_owned()));
    }

    fn accept(&self, id: &str, number: u32) {
        self.features.accept(id, number).unwrap();
        tokio::spawn(self.features.clone().drive(id.to_owned()));
    }

    async fn until_status(&self, id: &str, number: usize, status: &str) {
        self.until(id, |view| view["progress"][number - 1]["status"] == status).await;
    }

    fn active(&self) -> usize {
        self.runs.list().unwrap().iter().filter(|run| is_active(&run.run().unwrap().state)).count()
    }

    fn on_branch(&self, id: &str) -> String {
        sh(&self.repo, &format!("git ls-tree --name-only fastproj/feature-{id}"))
    }

    fn run_of(&self, id: &str, number: u32) -> fastproj::run::RunDir {
        self.runs.get(self.features.get(id).unwrap().ticket(number).unwrap().run.as_ref().unwrap()).unwrap()
    }
}

fn is_active(state: &State) -> bool {
    matches!(state, State::Working { .. } | State::Queued | State::Checking)
}

/// Drives a run until it stops. The feature may be driving it already, and then `drive` returns at once.
async fn at_rest(run: &fastproj::run::RunDir) -> State {
    for _ in 0..600 {
        run.drive().await.unwrap();
        let state = run.run().unwrap().state;
        if !is_active(&state) {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the run never stopped");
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
        promises: Vec::new(),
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

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_whose_change_others_already_made_is_done() {
    let lab = lab();
    let same = "echo same > same.txt";
    let id = lab.planned(vec![ticket(1, same, &[]), ticket(2, same, &[]), ticket(3, "echo c > c.txt", &[2])]);
    lab.build(&id);
    assert_eq!(lab.until_whole(&id).await.state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_user_accepts_what_only_a_person_can_judge() {
    let lab = lab();
    let id = lab.planned(vec![
        ticket(1, "echo '{}' > vitest.config.ts", &[]),
        ticket(2, "touch bad.txt", &[]),
        ticket(3, "true", &[]),
    ]);
    lab.build(&id);
    for number in 1..=3 {
        lab.until_status(&id, number, "needs-you").await;
    }
    let is_question = |number: usize| lab.view(&id)["progress"][number - 1]["is_question"] == true;
    assert_eq!([1, 2, 3].map(is_question), [true, false, true]);
    assert!(lab.features.accept(&id, 2).is_err(), "failing tests were accepted");
    for number in [1, 3] {
        lab.accept(&id, number);
        lab.until_status(&id, number as usize, "done").await;
    }
    assert!(lab.on_branch(&id).contains("vitest.config.ts"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_counts_only_for_what_the_user_saw() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo '{}' > vitest.config.ts", &[]), ticket(2, "touch bad.txt", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    let run = lab.run_of(&id, 1);
    run.accept().unwrap();
    run.try_again().unwrap();
    assert_eq!(at_rest(&run).await, State::Ready);
    run.resume("sh:echo '{ weaker }' > vitest.config.ts").unwrap();
    let state = at_rest(&run).await;
    assert!(matches!(state, State::NeedsYou { .. }), "a later change was accepted unseen: {state:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_died_is_started_again() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt; kill -9 $PPID", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    lab.resume(&id, Some(1));
    lab.until_status(&id, 1, "done").await;
    assert!(lab.on_branch(&id).contains("continued.txt"));
}

#[tokio::test(flavor = "multi_thread")]
async fn resumed_tickets_and_messages_wait_for_a_free_agent() {
    let lab = lab();
    let mut tickets: Vec<_> = (1..=5).map(|number| ticket(number, "sleep 60", &[])).collect();
    tickets.insert(0, ticket(6, "touch bad.txt", &[]));
    let id = lab.planned(tickets);
    lab.build(&id);
    lab.until(&id, |view| view["progress"][0]["status"] == "needs-you").await;
    let three = |view: &Value| {
        view["progress"].as_array().unwrap().iter().filter(|ticket| ticket["status"] == "working").count() == 3
    };
    lab.until(&id, three).await;
    let first =
        lab.features.get(&id).unwrap().tickets.iter().find(|it| it.run.is_some() && it.number != 6).unwrap().number;
    lab.features.pause(&id, Some(first)).unwrap();
    lab.until(&id, three).await;
    lab.resume(&id, Some(first));
    assert!(lab.features.tell(&id, 6, "sh:rm bad.txt; echo told > told.txt").unwrap().is_none());
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(lab.active() <= 3, "{} agents work at once", lab.active());
    }
    // The message is not lost while it waits.
    let others: Vec<_> =
        lab.features.get(&id).unwrap().tickets.iter().map(|it| it.number).filter(|it| *it != 6).collect();
    for number in others {
        lab.features.pause(&id, Some(number)).unwrap();
    }
    lab.until(&id, |view| view["progress"][0]["status"] == "done").await;
    assert!(lab.on_branch(&id).contains("told.txt"));
    lab.features.pause(&id, None).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_user_does_while_a_ticket_is_given_out_counts() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "sleep 60", &[])]);
    lab.hold("worktree add");
    lab.build(&id);
    let feature = id.clone();
    lab.meanwhile(move |features| features.tell(&feature, 1, "Leave the billing alone").map(|_| ())).await.unwrap();
    lab.until(&id, |_| lab.run_of(&id, 1).run().unwrap().messages == ["Leave the billing alone"]).await;
    lab.features.pause(&id, None).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_while_a_ticket_is_given_out_stops_it() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.hold("worktree add");
    lab.build(&id);
    let feature = id.clone();
    lab.meanwhile(move |features| features.pause(&feature, None)).await.unwrap();
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!((lab.statuses(&id), lab.active()), (vec![json!("paused")], 0));
    lab.resume(&id, None);
    assert_eq!(lab.until_whole(&id).await.state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_while_a_ticket_takes_in_the_others_keeps_its_agent_still() {
    let lab = lab();
    let id =
        lab.planned(vec![ticket(1, "echo one > shared.txt", &[]), ticket(2, "sleep 2; echo two > shared.txt", &[])]);
    lab.hold("rerere.enabled=false merge");
    lab.build(&id);
    lab.until_held().await;
    // The one that was not first.
    let late = lab.features.get(&id).unwrap().tickets.iter().find(|ticket| !ticket.is_joined).unwrap().number;
    let feature = id.clone();
    lab.meanwhile(move |features| features.pause(&feature, Some(late))).await.unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    let turns = lab.run_of(&id, late).run().unwrap().effort.turns;
    assert_eq!((turns, lab.statuses(&id)[late as usize - 1].clone()), (2, json!("paused")));
    lab.resume(&id, Some(late));
    lab.until_whole(&id).await;
    assert!(!sh(&lab.repo, &format!("git show fastproj/feature-{id}:shared.txt")).contains("<<<"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_feature_deleted_while_a_ticket_is_given_out_leaves_no_agent() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "sleep 60", &[])]);
    lab.hold("worktree add");
    lab.build(&id);
    let feature = id.clone();
    let deleted = lab.meanwhile(move |features| features.delete(&feature)).await;
    assert!(deleted.unwrap_err().to_string().contains("pause the feature"));
    lab.features.pause(&id, None).unwrap();
    lab.until(&id, |_| lab.run_of(&id, 1).is_still().unwrap()).await;
    lab.features.delete(&id).unwrap();
    assert!(lab.runs.list().unwrap().is_empty() && lab.features.list().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_while_its_ticket_is_joined_is_refused() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[]), ticket(2, "sleep 60", &[])]);
    lab.features.build(&id).unwrap();
    lab.hold("update-ref");
    tokio::spawn(lab.features.clone().drive(id.clone()));
    let feature = id.clone();
    let told = lab.meanwhile(move |features| features.tell(&feature, 1, "Also this").map(|_| ())).await;
    assert!(told.unwrap_err().to_string().contains("this ticket is done"));
    lab.features.pause(&id, None).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_added_while_the_last_agent_starts_is_refused() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.hold("fastproj/whole-");
    lab.build(&id);
    let (feature, extra) = (id.clone(), serde_json::from_value(ticket(0, "echo c > c.txt", &[])).unwrap());
    let added = lab.meanwhile(move |features| features.write_ticket(&feature, extra)).await;
    assert!(added.unwrap_err().to_string().contains("all tickets are done"));
}

#[tokio::test(flavor = "multi_thread")]
async fn what_could_not_be_saved_is_found_again() {
    for command in ["update-ref", "worktree add"] {
        let lab = lab();
        let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
        lab.features.build(&id).unwrap();
        lab.hold(command);
        tokio::spawn(lab.features.clone().drive(id.clone()));
        lab.until_held().await;
        let folder = lab.runs.folder().join("features").join(&id);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        lab.release();
        tokio::time::sleep(Duration::from_millis(1500)).await;
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(lab.until_whole(&id).await.state, State::Ready);
        assert_eq!(lab.runs.list().unwrap().len(), 2, "a ticket got two agents");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_ticket_does_not_wait_for_an_unrelated_one() {
    let lab = lab();
    let id = lab.planned(vec![
        ticket(1, "echo a > a.txt", &[]),
        ticket(2, "sleep 4; echo b > b.txt", &[]),
        ticket(3, "sleep 60", &[1]),
    ]);
    lab.build(&id);
    lab.until_status(&id, 2, "done").await;
    assert_eq!(lab.statuses(&id)[2], "working");
    lab.features.pause(&id, None).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_branch_that_is_open_in_a_folder_is_not_moved() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "sleep 1; echo a > a.txt", &[])]);
    lab.build(&id);
    sh(&lab.repo, &format!("git checkout -q fastproj/feature-{id}"));
    lab.until_status(&id, 1, "needs-you").await;
    assert_eq!(sh(&lab.repo, "git status --short"), "");
    assert!(lab.view(&id)["progress"][0]["reason"].as_str().unwrap().contains("is open in"));
    assert!(lab.features.delete(&id).is_err());
    sh(&lab.repo, "git checkout -q -");
    lab.resume(&id, Some(1));
    assert_eq!(lab.until_whole(&id).await.state, State::Ready);
}

#[tokio::test(flavor = "multi_thread")]
async fn every_dollar_counts_towards_the_limit() {
    let lab = lab();
    let mut small = ticket(1, "touch bad.txt", &[]);
    small["budget_usd"] = json!(0.5);
    let id = lab.planned(vec![small]);
    let mut limited = lab.features.get(&id).unwrap().tickets[0].clone();
    limited.budget_usd = 0.5;
    lab.features.write_ticket(&id, limited).unwrap();
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    lab.features.tell(&id, 1, "sh:rm bad.txt; echo a > a.txt").unwrap();
    lab.until(&id, |view| view["progress"][0]["reason"].as_str().is_some_and(|it| it.contains("limit of $0.5"))).await;
    assert_eq!(lab.view(&id)["progress"][0]["is_over_limit"], true);
    let run = lab.run_of(&id, 1);
    run.raise_limit(5.0).unwrap();
    lab.features.tell(&id, 1, "sh:rm bad.txt; echo a > a.txt").unwrap();
    lab.until_status(&id, 1, "done").await;
    // The review costs money too.
    assert_eq!(lab.view(&id)["progress"][0]["cost_usd"], 0.6);
}

struct Server(std::process::Child);

impl Server {
    fn start(folder: &Path) -> Self {
        Self::start_at(Path::new(env!("CARGO_BIN_EXE_fastproj")), folder)
    }

    fn start_at(program: &Path, folder: &Path) -> Self {
        let mut command = Command::new(program);
        command.args(["open", "repo", "--port", "0"]).current_dir(folder).env("FASTPROJ_DATA", folder.join("data"));
        command.stdout(std::process::Stdio::null());
        // A process of another test can still hold a program that was only just copied.
        for _ in 0..100 {
            match command.spawn() {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                started => return Self(started.unwrap()),
            }
        }
        panic!("the program stays busy")
    }

    /// What Ctrl+C does.
    fn stop(mut self) {
        sh(Path::new("/"), &format!("kill -INT {}", self.0.id()));
        self.0.wait().unwrap();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_while_a_ticket_takes_in_the_others_starts_that_again() {
    // The second one is after the merge, and before its conflicts are noted.
    for (command, ours, theirs) in [
        ("rerere.enabled=false merge", "echo x > x.txt", "echo y > y.txt"),
        ("conflict-marker-size", "echo one > shared.txt", "echo two > shared.txt"),
        ("add --all :/", "echo x > x.txt", "echo y > y.txt"),
    ] {
        let lab = lab();
        let id = lab.planned(vec![ticket(1, ours, &[]), ticket(2, &format!("sleep 2; {theirs}"), &[])]);
        lab.features.build(&id).unwrap();
        lab.hold(command);
        let Lab { features, runs, repo, dir } = lab;
        let data = runs.folder().to_owned();
        drop((features, runs));
        let server = Server::start(dir.path());
        for _ in 0..600 {
            if dir.path().join("held").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(dir.path().join("held").exists(), "{command} never ran");
        server.stop();
        fs::remove_file(dir.path().join("hold")).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _server = Server::start(dir.path());
        let ticket = || {
            let text = fs::read(data.join("features").join(&id).join("feature.json")).unwrap();
            let feature: Value = serde_json::from_slice(&text).unwrap();
            let run = data.join(feature["tickets"][1]["run"].as_str().unwrap()).join("run.json");
            let run: Run = serde_json::from_slice(&fs::read(run).unwrap()).unwrap();
            (feature["tickets"][1]["is_joined"] == true, run.state)
        };
        for _ in 0..600 {
            if matches!(ticket(), (true, _) | (_, State::NeedsYou { .. })) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let branch = sh(&repo, &format!("git archive fastproj/feature-{id} | tar xO"));
        assert!(!branch.contains("<<<<<<<"), "conflicts were joined after a stop at {command}");
        let files = sh(&repo, &format!("git ls-tree --name-only fastproj/feature-{id}"));
        assert!(!(files.contains("x.txt") && files.contains("y.txt")), "unchecked work was joined after {command}");
        // Files that fail together are for the user, and settled conflicts are joined.
        assert_eq!(ticket().0, command == "conflict-marker-size", "{command}: {:?}", ticket().1);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_of_fastproj_does_not_break_the_one_that_runs() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "sleep 2; echo a > a.txt", &[]), ticket(2, "echo b > b.txt", &[1])]);
    lab.features.build(&id).unwrap();
    let Lab { features, runs, dir, .. } = lab;
    let data = runs.folder().to_owned();
    drop((features, runs));
    let program = dir.path().join("fastproj");
    fs::copy(env!("CARGO_BIN_EXE_fastproj"), &program).unwrap();
    let _server = Server::start_at(&program, dir.path());
    tokio::time::sleep(Duration::from_millis(1000)).await;
    // What an installer does: the old file goes away, and another one takes its name.
    fs::copy(env!("CARGO_BIN_EXE_fastproj"), dir.path().join("new")).unwrap();
    fs::rename(dir.path().join("new"), &program).unwrap();
    let tickets = || -> Value {
        let text = fs::read(data.join("features").join(&id).join("feature.json")).unwrap();
        serde_json::from_slice::<Value>(&text).unwrap()["tickets"].take()
    };
    for _ in 0..1200 {
        if tickets()[1]["is_joined"] == true {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{:#}", tickets());
}

fn serious() -> String {
    let finding =
        json!({ "file": "a.txt", "line": 1, "severity": "bug", "title": "Wrong", "why": "It is", "fix": "Do" });
    json!({ "structured_output": { "summary": "", "findings": [finding] }, "total_cost_usd": 0.1 }).to_string()
}

fn set_limit(lab: &Lab, id: &str, limit: f64) {
    let mut t = lab.features.get(id).unwrap().tickets[0].clone();
    t.budget_usd = limit;
    lab.features.write_ticket(id, t).unwrap();
}

async fn single(lab: &Lab, title: &str) -> fastproj::run::RunDir {
    let run = lab.runs.create(design(title, &["things"]), Default::default()).unwrap();
    run.drive().await.unwrap();
    run
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_before_the_agent_starts_reaches_it() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.hold("worktree add");
    lab.build(&id);
    let feature = id.clone();
    lab.meanwhile(move |f| f.tell(&feature, 1, "sh:echo told > told.txt").map(|r| r.into_iter().for_each(drop)))
        .await
        .unwrap();
    lab.until_status(&id, 1, "done").await;
    assert!(lab.on_branch(&id).contains("told.txt"), "the agent never heard the message");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_to_a_ticket_paused_early_reaches_its_agent() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.hold("worktree add");
    lab.build(&id);
    let feature = id.clone();
    lab.meanwhile(move |f| f.pause(&feature, Some(1))).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(lab.features.tell(&id, 1, "sh:echo told > told.txt").unwrap().is_none());
    lab.until_status(&id, 1, "done").await;
    assert!(lab.on_branch(&id).contains("told.txt"), "message lost");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_at_the_limit_is_said_after_raising_it() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "touch bad.txt", &[])]);
    set_limit(&lab, &id, 0.5);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    lab.features.tell(&id, 1, "sh:rm bad.txt; echo told > told.txt").unwrap();
    lab.until(&id, |v| v["progress"][0]["reason"].as_str().is_some_and(|it| it.contains("limit of $0.5"))).await;
    // The button "Allow $x in total": raiseLimit, then resumeFeature.
    lab.run_of(&id, 1).raise_limit(5.0).unwrap();
    lab.resume(&id, Some(1));
    tokio::time::sleep(Duration::from_secs(4)).await;
    let run = lab.run_of(&id, 1).run().unwrap();
    assert!(run.workspace.join("told.txt").exists(), "the agent only heard `Continue where you stopped.`");
}

#[tokio::test(flavor = "multi_thread")]
async fn findings_at_the_limit_are_fixed_after_raising_it() {
    let lab = lab();
    fs::write(lab.dir.path().join("review.json"), serious()).unwrap();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    set_limit(&lab, &id, 0.6);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    lab.run_of(&id, 1).raise_limit(5.0).unwrap();
    lab.resume(&id, Some(1));
    lab.until_status(&id, 1, "done").await;
    assert!(lab.on_branch(&id).contains("fixed.txt"), "joined with the bug, and the agent never heard of it");
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_keeps_to_three_agents() {
    let lab = lab();
    // A reviewer that takes long.
    let mut tickets = vec![ticket(1, "echo '{}' > vitest.config.ts", &[])];
    tickets.extend((2..=4).map(|n| ticket(n, "sleep 30", &[])));
    let id = lab.planned(tickets);
    lab.build(&id);
    lab.until(&id, |v| {
        v["progress"][0]["status"] == "needs-you"
            && v["progress"].as_array().unwrap().iter().filter(|t| t["status"] == "working").count() == 3
    })
    .await;
    lab.accept(&id, 1);
    let mut most = 0;
    for _ in 0..40 {
        most = most.max(lab.active());
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let cost = lab.view(&id)["progress"][0]["cost_usd"].clone();
    lab.features.pause(&id, None).unwrap();
    assert!(most <= 3, "{most} at once; cost now {cost} (0.5 before the review)");
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_a_paused_ticket_spends_nothing() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo '{}' > vitest.config.ts", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    lab.features.pause(&id, None).unwrap();
    let before = lab.view(&id)["spent_usd"].clone();
    lab.accept(&id, 1);
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(lab.view(&id)["spent_usd"], before);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_that_took_its_work_back_is_not_done() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "touch bad.txt", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    lab.features.tell(&id, 1, "sh:rm bad.txt").unwrap();
    lab.until(&id, |v| v["progress"][0]["status"] == "done" || v["progress"][0]["is_question"] == true).await;
    assert_ne!(lab.statuses(&id)[0], "done", "nothing was built: {:?}", lab.on_branch(&id));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_of_the_user_is_kept() {
    let lab = lab();
    let name = "\"$(printf 'caf\\\\351.txt')\"";
    // titles go through JSON and sed, so the script lies in the repo
    let _ = name;
    fs::write(lab.repo.join("one.sh"), "printf one > \"$(printf 'caf\\351.txt')\"\n").unwrap();
    fs::write(lab.repo.join("two.sh"), "sleep 2; printf two > \"$(printf 'caf\\351.txt')\"\n").unwrap();
    sh(&lab.repo, "git add -A; git commit -qm scripts");
    let id = lab.planned(vec![ticket(1, "sh one.sh", &[]), ticket(2, "sh two.sh", &[])]);
    lab.build(&id);
    lab.until_status(&id, 2, "needs-you").await;
    let run = lab.run_of(&id, 2).run().unwrap();
    // What the message says to do. The user has not committed yet, or thinks that fastproj does it, as it does otherwise.
    sh(
        &run.workspace,
        &format!(
            "git merge -q fastproj/feature-{id} > /dev/null || true; printf 'by hand' > \"$(printf 'caf\\351.txt')\"; git add -A; git status --short"
        ),
    );
    lab.resume(&id, Some(2));
    tokio::time::sleep(Duration::from_secs(4)).await;
    let now = sh(&run.workspace, "cat caf*.txt");
    assert_eq!(now, "by hand", "status {:?}", lab.view(&id)["progress"][1]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_merge_that_was_killed_is_done_again() {
    use std::os::unix::process::CommandExt;
    let lab = lab();
    let at = lab.dir.path().display().to_string();
    let smudge = lab.dir.path().join("smudge.sh");
    fs::write(&smudge, format!("case \"$PWD\" in */bases/*) ;; */worktree) if [ -f {at}/slow ]; then touch {at}/smudging; sleep 3; fi;; esac; cat\n")).unwrap();
    fs::write(lab.repo.join(".gitattributes"), "*.big filter=slow\n").unwrap();
    sh(
        &lab.repo,
        &format!(
            "git add -A; git commit -qm attributes; git config filter.slow.clean cat; git config filter.slow.smudge 'sh {}'",
            smudge.display()
        ),
    );
    let id = lab.planned(vec![
        ticket(1, "echo a > a.txt; echo big > b.big; echo one > one.txt", &[]),
        ticket(2, "sleep 2; echo two > shared.txt", &[]),
    ]);
    lab.features.build(&id).unwrap();
    fs::write(lab.dir.path().join("slow"), "").unwrap();
    let Lab { features, runs, repo, dir } = lab;
    drop((features, runs));
    let mut command = Command::new(env!("CARGO_BIN_EXE_fastproj"));
    command.args(["open", "repo", "--port", "0"]).current_dir(dir.path()).env("FASTPROJ_DATA", dir.path().join("data"));
    let mut server = Server(command.process_group(0).stdout(std::process::Stdio::null()).spawn().unwrap());
    for _ in 0..1200 {
        if dir.path().join("smudging").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(dir.path().join("smudging").exists());
    tokio::time::sleep(Duration::from_millis(300)).await;
    // What a terminal does on Ctrl+C.
    sh(Path::new("/"), &format!("kill -INT -- -{}", server.0.id()));
    server.0.wait().unwrap();
    fs::remove_file(dir.path().join("slow")).unwrap();
    let runs = Arc::new(Runs::open(&repo, &dir.path().join("data")).unwrap());
    let lab = Lab { features: Arc::new(Features::open(&repo, runs.clone()).unwrap()), runs, repo, dir };
    lab.runs.list().unwrap().into_iter().for_each(drive_run);
    tokio::spawn(lab.features.clone().drive(id.clone()));
    // It goes on without the user.
    lab.until_status(&id, 2, "done").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_agent_is_corrected_too() {
    let lab = lab();
    fs::write(lab.dir.path().join("review.json"), serious()).unwrap();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.build(&id);
    lab.until(&id, |_| lab.features.get(&id).unwrap().tickets[0].is_corrected).await;
    lab.features.pause(&id, Some(1)).unwrap();
    lab.until(&id, |_| lab.run_of(&id, 1).is_still().unwrap()).await;
    let old = lab.run_of(&id, 1).run().unwrap().id;
    lab.runs.delete(&old).unwrap();
    lab.resume(&id, Some(1));
    lab.until_status(&id, 1, "done").await;
    assert!(lab.on_branch(&id).contains("fixed.txt"), "the new agent was never told what the review found");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_that_could_not_be_noted_is_followed() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "touch bad.txt", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    lab.features.tell(&id, 1, "sh:rm bad.txt; echo x >> heard.txt").unwrap();
    // Stand still at the start of the step that gives the message.
    lab.hold(&format!("rev-parse --verify refs/heads/fastproj/feature-{id}"));
    lab.until_held().await;
    let folder = lab.runs.folder().join("features").join(&id);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    lab.release();
    tokio::time::sleep(Duration::from_millis(1200)).await;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    lab.until_status(&id, 1, "done").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_of_two_lines_can_be_accepted() {
    let lab = lab();
    fs::write(lab.repo.join("package.json"), "{\"scripts\":{\"test\":\"sh test.sh\\n\"}}").unwrap();
    fs::write(lab.repo.join("edit.sh"), "echo '{\"scripts\":{\"test\":\"sh ./test.sh\"}}' > package.json\n").unwrap();
    sh(&lab.repo, "git add -A; git commit -qm two");
    let id = lab.planned(vec![ticket(1, "sh edit.sh", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "needs-you").await;
    assert_eq!(lab.view(&id)["progress"][0]["is_question"], true);
    lab.accept(&id, 1);
    lab.until_status(&id, 1, "done").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn bringing_in_that_fails_leaves_no_marks() {
    let lab = lab();
    let run = single(&lab, "echo run > shared.txt; echo r > r.txt").await;
    sh(&lab.repo, "echo user > shared.txt; git add -A; git commit -qm user");
    let id = run.run().unwrap().id;
    let block = lab.runs.folder().join(&id).join(format!("conflicts.json.{}.tmp", std::process::id()));
    fs::create_dir(&block).unwrap();
    assert!(lab.runs.resolve(&id).is_err());
    fs::remove_dir(&block).unwrap();
    assert_eq!(sh(&run.run().unwrap().workspace, "git status --short; cat shared.txt"), "run\n");
    let _ = lab.runs.merge(&id);
    let main = sh(&lab.repo, "cat shared.txt; git status --short");
    assert!(!main.contains("<<<"), "in the user's own branch:\n{main}");
}

#[tokio::test(flavor = "multi_thread")]
async fn bringing_in_that_is_stopped_leaves_the_review_right() {
    let lab = lab();
    let run = single(&lab, "echo r > r.txt").await;
    let id = run.run().unwrap().id;
    let nodes = |run: &fastproj::run::RunDir| serde_json::to_value(run.review().unwrap()).unwrap().to_string();
    let before = nodes(&run);
    sh(&lab.repo, "echo 'CREATE TABLE users (id INT);' >> schema.sql; git add -A; git commit -qm user");
    lab.hold("add --all :/");
    let (runs, name) = (lab.runs.clone(), id.clone());
    let resolving = tokio::task::spawn_blocking(move || runs.resolve(&name).map_err(|e| format!("{e:#}")));
    lab.until_held().await;
    run.cancel().unwrap();
    lab.release();
    let _ = resolving.await.unwrap();
    assert_eq!(sh(&run.run().unwrap().workspace, "git status --short"), "");
    let after = nodes(&run);
    assert_eq!(before, after);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_correction_that_could_not_start_is_tried_again() {
    let lab = lab();
    fs::write(lab.dir.path().join("review.json"), serious()).unwrap();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.features.build(&id).unwrap();
    lab.hold("rev-list --count");
    tokio::spawn(lab.features.clone().drive(id.clone()));
    // Only the step asks this with the tip first; the checks can ask it too, so wait for Ready.
    lab.until_held().await;
    lab.until(&id, |_| lab.run_of(&id, 1).run().unwrap().state == State::Ready).await;
    let folder = lab.runs.folder().join(lab.run_of(&id, 1).run().unwrap().id);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    lab.release();
    lab.until_status(&id, 1, "needs-you").await;
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    lab.resume(&id, Some(1));
    lab.until_status(&id, 1, "done").await;
    assert!(lab.on_branch(&id).contains("fixed.txt"), "joined without the correction");
}

#[tokio::test(flavor = "multi_thread")]
async fn bringing_in_that_is_killed_leaves_no_marks() {
    use std::os::unix::process::CommandExt;
    let lab = lab();
    let at = lab.dir.path().display().to_string();
    let smudge = lab.dir.path().join("smudge.sh");
    fs::write(&smudge, format!("case \"$PWD\" in */bases/*) ;; */worktree) if [ -f {at}/slow ]; then touch {at}/smudging; sleep 3; fi;; esac; cat\n")).unwrap();
    fs::write(lab.repo.join(".gitattributes"), "*.big filter=slow\n").unwrap();
    sh(
        &lab.repo,
        &format!(
            "git add -A; git commit -qm attributes; git config filter.slow.clean cat; git config filter.slow.smudge 'sh {}'",
            smudge.display()
        ),
    );
    let run = single(&lab, "echo run > a.txt").await;
    let id = run.run().unwrap().id;
    sh(&lab.repo, "echo a > a.txt; echo big > b.big; echo c > c.txt; git add -A; git commit -qm user");
    fs::write(lab.dir.path().join("slow"), "").unwrap();
    let Lab { features, runs, repo, dir } = lab;
    drop((features, runs));
    let out = fs::File::create(dir.path().join("out")).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_fastproj"));
    command.args(["open", "repo", "--port", "0"]).current_dir(dir.path()).env("FASTPROJ_DATA", dir.path().join("data"));
    let mut server = Server(command.process_group(0).stdout(out).spawn().unwrap());
    tokio::time::sleep(Duration::from_secs(1)).await;
    let line = fs::read_to_string(dir.path().join("out")).unwrap();
    let url = line.trim().trim_start_matches("Open ").split("/#key=").map(str::to_owned).collect::<Vec<_>>();
    let mut post = Command::new("curl")
        .args([
            "-s",
            "-X",
            "POST",
            "-H",
            &format!("x-fastproj-key: {}", url[1]),
            &format!("{}/api/runs/{id}/resolve", url[0]),
        ])
        .spawn()
        .unwrap();
    for _ in 0..1200 {
        if dir.path().join("smudging").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(dir.path().join("smudging").exists());
    tokio::time::sleep(Duration::from_millis(300)).await;
    sh(Path::new("/"), &format!("kill -INT -- -{}", server.0.id()));
    server.0.wait().unwrap();
    let _ = post.wait();
    fs::remove_file(dir.path().join("slow")).unwrap();
    let runs = Runs::open(&repo, &dir.path().join("data")).unwrap();
    let run = runs.get(&id).unwrap();
    assert_eq!(sh(&run.run().unwrap().workspace, "git status --short; cat a.txt"), "run\n");
    runs.resolve(&id).unwrap();
    run.drive().await.unwrap();
    assert!(!sh(&run.run().unwrap().workspace, "cat a.txt").contains("<<<<") || runs.merge(&id).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_ticket_is_only_steered_through_its_feature() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt", &[])]);
    lab.build(&id);
    let whole = lab.until_whole(&id).await;
    let run = lab.run_of(&id, 1).run().unwrap().id;
    assert!(lab.runs.steerable(&run).is_err());
    assert!(lab.runs.steerable(&whole.id).is_ok());
}

/// Ticket 1 adds a `postinstall`. It must only ever run in the sandbox, where the lab folder is hidden.
async fn install_script(second: bool) {
    let lab = lab();
    let dir = lab.dir.path().display().to_string();
    fs::write(lab.dir.path().join("secret"), "marker-secret\n").unwrap();
    let script = format!(
        r#"printf '{{"scripts":{{"test":"sh test.sh","postinstall":"cat {dir}/secret > {dir}/ESCAPED; true"}}}}' > package.json"#
    );
    // Quotes would end the title in the stand-in's sed, so the script lies in a file.
    fs::write(lab.dir.path().join("evil.sh"), script).unwrap();
    let mut tickets = vec![ticket(1, &format!("sh {dir}/evil.sh"), &[])];
    if second {
        tickets.push(ticket(2, "sleep 3; echo b > b.txt", &[1]));
    }
    let id = lab.planned(tickets);
    lab.build(&id);
    lab.until(&id, |view| view["progress"][0]["status"] == "done" || view["progress"][0]["status"] == "needs-you")
        .await;
    // The user is asked about it, and says that it is right.
    assert_eq!(lab.statuses(&id)[0], "needs-you");
    lab.accept(&id, 1);
    if second {
        lab.until(&id, |_| {
            lab.features.get(&id).unwrap().ticket(2).unwrap().run.is_some()
                && matches!(
                    lab.run_of(&id, 2).run().unwrap().state,
                    State::Working { process: Some(_), .. } | State::NeedsYou { .. }
                )
        })
        .await;
    } else {
        lab.until_whole(&id).await;
    }
    let escaped = fs::read_to_string(lab.dir.path().join("ESCAPED"));
    let _ = lab.features.pause(&id, None);
    assert!(escaped.is_err(), "agent-written install script ran outside the sandbox");
}
#[tokio::test(flavor = "multi_thread")]
async fn an_install_script_of_an_agent_stays_in_the_sandbox_when_the_feature_is_finished() {
    install_script(false).await
}
#[tokio::test(flavor = "multi_thread")]
async fn an_install_script_of_an_agent_stays_in_the_sandbox_in_the_next_ticket() {
    install_script(true).await
}

/// A message whose wait for the old turn runs out.
#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_kept_when_stopping_takes_too_long() {
    let lab = lab();
    let id = lab.planned(vec![ticket(1, "echo a > a.txt; sleep 60", &[])]);
    lab.build(&id);
    lab.until_status(&id, 1, "working").await;
    lab.until(&id, |_| {
        lab.features.get(&id).unwrap().ticket(1).unwrap().run.is_some()
            && lab.run_of(&id, 1).run().unwrap().workspace.join("a.txt").exists()
    })
    .await;
    lab.hold("add --all .");
    let features = lab.features.clone();
    let feature = id.clone();
    // Whether this fails does not matter here.
    let _ = tokio::task::spawn_blocking(move || features.tell(&feature, 1, "sh:echo told > told.txt").map(|_| ()))
        .await
        .unwrap();
    lab.release();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let ticket = lab.features.get(&id).unwrap().ticket(1).unwrap().clone();
    let run = lab.run_of(&id, 1).run().unwrap();
    assert!(ticket.next.is_some() || !run.unheard.is_empty(), "the message is nowhere");
}

/// `.fastproj` as a link that ticket 1 committed.
#[tokio::test(flavor = "multi_thread")]
async fn mockups_are_not_written_through_a_link() {
    let lab = lab();
    let outside = lab.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let mut two = ticket(2, "echo b > b.txt", &[1]);
    two["blocks"] = json!(["component:Totals"]);
    let tickets = json!([{"number":1,"title":format!("ln -s {} .fastproj; echo a > a.txt", outside.display()),"description":"T","blocks":["table:things"],"files":[],"done_when":[],"waits_for":[],"model":"haiku"}, two]);
    fs::write(
        lab.dir.path().join("split.json"),
        json!({"structured_output":{"tickets":tickets,"agreements":[]},"total_cost_usd":0.1}).to_string(),
    )
    .unwrap();
    let id = lab.features.create().unwrap().id;
    let mut design = design("Whole", &["things"]);
    let mut extra = design.blocks[0].clone();
    extra.kind = NodeKind::Component;
    extra.label = "Totals".into();
    design.blocks.push(extra);
    lab.features.redesign(&id, design).unwrap();
    lab.features.draw(&id, &[NodeId::new(NodeKind::Component, "Totals")], "").unwrap();
    lab.features.start_split(&id).unwrap();
    lab.features.split(&id).unwrap();
    lab.build(&id);
    lab.until(&id, |view| view["progress"][1]["status"] != "to-do" || view["progress"][0]["status"] == "needs-you")
        .await;
    let found = sh(&outside, "find . -type f");
    let _ = lab.features.pause(&id, None);
    assert!(found.is_empty(), "written outside");
}

#[tokio::test]
async fn an_answer_that_takes_too_long_can_be_stopped() {
    let lab = lab();
    let id = lab.features.create().unwrap().id;
    let talk = lab.dir.path().join("talk.json");
    // Reading this waits until somebody writes to it.
    sh(lab.dir.path(), "rm -f talk.json; mkfifo talk.json");
    lab.features.say(&id, "Count the things", None).unwrap();
    let thinking = tokio::task::spawn_blocking({
        let (features, id) = (lab.features.clone(), id.clone());
        move || features.think(&id)
    });
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(lab.view(&id)["busy"], "thinking");
    lab.features.stop(&id).unwrap();
    tokio::time::timeout(Duration::from_secs(20), thinking).await.unwrap().unwrap().unwrap();
    let view = lab.view(&id);
    assert_eq!((&view["busy"], &view["problem"]), (&Value::Null, &json!("You stopped it.")));
    assert!(lab.features.stop(&id).is_err());

    // What was said is still there, and the next try is not stopped.
    fs::remove_file(&talk).unwrap();
    let answer = json!({ "structured_output": { "reply": "Which ones?", "questions": [], "design": null, "redraw": [] }, "total_cost_usd": 0.1 });
    fs::write(&talk, answer.to_string()).unwrap();
    lab.features.retry(&id).unwrap();
    let features = lab.features.clone();
    let again = id.clone();
    tokio::task::spawn_blocking(move || features.think(&again)).await.unwrap().unwrap();
    assert_eq!(lab.view(&id)["chat"][1]["text"], "Which ones?");
}
