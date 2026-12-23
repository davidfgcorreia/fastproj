//! Reads the event stream that `claude --output-format stream-json` writes.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use serde_json::Value;

use super::hooks::SENT_BACK;

#[derive(Debug, Serialize)]
pub struct Activity {
    /// The member of the team. `None` for the lead, or for an agent that works alone.
    pub agent: Option<String>,
    #[serde(flatten)]
    pub action: Action,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Action {
    Said {
        text: String,
    },
    Used {
        tool: String,
        target: String,
    },
    /// A member began its part.
    Joined {
        task: String,
    },
    /// A member is done with its part, or gave up. Only the task says which member.
    Left {
        task: String,
        succeeded: bool,
    },
    /// The whole turn went wrong.
    Failed {
        message: String,
    },
}

#[derive(Debug, Serialize)]
pub struct ActivityPage {
    pub items: Vec<Activity>,
    /// Pass this back to read only what is new.
    pub next: u64,
}

pub struct Outcome {
    pub succeeded: bool,
    pub message: String,
}

/// What a run took, over all its turns.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Effort {
    pub cost_usd: f64,
    pub turns: u64,
    /// How long the model worked. Waiting for checks is not part of it.
    pub model_seconds: f64,
    pub input_tokens: u64,
    /// The part of the input that was cheap, because the model had just read it.
    pub cached_tokens: u64,
    pub output_tokens: u64,
    /// How often checks sent the agent back to work.
    pub sent_back: usize,
    pub models: BTreeSet<String>,
    /// The last turn was cut short, so its cost and time are not known.
    pub is_partial: bool,
}

fn events(path: &Path, after: u64) -> Result<(Vec<Value>, u64)> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok((Vec::new(), after)),
        Err(error) => return Err(error.into()),
    };
    file.seek(SeekFrom::Start(after))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    // The last line may still be in the middle of being written.
    let complete = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |end| end + 1);
    let events = bytes[..complete].split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice(line).ok());
    Ok((events.collect(), after + complete as u64))
}

pub fn read(path: &Path, after: u64) -> Result<ActivityPage> {
    let (events, next) = events(path, after)?;
    Ok(ActivityPage { items: events.iter().flat_map(activities).collect(), next })
}

/// How the turn that began at `from` ended. `None` when it was cut off.
pub fn outcome(path: &Path, from: u64) -> Result<Option<Outcome>> {
    let is_result = |event: &&Value| event["type"] == "result";
    let (turn, _) = events(path, from)?;
    let Some(result) = turn.iter().rfind(is_result) else { return Ok(None) };
    Ok(Some(Outcome {
        succeeded: result["is_error"] == false && result["subtype"] == "success",
        message: message(result),
    }))
}

/// Whether the agent said anything since `from`. Before that it can have died without reading its message.
pub fn has_answered(path: &Path, from: u64) -> Result<bool> {
    let (turn, _) = events(path, from)?;
    Ok(turn.iter().any(|event| event["type"] == "assistant" || event["type"] == "result"))
}

pub fn effort(path: &Path) -> Result<Effort> {
    let (events, _) = events(path, 0)?;
    let results: Vec<_> = events.iter().filter(|event| event["type"] == "result").collect();
    // Claude Code counts these on from turn to turn, so the last report holds everything up to there.
    let highest = |name: &str| results.iter().filter_map(|event| event[name].as_f64()).fold(0.0, f64::max);
    let mut effort = Effort {
        cost_usd: highest("total_cost_usd"),
        turns: results.iter().filter_map(|event| event["num_turns"].as_u64()).sum(),
        model_seconds: highest("duration_api_ms") / 1000.0,
        sent_back: events.iter().filter(|event| is_sent_back(event)).count(),
        ..Effort::default()
    };
    for (model, used) in results.iter().rev().find_map(|event| event["modelUsage"].as_object()).into_iter().flatten() {
        let count = |name: &str| used[name].as_u64().unwrap_or(0);
        effort.models.insert(model.clone());
        effort.count(
            count("inputTokens") + count("cacheCreationInputTokens"),
            count("cacheReadInputTokens"),
            count("outputTokens"),
        );
    }
    // A turn that was cut short has no report, but every answer says what it used. One answer can span several events.
    let last_report = events.iter().rposition(|event| event["type"] == "result").map_or(0, |index| index + 1);
    let unreported = events[last_report..].iter().filter(|event| event["type"] == "assistant");
    let answers: BTreeMap<_, _> =
        unreported.filter_map(|event| Some((event["message"]["id"].as_str()?, &event["message"]))).collect();
    effort.is_partial = !answers.is_empty();
    for answer in answers.into_values() {
        let count = |name: &str| answer["usage"][name].as_u64().unwrap_or(0);
        effort.models.extend(answer["model"].as_str().map(str::to_owned));
        effort.count(
            count("input_tokens") + count("cache_creation_input_tokens"),
            count("cache_read_input_tokens"),
            count("output_tokens"),
        );
    }
    Ok(effort)
}

