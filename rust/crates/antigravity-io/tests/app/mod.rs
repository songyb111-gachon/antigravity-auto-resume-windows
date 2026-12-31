//! Antigravity's data folder as the tests make it: the tables of the reference's tests, the payloads of MEASUREMENTS.md
//! (Check 4 part 2, Check 8), and a clock that stands still.
#![allow(dead_code)]
use crate::world::Scene;
use antigravity_io::clock::Clock;
use antigravity_io::data::Home;
use antigravity_io::reader::Desktop;
use app_antigravity::relay::document::BEAT_FORMAT;
use app_contract::evidence::{Anchor, Conversation, Scope};
use app_contract::ids::{ConversationId, EventId, ProductId, RootId, Sequence, SurfaceId, Time};
use app_contract::traits::CheckRequest;
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::Duration;

pub const P: ProductId = ProductId::Antigravity;
/// 2026-12-20T12:00:00Z.
pub const EVENING: f64 = 1_797_768_000.0;
pub const NOW: f64 = EVENING + 600.0;
pub const GEMINI: &str = "gemini-4-hydrogen-low";
pub const CLAUDE: &str = "claude-sample";
pub const MARK: &str = "[antigravity-auto-resume:c3c3c3c3c3c3c3c3]";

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
/// For the days from 2026-12-20 to the end of January.
pub fn iso(at: f64) -> String {
    let (day, second) = ((at / 86400.0).floor() as i64, at.rem_euclid(86400.0) as i64);
    let day = day - (EVENING / 86400.0).floor() as i64;
    let date = if day <= 11 {
        format!("2026-12-{:02}", 20 + day)
    } else {
        format!("2027-01-{:02}", day - 11)
    };
    let (hour, minute) = (second / 3600, second / 60 % 60);
    format!("{date}T{hour:02}:{minute:02}:{:02}Z", second % 60)
}

