//! Incremental counts. Only totals, dates, and file and conversation identities survive a pass.
use crate::{
    delivery::parse_iso_epoch, digest::sha256_hex, json_input, listing::Row, task::row_project_key,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const LINE: usize = 1024 * 1024;
pub const FILE: u64 = 4 * 1024 * 1024;
pub const PASS: u64 = 2 * FILE;
pub const FILES: usize = 20_000;

pub fn file_key(normal_path: &str) -> String {
    sha256_hex(normal_path.as_bytes())
        .chars()
        .take(16)
        .collect()
}

pub struct Root {
    pub thread: String,
    pub project: Option<String>,
}

/// Resolve each chain once. A cycle or a child with no root does not own a project.
pub fn roots(rows: &[&Row]) -> BTreeMap<String, Root> {
    let by_id: BTreeMap<_, _> = rows
        .iter()
        .take(FILES)
        .map(|r| (r.conversation.as_str(), *r))
        .collect();
    let mut resolved = BTreeMap::new();
    let mut found = BTreeMap::new();
    for &start in by_id.keys() {
        let mut path = BTreeSet::new();
        let mut id = start;
        let root = loop {
            if let Some(&root) = resolved.get(id) {
                break root;
            }
            let Some(row) = by_id.get(id) else { break None };
            if !path.insert(id) {
                break None;
            }
            if let Some(parent) = row.parent.as_deref() {
                id = parent;
            } else {
                break (row.nesting_depth == 0 && !row.column("nesting_depth").is_null())
                    .then_some(*row);
            }
        };
        for name in path {
            resolved.insert(name, root);
        }
        if let Some(row) = root {
            found.insert(
                start.to_owned(),
                Root {
                    thread: row.conversation.clone(),
                    project: row_project_key(Some(row)).map(|s| s.chars().take(16).collect()),
                },
            );
        }
    }
    found
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    pub key: String,
    pub thread: String,
    pub project: Option<String>,
    pub size: u64,
    pub changed_ns: i128,
    pub identity: [u8; 24],
    pub twin: Option<String>,
}

impl File {
    pub fn recent(&self, now: f64) -> bool {
        self.changed_ns as f64 / 1e9 >= now - 90.0 * 86400.0
    }

    pub fn unchanged(&self, known: Option<&Cursor>) -> bool {
        known.is_some_and(|k| {
            self.key == k.file.key
                && self.thread == k.file.thread
                && self.identity == k.file.identity
                && self.changed_ns == k.file.changed_ns
                && self.size == k.file.size
                && k.offset >= self.size
        })
    }

    pub fn plan(&self, known: Option<&Cursor>, budget: u64) -> Plan {
        let offset = known
            .filter(|k| {
                k.file.key == self.key
                    && k.file.thread == self.thread
                    && k.file.identity == self.identity
                    && self.size >= k.file.size
                    && k.offset <= self.size
            })
            .map_or(0, |k| k.offset);
        let probe = u64::from(offset > 0 && budget > 0);
        let start = offset.saturating_sub(probe);
        let bytes = budget.min(FILE).min(self.size.saturating_sub(start));
        Plan {
            start,
            bytes,
            probe: probe != 0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Cursor {
    pub file: File,
    pub offset: u64,
}

pub struct Plan {
    pub start: u64,
    pub bytes: u64,
    pub probe: bool,
}

pub type Counts = [u64; 5];
pub type LocalDay<'a> = dyn Fn(f64) -> Option<String> + 'a;

pub fn event(line: &[u8], local: &LocalDay<'_>, after: Option<f64>) -> Option<(String, Counts)> {
    if line.len() > LINE
        || !(line.windows(8).any(|w| w == b"_tokens\"")
            || line.windows(10).any(|w| w == b"USER_INPUT"))
    {
        return None;
    }
    let row = json_input::parse(line)?;
    let at = parse_iso_epoch(&row["created_at"])?;
    if after.is_some_and(|cut| at <= cut) {
        return None;
    }
    let count = |k: &str| {
        row.get(k)
            .map_or(Some(0), Value::as_u64)
            .filter(|n| *n <= 10_000_000_000_000)
    };
    let turn = row["type"] == "USER_INPUT" && row["source"] == "USER_EXPLICIT";
    Some((
        local(at)?,
        [
            count("input_tokens")?,
            count("cache_read_tokens")?,
            count("output_tokens")?,
            0,
            u64::from(turn),
        ],
    ))
}

#[derive(Debug)]
pub struct Read {
    pub cursor: Cursor,
    pub days: BTreeMap<String, Counts>,
    pub consumed: u64,
    pub capped: bool,
}

impl Plan {
    /// The probe byte belongs to the budget, never to a new event. An unfinished normal
    /// line stays at its start. An oversized one advances until the next newline.
    pub fn read(
        &self,
        file: &File,
        bytes: &[u8],
        local: &LocalDay<'_>,
        after: Option<f64>,
    ) -> Option<Read> {
        if bytes.len() as u64 != self.bytes || self.bytes > FILE {
            return None;
        }
        let mut offset = self.start;
        let mut skipping = false;
        let mut body = bytes;
        if self.probe {
            let (previous, rest) = bytes.split_first()?;
            skipping = *previous != b'\n';
            offset = offset.checked_add(1)?;
            body = rest;
        }
        let mut days = BTreeMap::new();
        for line in body.split_inclusive(|b| *b == b'\n') {
            let complete = line.ends_with(b"\n");
            if skipping || line.len() > LINE {
                skipping = !complete;
            } else {
                if !complete {
                    break;
                }
                if let Some((day, counts)) = event(line, local, after)
                    && counts.iter().any(|n| *n != 0)
                {
                    let kept = days.entry(day).or_insert([0u64; 5]);
                    for (total, n) in kept.iter_mut().zip(counts) {
                        *total = total.checked_add(n)?;
                    }
                }
            }
            offset = offset.checked_add(line.len() as u64)?;
        }
        Some(Read {
            cursor: Cursor {
                file: file.clone(),
                offset,
            },
            days,
            consumed: self.bytes,
            capped: offset < file.size,
        })
    }
}

/// A file on the desktop shadows the same conversation in the other store
/// even after it ages out. A fault shadows only the conversation it belongs to.
#[derive(Default)]
pub struct Catalogue {
    seen: BTreeSet<String>,
}

impl Catalogue {
    pub fn wants(&self, conversation: &str) -> bool {
        !self.seen.contains(conversation)
    }

    pub fn include(&mut self, conversation: &str, file: Option<&File>, now: f64) -> bool {
        self.seen.insert(conversation.to_owned()) && file.is_some_and(|f| f.recent(now))
    }
}

pub fn newest_first<T>(items: &mut [T], file: impl Fn(&T) -> &File) {
    items.sort_by_key(|t| std::cmp::Reverse(file(t).changed_ns));
}

impl File {
    /// Rows copied from the other store have already counted through its last write.
    pub fn after(&self, known: &BTreeMap<String, Cursor>) -> Option<f64> {
        self.twin
            .as_ref()
            .and_then(|key| known.get(key))
            .map(|k| k.file.changed_ns as f64 / 1e9)
    }
}
