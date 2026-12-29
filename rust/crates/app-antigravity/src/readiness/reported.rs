//! Community counts are for display alone. Neither a missing nor a damaged table changes the gate.
use super::compat::{
    Refusal::{self, *},
    decode::decode,
    is_version,
    refresh::space,
};
use serde_json::Value;
use std::collections::BTreeMap;

pub const MAX_BYTES: usize = 128 * 1024;
const FORMAT: &str = "antigravity-auto-resume-reported/1";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub reports: u32,
    pub worked: u32,
    pub failed: u32,
    pub neither: u32,
    pub both: u32,
}
pub type Table = BTreeMap<String, Counts>;

pub fn parse(raw: &[u8]) -> Result<Table, Refusal> {
    let value = decode(raw, MAX_BYTES)?;
    let top = value.as_object().ok_or(NotAnObject)?;
    if top.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(UnknownFormat);
    }
    if top
        .keys()
        .any(|k| !matches!(k.as_str(), "_comment" | "format" | "versions"))
    {
        return Err(InvalidField);
    }
    if let Some(comment) = top.get("_comment") {
        let lines = comment.as_array().ok_or(InvalidField)?;
        if lines.len() > 40
            || !lines
                .iter()
                .all(|v| v.as_str().is_some_and(|s| s.chars().count() <= 200))
        {
            return Err(InvalidField);
        }
    }
    let entries = top
        .get("versions")
        .and_then(Value::as_array)
        .ok_or(InvalidField)?;
    if entries.len() > 500 {
        return Err(TooMany);
    }
    let mut table = Table::new();
    for entry in entries {
        let fields = entry
            .as_object()
            .filter(|m| m.len() == 6)
            .ok_or(InvalidField)?;
        let version = fields
            .get("version")
            .and_then(Value::as_str)
            .filter(|s| is_version(s))
            .ok_or(InvalidField)?;
        let count = |key: &str| {
            fields
                .get(key)
                .and_then(Value::as_u64)
                .filter(|n| *n <= 100_000)
                .map(|n| n as u32)
                .ok_or(InvalidField)
        };
        let reports = count("reports")?;
        let worked = count("worked")?;
        let failed = count("failed")?;
        let neither = count("neither")?;
        let both = count("both")?;
        // A report in both columns was counted twice. All five counts are bounded above.
        if reports == 0
            || worked.max(failed).max(neither) > reports
            || both > worked.min(failed)
            || reports + both != worked + failed + neither
        {
            return Err(InvalidField);
        }
        if table
            .insert(
                version.into(),
                Counts {
                    reports,
                    worked,
                    failed,
                    neither,
                    both,
                },
            )
            .is_some()
        {
            return Err(InvalidField);
        }
    }
    Ok(table)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Reported,
    NoneYet,
    Unavailable,
    Rejected,
}
impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Reported => "reported",
            Self::NoneYet => "none_yet",
            Self::Unavailable => "unavailable",
            Self::Rejected => "rejected",
        }
    }
}
pub fn named(version: Option<&str>) -> Option<&str> {
    let s = version?.trim_matches(space);
    let name = s
        .strip_prefix("Antigravity ")
        .unwrap_or(s)
        .trim_matches(space);
    is_version(name).then_some(name)
}

pub fn lookup(version: Option<&str>, table: Result<Option<&Table>, Refusal>) -> (State, Counts) {
    let state = match (named(version), table) {
        (None, _) | (_, Ok(None)) => State::Unavailable,
        (_, Err(_)) => State::Rejected,
        (Some(name), Ok(Some(table))) => match table.get(name) {
            Some(counts) => return (State::Reported, *counts),
            None => State::NoneYet,
        },
    };
    (state, Counts::default())
}