/// What an error step says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Error {
    /// (model, reset)
    Limit(&'static str, f64),
    Server(&'static str),
    /// Any other answer of the server, by its number alone.
    Code(u64),
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub index: u64,
    /// 14, 15, 17, or any other.
    pub kind: u64,
    pub status: u64,
    pub at: f64,
    pub content: String,
    pub error: Option<Error>,
}
impl Entry {
    pub fn payload(&self) -> Option<Vec<u8>> {
        let details = |items: Value| bytes(10, items.to_string().as_bytes());
        let step = format!("tttt-{}", self.index);
        let info = "type.googleapis.com/google.rpc.ErrorInfo";
        let inner = match self.error? {
            Error::Limit(model, reset) => {
                let status = "RESOURCE_EXHAUSTED (code 429): Individual quota reached.";
                [
                    bytes(1, b"Individual quota reached."),
                    bytes(2, status.as_bytes()),
                    bytes(6, step.as_bytes()),
                    int(7, 429),
                    bytes(9, status.as_bytes()),
                    details(json!([{"@type": info, "reason": "QUOTA_EXHAUSTED",
                        "domain": "cloudcode-pa.googleapis.com", "metadata": {"model": model,
                        "quotaResetTimeStamp": iso(reset), "uiMessage": "true",
                        "quotaResetDelay": format!("{}s", reset - self.at)}}])),
                ]
                .concat()
            }
            Error::Code(code) => [
                bytes(1, b"Refused."),
                bytes(6, step.as_bytes()),
                int(7, code),
                details(json!([])),
            ]
            .concat(),
            Error::Server(model) => [
                bytes(1, b"Overloaded."),
                bytes(6, step.as_bytes()),
                int(7, 503),
                details(json!([{"@type": info, "reason": "MODEL_CAPACITY_EXHAUSTED",
                    "metadata": {"model": model}}])),
            ]
            .concat(),
        };
        let message = [bytes(3, &inner), int(5, 1)].concat();
        Some([int(1, 17), int(4, 3), bytes(24, &message)].concat())
    }
    pub fn metadata(&self) -> Vec<u8> {
        bytes(1, &int(1, self.at as u64))
    }
    /// Its line in the transcript. A stopped step has none (Check 4).
    pub fn line(&self) -> Option<Value> {
        let (kind, source) = match self.kind {
            14 => ("USER_INPUT", "USER_EXPLICIT"),
            15 => ("PLANNER_RESPONSE", "MODEL"),
            _ => return None,
        };
        let mut line = json!({"type": kind, "source": source, "status": "DONE", "step_index": self.index,
            "created_at": iso(self.at), "content": self.content, "input_tokens": 5});
        // The app names a model on an answer, never on a person's message.
        if self.kind == 15 {
            line["model"] = json!(GEMINI);
        }
        Some(line)
    }
}

/// One conversation as it is meant to be written.
#[derive(Debug, Clone)]
pub struct Talk {
    pub id: ConversationId,
    pub steps: Vec<Entry>,
    /// Columns written over the summary's own.
    pub over: Value,
    /// Fields of `raw_summary`: run status, not fully idle, reason, background tasks.
    pub summary: [Option<u64>; 4],
}
impl Talk {
    /// `None` is a turn that was answered.
    pub fn new(number: u32, turns: &[(f64, Option<Error>)]) -> Self {
        let mut one = Self {
            id: id(number),
            steps: Vec::new(),
            over: json!({}),
            summary: [Some(1), None, Some(4), None],
        };
        for (at, error) in turns {
            one.turn(*at, "Go on.", *error);
        }
        one
    }
    /// One that was answered and then stopped at a limit that comes back in an hour.
    pub fn stopped(number: u32) -> Self {
        let limit = Error::Limit(GEMINI, EVENING + 3600.0);
        Self::new(number, &[(EVENING - 900.0, None), (EVENING, Some(limit))])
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
        let index = self.steps.last().map_or(0, |step| step.index + 1);
        let (status, content) = (3, content.to_owned());
        self.steps.push(Entry {
            index,
            kind,
            status,
            at,
            content,
            error,
        });
    }
    pub fn raw_summary(&self) -> Vec<u8> {
        let fields = [5, 21, 28, 29].iter().zip(self.summary);
        fields
            .filter_map(|(field, value)| Some(int(*field, value?)))
            .flatten()
            .collect()
    }
    pub fn columns(&self) -> Value {
        let user = self.steps.iter().rev().find(|step| step.kind == 14);
        let user = user.map_or(0, |step| step.index as i64);
        let mut row = json!({"conversation_id": self.id.as_str(), "parent_conversation_id": "", "nesting_depth": 0,
            "status": "CASCADE_RUN_STATUS_IDLE", "step_count": self.steps.len(), "not_fully_idle": 0, "killed": 0,
            // Measured 2026-12-19: -1 while the newest user step is step 0.
            "last_user_input_step_index": if user == 0 { -1 } else { user },
            "last_modified_time": iso(self.steps.last().map_or(EVENING, |step| step.at)), "source": "",
            "title": "Sample", "workspace_uris": "[\"file:///d%3A/work/sample\"]"});
        for (name, value) in self.over.as_object().into_iter().flatten() {
            row[name.as_str()] = value.clone();
        }
        row
    }
    pub fn stop(&self) -> u64 {
        let mut errors = self.steps.iter().filter(|step| step.kind == 17);
        errors.next_back().expect("a stop").index
    }
    pub fn request(&self, now: f64) -> CheckRequest {
        CheckRequest {
            conversation: self.conversation(),
            stop: anchor(&self.id, self.stop()),
            not_older_than: Time::new(now).expect("time"),
        }
    }
    pub fn conversation(&self) -> Conversation {
        Conversation::new(scope(), self.id.clone()).expect("one product")
    }
}

pub fn id(number: u32) -> ConversationId {
    ConversationId::read(P, &format!("0a1b2c3d-0001-4000-8000-{number:012x}")).expect("an ID")
}
pub fn scope() -> Scope {
    Scope {
        surface: SurfaceId::lit("desktop"),
        root: RootId::standard(P),
    }
}
/// The name of a step as the part itself gives it for a marker's row, which is not how the reader gets it.
pub fn event(id: &ConversationId, step: u64) -> EventId {
    use app_antigravity::delivery::{marker_rows, parse_rows};
    let row = json!({"step_index": step, "type": "USER_INPUT", "source": "USER_EXPLICIT", "content": MARK});
    let parsed = parse_rows(&[Some(row)], true).expect("row");
    let rows = marker_rows(id.as_str(), MARK, &parsed).expect("rows");
    EventId::read(P, &rows[0].turn_id).expect("a UUID")
}
pub fn anchor(id: &ConversationId, step: u64) -> Anchor {
    Anchor {
        event: event(id, step),
        index: Sequence::new(step as i64).expect("a step"),
    }
}

/// A clock that stands still, and does not wait.
pub struct Still(pub f64);
impl Clock for Still {
    fn wall(&self) -> f64 {
        self.0
    }
    fn steady(&self) -> Duration {
        Duration::ZERO
    }
    fn sleep(&self, _: Duration) {}
}

const SUMMARIES: &str = "CREATE TABLE IF NOT EXISTS conversation_summaries (conversation_id TEXT PRIMARY KEY, title TEXT,
    parent_conversation_id TEXT, nesting_depth INTEGER, status TEXT, step_count INTEGER, last_user_input_step_index INTEGER,
    not_fully_idle INTEGER, killed INTEGER, workspace_uris TEXT, last_modified_time TEXT, source TEXT, raw_summary BLOB)";
