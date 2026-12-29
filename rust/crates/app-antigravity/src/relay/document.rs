//! The protocol's documents: heartbeat, request and answer, and what makes each believable (`antigravity/relay.py`).
use super::{
    MAX_RECORD, MAX_REQUEST_AGE, MAX_TEXT, Meaning, Outcome, PROOF_LASTS, Refusal, STALE_AFTER,
    name,
};
use crate::{digest::is_digest, json_input, step_id::is_uuid, version_word};
use serde_json::{Map, Value, json};

/// The request's format tag. A relay from before consent was checked again at launch refuses it (`relay.REQUEST_FORMAT`).
pub const REQUEST_FORMAT: &str = "antigravity-auto-resume-relay-request-v2";
/// The answer's format tag (`relay.RESULT_FORMAT`).
pub const RESULT_FORMAT: &str = "antigravity-auto-resume-relay-result-v2";
/// The heartbeat's format tag (`relay.BEAT_FORMAT`).
pub const BEAT_FORMAT: &str = "antigravity-auto-resume-relay-heartbeat-v2";
/// The word a relay says it takes a message of the edition's own with (`relay.TAKES_RECORDS`).
pub const TAKES_RECORDS: &str = "record_claim";
/// A new watcher can publish outside the directory an older sidecar
/// drains unconditionally. Claims and answers stay shared across versions.
pub const ROUTED: &str = "requests_bound";
pub const LEGACY: &str = "requests";

/// A positive time in seconds (`relay._timestamp`), never a truth value. Whole numbers too large for a float to
/// hold exactly are refused: two of them could compare equal here and differ there.
pub(crate) fn timestamp(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .filter(|n| *n > 0.0 && *n < 9_007_199_254_740_992.0)
}
pub(crate) fn valid_time(value: f64) -> bool {
    value > 0.0 && value < 9_007_199_254_740_992.0
}

/// Read one bounded JSON object (`relay.read_json`). `None` for everything else.
pub fn read_object(raw: &[u8]) -> Option<Value> {
    if raw.len() > MAX_RECORD {
        return None;
    }
    json_input::parse(raw).filter(Value::is_object)
}

/// One run of the relay: its process and when it started. A relay started later is another one, even with the
/// same process number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Identity {
    pub pid: u64,
    pub started_at: f64,
}
impl Identity {
    /// The two-element list in a request or an answer (`relay._identity_shape`).
    pub fn read(value: &Value) -> Option<Self> {
        let [pid, started] = value.as_array()?.as_slice() else {
            return None;
        };
        Some(Self {
            pid: pid.as_u64().filter(|n| *n > 0)?,
            started_at: timestamp(started)?,
        })
    }
    fn json(self) -> Value {
        json!([self.pid, self.started_at])
    }
    fn valid(self) -> bool {
        self.pid > 0 && valid_time(self.started_at)
    }
}

/// The heartbeat file as the caller found it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BeatFile<'a> {
    /// There is none: no relay ever ran for this installation.
    Missing,
    /// It is there and could not be read.
    Unreadable,
    Read(&'a [u8]),
}
/// A heartbeat that is fresh now.
#[derive(Debug, Clone, PartialEq)]
pub struct Beat {
    pub identity: Identity,
    /// The version the relay runs, for a person to read. It decides nothing.
    pub version: Option<String>,
    /// Whether it takes a message of the edition's own (`relay.relay_takes`). One started before an update says no.
    pub takes_model: bool,
    pub takes_records: bool,
    pub drop_folder: &'static str,
}
/// Whether a relay runs (`relay.relay_status`).
#[derive(Debug, Clone, PartialEq)]
pub enum RelayStatus {
    Off,
    /// There is a heartbeat, and it says nothing about now: old, from the future, damaged or of another format.
    Stale,
    On(Beat),
}
impl RelayStatus {
    /// The reference's word.
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Stale => "stale",
            Self::On(_) => "on",
        }
    }
    /// The running relay's identity, if one is known to run.
    pub fn identity(&self) -> Option<Identity> {
        match self {
            Self::On(beat) => Some(beat.identity),
            _ => None,
        }
    }
    pub fn takes_model(&self) -> bool {
        matches!(self, Self::On(beat) if beat.takes_model)
    }
    /// Whether the relay that runs now takes a message of the edition's own (`relay.relay_takes`).
    pub fn takes_records(&self) -> bool {
        matches!(self, Self::On(beat) if beat.takes_records)
    }
}

