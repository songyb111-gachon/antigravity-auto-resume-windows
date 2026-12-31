//! Record bytes belong to the product. Keep the old names, key, marker grammar,
//! column order and first failing check even when the caller only wants one field.
//! Selecting a codec is explicit. Schema 5 alone cannot identify a product.

use car_machine::app::ids::ProductId;
use car_machine::domain::states::RecordState;
use car_machine::json::Value;

use crate::columns::{NEEDS_RECOVERY_TURN, POOL_COLUMNS, SCHEMA_5_COLUMNS, v4_record_columns};
use crate::errors::{Error, Kind, Result};
use crate::machine::has;
use crate::machine::ids;
use crate::machine::policy::USAGE_LIMIT;
use crate::machine::vocab::{
    CATEGORIES, CLAIMED, HOLDS, IN_FLIGHT, OBSERVING, STATES, TURN_STATUSES, WITHDRAW_REASONS,
};
use crate::records::Register;
use crate::validate::{choice, flag, integer, is_home_key, short_text, timestamp, uuid};
use crate::value::{Row, get, int, is_in, py_eq, set, set_lit, string, text, text_of};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProductCodec {
    Codex,
    Grok,
    Claude,
    Antigravity,
}

impl ProductCodec {
    /// The layout this build writes, by the `id` of its table of names. An id nobody knows does not compile.
    pub const THIS: Self = match include!("../../car-brand/src/product.in").id.as_bytes() {
        b"codex" => Self::Codex,
        b"antigravity" => Self::Antigravity,
        b"grok" => Self::Grok,
        b"claude" => Self::Claude,
        _ => panic!("the table of names has an id no product's records belong to"),
    };

    /// The reservation index has its own version. These are the record layouts.
    pub const fn layout(self) -> i64 {
        if matches!(self, Self::Antigravity) {
            6
        } else {
            5
        }
    }

