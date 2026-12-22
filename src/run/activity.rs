//! Reads the event stream that `claude --output-format stream-json` writes.

use std::{
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::Result;
use serde::Serialize;
use serde_json::Value;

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
    pub cost_usd: f64,
    pub turns: u64,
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

/// How the latest turn of the agent ended. `None` when it was cut off.
pub fn outcome(path: &Path) -> Result<Option<Outcome>> {
    let (events, _) = events(path, 0)?;
    let is = |event: &Value, kind: &str| event["type"] == kind;
    let results = || events.iter().filter(|event| is(event, "result"));
    let last_result = events.iter().rposition(|event| is(event, "result"));
    let last_start = events.iter().rposition(|event| is(event, "system") && event["subtype"] == "init");
    if last_result < last_start {
        return Ok(None);
    }
    Ok(last_result.map(|index| {
        let result = &events[index];
        Outcome {
            succeeded: result["is_error"] == false && result["subtype"] == "success",
            message: message(result),
            cost_usd: results().filter_map(|event| event["total_cost_usd"].as_f64()).sum(),
            turns: results().filter_map(|event| event["num_turns"].as_u64()).sum(),
        }
    }))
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