/// Read the heartbeat at the moment `now` (`relay.relay_status`, `relay.relay_takes`).
pub fn relay_status(file: BeatFile<'_>, now: f64) -> RelayStatus {
    let raw = match file {
        BeatFile::Missing => return RelayStatus::Off,
        BeatFile::Unreadable => return RelayStatus::Stale,
        BeatFile::Read(raw) => raw,
    };
    let read = || {
        let row = read_object(raw)?;
        let beat = Beat {
            identity: Identity {
                pid: row["pid"].as_u64().filter(|n| *n > 0)?,
                started_at: timestamp(&row["started_at"])?,
            },
            version: version_word::read(&row["version"]),
            drop_folder: if row["takes"]
                .as_array()
                .is_some_and(|all| all.iter().any(|word| word.as_str() == Some(ROUTED)))
            {
                ROUTED
            } else {
                LEGACY
            },
            takes_model: row["takes"]
                .as_array()
                .is_some_and(|all| all.iter().any(|word| word.as_str() == Some("model"))),
            takes_records: row["takes"]
                .as_array()
                .is_some_and(|all| all.iter().any(|word| word.as_str() == Some(TAKES_RECORDS))),
        };
        let last = timestamp(&row["last_beat_at"])?;
        (row["format"].as_str() == Some(BEAT_FORMAT)
            && beat.identity.started_at <= last
            && last <= now
            && now <= last + STALE_AFTER)
            .then_some(beat)
    };
    read().map_or(RelayStatus::Stale, RelayStatus::On)
}

/// The heartbeat a relay writes (`Relay.beat`).
pub fn beat_document(own: Identity, now: f64, version: &str) -> Option<Value> {
    (own.valid() && valid_time(now)).then(|| {
        json!({"format": BEAT_FORMAT, "pid": own.pid, "started_at": own.started_at, "last_beat_at": now,
               "version": version, "takes": [TAKES_RECORDS, ROUTED, "model"]})
    })
}
/// Whether this relay may write its heartbeat over the one that is there (`Relay.beat`): the app it belongs to
/// must be known to live, and a relay started later keeps the file while it is running.
///
/// The reference asks no more than that, and a heartbeat written while the clock was ahead then silences every later
/// relay until the clock has caught up. A heartbeat that `relay_status` calls stale is no barrier here. A newer relay
/// that only slept takes the file back with its next heartbeat, and until then the older one finds its own in it.
pub fn may_beat(
    found: Option<&[u8]>,
    own_started_at: f64,
    app_alive: Option<bool>,
    now: f64,
) -> bool {
    app_alive == Some(true)
        && valid_time(now)
        && !found
            .and_then(|raw| relay_status(BeatFile::Read(raw), now).identity())
            .is_some_and(|other| other.started_at > own_started_at)
}

/// The durable reservation of a message of the edition's own, which has no row in the core's table.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordClaim {
    pub record_id: String,
    pub claimed_at: f64,
}
impl RecordClaim {
    fn read(value: &Value, created_at: f64) -> Option<Self> {
        let row = value.as_object().filter(|row| row.len() == 2)?;
        Some(Self {
            record_id: row
                .get("record_id")?
                .as_str()
                .filter(|id| is_digest(id))?
                .to_owned(),
            claimed_at: timestamp(row.get("claimed_at")?).filter(|at| *at <= created_at)?,
        })
    }
}