    pub fn columns(self) -> Vec<&'static str> {
        let mut columns = v4_record_columns();
        columns.extend(
            SCHEMA_5_COLUMNS
                .iter()
                .filter(|(table, ..)| *table == "interruptions")
                .map(|(_, name, _)| *name),
        );
        if self == Self::Antigravity {
            columns.extend(POOL_COLUMNS.iter().map(|(name, _)| *name));
        }
        columns
    }

    fn owns_marker(self, key: &str, marker: Option<&str>) -> bool {
        // The product built here is known by the marker of its own table, a made-up name included.
        let prefix = match self {
            Self::Codex if Self::THIS == Self::Codex => {
                return ids::record_markers(key)
                    .iter()
                    .any(|own| marker == Some(own.as_str()));
            }
            Self::Codex => ProductId::Codex.marker_prefix(),
            Self::Grok => ProductId::Grok.marker_prefix(),
            Self::Claude => ProductId::Claude.marker_prefix(),
            Self::Antigravity => ProductId::Antigravity.marker_prefix(),
        };
        let body = marker
            .and_then(|m| m.strip_prefix(prefix))
            .and_then(|m| m.strip_suffix(']'));
        body == Some(key) || (ids::is_digest_text(key) && body == key.get(..16))
    }

    /// Keep the original input for an INSERT. In particular a stored key is never
    /// calculated again, even for a legacy id that is shorter than a digest.
    pub fn encode(self, row: Row) -> Result<(Row, Vec<Value>)> {
        let row = self.decode(row)?;
        let values = self
            .columns()
            .iter()
            .map(|name| get(&row, name).clone())
            .collect();
        Ok((row, values))
    }

    /// `_validated_record(row)`: the whole record checked, its six flags made bools.
    pub fn decode(self, mut row: Row) -> Result<Row> {
        let columns = self.columns();
        if row.len() != columns.len() || !columns.iter().all(|name| row.contains_key(*name)) {
            return Err(Error::Store(
                Kind::RecordSchemaMismatch,
                "Invalid record schema".into(),
            ));
        }
        let key = get(&row, "interruption_id").clone();
        if !ids::is_interruption_id(&key, true) {
            return Err(Error::store("Invalid interruption_id"));
        }
        uuid(get(&row, "thread_id"), "thread_id")?;
        uuid(get(&row, "turn_id"), "turn_id")?;
        for field in [
            "completed_at",
            "detected_at",
            "next_retry_at",
            "chain_first_detected_at",
            "usage_unavailable_seconds",
        ] {
            timestamp(get(&row, field), field, false)?;
        }
        for field in [
            "started_at",
            "reset_at",
            "resumed_at",
            "submitted_at",
            "withdrawn_at",
            "turn_started_at",
            "outcome_at",
            "first_queued_at",
            "last_claim_at",
            "usage_probe_at",
            "gate_eval_at",
            "history_hidden_at",
            "not_before",
            "objection_at",
            "objection_until",
        ] {
            timestamp(get(&row, field), field, true)?;
        }
        for field in [
            "ordinal",
            "retry_count",
            "attempt_count",
            "recovery_attempts",
            "no_progress_count",
            "withdraw_failures",
            "chain_continuations",
            "budget_resets",
            "retry_now_count",
        ] {
            integer(get(&row, field), field)?;
        }
        if !is_in(get(&row, "category"), CATEGORIES) {
            return Err(Error::store("Invalid failure category"));
        }
        for field in [
            "uncertain",
            "cancel_requested",
            "user_joined",
            "after_user_work",
            "legacy",
            "withdraw_deleted",
        ] {
            let on = flag(get(&row, field), field)?;
            set(&mut row, field, Value::Bool(on));
        }
        short_text(get(&row, "limit_type"), "limit_type", 160, true)?;
        short_text(get(&row, "last_error"), "last_error", 240, true)?;
        short_text(get(&row, "gate_eval"), "gate_eval", 4000, true)?;
        if !is_in(get(&row, "state"), STATES) {
            return Err(Error::store("Unknown record state"));
        }
        let key = text(&key).ok_or_else(|| Error::store("Invalid interruption_id"))?;
        let marker = get(&row, "marker");
        if !self.owns_marker(key, text(marker)) {
            return Err(Error::store("Invalid record marker"));
        }
        choice(get(&row, "hold"), "hold", HOLDS)?;
        let task_print = get(&row, "task_print");
        if !matches!(task_print, Value::Null) && !ids::is_digest(task_print) {
            return Err(Error::store("Invalid task_print"));
        }
        let tokens = get(&row, "context_tokens");
        if !matches!(tokens, Value::Null) && integer(tokens, "context_tokens")? > 1 << 53 {
            return Err(Error::store("Invalid context_tokens"));
        }
        for field in ["queue_id", "recovery_turn_id"] {
            if !matches!(get(&row, field), Value::Null) {
                uuid(get(&row, field), field)?;
            }
        }
        let client = get(&row, "recovery_client_id");
        if !matches!(client, Value::Null) && !ids::is_client_id(client) {
            return Err(Error::store("Invalid recovery_client_id"));
        }
        choice(
            get(&row, "recovery_turn_status"),
            "recovery_turn_status",
            TURN_STATUSES,
        )?;
        choice(
            get(&row, "withdraw_reason"),
            "withdraw_reason",
            WITHDRAW_REASONS,
        )?;
        if !is_home_key(get(&row, "home_key")) {
            return Err(Error::store("Invalid home_key"));
        }
        if self == Self::Antigravity {
            for (field, _) in POOL_COLUMNS {
                if !is_in(get(&row, field), &["", "gemini", "claude_gpt", "unknown"]) {
                    return Err(Error::store(format!("Invalid {field}")));
                }
            }
        }
        let parent = get(&row, "parent_interruption_id");
        if !matches!(parent, Value::Null) && !ids::is_interruption_id(parent, true) {
            return Err(Error::store("Invalid parent_interruption_id"));
        }
        if !ids::is_interruption_id(get(&row, "chain_origin_id"), true) {
            return Err(Error::store("Invalid chain_origin_id"));
        }
        let state = text_of(&row, "state").ok_or_else(|| Error::store("Unknown record state"))?;
        if (has(CLAIMED, state) || has(IN_FLIGHT, state) || has(OBSERVING, state))
            && matches!(get(&row, "submitted_at"), Value::Null)
        {
            return Err(Error::store("Missing submission timestamp"));
        }
        if has(NEEDS_RECOVERY_TURN, state) && matches!(get(&row, "recovery_turn_id"), Value::Null) {
            return Err(Error::store("Missing recovery turn"));
        }
        if state == "withdrawn_unconfirmed"
            && (matches!(get(&row, "withdraw_reason"), Value::Null)
                || matches!(get(&row, "withdrawn_at"), Value::Null))
        {
            return Err(Error::store("Missing withdrawal details"));
        }
        Ok(row)
    }
}

