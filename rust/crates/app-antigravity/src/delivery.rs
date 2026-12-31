//! Parsed transcript rows and unique marker evidence (`transcript.py`, `delivery.py`, `source.py`).
use crate::{
    errors::{Pool, pool_for_model},
    quota, step_id,
    steps::Step,
    time,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const PREFIX: &str = "[antigravity-auto-resume:";
const MAX_BYTES: usize = 32 * 1024 * 1024;

/// Exact historical marker syntax (`domain.ids.is_marker`).
pub fn is_marker(s: &str) -> bool {
    s.strip_prefix(PREFIX)
        .and_then(|s| s.strip_suffix(']'))
        .is_some_and(|b| {
            matches!(b.len(), 16 | 64)
                && b.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        })
}

/// Find valid marker copies in appearance order (`domain.ids.find_markers`).
pub fn find_markers(text: &str) -> Option<Vec<String>> {
    (text.len() <= MAX_BYTES).then(|| marker_matches(text).map(str::to_owned).collect())
}

pub(crate) fn marker_matches(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices(PREFIX).filter_map(move |(start, _)| {
        [16, 64]
            .into_iter()
            .filter_map(|len| text.get(start..start + PREFIX.len() + len + 1))
            .find(|marker| is_marker(marker))
    })
}

fn truth(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A compact row with truncated fields cannot provide request proof (`transcript.can_trust_compact_row`).
pub fn can_trust_compact_row(row: &Value) -> bool {
    row.is_object() && !truth(&row["truncated_fields"])
}

/// Only explicit user request content, excluding app-added metadata, proves delivery (`transcript._user_markers`).
pub fn user_markers(row: &Value) -> Option<Vec<String>> {
    user_marker_content(row).map_or_else(|| Some(Vec::new()), find_markers)
}

pub(crate) fn user_marker_content(row: &Value) -> Option<&str> {
    if row["source"].as_str() != Some("USER_EXPLICIT") || !can_trust_compact_row(row) {
        return None;
    }
    let content = row["content"].as_str()?;
    if let Some(wrapped) = content.strip_prefix("<USER_REQUEST>\n") {
        wrapped
            .split_once("\n</USER_REQUEST>")
            .map(|(body, _)| body)
    } else {
        Some(content)
    }
}

/// Parse a recorded numeric or ISO epoch (`transcript._parse_iso_epoch`).
pub fn parse_iso_epoch(v: &Value) -> Option<f64> {
    if let Some(n) = v.as_f64() {
        return n.is_finite().then_some(n);
    }
    let text = v.as_str()?.trim();
    if text.len() > 128 {
        return None;
    }
    let normalized = text.replace(' ', "T");
    quota::epoch(&normalized)
        .or_else(|| time::utc(&format!("{normalized}Z")))
        .or_else(|| {
            if normalized.len() == 10 {
                time::utc(&format!("{normalized}T00:00:00Z"))
            } else {
                None
            }
        })
}

/// User row facts from `read_transcript_full`; content is discarded after marker extraction.
#[derive(Debug, Clone, PartialEq)]
pub struct UserInput {
    pub step_index: Option<u64>,
    pub created_at: Option<RecordedTime>,
    pub created_at_epoch: Option<f64>,
    pub source: Option<String>,
    pub content_complete: bool,
    pub status: Option<String>,
    pub markers: Vec<String>,
}
/// Original scalar timestamp carried by a transcript row (`read_transcript_full`).
#[derive(Debug, Clone, PartialEq)]
pub enum RecordedTime {
    Text(String),
    Epoch(f64),
}

fn recorded_time(value: &Value) -> Option<RecordedTime> {
    if let Some(text) = value.as_str() {
        Some(RecordedTime::Text(text.to_owned()))
    } else {
        value
            .as_f64()
            .filter(|n| n.is_finite())
            .map(RecordedTime::Epoch)
    }
}
/// Native turn types retained by the transcript reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnType {
    UserInput,
    PlannerResponse,
}
/// A user or planner row (`read_transcript_full`).
#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub model: Option<String>,
    pub kind: TurnType,
    pub step_index: Option<u64>,
    pub created_at: Option<RecordedTime>,
    pub created_at_epoch: Option<f64>,
    pub status: Option<String>,
    pub markers: Vec<String>,
}
/// Error-bearing row (`read_transcript_full`), including the app's explicit error text if present.
#[derive(Debug, Clone, PartialEq)]
pub struct ErrorLine {
    pub step_index: Option<u64>,
    pub created_at: Option<RecordedTime>,
    pub created_at_epoch: Option<f64>,
    pub model: Option<String>,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub error: Option<String>,
}
/// Full transcript facts; `complete` requires an ordered snapshot (`read_transcript_full`).
#[derive(Debug, PartialEq)]
pub struct Transcript {
    pub complete: bool,
    /// Whether a person edited or retried an earlier message, so that later rows replaced turns above them.
    pub rewound: bool,
    pub users: Vec<UserInput>,
    pub turns: Vec<Turn>,
    pub errors: Vec<ErrorLine>,
    pub markers: Vec<String>,
    pub last_step_index: Option<u64>,
    pub token_total: Option<u64>,
    pub conversation_model: Option<String>,
    pub conversation_pool: Pool,
}