/// Whether the text could be read as empty by Python's `str.strip`, which also drops the four separators.
fn blank(text: &str) -> bool {
    text.chars()
        .all(|c| c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c))
}
/// Why a conversation and a text may not be put on `agentapi`'s command line (`relay._payload_problem`). The
/// command has no end-of-options mark, so a text that begins with a dash could be read as an option.
pub fn payload_problem(conversation: &str, text: &str) -> Option<Refusal> {
    if !is_uuid(conversation) {
        Some(Refusal::ConversationId)
    } else if text.chars().take(MAX_TEXT + 1).count() > MAX_TEXT
        || blank(text)
        || text.starts_with('-')
        || text.contains('\0')
    {
        Some(Refusal::Text)
    } else {
        None
    }
}

/// One request, complete and well formed. It is neither copied nor changed: one drop, one handling.
#[derive(Debug, PartialEq)]
pub struct Request {
    pub(super) id: String,
    pub(super) conversation: String,
    pub(super) text: String,
    pub(super) model: Option<String>,
    pub(super) relay: Identity,
    pub(super) home_key: String,
    pub(super) created_at: f64,
    pub(super) expires_at: f64,
    pub(super) record_claim: Option<RecordClaim>,
}
impl Request {
    /// The request's ID.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The exact conversation it is for.
    pub fn conversation(&self) -> &str {
        &self.conversation
    }
    /// The message, word for word.
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }
    /// The one relay run that may take it.
    pub fn relay(&self) -> Identity {
        self.relay
    }
    /// When it was written.
    pub fn created_at(&self) -> f64 {
        self.created_at
    }
    /// From this moment on it is never sent.
    pub fn expires_at(&self) -> f64 {
        self.expires_at
    }
    /// The reservation of a message of the edition's own, where it is one.
    pub fn record_claim(&self) -> Option<&RecordClaim> {
        self.record_claim.as_ref()
    }

    /// Read a request the relay has taken, in the reference's order (`relay.request_problem`, up to the payload).
    /// `raw` is `None` where the file could not be read.
    pub fn read(raw: Option<&[u8]>, id: &str, now: f64) -> Result<Self, Outcome> {
        let row = raw.and_then(read_object).unwrap_or(Value::Null);
        Self::from_row(&row, id, now)
    }
    pub(super) fn from_row(row: &Value, id: &str, now: f64) -> Result<Self, Outcome> {
        let refused = |why| Err(Outcome::Refused(why));
        if row["format"].as_str() != Some(REQUEST_FORMAT) {
            return refused(Refusal::Format);
        }
        if !name::is_request_id(id) || row["request_id"].as_str() != Some(id) {
            return refused(Refusal::RequestId);
        }
        let home = row["target_home_key"].as_str().filter(|key| is_digest(key));
        let (Some(relay), Some(home)) = (Identity::read(&row["relay_identity"]), home) else {
            return refused(Refusal::Unbound);
        };
        let times = timestamp(&row["created_at"]).zip(timestamp(&row["expires_at"]));
        let Some((created_at, expires_at)) =
            times.filter(|(from, to)| from <= to && *to <= from + MAX_REQUEST_AGE)
        else {
            return refused(Refusal::Timestamp);
        };
        let claim = &row["record_claim"];
        let record_claim = RecordClaim::read(claim, created_at);
        if !claim.is_null() && record_claim.is_none() {
            return refused(Refusal::Consent);
        }
        if !now.is_finite() || created_at > now {
            return refused(Refusal::Timestamp);
        }
        if now >= expires_at {
            return Err(Outcome::Expired);
        }
        let conversation = row["conversation_id"].as_str().unwrap_or_default();
        let text = row["text"].as_str().unwrap_or_default();
        if let Some(why) = payload_problem(conversation, text) {
            return refused(why);
        }
        let model = match row.get("model") {
            None => None,
            Some(Value::String(id))
                if record_claim.is_none()
                    && crate::models::prefix(id) != crate::errors::Pool::Unknown =>
            {
                Some(id.clone())
            }
            _ => return refused(Refusal::Model),
        };
        Ok(Self {
            model,
            id: id.to_owned(),
            conversation: conversation.to_owned(),
            text: text.to_owned(),
            relay,
            home_key: home.to_owned(),
            created_at,
            expires_at,
            record_claim,
        })
    }

    /// The document the watcher writes (`relay.request_send`).
    pub fn document(&self) -> Value {
        let mut row = json!({"format": REQUEST_FORMAT, "request_id": self.id, "conversation_id": self.conversation,
                             "text": self.text});
        if let Some(model) = &self.model {
            row["model"] = json!(model);
        }
        if let Some(claim) = &self.record_claim {
            row["record_claim"] =
                json!({"record_id": claim.record_id, "claimed_at": claim.claimed_at});
        }
        row["relay_identity"] = self.relay.json();
        row["target_home_key"] = json!(self.home_key);
        row["created_at"] = json!(self.created_at);
        row["expires_at"] = json!(self.expires_at);
        row
    }

    /// Read an answer to exactly this request (`relay.request_send`). `None` for one that is missing, damaged, of
    /// another relay run, folder or time: the watcher goes on waiting, and its end stays unclear.
    ///
    /// An answer that no child was started is `Unanswered` once it was given later than `PROOF_LASTS` after the request:
    /// a relay that takes a second copy after an hour finds no marker, says `expired`, and writes that over the answer
    /// to the first. The reference believes it.
    pub fn read_answer(&self, raw: &[u8]) -> Option<Outcome> {
        let row = read_object(raw)?;
        let finished_at = timestamp(&row["finished_at"])?;
        let outcome = (row["format"].as_str() == Some(RESULT_FORMAT)
            && row["request_id"].as_str() == Some(&self.id)
            && Identity::read(&row["relay_identity"]) == Some(self.relay)
            && row["target_home_key"].as_str() == Some(&self.home_key)
            && finished_at >= self.created_at)
            .then(|| row["outcome"].as_str().and_then(Outcome::from_receipt))??;
        let too_late = finished_at - self.created_at > PROOF_LASTS;
        Some(if too_late && outcome.meaning() == Meaning::NotStarted {
            Outcome::Unanswered
        } else {
            outcome
        })
    }
}

