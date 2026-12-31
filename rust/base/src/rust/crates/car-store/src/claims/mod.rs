//! Claiming the right to send, and letting it go again (store/claims.py, store/ledger.py).
//!
//! BEGIN IMMEDIATE serializes the gate recheck. A second claimant sees the first submission.
//!
//! For plugged claims the ledger runs last, inside its own savepoint.
//! A hold or an error on a claim carrying an answer rolls its writes back.

use std::collections::BTreeSet;

use car_machine::domain::states::RecordState;
use car_machine::json::Value;
use car_policy::classify::failures::{ADMISSIBLE, reset_verified};
use car_policy::classify::gates::{FORCEABLE, SEND_NOW, own_budget_only};
use car_policy::classify::ladder::{CAPACITY_MAX_SECONDS, EARLY_STATES};
use car_policy::plug::{Guarded, Point};
use rusqlite::Connection;

use crate::errors::{Error, Result};
use crate::journal::{Event, event, finite_value};
use crate::machine::policy::gates::{
    BLOCK, HELD, Limits, PASS, RESEND, Vector, WAIT, counted_from, encode_gates, first_refusal,
    gate, gate_budgets, gate_consent, gate_schedule, gate_submission_safe, resend_candidate,
    was_resent,
};
use crate::machine::policy::{USAGE_LIMIT, is_recoverable};
use crate::machine::vocab::{RELEASABLE_WITHDRAWALS, WAITING, WATCHED};
use crate::machine::{has, ids, may_be_queued, turn_status};
use crate::policy::thread_enabled;
use crate::session::{Store, read_settings};
use crate::validate::{claim_cost, is_usage, now as check_now, uuid, uuid_text, validated_record};
use crate::value::{
    Row, execute, get, int, integer, or, scalar, set_lit, string, text_of, truthy, tuples,
};

mod owners;
pub(crate) use owners::OwnerCheck;
mod release;
mod reserve;
pub use release::*;

/// `reserve_detailed`'s keywords. `plugged` is `not ledger.null` (the plug is not NULL's) and `carried` the points
/// whose answers the send carries, which its ledger pays for; the ledger itself (P11) is `reserve_ledgered`'s.
#[derive(Clone, Debug, Default)]
pub struct Claim {
    pub plugged: bool,
    pub carried: BTreeSet<Point>,
    pub limits: Option<Limits>,
    pub gates: Option<Vector>,
    pub quiet_until: Option<f64>,
    pub relaxed: Option<String>,
    /// (after, until) seconds from its send: an uncertain submission claimed once more.
    pub resend: Option<(f64, f64)>,
    pub forced: bool,
    /// (claims a day, spacing in seconds).
    pub caps: Option<(f64, f64)>,
}

/// (claimed, refusing gate, reason).
pub type Claimed = (bool, Option<String>, Option<String>);

/// `_priced(store, connection, row, refund)`: `claim_cost` of `row`, with the parent a usage limit's link is weighed
/// against (`progress_link`, issue #73) read in the same transaction, so a claim and its refund see the same two rows.
fn priced(store: &Store, connection: &Connection, row: &Row, refund: bool) -> Result<String> {
    let parent = match text_of(row, "parent_interruption_id") {
        Some(parent_id) if is_usage(row) => store.row(connection, parent_id)?,
        _ => None,
    };
    Ok(claim_cost(row, refund, parent.as_ref()))
}

fn refused(name: &str, reason: &str) -> Claimed {
    (false, Some(name.to_string()), Some(reason.to_string()))
}

mod options;
pub use options::Correlate;

pub const FLAG_AFTER_USER_WORK: i64 = 1;
pub const FLAG_USER_JOINED: i64 = 2;
pub const FLAG_WITHDRAW_DELETED: i64 = 4;

fn others_in_flight(
    connection: &Connection,
    thread_id: &Value,
    exclude: &str,
    indexed: bool,
) -> Result<i64> {
    let sql = "SELECT state, queue_id FROM interruptions WHERE thread_id=? AND interruption_id<>?";
    let mut count = 0_i64;
    if !indexed {
        for row in tuples(connection, sql, &[thread_id.clone(), string(exclude)])? {
            if may_be_queued(&row[0], &row[1])? {
                count += 1;
            }
        }
        return Ok(count);
    }
    let mut statement = connection.prepare_cached(sql)?;
    let mut rows = statement.query(rusqlite::params![crate::value::Sql(thread_id), exclude])?;
    while let Some(row) = rows.next()? {
        let state = crate::value::from_sql(row.get_ref(0)?)?;
        let queue = crate::value::from_sql(row.get_ref(1)?)?;
        if may_be_queued(&state, &queue)? {
            count = count.saturating_add(1);
        }
    }
    Ok(count)
}