/// Extract row facts from a bounded parsed transcript; `None` rows mean malformed lines and `stable` is snapshot evidence.
///
/// An edited or retried message is written again at its own step number, below the turns it replaces, and the new turns
/// go on from there. What they replace is dropped, but for the tokens it used and the markers it showed: those stay in
/// `markers`, so nothing is sent twice, and prove no delivery. Any other step out of order leaves the rows incomplete.
pub fn parse_rows(rows: &[Option<Value>], stable: bool) -> Option<Transcript> {
    if rows.len() > MAX_BYTES / 2 {
        return None;
    }
    let mut out = Transcript {
        complete: false,
        rewound: false,
        users: Vec::new(),
        turns: Vec::new(),
        errors: Vec::new(),
        markers: Vec::new(),
        last_step_index: None,
        token_total: None,
        conversation_model: None,
        conversation_pool: Pool::Unknown,
    };
    let mut ordered = true;
    let mut models: Vec<(Option<u64>, &str)> = Vec::new();
    let mut replaced = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut taken = 0usize;
    let mut retained = 0usize;
    for row in rows {
        let Some(row) = row.as_ref().filter(|v| v.is_object()) else {
            ordered = false;
            continue;
        };
        let index = row["step_index"].as_u64();
        let mut replaces = false;
        if index > out.last_step_index {
            out.last_step_index = index;
        } else {
            // Every list is in step order as long as `ordered` holds.
            let from = out.users.partition_point(|user| user.step_index < index);
            replaces = ordered
                && index.is_some()
                && row["type"].as_str() == Some("USER_INPUT")
                && row["source"].as_str() == Some("USER_EXPLICIT")
                && out
                    .users
                    .get(from)
                    .is_some_and(|user| user.step_index == index);
            if replaces {
                replaced.extend(out.users.drain(from..).flat_map(|user| user.markers));
                out.turns
                    .truncate(out.turns.partition_point(|turn| turn.step_index < index));
                out.errors
                    .truncate(out.errors.partition_point(|error| error.step_index < index));
                models.truncate(models.partition_point(|(at, _)| *at < index));
                out.conversation_model = models.last().and_then(|(_, model)| kept_model(model));
                out.last_step_index = index;
                out.rewound = true;
            } else {
                ordered = false;
            }
        }
        for field in ["input_tokens", "output_tokens", "cache_read_tokens"] {
            if let Some(n) = row[field].as_u64() {
                out.token_total = Some(out.token_total.unwrap_or(0).checked_add(n)?);
            }
        }
        for field in [
            "model",
            "content",
            "source",
            "status",
            "type",
            "created_at",
            "error",
        ] {
            if let Some(s) = row[field].as_str() {
                taken = taken.checked_add(s.len())?;
            }
        }
        if taken > MAX_BYTES {
            return None;
        }
        let model = row["model"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(model) = model {
            out.conversation_model = kept_model(model);
            models.push((index, model));
        }
        retained = retained.checked_add(crate::delivery_budget::retained_cost(
            row,
            out.conversation_model.as_deref(),
        )?)?;
        let model_size = out.conversation_model.as_ref().map_or(0, String::len);
        if retained.checked_add(model_size)? > MAX_BYTES {
            return None;
        }
        let status = row["status"].as_str().map(str::to_owned);
        let kind = row["type"].as_str();
        let created_at_epoch = parse_iso_epoch(&row["created_at"]);
        let created_at = recorded_time(&row["created_at"]);
        if kind == Some("USER_INPUT") {
            let markers = user_markers(row)?;
            if replaces {
                replaced.extend(markers.iter().cloned());
            }
            let trust = can_trust_compact_row(row);
            if trust && let Some(content) = row["content"].as_str() {
                for m in marker_matches(content) {
                    if !seen.contains(m) {
                        retained = retained
                            .checked_add(crate::delivery_budget::aggregate_marker_cost(m))?;
                        if retained.checked_add(model_size)? > MAX_BYTES {
                            return None;
                        }
                        seen.insert(m.to_owned());
                        out.markers.push(m.to_owned());
                    }
                }
            }
            out.users.push(UserInput {
                step_index: index,
                created_at: created_at.clone(),
                created_at_epoch,
                source: row["source"].as_str().map(str::to_owned),
                content_complete: trust
                    && row["content"]
                        .as_str()
                        .is_some_and(|s| !crate::text::strip(s).is_empty()),
                status: status.clone(),
                markers: markers.clone(),
            });
            out.turns.push(Turn {
                model: None,
                kind: TurnType::UserInput,
                step_index: index,
                created_at: created_at.clone(),
                created_at_epoch,
                status: status.clone(),
                markers,
            });
        } else if kind == Some("PLANNER_RESPONSE") {
            out.turns.push(Turn {
                model: model
                    .filter(|v| crate::errors::model_length_valid(v))
                    .map(str::to_owned),
                kind: TurnType::PlannerResponse,
                step_index: index,
                created_at: created_at.clone(),
                created_at_epoch,
                status: status.clone(),
                markers: Vec::new(),
            });
        }
        if kind == Some("ERROR_MESSAGE") || status.as_deref() == Some("ERROR") {
            out.errors.push(ErrorLine {
                step_index: index,
                created_at,
                created_at_epoch,
                model: out.conversation_model.clone(),
                kind: kind.map(str::to_owned),
                status,
                error: row["error"].as_str().map(str::to_owned),
            });
        }
    }
    if !replaced.is_empty() {
        let users = out.users.iter_mut().map(|user| &mut user.markers);
        for markers in users.chain(out.turns.iter_mut().map(|turn| &mut turn.markers)) {
            markers.retain(|marker| !replaced.contains(marker));
        }
    }
    out.complete = stable && ordered;
    out.conversation_pool = pool_for_model(out.conversation_model.as_deref());
    Some(out)
}

fn kept_model(model: &str) -> Option<String> {
    crate::errors::model_length_valid(model).then(|| model.to_owned())
}

/// Delivery requires precisely one marker in a complete user request after the failed step (`check_marker_in_transcript`).
pub fn check_marker_in_transcript(parsed: &Transcript, marker: &str, after: i64) -> Option<bool> {
    if !parsed.complete || !is_marker(marker) {
        return None;
    }
    let mut hits = parsed.users.iter().flat_map(|u| {
        u.markers
            .iter()
            .filter(move |m| m.as_str() == marker)
            .map(move |_| u.step_index)
    });
    match hits.next() {
        None => Some(false),
        Some(Some(i)) if hits.next().is_none() => Some(i64::try_from(i).ok()? > after),
        _ => None,
    }
}

/// Reason supplied by `delivery.confirm_live_delivery` when the marker observation is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeliveryReason {
    MarkerInTranscript,
    MarkerNotInTranscript,
}
impl DeliveryReason {
    /// Reference reason word.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MarkerInTranscript => "marker_in_transcript",
            Self::MarkerNotInTranscript => "marker_not_in_transcript",
        }
    }
}