/// Who an answer goes back to: the request's ID and whatever of its binding could be read, so that a refused
/// request is answered to the watcher that wrote it (`Relay.handle`).
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub(super) id: String,
    pub(super) relay: Option<Identity>,
    pub(super) home_key: Option<String>,
}
impl Reply {
    pub(super) fn of(id: &str, row: &Value) -> Self {
        Self {
            id: id.to_owned(),
            relay: Identity::read(&row["relay_identity"]),
            home_key: row["target_home_key"]
                .as_str()
                .filter(|key| is_digest(key))
                .map(str::to_owned),
        }
    }
    /// The line for the relay's own log: codes and times, never the conversation or the text.
    pub fn log_row(&self, outcome: Outcome, finished_at: f64) -> Value {
        json!({"format": RESULT_FORMAT, "request_id": self.id, "outcome": outcome.text(), "finished_at": finished_at})
    }
    /// The answer's document.
    pub fn document(&self, outcome: Outcome, finished_at: f64) -> Value {
        let mut row = self.log_row(outcome, finished_at);
        let mut more = Map::new();
        if let Some(relay) = self.relay {
            more.insert("relay_identity".to_owned(), relay.json());
        }
        if let Some(key) = &self.home_key {
            more.insert("target_home_key".to_owned(), json!(key));
        }
        if let Some(row) = row.as_object_mut() {
            row.extend(more);
        }
        row
    }
}
