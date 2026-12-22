//! A feature from its first sentence to finished code: a conversation that becomes a design, the tickets it is split
//! into, and the agents that build them.
//!
//! Each ticket is a run that starts from the feature's branch. A finished ticket first takes in what the others made,
//! and passes its checks again. Only then does the branch move, so it never holds work that failed.

mod store;
mod work;

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub use self::{
    store::{Features, View},
    work::{Status, drive_run},
};
use crate::{
    design::{self, Design},
    graph::NodeId,
};

/// How many agents may work on one feature at the same time.
pub const AGENTS: usize = 3;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Feature {
    pub id: String,
    pub created_at: u64,
    pub design: Design,
    #[serde(default)]
    pub chat: Vec<Message>,
    #[serde(default)]
    pub mockups: BTreeMap<NodeId, Mockup>,
    #[serde(default)]
    pub tickets: Vec<Ticket>,
    #[serde(default)]
    pub agreements: Vec<Agreement>,
    pub stage: Stage,
    /// What went wrong the last time Claude was asked something.
    #[serde(default)]
    pub problem: Option<String>,
    /// What Claude cost while designing.
    #[serde(default)]
    pub cost_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum Stage {
    Designing,
    /// The tickets wait for the user to approve them.
    Planned,
    Building {
        /// The commit that the feature starts from.
        base: String,
        branch: String,
        /// The run that finishes and tests everything together.
        whole: Option<String>,
        paused: bool,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub is_user: bool,
    pub text: String,
    /// The block, box or row the user wrote this on.
    #[serde(default)]
    pub about: Option<String>,
    #[serde(default)]
    pub questions: Vec<Question>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Question {
    pub text: String,
    pub options: Vec<Choice>,
    #[serde(default)]
    pub takes_several: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "name", rename_all = "kebab-case")]
pub enum Mockup {
    Drawing,
    /// The number of its file.
    Ready {
        file: u64,
    },
    Failed {
        problem: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ticket {
    pub number: u32,
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub blocks: Vec<NodeId>,
    /// The files it is expected to touch.
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub done_when: Vec<String>,
    #[serde(default)]
    pub waits_for: Vec<u32>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default = "budget")]
    pub budget_usd: f64,
    #[serde(default)]
    pub run: Option<String>,
    /// Its work is on the branch of the feature.
    #[serde(default)]
    pub is_joined: bool,
    #[serde(default)]
    pub is_paused: bool,
    /// Whether its agent was already sent back with what the review found.
    #[serde(default)]
    pub is_corrected: bool,
    /// What its agent hears as soon as it may work again. Empty when it only has to try again.
    #[serde(default)]
    pub next: Option<String>,
    /// Why it cannot go on, when that is not about its own run.
    #[serde(default)]
    pub problem: Option<String>,
}

fn budget() -> f64 {
    30.0
}

/// Data that goes from the work of one ticket to that of another.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agreement {
    pub name: String,
    pub format: String,
    pub tickets: Vec<u32>,
}

/// Checks that the tickets build the whole design and can all start at some point.
pub fn check_plan(design: &Design, tickets: &[Ticket]) -> Result<()> {
    ensure!(!tickets.is_empty(), "there are no tickets");
    let mut owned = BTreeSet::new();
    let mut numbers = BTreeSet::new();
    for ticket in tickets {
        ensure!(numbers.insert(ticket.number), "two tickets have the number {}", ticket.number);
        ensure!(!ticket.title.trim().is_empty(), "ticket {} has no title", ticket.number);
        ensure!(ticket.budget_usd > 0.0, "the spending limit of ticket {} must be above zero", ticket.number);
        for block in &ticket.blocks {
            ensure!(design.blocks.iter().any(|known| known.id() == *block), "the design has no {block}");
            ensure!(owned.insert(block), "two tickets build {block}");
        }
    }
    if let Some(block) = design.blocks.iter().find(|block| !owned.contains(&block.id())) {
        anyhow::bail!("no ticket builds {}", block.id());
    }
    let mut done: BTreeSet<u32> = BTreeSet::new();
    while done.len() < tickets.len() {
        let next = tickets.iter().find(|ticket| {
            !done.contains(&ticket.number) && ticket.waits_for.iter().all(|number| done.contains(number))
        });
        done.insert(next.context("some tickets wait for each other, or for a ticket that does not exist")?.number);
    }
    Ok(())
}

impl Feature {
    pub fn ticket(&self, number: u32) -> Result<&Ticket> {
        self.tickets.iter().find(|ticket| ticket.number == number).context("there is no such ticket")
    }

    fn ticket_mut(&mut self, number: u32) -> Result<&mut Ticket> {
        self.tickets.iter_mut().find(|ticket| ticket.number == number).context("there is no such ticket")
    }

    /// Every ticket that has to be done before this one starts.
    fn before(&self, ticket: &Ticket) -> BTreeSet<u32> {
        let mut found = BTreeSet::new();
        let mut next = ticket.waits_for.clone();
        while let Some(number) = next.pop() {
            if found.insert(number) {
                next.extend(self.ticket(number).iter().flat_map(|ticket| &ticket.waits_for));
            }
        }
        found
    }

    /// A ticket as the brief of one agent.
    fn brief(&self, ticket: &Ticket) -> Design {
        use std::fmt::Write;
        let before = self.before(ticket);
        let owner = |id: &NodeId| self.tickets.iter().find(|ticket| ticket.blocks.contains(id));
        let is_there =
            |id: &NodeId| owner(id).is_none_or(|owner| owner.number == ticket.number || before.contains(&owner.number));
        let is_mine = |link: &&crate::graph::LinkKey| {
            let owners = [owner(&link.from), owner(&link.to)];
            // A link between two blocks that nobody changes still needs somebody.
            let is_free = owners.iter().all(Option::is_none) && self.tickets[0].number == ticket.number;
            is_free || owners.into_iter().flatten().any(|owner| owner.number == ticket.number)
        };
        let (links, later): (Vec<_>, Vec<_>) =
            self.design.links.iter().filter(is_mine).partition(|link| is_there(&link.from) && is_there(&link.to));

        let mut goal = format!("{}\n", ticket.description);
        let mut list = |title: &str, items: Vec<String>| {
            if !items.is_empty() {
                write!(goal, "\n## {title}\n\n- {}\n", items.join("\n- ")).expect("write to a string");
            }
        };
        list("Done when", ticket.done_when.clone());
        list("Files this is expected to touch", ticket.files.clone());
        let agreed = self.agreements.iter().filter(|agreed| agreed.tickets.contains(&ticket.number));
        list(
            "Agreed data formats. Other agents rely on them, so keep to them exactly",
            agreed.map(|agreed| format!("{}: {}", agreed.name, agreed.format)).collect(),
        );
        list(
            "Links to blocks that other agents build at this moment. Write your side of them. The other side comes later",
            later.iter().map(|link| design::describe(link)).collect(),
        );
        let drawn = self.drawn(&ticket.blocks).into_iter().map(|(id, name, _)| {
            format!("{id}: read `{}/mockups/{name}` and match its layout, texts and states", crate::demo::FOLDER)
        });
        list("Approved mockups. Use the project's own components and styles to match them", drawn.collect());
        let others = self.tickets.iter().filter(|other| other.number != ticket.number);
        list(
            "Not your work, because these are other tickets",
            others.map(|other| format!("{}{}", other.title, if other.is_joined { " (done)" } else { "" })).collect(),
        );
        write!(goal, "\nThis is one ticket of the feature \"{}\": {}", self.design.title, self.design.goal)
            .expect("write to a string");
        let blocks = self.design.blocks.iter().filter(|block| ticket.blocks.contains(&block.id())).cloned().collect();
        Design { title: ticket.title.clone(), goal, blocks, links: links.into_iter().cloned().collect() }
    }

    /// The finished mockups of some blocks: the block, a file name for it and the number of its page.
    fn drawn(&self, blocks: &[NodeId]) -> Vec<(NodeId, String, u64)> {
        let ready = self.mockups.iter().filter(|(id, _)| blocks.contains(id)).filter_map(|(id, mockup)| {
            let Mockup::Ready { file } = mockup else { return None };
            let name: String =
                id.to_string().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
            Some((id.clone(), format!("{name}-{file}.html"), *file))
        });
        ready.collect()
    }
}
