//! One conversation as Antigravity's files tell it, in the shapes MEASUREMENTS.md records (Check 4 part 2, Check 8).
//! The database is the truth; the transcript and the summary are drawn from it and may lag behind.
#![allow(dead_code)]
use app_antigravity::{
    delivery::{Transcript, parse_rows},
    errors::Pool,
    listing::{Read, Row, is_fully_idle},
    passed::{Around, ClaimedStop, ErrorStep, Judged, is_still_at, judge},
    quota::{Pools, Reading, ResetEvidence, combined, newest_reset, newest_stop},
    steps::{Step, step_times, summary_facts},
};
use serde_json::{Value, json};

pub const ID: &str = "12345678-1234-4234-8234-123456789abc";
pub const KEY: &str = "c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3";
pub const MARK: &str = "[antigravity-auto-resume:c3c3c3c3c3c3c3c3]";
/// 2026-12-20T12:00:00Z.
pub const EVENING: f64 = 1_797_768_000.0;

fn varint(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while n >= 128 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
    out
}
pub fn int(field: u64, n: u64) -> Vec<u8> {
    [varint(field << 3), varint(n)].concat()
}
pub fn bytes(field: u64, raw: &[u8]) -> Vec<u8> {
    [
        varint(field << 3 | 2),
        varint(raw.len() as u64),
        raw.to_vec(),
    ]
    .concat()
}
pub fn iso(at: f64) -> String {
    let (day, second) = ((at / 86400.0).floor() as i64, at.rem_euclid(86400.0) as i64);
    // Days from 2026-12-20, for the few days these worlds span.
    let date = day - (EVENING / 86400.0).floor() as i64;
    let date = if date <= 11 {
        format!("2026-12-{:02}", 20 + date)
    } else {
        format!("2027-01-{:02}", date - 11)
    };
    format!(
        "{date}T{:02}:{:02}:{:02}Z",
        second / 3600,
        second / 60 % 60,
        second % 60
    )
}

