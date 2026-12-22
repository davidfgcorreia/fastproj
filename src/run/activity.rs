//! Reads the event stream that `claude --output-format stream-json` writes.

use std::{
    collections::BTreeSet,
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use serde_json::Value;

use super::hooks::SENT_BACK;

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Activity {
    Said { text: String },
    Used { tool: String, target: String },
    Finished { succeeded: bool, message: String },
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
    pub effort: Effort,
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
    let (all, _) = events(path, 0)?;
    Ok(Some(Outcome {
        succeeded: result["is_error"] == false && result["subtype"] == "success",
        message: message(result),
        effort: effort(&all),
    }))
}

fn effort(events: &[Value]) -> Effort {
    let results: Vec<_> = events.iter().filter(|event| event["type"] == "result").collect();
    let sum = |read: &dyn Fn(&Value) -> Option<u64>| results.iter().filter_map(|event| read(event)).sum::<u64>();
    let usage = |name: &'static str| sum(&move |event| event["usage"][name].as_u64());
    let cached_tokens = usage("cache_read_input_tokens");
    Effort {
        cost_usd: results.iter().filter_map(|event| event["total_cost_usd"].as_f64()).sum(),
        turns: sum(&|event| event["num_turns"].as_u64()),
        model_seconds: sum(&|event| event["duration_api_ms"].as_u64()) as f64 / 1000.0,
        input_tokens: usage("input_tokens") + usage("cache_creation_input_tokens") + cached_tokens,
        cached_tokens,
        output_tokens: usage("output_tokens"),
        sent_back: events.iter().filter(|event| event.to_string().contains(SENT_BACK)).count(),
        models: results
            .iter()
            .filter_map(|event| event["modelUsage"].as_object())
            .flat_map(|used| used.keys().cloned())
            .collect(),
    }
}

fn message(result: &Value) -> String {
    let text = result["result"].as_str().or_else(|| result["errors"][0].as_str());
    text.or_else(|| result["subtype"].as_str()).unwrap_or("The agent gave no reason.").to_owned()
}

fn activities(event: &Value) -> Vec<Activity> {
    match event["type"].as_str() {
        Some("assistant") => event["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| match part["type"].as_str()? {
                "text" => Some(Activity::Said { text: part["text"].as_str()?.to_owned() }),
                "tool_use" => {
                    let target =
                        ["file_path", "command", "pattern"].iter().find_map(|key| part["input"][*key].as_str());
                    Some(Activity::Used {
                        tool: part["name"].as_str()?.to_owned(),
                        target: target.unwrap_or_default().to_owned(),
                    })
                }
                _ => None,
            })
            .collect(),
        Some("result") => {
            vec![Activity::Finished { succeeded: event["subtype"] == "success", message: message(event) }]
        }
        _ => Vec::new(),
    }
}
