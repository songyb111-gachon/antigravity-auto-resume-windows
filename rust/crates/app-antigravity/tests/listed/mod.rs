//! How the fixtures of `golden/export2_listing.py` spell a conversation.
#![allow(dead_code)] // each test crate uses a part of it
use app_antigravity::{
    delivery::{Transcript, parse_rows},
    listing::{Read, Row},
    passed::ErrorStep,
    steps::{StepTimes, SummaryFacts, step_times, summary_facts},
};
use serde_json::Value;

pub fn cases(text: &str) -> Vec<Value> {
    serde_json::from_value(crate::fixtures::read(text)).expect("fixtures")
}
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn bytes(v: &Value) -> Vec<u8> {
    let hex = text(v);
    (0..hex.len() / 2)
        .map(|at| u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).expect("hex"))
        .collect()
}
pub fn facts(row: &Value) -> SummaryFacts {
    summary_facts(
        text(&row["raw_summary_type"]),
        Some(&bytes(&row["raw_summary"])),
    )
}
pub fn read(row: &Value, include_subagents: bool) -> Read {
    Row::read(row.clone(), facts(row), include_subagents)
}
/// The transcript of these lines; `None` where the conversation has none.
pub fn transcript(lines: &Value) -> Option<Transcript> {
    let rows: Vec<Option<Value>> = lines
        .as_array()?
        .iter()
        .map(|row| (!row.is_null()).then(|| row.clone()))
        .collect();
    Some(parse_rows(&rows, true).expect("a transcript"))
}
/// An error step that owns what `ErrorStep` borrows.
pub struct Step {
    index: u64,
    payload: Vec<u8>,
    status: Value,
    times: StepTimes,
    user: Option<u64>,
}
impl Step {
    pub fn read(step: &Value) -> Self {
        let payload = bytes(&step["payload"]);
        Self {
            index: step["index"].as_u64().expect("an index"),
            times: step_times(Some(&bytes(&step["metadata"])), Some(&payload)),
            payload,
            status: step["status"].clone(),
            user: step["user"].as_u64(),
        }
    }
    pub fn lend(&self) -> ErrorStep<'_> {
        ErrorStep {
            step_index: self.index,
            payload: Some(&self.payload),
            status: &self.status,
            times: &self.times,
            user_index: self.user,
        }
    }
}