fn consent(connection: &Connection, settings: &Row, row: &Row) -> Result<(String, String)> {
    let on = |name: &str| matches!(get(settings, name), Value::Bool(true));
    Ok(gate_consent(
        on("enabled"),
        thread_enabled(connection, text_of(row, "thread_id").unwrap_or_default())?,
        truthy(get(row, "cancel_requested")),
        on("observe_only"),
        get(row, "hold"),
    ))
}

/// `_caps_refusal`: the conversation's day and spacing, read inside the claim.
fn caps_refusal(
    connection: &Connection,
    row: &Row,
    now: f64,
    vector: &mut Vector,
    caps: (f64, f64),
    forced: bool,
) -> Result<Option<(String, String)>> {
    let (per_day, cooldown) = caps;
    let thread = get(row, "thread_id").clone();
    let since = Value::Float(now - 86400.0);
    let count = integer(
        connection,
        "SELECT coalesce(sum(max(attempt_count, 1)), 0) FROM interruptions WHERE thread_id=? AND coalesce(submitted_at, last_claim_at)>?",
        &[thread.clone(), since.clone()],
    )?;
    let reason = if count as f64 >= per_day {
        "daily_submission_cap"
    } else {
        let latest = scalar(
            connection,
            "SELECT max(coalesce(submitted_at, last_claim_at)) FROM interruptions WHERE thread_id=? AND coalesce(submitted_at, last_claim_at)>?",
            &[thread, since],
        )?;
        // `forced or latest is None or now - latest >= cooldown` passes: a NaN spacing is never reached, so it refuses.
        let spaced = |latest: f64| {
            matches!(
                (now - latest).partial_cmp(&cooldown),
                Some(std::cmp::Ordering::Greater | std::cmp::Ordering::Equal)
            )
        };
        match finite_value(&latest, None) {
            Some(latest) if !forced && !spaced(latest) => "thread_submission_cooldown",
            _ => return Ok(None),
        }
    };
    vector.set("attempt_budget", gate(WAIT, reason));
    Ok(Some(("attempt_budget".into(), reason.into())))
}

/// `_early_claim`: whether the claim skips a record's next look and its reset time (EARLY): only for one that waits
/// for a usage limit to reset, or for usage, and only as a relaxation the plug's ledger pays for.
fn early_claim(row: &Row, options: &Claim) -> bool {
    options.relaxed.as_deref() == Some("early")
        && text_of(row, "category") == Some(USAGE_LIMIT)
        && has(EARLY_STATES, text_of(row, "state").unwrap_or_default())
        && options.plugged
        && options.carried.contains(&Point::Schedule)
}

/// `_forced_claim`: a person's Send now (SEND_NOW) as the claim takes it, written into `vector`.
fn forced_claim(row: &Row, now: f64, vector: &mut Vector, options: &Claim) {
    let Some(limits) = &options.limits else {
        return;
    };
    if !has(WAITING, text_of(row, "state").unwrap_or_default())
        || !options.plugged
        || !options.carried.contains(&Point::Schedule)
    {
        return;
    }
    if vector
        .get("schedule")
        .is_some_and(|found| has(FORCEABLE, &found.1))
    {
        let again = gate_schedule(row, now, options.quiet_until, false, true);
        vector.set(
            "schedule",
            if again.0 == PASS {
                gate(PASS, SEND_NOW)
            } else {
                again
            },
        );
    }
    if vector
        .get("attempt_budget")
        .is_some_and(|found| found.0 == BLOCK && found.1 == "recovery_budget")
        && own_budget_only(row, limits.managed_max_recovery_attempts)
    {
        vector.set("attempt_budget", gate(PASS, SEND_NOW));
    }
}

/// `reset_refused` (v0.6.22, issue #59): a verified reset's day, claimed only while the recorded reset is behind `now`,
/// the usage gate passed, and the plug's own channel or route carries it.
fn reset_refused(
    row: &Row,
    now: f64,
    vector: &mut Vector,
    options: &Claim,
) -> Option<(String, String)> {
    if options.relaxed.as_deref() != Some("reset") {
        return None;
    }
    let usage_passed = vector.get("usage").is_some_and(|found| found.0 == PASS);
    if reset_verified(row, now)
        && options.plugged
        && options.carried.contains(&Point::Gates)
        && (options.carried.contains(&Point::Sender) || options.carried.contains(&Point::Unloaded))
        && usage_passed
    {
        return None;
    }
    vector.set("submission_safe", gate(WAIT, HELD));
    Some(("submission_safe".into(), HELD.into()))
}