/// The observed marker evidence (`delivery.confirm_live_delivery`); unknown cannot prove an unsent message.
#[derive(Debug, PartialEq, Eq)]
pub struct DeliveryConfirmation {
    pub confirmed: Option<bool>,
    pub marker_seen: Option<bool>,
    pub reason: Option<DeliveryReason>,
}

/// Report the observed unique marker after the failed step (`delivery.confirm_live_delivery`).
/// This proves arrival only. `delivery_rows` supplies the independent intervening-user-work evidence.
pub fn confirm_live_delivery(
    parsed: &Transcript,
    marker: &str,
    after: i64,
) -> DeliveryConfirmation {
    let seen = check_marker_in_transcript(parsed, marker, after);
    DeliveryConfirmation {
        confirmed: seen,
        marker_seen: seen,
        reason: seen.map(|b| {
            if b {
                DeliveryReason::MarkerInTranscript
            } else {
                DeliveryReason::MarkerNotInTranscript
            }
        }),
    }
}

/// User inputs after a step; ambiguous or incomplete content leaves that index unknown (`delivery.user_input_after`).
pub fn user_input_after(
    parsed: &Transcript,
    after: i64,
) -> Option<BTreeMap<u64, Option<&UserInput>>> {
    if !parsed.complete {
        return None;
    }
    let mut users = BTreeMap::new();
    for row in &parsed.users {
        if let Some(i) = row.step_index
            && i64::try_from(i).ok()? > after
        {
            let clear = row.content_complete && !users.contains_key(&i);
            users.insert(i, clear.then_some(row));
        }
    }
    Some(users)
}