const STEPS: &str =
    "CREATE TABLE IF NOT EXISTS steps (idx INTEGER PRIMARY KEY, step_type INTEGER, status INTEGER,
    has_subtrajectory INTEGER, error_details BLOB, step_payload BLOB, metadata BLOB)";

pub struct App {
    pub scene: Scene,
    pub clock: Still,
}
impl App {
    pub fn new(name: &str) -> Self {
        let app = Self {
            scene: Scene::new(name),
            clock: Still(NOW),
        };
        fs::create_dir_all(app.home().join("conversations")).expect("a folder");
        app.summaries().execute_batch(SUMMARIES).expect("a table");
        app.beat(NOW - 1.0);
        app
    }
    pub fn home(&self) -> PathBuf {
        self.scene.root.join(".gemini").join("antigravity")
    }
    pub fn desktop(&self) -> Desktop<'_> {
        let home = Home::open(&self.home()).expect("a home");
        Desktop::new(scope(), home, &self.clock).with_relay(self.scene.folders())
    }
    /// The heartbeat of a relay that runs, as the relay writes it.
    pub fn beat(&self, at: f64) {
        self.scene.folders();
        let beat = json!({"format": BEAT_FORMAT, "pid": 7, "started_at": EVENING - 60.0,
            "last_beat_at": at, "version": "1"});
        fs::write(self.scene.at("heartbeat.json"), beat.to_string()).expect("a heartbeat");
    }
    /// A connection that writes as the app does: rows stay in the log beside the file until somebody moves them.
    pub fn writer(path: PathBuf) -> Connection {
        let open = Connection::open(path).expect("a database");
        open.pragma_update(None, "journal_mode", "WAL")
            .expect("a log");
        open.pragma_update(None, "wal_autocheckpoint", 0)
            .expect("a log");
        open.busy_timeout(Duration::from_secs(20)).expect("a wait");
        open
    }
    pub fn summaries(&self) -> Connection {
        Self::writer(self.home().join("conversation_summaries.db"))
    }
    pub fn database(&self, id: &ConversationId) -> PathBuf {
        self.home().join("conversations").join(format!("{id}.db"))
    }
    pub fn steps(&self, id: &ConversationId) -> Connection {
        let open = Self::writer(self.database(id));
        open.execute_batch(STEPS).expect("a table");
        open
    }
    pub fn transcript(&self, id: &ConversationId) -> PathBuf {
        let logs = self
            .home()
            .join("brain")
            .join(id.as_str())
            .join(".system_generated")
            .join("logs");
        fs::create_dir_all(&logs).expect("a folder");
        logs.join("transcript_full.jsonl")
    }
    pub fn write(&self, talk: &Talk) {
        self.put_steps(&self.steps(&talk.id), &talk.steps);
        self.put_lines(talk, &talk.steps);
        self.put_summary(&self.summaries(), talk);
    }
    pub fn put_steps(&self, open: &Connection, steps: &[Entry]) {
        for step in steps {
            open.execute(
                "INSERT INTO steps (idx, step_type, status, step_payload, metadata) VALUES (?, ?, ?, ?, ?)",
                params![step.index as i64, step.kind as i64, step.status as i64, step.payload(), step.metadata()],
            )
            .expect("a step");
        }
    }
    pub fn put_lines(&self, talk: &Talk, steps: &[Entry]) {
        let lines: String = steps
            .iter()
            .filter_map(Entry::line)
            .map(|line| format!("{line}\n"))
            .collect();
        self.append(&talk.id, lines.as_bytes());
    }
    pub fn append(&self, id: &ConversationId, raw: &[u8]) {
        let path = self.transcript(id);
        let mut file = fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)
            .expect("a file");
        file.write_all(raw).expect("a line");
    }
    pub fn put_summary(&self, open: &Connection, talk: &Talk) {
        let row = talk.columns();
        let row = row.as_object().expect("columns");
        let names: Vec<&str> = row
            .keys()
            .map(String::as_str)
            .chain(["raw_summary"])
            .collect();
        let places = vec!["?"; names.len()].join(", ");
        let query = format!(
            "INSERT OR REPLACE INTO conversation_summaries ({}) VALUES ({places})",
            names.join(", ")
        );
        let mut values: Vec<rusqlite::types::Value> = row
            .values()
            .map(|value| match value {
                Value::Null => rusqlite::types::Value::Null,
                Value::Number(number) => number.as_i64().expect("a number").into(),
                Value::String(text) => text.clone().into(),
                other => panic!("{other}"),
            })
            .collect();
        values.push(talk.raw_summary().into());
        open.execute(&query, rusqlite::params_from_iter(values))
            .expect("a row");
    }
}