const REQUIRED: &[&str] = &[
    "thread_id",
    "turn_id",
    "completed_at",
    "started_at",
    "ordinal",
    "interruption_id",
    "reset_at",
    "limit_type",
    "uncertain",
];

/// New detections and dispatch are wired only for Codex. The other layouts
/// are readers for old rows and confer no right to send.
pub(crate) struct Codex;

impl Codex {
    pub(crate) fn same_failure(existing: &Row, row: &Row) -> bool {
        [
            "thread_id",
            "turn_id",
            "completed_at",
            "started_at",
            "ordinal",
        ]
        .iter()
        .all(|name| py_eq(get(existing, name), get(row, name)))
    }

    pub(crate) fn full_marker(key: &str) -> Value {
        string(&ids::marker(key))
    }

    pub(crate) fn detection(record: &Row, now: f64, options: &Register) -> Result<Row> {
        let keys_ok = REQUIRED.iter().all(|name| record.contains_key(*name))
            && record.keys().all(|name| {
                name.as_str()
                    .is_some_and(|name| REQUIRED.contains(&name) || name == "category")
            });
        if !keys_ok {
            return Err(Error::store("Invalid detection record"));
        }
        if !RecordState::parse(&options.state).is_some_and(RecordState::is_waiting) {
            return Err(Error::store(
                "A new interruption must start in a waiting state",
            ));
        }
        let mut row = Row::new();
        set_lit(&mut row, "category", string(USAGE_LIMIT));
        for (name, value) in record {
            row.insert(name.clone(), value.clone());
        }
        let key_value = get(&row, "interruption_id").clone();
        let record_key = text(&key_value).unwrap_or_default().to_string();
        let defaults: Vec<(&str, Value)> = vec![
            ("detected_at", Value::Float(now)),
            ("state", string(&options.state)),
            ("retry_count", int(0)),
            (
                "next_retry_at",
                Value::Float(options.next_retry_at.unwrap_or(now)),
            ),
            ("resumed_at", Value::Null),
            ("last_error", Value::Null),
            ("marker", string(&ids::short_marker(&record_key))),
            ("queue_id", Value::Null),
            ("submitted_at", Value::Null),
            ("attempt_count", int(0)),
            ("cancel_requested", Value::Bool(false)),
            ("recovery_attempts", int(0)),
            ("no_progress_count", int(0)),
            ("recovery_turn_id", Value::Null),
            ("recovery_client_id", Value::Null),
            ("recovery_turn_status", Value::Null),
            ("user_joined", Value::Bool(false)),
            ("after_user_work", Value::Bool(false)),
            ("legacy", Value::Bool(false)),
            ("withdraw_reason", Value::Null),
            ("withdrawn_at", Value::Null),
            ("withdraw_deleted", Value::Bool(false)),
            ("withdraw_failures", int(0)),
            ("turn_started_at", Value::Null),
            ("outcome_at", Value::Null),
            ("first_queued_at", Value::Null),
            ("last_claim_at", Value::Null),
            ("parent_interruption_id", Value::Null),
            ("chain_origin_id", key_value.clone()),
            ("chain_first_detected_at", Value::Float(now)),
            ("chain_continuations", int(0)),
            ("budget_resets", int(0)),
            ("retry_now_count", int(0)),
            ("usage_unavailable_seconds", Value::Float(0.0)),
            ("usage_probe_at", Value::Null),
            ("gate_eval", Value::Null),
            ("gate_eval_at", Value::Null),
            ("history_hidden_at", Value::Null),
            ("not_before", Value::Null),
            ("hold", options.hold.clone()),
            ("task_print", options.task_print.clone()),
            ("context_tokens", options.context_tokens.clone()),
            ("objection_at", Value::Null),
            ("objection_until", Value::Null),
            ("home_key", options.home_key.clone()),
        ];
        for (name, value) in defaults {
            set(&mut row, name, value);
        }
        if ProductCodec::THIS == ProductCodec::Antigravity {
            for ((name, _), pool) in POOL_COLUMNS.iter().zip(&options.pools) {
                set(&mut row, name, string(pool));
            }
        }
        ProductCodec::THIS.decode(row)
    }
}