/// `_relaxation_refused`: a kind core recovers passes unless a relaxation was asked for that the plug's ledger does
/// not pay for; a kind it never recovers alone is claimed only as "admitted", with the gates among what is paid for.
fn relaxation_refused(
    connection: &Connection,
    row: &Row,
    now: f64,
    vector: &mut Vector,
    relaxed: Option<&str>,
    options: &Claim,
) -> Result<Option<(String, String)>> {
    let category = text_of(row, "category").unwrap_or_default();
    if is_recoverable(category) {
        if relaxed != Some("capacity") {
            return Ok(reset_refused(row, now, vector, options));
        }
        let origin = scalar(
            connection,
            "SELECT detected_at FROM interruptions WHERE interruption_id=?",
            &[get(row, "chain_origin_id").clone()],
        )?;
        let within = finite_value(&origin, None)
            .is_some_and(|started| now - started < CAPACITY_MAX_SECONDS as f64);
        if category != "server_5xx"
            || !options.plugged
            || !options.carried.contains(&Point::Gates)
            || matches!(origin, Value::Null)
            || !within
        {
            vector.set("chain_budget", gate(BLOCK, "capacity_window"));
            return Ok(Some(("chain_budget".into(), "capacity_window".into())));
        }
        return Ok(None);
    }
    if relaxed != Some("admitted")
        || !has(ADMISSIBLE, category)
        || !options.plugged
        || !options.carried.contains(&Point::Gates)
    {
        vector.set("known_failure", gate(BLOCK, "not_recoverable"));
        return Ok(Some(("known_failure".into(), "not_recoverable".into())));
    }
    Ok(None)
}

impl Store {
    /// `recent_claims(thread_id, since)`: the latest claim of each record, newest first.
    pub fn recent_claims(&self, thread_id: &str, since: f64) -> Result<Vec<Value>> {
        uuid_text(thread_id, "thread_id")?;
        let found = self.read(|connection| {
            Ok(tuples(
                connection,
                "SELECT coalesce(submitted_at, last_claim_at) AS at FROM interruptions WHERE thread_id=? AND coalesce(submitted_at, last_claim_at) > ? ORDER BY at DESC",
                &[string(thread_id), Value::Float(since)],
            )?)
        })?;
        Ok(found
            .into_iter()
            .map(|mut row| row.remove(0))
            .filter(|at| finite_value(at, None).is_some())
            .collect())
    }

    /// `recent_claim_count(thread_id, since)`: a conservative attempt count.
    pub fn recent_claim_count(&self, thread_id: &str, since: f64) -> Result<i64> {
        uuid_text(thread_id, "thread_id")?;
        self.read(|connection| {
            Ok(integer(
                connection,
                "SELECT coalesce(sum(max(attempt_count, 1)), 0) FROM interruptions WHERE thread_id=? AND coalesce(submitted_at, last_claim_at)>?",
                &[string(thread_id), Value::Float(since)],
            )?)
        })
    }

    /// `others_in_flight(thread_id, exclude)`.
    pub fn others_in_flight(&self, thread_id: &str, exclude: &str) -> Result<i64> {
        self.read(|connection| {
            others_in_flight(connection, &string(thread_id), exclude, self.indexed)
        })
    }

    /// `record_gates(interruption_id, gates, now)`: a due, unclaimable record's vector, its last wait ended.
    pub fn record_gates(&self, interruption_id: &str, gates: &Vector, now: f64) -> Result<()> {
        check_now(now)?;
        let encoded = encode_gates(gates);
        self.transaction(|connection| {
            let Some(row) = self.row(connection, interruption_id)? else { return Ok(()) };
            if !has(WAITING, text_of(&row, "state").unwrap_or_default()) {
                return Ok(());
            }
            execute(
                connection,
                "UPDATE interruptions SET gate_eval=?, gate_eval_at=?, chain_first_detected_at=? WHERE interruption_id=?",
                &[crate::schedule::waiting_gates(&row, &encoded), Value::Float(now), counted_from(&row, now), string(interruption_id)],
            )?;
            Ok(())
        })
    }

    /// `record_would_send(interruption_id, gates, now, next_retry_at)`: Observe only's parked record; whether
    /// it was journaled.
    pub fn record_would_send(
        &self,
        interruption_id: &str,
        gates: &Vector,
        now: f64,
        next_retry_at: f64,
    ) -> Result<bool> {
        check_now(now)?;
        crate::validate::timestamp(&Value::Float(next_retry_at), "next_retry_at", false)?;
        let encoded = encode_gates(gates);
        self.transaction(|connection| {
            let Some(row) = self.row(connection, interruption_id)? else { return Ok(false) };
            if !has(WAITING, text_of(&row, "state").unwrap_or_default()) || !matches!(get(&row, "submitted_at"), Value::Null) {
                return Ok(false);
            }
            let latest = crate::schedule::waiting_gates(&row, &encoded);
            let fresh = get(&row, "gate_eval") != &latest;
            execute(
                connection,
                "UPDATE interruptions SET gate_eval=?, gate_eval_at=?, next_retry_at=?, chain_first_detected_at=? WHERE interruption_id=?",
                &[latest, Value::Float(now), Value::Float(next_retry_at), counted_from(&row, now), string(interruption_id)],
            )?;
            if fresh {
                let state = text_of(&row, "state");
                event(connection, now, "would_send", Event {
                    record: Some(&row),
                    from_state: state,
                    to_state: state,
                    value: Some(now),
                    ..Event::default()
                })?;
            }
            Ok(fresh)
        })
    }

