//! Keeps features on disk, and asks Claude to design them.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use super::{Feature, Message, Mockup, Stage, Ticket, check_plan, work::TicketView};
use crate::{
    analyze::analyze,
    assistant::{self, Idea},
    design::Design,
    gallery,
    graph::{NodeId, NodeKind},
    run::Runs,
};

/// How many mockups are drawn at the same time.
const DRAWERS: usize = 3;

/// All features of one repo.
pub struct Features {
    root: PathBuf,
    dir: PathBuf,
    pub(super) runs: Arc<Runs>,
    /// What Claude is doing for a feature right now.
    busy: Mutex<BTreeMap<String, Task>>,
    /// Features for which the user does not want to wait for Claude any more.
    stopped: Mutex<BTreeSet<String>>,
    /// Features whose tickets are being given out.
    pub(super) driven: Mutex<BTreeSet<String>>,
    writer: Mutex<()>,
    /// One for each feature. Held by everything that gives out, stops or joins work, so that they never overlap.
    turns: Mutex<BTreeMap<String, Arc<Mutex<()>>>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Task {
    Thinking,
    Splitting,
}

/// A feature as the user sees it.
#[derive(Serialize)]
pub struct View {
    #[serde(flatten)]
    feature: Feature,
    busy: Option<Task>,
    /// In the order of the tickets.
    progress: Vec<TicketView>,
    /// What the agents have cost until now.
    spent_usd: f64,
}

pub(super) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Ends the task also when the thread that did it panics.
struct Busy<'a>(&'a Features, &'a str);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(&self.0.busy).remove(self.1);
    }
}

impl Features {
    pub fn open(root: &Path, runs: Arc<Runs>) -> Result<Self> {
        let dir = runs.folder().join("features");
        fs::create_dir_all(&dir)?;
        let features = Self {
            root: root.to_owned(),
            dir,
            runs,
            busy: Mutex::default(),
            stopped: Mutex::default(),
            driven: Mutex::default(),
            writer: Mutex::default(),
            turns: Mutex::default(),
        };
        for feature in features.list()? {
            // Nobody draws these any more.
            if feature.mockups.values().any(|mockup| matches!(mockup, Mockup::Drawing)) {
                features.update(&feature.id, |feature| {
                    for mockup in feature.mockups.values_mut().filter(|mockup| matches!(mockup, Mockup::Drawing)) {
                        *mockup = Mockup::Failed { problem: "fastproj was stopped while drawing this".to_owned() };
                    }
                    Ok(())
                })?;
            }
        }
        Ok(features)
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(id).join("feature.json")
    }