/// Turn outcome within a user step's slice (`source._slice_status`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStatus {
    Failed,
    InProgress,
    Completed,
    Unknown,
}
/// Source marker observation with legacy deterministic turn ID (`source._marker_rows`).
#[derive(Debug, PartialEq, Eq)]
pub struct MarkerRow {
    pub turn_id: String,
    pub ordinal: u64,
    pub status: TurnStatus,
    pub first_unset: bool,
    pub starts_turn: bool,
    pub client_id: Option<String>,
    pub before_user_work: Option<bool>,
}

pub fn slice_status(parsed: &Transcript, index: u64) -> TurnStatus {
    let next = parsed
        .users
        .iter()
        .filter_map(|u| u.step_index)
        .filter(|i| *i > index)
        .min();
    let within = |i: u64| i >= index && next.is_none_or(|n| i < n);
    let planners: Vec<_> = parsed
        .turns
        .iter()
        .filter(|t| t.kind == TurnType::PlannerResponse && t.step_index.is_some_and(within))
        .collect();
    let max_planner = planners.iter().filter_map(|t| t.step_index).max();
    let max_error = parsed
        .errors
        .iter()
        .filter_map(|e| e.step_index)
        .filter(|i| within(*i))
        .max();
    if max_error.is_some() && max_error >= max_planner {
        TurnStatus::Failed
    } else if planners.iter().any(|t| t.status.is_none()) {
        TurnStatus::Unknown
    } else if planners.is_empty()
        || planners
            .iter()
            .any(|t| t.status.as_deref() == Some("RUNNING"))
    {
        TurnStatus::InProgress
    } else if planners.iter().all(|t| t.status.as_deref() == Some("DONE")) {
        TurnStatus::Completed
    } else {
        TurnStatus::Unknown
    }
}

/// Return every marker occurrence so duplicates cannot be hidden (`source._marker_rows`).
pub fn marker_rows(thread: &str, marker: &str, parsed: &Transcript) -> Option<Vec<MarkerRow>> {
    if !parsed.complete || !step_id::is_uuid(thread) || !is_marker(marker) {
        return None;
    }
    let mut found = Vec::new();
    for user in &parsed.users {
        for _ in user.markers.iter().filter(|m| m.as_str() == marker) {
            let ordinal = user.step_index?;
            found.push(MarkerRow {
                turn_id: step_id::step_turn_id(thread, ordinal)?,
                ordinal,
                status: slice_status(parsed, ordinal),
                first_unset: false,
                starts_turn: true,
                client_id: None,
                before_user_work: None,
            });
        }
    }
    Some(found)
}

/// Reconcile a unique marker with database user order (`source.delivery_rows`).
pub fn delivery_rows(
    thread: &str,
    marker: &str,
    parsed: &Transcript,
    steps: &[Step],
    after: i64,
) -> Option<Vec<MarkerRow>> {
    let mut found = marker_rows(thread, marker, parsed)?;
    if let [hit] = found.as_mut_slice()
        && i64::try_from(hit.ordinal).ok()? > after
    {
        let within = |i: u64| i64::try_from(i).is_ok_and(|i| i > after) && i <= hit.ordinal;
        let indexed: Vec<_> = steps
            .iter()
            .filter(|s| s.step_type == 14 && within(s.index))
            .map(|s| s.index)
            .collect();
        let users: Vec<_> = parsed
            .users
            .iter()
            .filter_map(|u| u.step_index)
            .filter(|i| within(*i))
            .collect();
        if indexed != users {
            return None;
        }
        hit.before_user_work = Some(users.len() > 1);
    }
    Some(found)
}