/// What the checks said each time they sent the agent back.
pub fn sent_back(path: &Path) -> Result<Vec<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    // Few of many lines are about this, and reading each one as JSON takes long.
    let events =
        text.lines().filter(|line| line.contains(SENT_BACK)).filter_map(|line| serde_json::from_str(line).ok());
    let said = |event: Value| {
        let content = &event["message"]["content"];
        content.as_str().or_else(|| content[0]["text"].as_str()).map(str::to_owned)
    };
    Ok(events.filter(is_sent_back).filter_map(said).collect())
}

impl Effort {
    fn count(&mut self, fresh: u64, cached: u64, output: u64) {
        self.input_tokens += fresh + cached;
        self.cached_tokens += cached;
        self.output_tokens += output;
    }
}

/// Claude Code passes the words of a hook on as a message of the user.
fn is_sent_back(event: &Value) -> bool {
    event["type"] == "user" && event["isSynthetic"] == true && event["message"].to_string().contains(SENT_BACK)
}

fn message(result: &Value) -> String {
    let text = result["result"].as_str().or_else(|| result["errors"][0].as_str());
    text.or_else(|| result["subtype"].as_str()).unwrap_or("The agent gave no reason.").to_owned()
}

fn activities(event: &Value) -> Vec<Activity> {
    let agent = event["subagent_type"].as_str().map(str::to_owned);
    let task = || event["task_id"].as_str().unwrap_or_default().to_owned();
    let activity = |action| Activity { agent: agent.clone(), action };
    match (event["type"].as_str(), event["subtype"].as_str()) {
        (Some("assistant"), _) => {
            let parts = event["message"]["content"].as_array().into_iter().flatten();
            parts.filter_map(action).map(activity).collect()
        }
        (Some("system"), Some("task_started")) if agent.is_some() => vec![activity(Action::Joined { task: task() })],
        (Some("system"), Some("task_notification")) => {
            vec![activity(Action::Left { task: task(), succeeded: event["status"] == "completed" })]
        }
        (Some("result"), subtype) if subtype != Some("success") => {
            vec![activity(Action::Failed { message: message(event) })]
        }
        _ => Vec::new(),
    }
}

fn action(part: &Value) -> Option<Action> {
    match part["type"].as_str()? {
        "text" => Some(Action::Said { text: part["text"].as_str()?.to_owned() }),
        "tool_use" => {
            let known = ["file_path", "command", "pattern", "description"];
            let target = known.iter().find_map(|key| part["input"][*key].as_str());
            let tool = part["name"].as_str()?.to_owned();
            Some(Action::Used { tool, target: target.unwrap_or_default().to_owned() })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn activity_says_which_member_did_it() {
        let events = [
            json!({ "type": "system", "subtype": "task_started", "task_id": "1", "subagent_type": "backend" }),
            json!({ "type": "assistant", "subagent_type": "backend", "message": { "content": [
                { "type": "tool_use", "name": "Write", "input": { "file_path": "a.py" } }] } }),
            json!({ "type": "system", "subtype": "task_notification", "task_id": "1", "status": "completed" }),
            json!({ "type": "result", "subtype": "success", "result": "ok" }),
        ];
        let seen = serde_json::to_value(events.iter().flat_map(activities).collect::<Vec<_>>()).unwrap();
        let expected = json!([
            { "agent": "backend", "type": "joined", "task": "1" },
            { "agent": "backend", "type": "used", "tool": "Write", "target": "a.py" },
            { "agent": null, "type": "left", "task": "1", "succeeded": true },
        ]);
        assert_eq!(seen, expected);
    }

    fn effort_of(events: &[Value]) -> Effort {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), events.iter().map(|event| format!("{event}\n")).collect::<String>()).unwrap();
        effort(file.path()).unwrap()
    }

    /// Claude Code reports totals so far, also after a session is continued.
    #[test]
    fn effort_does_not_add_up_totals_and_knows_what_is_missing() {
        let report = |cost: f64, output: u64| {
            json!({ "type": "result", "total_cost_usd": cost, "num_turns": 2, "duration_api_ms": 1000.0 * cost,
                    "modelUsage": { "m": { "inputTokens": 1, "cacheReadInputTokens": 10, "outputTokens": output } } })
        };
        let said = |id: &str| {
            json!({ "type": "assistant", "message": { "id": id, "model": "m", "usage": { "input_tokens": 5, "output_tokens": 7 },
                    "content": [{ "type": "text", "text": SENT_BACK }] } })
        };
        let back = json!({ "type": "user", "isSynthetic": true, "message": { "content": SENT_BACK } });
        let done = effort_of(&[said("a"), back, report(1.0, 20), report(3.0, 30)]);
        assert_eq!((done.cost_usd, done.turns, done.model_seconds, done.sent_back), (3.0, 4, 3.0, 1));
        assert_eq!((done.input_tokens, done.cached_tokens, done.output_tokens, done.is_partial), (11, 10, 30, false));
        let stopped = effort_of(&[report(1.0, 20), said("b"), said("b"), said("c")]);
        assert_eq!((stopped.cost_usd, stopped.output_tokens, stopped.is_partial), (1.0, 34, true));
    }
}