/// What an error step says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Error {
    /// (model, reset, whether `quotaResetDelay` is there)
    Limit(&'static str, f64, bool),
    Server(&'static str),
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub index: u64,
    /// 14, 15, 17, 101 or 23.
    pub kind: u64,
    pub at: f64,
    pub content: String,
    pub error: Option<Error>,
}
impl Entry {
    pub fn payload(&self) -> Vec<u8> {
        let Some(error) = self.error else {
            return Vec::new();
        };
        let details = |items: Value| bytes(10, items.to_string().as_bytes());
        let inner = match error {
            Error::Limit(model, reset, delay) => {
                let mut meta = json!({"model": model, "quotaResetTimeStamp": iso(reset), "uiMessage": "true"});
                if delay {
                    meta["quotaResetDelay"] = json!(format!("{}s", reset - self.at));
                }
                let status = "RESOURCE_EXHAUSTED (code 429): Individual quota reached.";
                [
                    bytes(1, b"Individual quota reached."),
                    bytes(2, status.as_bytes()),
                    bytes(6, format!("tttt-{}", self.index).as_bytes()),
                    int(7, 429),
                    bytes(9, status.as_bytes()),
                    details(json!([{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "QUOTA_EXHAUSTED",
                                    "domain": "cloudcode-pa.googleapis.com", "metadata": meta}])),
                ]
                .concat()
            }
            Error::Server(model) => [
                bytes(1, b"Overloaded."),
                bytes(6, format!("tttt-{}", self.index).as_bytes()),
                int(7, 503),
                details(json!([{"@type": "type.googleapis.com/google.rpc.ErrorInfo",
                                "reason": "MODEL_CAPACITY_EXHAUSTED", "metadata": {"model": model}}])),
            ]
            .concat(),
        };
        [
            int(1, 17),
            int(4, 3),
            bytes(24, &[bytes(3, &inner), int(5, 1)].concat()),
        ]
        .concat()
    }
    pub fn metadata(&self) -> Vec<u8> {
        bytes(1, &int(1, self.at as u64))
    }
    fn line(&self) -> Option<Value> {
        // Check 4: a stopped step has no row of its own.
        let (kind, source) = match self.kind {
            14 => ("USER_INPUT", "USER_EXPLICIT"),
            15 => ("PLANNER_RESPONSE", "MODEL"),
            101 => ("SYSTEM_MESSAGE", "SYSTEM"),
            _ => return None,
        };
        Some(
            json!({"type": kind, "source": source, "status": "DONE", "step_index": self.index,
                    "created_at": iso(self.at), "content": self.content}),
        )
    }
}
#[derive(Debug, Clone)]
pub struct World {
    pub steps: Vec<Entry>,
    /// How many of the newest steps the transcript and the summary do not show yet.
    pub transcript_lag: usize,
    pub summary_lag: usize,
    /// Columns written over the summary's own.
    pub over: Value,
    /// Fields of `raw_summary`: run status, not fully idle, reason, background tasks.
    pub summary: [Option<u64>; 4],
}
impl World {
    /// A conversation of turns: `None` is a turn that was answered.
    pub fn new(turns: &[(f64, Option<Error>)]) -> Self {
        let mut one = Self {
            steps: Vec::new(),
            transcript_lag: 0,
            summary_lag: 0,
            over: json!({}),
            summary: [Some(1), None, Some(4), None],
        };
        for (at, error) in turns {
            one.turn(*at, "Go on.", *error);
        }
        one
    }
    pub fn turn(&mut self, at: f64, text: &str, error: Option<Error>) {
        self.push(14, at, text, None);
        self.push(
            if error.is_some() { 17 } else { 15 },
            at + 2.0,
            "Done.",
            error,
        );
        self.summary[2] = Some(if error.is_some() { 1 } else { 4 });
    }
    pub fn push(&mut self, kind: u64, at: f64, content: &str, error: Option<Error>) {
        let index = self.steps.last().map_or(0, |s| s.index + 1);
        self.steps.push(Entry {
            index,
            kind,
            at,
            content: content.to_owned(),
            error,
        });
    }
    fn seen(&self, lag: usize) -> &[Entry] {
        &self.steps[..self.steps.len().saturating_sub(lag)]
    }
    pub fn transcript(&self) -> Option<Transcript> {
        let rows: Vec<Option<Value>> = self
            .seen(self.transcript_lag)
            .iter()
            .filter_map(Entry::line)
            .map(Some)
            .collect();
        parse_rows(&rows, true)
    }
    pub fn columns(&self) -> Value {
        let seen = self.seen(self.summary_lag);
        let user = seen
            .iter()
            .rev()
            .find(|s| s.kind == 14)
            .map_or(0, |s| s.index as i64);
        let mut row = json!({"conversation_id": ID, "parent_conversation_id": "", "nesting_depth": 0,
            "status": "CASCADE_RUN_STATUS_IDLE", "step_count": seen.len(), "not_fully_idle": 0, "killed": 0,
            // Measured 2026-12-19: -1 while the newest user step is step 0.
            "last_user_input_step_index": if user == 0 { -1 } else { user },
            "last_modified_time": iso(seen.last().map_or(EVENING, |s| s.at)), "source": "", "title": "Sample"});
        for (name, value) in self.over.as_object().into_iter().flatten() {
            row[name.as_str()] = value.clone();
        }
        row
    }
    pub fn raw_summary(&self) -> Vec<u8> {
        [5, 21, 28, 29]
            .iter()
            .zip(self.summary)
            .filter_map(|(f, v)| Some(int(*f, v?)))
            .flatten()
            .collect()
    }
    pub fn row(&self) -> Row {
        match Row::read(
            self.columns(),
            summary_facts("blob", Some(&self.raw_summary())),
            false,
        ) {
            Read::Row(row) => *row,
            other => panic!("{other:?}"),
        }
    }
    pub fn idle(&self) -> bool {
        is_fully_idle(&[(
            &self.columns(),
            &summary_facts("blob", Some(&self.raw_summary())),
        )])
    }
    pub fn native(&self) -> Vec<Step> {
        self.steps
            .iter()
            .map(|s| Step {
                index: s.index,
                step_type: s.kind,
            })
            .collect()
    }
    /// The newest error step as detection reads it, with the newest turn step of one read.
    pub fn judged(&self, now: f64) -> Option<Judged> {
        self.judged_with(
            now,
            self.steps
                .iter()
                .rev()
                .find(|s| matches!(s.kind, 14 | 15 | 17))
                .map(|s| s.index),
        )
    }
    pub fn judged_with(&self, now: f64, latest: Option<u64>) -> Option<Judged> {
        let step = self.steps.iter().rev().find(|s| s.kind == 17)?;
        let (payload, status) = (step.payload(), json!(3));
        let times = step_times(Some(&step.metadata()), Some(&payload));
        judge(
            &ErrorStep {
                step_index: step.index,
                payload: Some(&payload),
                status: &status,
                times: &times,
                user_index: self
                    .steps
                    .iter()
                    .rev()
                    .find(|s| s.kind == 14 && s.index < step.index)
                    .map(|s| s.index),
            },
            &Around {
                conversation: ID,
                transcript: self.transcript().as_ref(),
                summary: Some(&self.row()),
                latest_turn_step: latest,
                allow_subagent: false,
                now,
            },
        )
    }
    /// Whether the relay's own look finds the very stop that detection took up from the same files.
    pub fn still(&self, now: f64) -> bool {
        let judged = self.judged(now);
        let found = judged.as_ref().and_then(|j| j.verdict.as_ref().ok());
        found.is_some_and(|found| {
            is_still_at(
                &ClaimedStop {
                    interruption_id: KEY,
                    marker: MARK,
                    turn_id: &found.turn_id,
                    step_index: found.step_index,
                    blocked_pool: Some(found.classified.blocked_pool),
                },
                Some(&self.row()),
                self.transcript().as_ref(),
                Some(found),
                Some(KEY),
            )
        })
    }
}
/// Every pool from the newest stops of these conversations and a live reading (`usage.probe_usage`).
pub fn usage(all: &[&World], live: Option<&Pools>, now: f64) -> (Pools, Option<f64>) {
    let mut at = None;
    let mut one = |pool: Pool| -> Reading {
        let mut stops = Vec::new();
        let mut times = Vec::new();
        for world in all {
            for step in world.steps.iter().rev().filter(|s| s.kind == 17) {
                let (payload, index, status) = (step.payload(), json!(step.index), json!(3));
                let found = app_antigravity::errors::classify_error(
                    Some(&app_antigravity::errors::ErrorRow {
                        payload: Some(&payload),
                        step_index: &index,
                        step_status: &status,
                        summary_cut_off: false,
                        summary_refusal: None,
                    }),
                    None,
                    false,
                );
                if found.blocked_pool == pool
                    && let Some(reset) = found.reset_at
                {
                    stops.push((found.stopped_at, reset));
                    times.push(found.stopped_at.or(Some(step.at)));
                    break;
                }
            }
        }
        let reset: ResetEvidence = newest_reset(&stops);
        at = at.or(newest_stop(&times));
        combined(pool, reset, live.and_then(|p| p.get(pool)), now, false)
    };
    let pools = Pools {
        gemini: one(Pool::Gemini),
        claude_gpt: one(Pool::ClaudeGpt),
    };
    (pools, at)
}