    /// The newest first.
    pub fn list(&self) -> Result<Vec<Feature>> {
        let mut found = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let id = entry?.file_name().to_string_lossy().into_owned();
            if self.file(&id).exists() {
                found.push(self.get(&id)?);
            }
        }
        found.sort_by_key(|feature| std::cmp::Reverse(feature.created_at));
        Ok(found)
    }

    pub(super) fn turn(&self, id: &str) -> Arc<Mutex<()>> {
        lock(&self.turns).entry(id.to_owned()).or_default().clone()
    }

    pub(super) fn exists(&self, id: &str) -> bool {
        self.file(id).exists()
    }

    pub fn get(&self, id: &str) -> Result<Feature> {
        ensure!(id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "invalid feature id");
        let text = fs::read(self.file(id)).with_context(|| format!("there is no feature {id}"))?;
        serde_json::from_slice(&text).with_context(|| format!("read the feature {id}"))
    }

    pub fn view(&self, id: &str) -> Result<View> {
        let feature = self.get(id)?;
        let progress: Vec<_> = feature.tickets.iter().map(|ticket| self.look_at(&feature, ticket)).collect();
        let whole = match &feature.stage {
            Stage::Building { whole: Some(run), .. } => self.runs.get(run).and_then(|run| run.run()).ok(),
            _ => None,
        };
        let spent_usd =
            progress.iter().map(|ticket| ticket.cost_usd).sum::<f64>() + whole.map_or(0.0, |run| run.cost_usd());
        Ok(View { busy: lock(&self.busy).get(id).copied(), feature, progress, spent_usd })
    }

    pub fn create(&self) -> Result<Feature> {
        let created_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
        let id = uuid::Uuid::new_v4().to_string();
        fs::create_dir(self.dir.join(&id))?;
        let design = Design { title: String::new(), goal: String::new(), blocks: Vec::new(), links: Vec::new() };
        let feature = Feature {
            id,
            created_at,
            design,
            chat: Vec::new(),
            mockups: BTreeMap::new(),
            tickets: Vec::new(),
            agreements: Vec::new(),
            stage: Stage::Designing,
            problem: None,
            cost_usd: 0.0,
        };
        self.save(&feature)?;
        Ok(feature)
    }

    fn save(&self, feature: &Feature) -> Result<()> {
        // A rename is atomic, so a reader never sees half a file.
        let draft = self.file(&feature.id).with_extension("tmp");
        fs::write(&draft, serde_json::to_vec_pretty(feature)?)?;
        Ok(fs::rename(draft, self.file(&feature.id))?)
    }

    pub(super) fn update<T>(&self, id: &str, change: impl FnOnce(&mut Feature) -> Result<T>) -> Result<T> {
        let _guard = lock(&self.writer);
        let mut feature = self.get(id)?;
        let answer = change(&mut feature)?;
        self.save(&feature)?;
        Ok(answer)
    }

    fn change_design<T>(&self, id: &str, change: impl FnOnce(&mut Feature) -> Result<T>) -> Result<T> {
        self.update(id, |feature| {
            ensure!(feature.stage == Stage::Designing, "the design is already split into tickets");
            ensure!(!lock(&self.busy).contains_key(id), "wait until Claude has answered");
            change(feature)
        })
    }

    /// Saves what the user drew by hand.
    pub fn redesign(&self, id: &str, design: Design) -> Result<()> {
        self.change_design(id, |feature| {
            // A block that only got another name still looks the same.
            if feature.design.blocks.len() == design.blocks.len() {
                for (old, new) in feature.design.blocks.iter().zip(&design.blocks) {
                    if old.id() != new.id()
                        && old.kind == new.kind
                        && let Some(mockup) = feature.mockups.remove(&old.id())
                    {
                        feature.mockups.insert(new.id(), mockup);
                    }
                }
            }
            feature.mockups.retain(|id, _| design.blocks.iter().any(|block| block.id() == *id));
            feature.design = design;
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        ensure!(!lock(&self.busy).contains_key(id), "wait until Claude has answered");
        let turn = self.turn(id);
        let _turn = lock(&turn);
        let feature = self.get(id)?;
        self.clean_up(&feature)?;
        fs::remove_dir_all(self.dir.join(&feature.id)).context("remove the feature")
    }

    fn start(&self, id: &str, task: Task) -> Result<()> {
        ensure!(lock(&self.busy).insert(id.to_owned(), task).is_none(), "wait until Claude has answered");
        lock(&self.stopped).remove(id);
        Ok(())
    }

    /// Ends what Claude does for the feature right now. What the user said stays, and can be sent again.
    pub fn stop(&self, id: &str) -> Result<()> {
        ensure!(lock(&self.busy).contains_key(id), "Claude is not working on this right now");
        lock(&self.stopped).insert(id.to_owned());
        Ok(())
    }

    fn is_stopped(&self, id: &str) -> bool {
        lock(&self.stopped).contains(id)
    }

    /// Adds what the user says. `think` has to follow.
    pub fn say(&self, id: &str, text: &str, about: Option<String>) -> Result<()> {
        ensure!(!text.trim().is_empty(), "write a message first");
        self.change_design(id, |feature| {
            let text = text.trim().to_owned();
            feature.chat.push(Message { is_user: true, text, about, questions: Vec::new() });
            feature.problem = None;
            Ok(())
        })?;
        self.start(id, Task::Thinking)
    }

    /// Asks Claude again after it could not answer.
    pub fn retry(&self, id: &str) -> Result<()> {
        self.change_design(id, |feature| {
            ensure!(feature.chat.last().is_some_and(|message| message.is_user), "there is nothing to answer");
            feature.problem = None;
            Ok(())
        })?;
        self.start(id, Task::Thinking)
    }

    /// Lets Claude answer the last message, with questions or with a drawing.
    pub fn think(&self, id: &str) -> Result<()> {
        let busy = Busy(self, id);
        let work = || -> Result<Vec<NodeId>> {
            let feature = self.get(id)?;
            let analysis = analyze(&self.root)?;
            let Idea { reply, questions, design, redraw, cost_usd } =
                assistant::talk(&self.root, &analysis.architecture, &feature.design, &feature.chat, &|| {
                    self.is_stopped(id)
                })?;
            self.update(id, |feature| {
                feature.cost_usd += cost_usd;
                feature.chat.push(Message { is_user: false, text: reply, about: None, questions });
                let Some(design) = design else { return Ok(Vec::new()) };
                let is_kept = |id: &NodeId| design.blocks.iter().any(|block| block.id() == *id) && !redraw.contains(id);
                feature.mockups.retain(|id, _| is_kept(id));
                let is_seen = |kind| matches!(kind, NodeKind::Page | NodeKind::Component);
                let blocks = design.blocks.iter().filter(|block| is_seen(block.kind)).map(|block| block.id());
                let missing = blocks.filter(|id| !feature.mockups.contains_key(id)).collect();
                feature.design = design;
                Ok(missing)
            })
        };
        let missing = self.report(id, work())?;
        // The user can go on while the pictures are made.
        drop(busy);
        self.draw(id, &missing.unwrap_or_default(), "")
    }

    /// Keeps what went wrong for the user.
    fn report<T>(&self, id: &str, result: Result<T>) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) => self.update(id, |feature| {
                feature.problem =
                    Some(if self.is_stopped(id) { "You stopped it.".to_owned() } else { format!("{error:#}") });
                Ok(None)
            }),
        }
    }

    /// Draws how blocks will look. `wish` is what the user wants different.
    pub fn draw(&self, id: &str, blocks: &[NodeId], wish: &str) -> Result<()> {
        let feature = self.update(id, |feature| {
            ensure!(feature.stage == Stage::Designing, "the design is already split into tickets");
            for block in blocks {
                ensure!(!matches!(feature.mockups.get(block), Some(Mockup::Drawing)), "{block} is being drawn");
            }
            let before = feature.clone();
            feature.mockups.extend(blocks.iter().map(|block| (block.clone(), Mockup::Drawing)));
            Ok(before)
        })?;
        let pictures = gallery::read(&self.root, self.runs.folder()).ok().flatten().unwrap_or_default();
        let folder = gallery::folder(&self.root, self.runs.folder()).ok();
        let draw = |block: &NodeId| {
            let work = || -> Result<(u64, f64)> {
                let known = feature.design.blocks.iter().find(|other| other.id() == *block);
                let today = pictures.get(block.to_string().as_str());
                let today = today.zip(folder.as_ref()).map(|(it, folder)| folder.join(format!("{}.jpg", it.file)));
                let old = match feature.mockups.get(block) {
                    Some(Mockup::Ready { file }) => self.mockup(id, *file).ok(),
                    _ => None,
                };
                let (page, cost) = assistant::mockup(&assistant::Sketch {
                    workspace: &self.root,
                    design: &feature.design,
                    block: known.context("the block is not in the design any more")?,
                    today: today.as_deref(),
                    old: old.as_deref(),
                    wish,
                })?;
                // JavaScript cannot hold longer numbers exactly.
                let file = SystemTime::now().duration_since(UNIX_EPOCH)?.as_micros() as u64;
                fs::write(self.mockup_file(id, file), page)?;
                Ok((file, cost))
            };
            let done = work();
            self.update(id, |feature| {
                // The block can be gone by now.
                if let Some(mockup) = feature.mockups.get_mut(block) {
                    *mockup = match &done {
                        Ok((file, _)) => Mockup::Ready { file: *file },
                        Err(error) => Mockup::Failed { problem: format!("{error:#}") },
                    };
                }
                feature.cost_usd += done.as_ref().map_or(0.0, |(_, cost)| *cost);
                Ok(())
            })
        };
        let queue = Mutex::new(blocks.iter());
        thread::scope(|scope| {
            let workers: Vec<_> = (0..DRAWERS.min(blocks.len()))
                .map(|_| {
                    scope.spawn(|| -> Result<()> {
                        loop {
                            let next = lock(&queue).next();
                            let Some(block) = next else { return Ok(()) };
                            draw(block)?;
                        }
                    })
                })
                .collect();
            workers.into_iter().try_for_each(|worker| worker.join().expect("drawing does not panic"))
        })
    }

    fn mockup_file(&self, id: &str, file: u64) -> PathBuf {
        self.dir.join(id).join(format!("{file}.html"))
    }

    pub fn mockup(&self, id: &str, file: u64) -> Result<String> {
        fs::read_to_string(self.mockup_file(&self.get(id)?.id, file)).context("there is no such mockup")
    }

    /// Prepares splitting the design. `split` has to follow.
    pub fn start_split(&self, id: &str) -> Result<()> {
        self.change_design(id, |feature| {
            ensure!(!feature.design.title.trim().is_empty(), "give the feature a name first");
            ensure!(!feature.design.blocks.is_empty(), "the design has no blocks yet");
            let is_drawing = feature.mockups.values().any(|mockup| matches!(mockup, Mockup::Drawing));
            ensure!(!is_drawing, "wait until the mockups are drawn");
            feature.problem = None;
            Ok(())
        })?;
        self.start(id, Task::Splitting)
    }

    pub fn split(&self, id: &str) -> Result<()> {
        let _busy = Busy(self, id);
        let work = || -> Result<()> {
            let feature = self.get(id)?;
            let (tickets, agreements, cost) =
                assistant::split(&self.root, &feature.design, &feature.chat, &|| self.is_stopped(id))?;
            check_plan(&feature.design, &tickets).context("the tickets do not fit the design, try again")?;
            self.update(id, |feature| {
                feature.cost_usd += cost;
                feature.tickets = tickets;
                feature.agreements = agreements;
                feature.stage = Stage::Planned;
                Ok(())
            })
        };
        self.report(id, work()).map(drop)
    }

    /// Goes back to the design, without the tickets.
    pub fn unplan(&self, id: &str) -> Result<()> {
        self.update(id, |feature| {
            ensure!(feature.stage == Stage::Planned, "the agents have already started");
            feature.tickets.clear();
            feature.agreements.clear();
            feature.stage = Stage::Designing;
            Ok(())
        })
    }

    /// Saves a ticket that has not started. One with a new number is added.
    pub fn write_ticket(&self, id: &str, ticket: Ticket) -> Result<()> {
        let turn = self.turn(id);
        let _turn = lock(&turn);
        self.update(id, |feature| {
            let whole = match &feature.stage {
                Stage::Designing => anyhow::bail!("create the tickets first"),
                Stage::Planned => None,
                Stage::Building { whole, .. } => whole.as_ref(),
            };
            ensure!(whole.is_none(), "all tickets are done. Tell the agent that finishes the feature instead");
            // Only what the user can decide is taken from the request.
            let ticket = Ticket {
                run: None,
                is_joined: false,
                is_paused: false,
                is_corrected: false,
                next: None,
                problem: None,
                ..ticket
            };
            match feature.ticket_mut(ticket.number) {
                Ok(old) => {
                    ensure!(old.run.is_none(), "an agent already works on this ticket. Write to it instead");
                    *old = Ticket { is_paused: old.is_paused, ..ticket };
                }
                Err(_) => {
                    let number = feature.tickets.iter().map(|ticket| ticket.number).max().unwrap_or(0) + 1;
                    feature.tickets.push(Ticket { number, ..ticket });
                }
            }
            check_plan(&feature.design, &feature.tickets)
        })
    }
}