    /// `correlate(interruption_id, recovery_turn_id, now, ...)`: the exact Codex turn our continuation
    /// started, written once; a turn another record owns is refused (False).
    pub fn correlate(
        &self,
        interruption_id: &str,
        recovery_turn_id: &str,
        now: f64,
        options: &Correlate,
    ) -> Result<bool> {
        check_now(now)?;
        uuid(&string(recovery_turn_id), "recovery_turn_id")?;
        if !matches!(
            RecordState::parse(&options.state),
            Some(RecordState::TurnStarted | RecordState::HandedOver)
        ) {
            return Err(Error::store("Invalid correlation state"));
        }
        let client = if ids::is_client_id(&options.client_id) {
            options.client_id.clone()
        } else {
            Value::Null
        };
        self.transaction(|connection| {
            let Some(row) = self.row(connection, interruption_id)? else { return Ok(false) };
            if !has(WATCHED, text_of(&row, "state").unwrap_or_default()) {
                return Ok(false);
            }
            let turn = get(&row, "recovery_turn_id");
            if !matches!(turn, Value::Null) && crate::value::text(turn) != Some(recovery_turn_id) {
                return Ok(false);
            }
            let mut updated = row.clone();
            let handed = options.state == RecordState::HandedOver.as_str();
            set_lit(&mut updated, "state", string(&options.state));
            set_lit(&mut updated, "recovery_turn_id", string(recovery_turn_id));
            set_lit(&mut updated, "recovery_client_id", client.clone());
            set_lit(&mut updated, "recovery_turn_status", crate::value::optional(turn_status(&options.status).as_deref()));
            set_lit(&mut updated, "resumed_at", Value::Float(now));
            set_lit(&mut updated, "turn_started_at", Value::Float(now));
            set_lit(&mut updated, "last_error", options.reason.clone());
            set_lit(&mut updated, "first_queued_at", or(get(&row, "first_queued_at"), get(&row, "submitted_at")));
            set_lit(&mut updated, "after_user_work", Value::Bool(truthy(get(&row, "after_user_work")) || options.after_user_work));
            set_lit(&mut updated, "user_joined", Value::Bool(truthy(get(&row, "user_joined")) || options.user_joined));
            set_lit(&mut updated, "outcome_at", if handed { Value::Float(now) } else { Value::Null });
            let updated = validated_record(updated)?;
            let after = truthy(get(&updated, "after_user_work"));
            let joined = truthy(get(&updated, "user_joined"));
            let written = execute(
                connection,
                "UPDATE interruptions SET state=?, recovery_turn_id=?, recovery_client_id=?, recovery_turn_status=?, resumed_at=?, turn_started_at=?, last_error=?, first_queued_at=?, after_user_work=?, user_joined=?, outcome_at=? WHERE interruption_id=?",
                &[
                    get(&updated, "state").clone(),
                    string(recovery_turn_id),
                    client.clone(),
                    get(&updated, "recovery_turn_status").clone(),
                    Value::Float(now),
                    Value::Float(now),
                    options.reason.clone(),
                    get(&updated, "first_queued_at").clone(),
                    int(i64::from(after)),
                    int(i64::from(joined)),
                    get(&updated, "outcome_at").clone(),
                    string(interruption_id),
                ],
            );
            if let Err(error) = written {
                let error = Error::from(error);
                if error.is_integrity() {
                    return Ok(false);
                }
                return Err(error);
            }
            self.close_reservation(connection, &row)?;
            let flags = (if after { FLAG_AFTER_USER_WORK } else { 0 }) | (if joined { FLAG_USER_JOINED } else { 0 });
            event(connection, now, "correlated", Event {
                record: Some(&updated),
                from_state: text_of(&row, "state"),
                to_state: Some(&options.state),
                reason: options.reason.clone(),
                turn_ref: Some("recovery"),
                flags,
                ..Event::default()
            })?;
            if let Some(extra) = options.extra_event.as_deref().filter(|extra| !extra.is_empty()) {
                event(connection, now, extra, Event {
                    record: Some(&updated),
                    turn_ref: Some("recovery"),
                    flags,
                    ..Event::default()
                })?;
            }
            Ok(true)
        })
    }
}
