//! An explicit stop follows even a late receipt, independently of the history database.
use super::*;
use std::sync::{Mutex, MutexGuard};

pub(super) type Dispatch<'a> = Option<(&'a Mutex<()>, MutexGuard<'a, ()>)>;

pub(super) fn acquire(lock: &Mutex<()>) -> MutexGuard<'_, ()> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

// A switch can change the stop reason while dispatch is free. The receipt
// still belongs to this submission, never to a replacement or a later state.
fn deleting<H: Host, T>(
    host: &mut H,
    key: &str,
    dispatch: &mut Dispatch<'_>,
    work: impl FnOnce(&mut H) -> T,
) -> Result<Option<(T, Row)>, Fault> {
    let Some(before) = host.watch_store().get(key)? else {
        return Ok(None);
    };
    let lock = dispatch.take().map(|(lock, _)| lock);
    let answer = work(host);
    *dispatch = lock.map(|lock| (lock, acquire(lock)));
    let Some(after) = host.watch_store().get(key)? else {
        return Ok(None);
    };
    let same = [
        "state",
        "queue_id",
        "attempt_count",
        "submitted_at",
        "last_claim_at",
        "thread_id",
        "home_key",
        "marker",
        "recovery_turn_id",
        "withdrawn_at",
        "withdraw_deleted",
    ]
    .iter()
    .all(|field| get(&before, field) == get(&after, field));
    Ok(same.then_some((answer, after)))
}

// These stops are final even if the switch has since changed. Starting
// another withdrawal for one of them can never release a second send.
pub(super) fn retained_stop(row: &Row) -> Option<&str> {
    held(row).filter(|reason| !matches!(*reason, "paused" | "observe_only"))
}

fn held(row: &Row) -> Option<&str> {
    car_machine::domain::states::held_stop(state_of(row), text_of(row, "withdraw_reason"))
}

pub(super) fn requested<H: Host>(host: &H, row: &Row) -> Result<Option<String>, Fault> {
    let thread = thread_of(row);
    let take = |reason: &str| Ok(Some(reason.to_owned()));
    if truthy(get(row, "cancel_requested")) {
        return take("cancel");
    }
    if !host
        .watch_store()
        .thread_enabled(&thread)
        .map_err(Fault::from_class)?
    {
        return take("thread_disabled");
    }
    let settings = host.watch_store().settings().map_err(Fault::from_class)?;
    let retained = held(row);
    // A late reappearance after an unconfirmed withdrawal cannot turn it
    // back into an ordinary queue entry, even if its original switch is off.
    if let Some(reason) = retained_stop(row) {
        return take(reason);
    }
    let enabled = truthy(get(&settings, "enabled")) && retained != Some("paused");
    if !enabled || retained == Some("observe_only") || host.observing(&settings) {
        let reason = if !enabled { "paused" } else { "observe_only" };
        // v0.6.14: or one resent.
        let uncertain = state_of(row) == Some(RecordState::SubmissionUnknown) || was_resent(row);
        return if uncertain {
            take(&format!("{reason}_unknown"))
        } else {
            take(reason)
        };
    }
    Ok(None)
}

pub(super) fn following<H: Host>(host: &H, row: &Row, now: f64) -> Result<bool, Fault> {
    let window = Value::Float(host.option("unknown_reconcile_window_seconds"));
    still_followed(&Value::Object(row.clone()), &Value::Float(now), &window)
        .map_err(Fault::from_class)
}

/// Keep the receipt before a later read, delete or second queue lookup can fail.
pub(super) fn remember<H: Host>(host: &H, row: &Row, queued: &[Map]) -> Result<(), Fault> {
    let Some(item) = queued.first() else {
        return Ok(());
    };
    if !pyval::eq(get(row, "queue_id"), get(item, "id")) {
        let changes = row_of(vec![("queue_id", get(item, "id").clone())]);
        host.watch_store()
            .update(&key_of(row), &changes, Some(host.clock()), None, 0)
            .map_err(Fault::from_class)?;
    }
    Ok(())
}

/// No history is no proof of non-delivery. A pause here must not release a second send.
pub(super) fn without_history<H: Host>(
    host: &mut H,
    row: &Row,
    dispatch: Dispatch<'_>,
    unavailable: impl FnOnce() -> Result<(), Fault>,
) -> Result<(), Fault> {
    let reason = if settling(row) {
        None
    } else if let Some(reason) = requested(host, row)? {
        Some(reason)
    } else {
        return unavailable();
    };
    let queued = host
        .watch_source()
        .queued_rows(&thread_of(row), &host.proof(row))
        .map_err(Fault::from_class)?;
    if queued.is_empty() {
        // When a returned item is gone, its old id must not keep the
        // one-second watch alive throughout a history outage.
        if reason.is_none()
            && state_of(row) == Some(RecordState::SubmissionUnknown)
            && !matches!(get(row, "queue_id"), Value::Null)
        {
            let changes = row_of(vec![("queue_id", Value::Null)]);
            host.watch_store()
                .update(&key_of(row), &changes, Some(host.clock()), None, 0)
                .map_err(Fault::from_class)?;
        }
        return unavailable();
    }
    let Some(reason) = reason else {
        return returned(host, row, &queued, dispatch);
    };
    unconfirmed(host, row, &queued, &reason, dispatch)
}

pub(super) fn unconfirmed<H: Host>(
    host: &mut H,
    row: &Row,
    queued: &[Map],
    reason: &str,
    dispatch: Dispatch<'_>,
) -> Result<(), Fault> {
    host.sighted(&key_of(row));
    let reason = match reason {
        "paused" => "paused_unknown",
        "observe_only" => "observe_only_unknown",
        other => other,
    };
    guard(host, row, queued, Some(reason), dispatch)
}

pub(super) fn settling(row: &Row) -> bool {
    state_of(row) == Some(RecordState::WithdrawnUnconfirmed)
        || (state_of(row) == Some(RecordState::SubmissionUnknown)
            && text_of(row, "last_error") == Some("withdraw_unconfirmed"))
}

fn retry_pending<H: Host>(host: &H, row: &Row, id: &Value) -> bool {
    let left = or_zero(get(row, "next_retry_at")) - host.clock();
    (state_of(row) == Some(RecordState::SubmissionUnknown) || truthy(get(row, "withdraw_failures")))
        && pyval::eq(id, get(row, "queue_id"))
        && left > 0.0
        && left <= host.option("delete_retry_seconds")
}

/// GFR-1: commit the no-release decision before another delete. Even if the watcher
/// ends during that delete, a second window can never be mistaken for the first.
pub(super) fn returned<H: Host>(
    host: &mut H,
    row: &Row,
    queued: &[Map],
    dispatch: Dispatch<'_>,
) -> Result<(), Fault> {
    returned_checked(host, row, queued, false, dispatch).map(|_| ())
}

pub(super) fn returned_checked<H: Host>(
    host: &mut H,
    row: &Row,
    queued: &[Map],
    strict: bool,
    mut dispatch: Dispatch<'_>,
) -> Result<bool, Fault> {
    host.sighted(&key_of(row));
    let Some(first) = queued.first() else {
        return Ok(false);
    };
    let id = get(first, "id");
    let pace = host.option("delete_retry_seconds");
    if retry_pending(host, row, id) {
        return Ok(false);
    }
    let extra = row_of(vec![("queue_id", id.clone())]);
    host.transition(
        row,
        RecordState::SubmissionUnknown.as_str(),
        Some("withdraw_unconfirmed"),
        Some(host.option("conservative_poll_seconds")),
        None,
        extra,
    )
    .map_err(Fault::from_class)?;
    let thread = thread_of(row);
    let Some((failed, _)) = deleting(host, &key_of(row), &mut dispatch, |host| {
        let mut failed = false;
        for item in queued {
            failed |= !delete(host, row, &thread, ownership::deletion_id(item), strict);
        }
        failed
    })?
    else {
        return Ok(false);
    };
    if failed {
        // Pace another deletion as usual, without opening a new settlement window.
        let now = host.clock();
        let wait = row_of(vec![("next_retry_at", Value::Float(now + pace))]);
        host.watch_store()
            .update(&key_of(row), &wait, Some(now), None, 0)
            .map_err(Fault::from_class)?;
    }
    Ok(!failed)
}

pub(super) fn guard<H: Host>(
    host: &mut H,
    row: &Row,
    queued: &[Map],
    stop: Option<&str>,
    dispatch: Dispatch<'_>,
) -> Result<(), Fault> {
    if settling(row)
        && let Some(first) = queued.first()
    {
        if retained_stop(row).is_none() {
            return returned(host, row, queued, dispatch);
        }
        if retry_pending(host, row, get(first, "id")) {
            return Ok(());
        }
    }
    if host.watch_source().queue_fingerprints() && ownership::edited(host, row, queued)? {
        return Ok(());
    }
    remember(host, row, queued)?;
    let reason = if queued.len() > 1 {
        Ok(Some("duplicate_owner".to_owned()))
    } else if let Some(stop) = stop {
        Ok(Some(stop.to_owned()))
    } else {
        withdraw_reason(host, row).map_err(Fault::from_class)?
    };
    let reason = match reason {
        Err(Undetermined) => return Ok(()),
        Ok(reason) => reason,
    };
    let Some(reason) = reason else {
        let Some(item) = queued.first() else {
            return Ok(());
        };
        let mut changes = Row::new();
        if matches!(get(row, "recovery_client_id"), Value::Null) && truthy(get(item, "client_id")) {
            changes.insert(
                Str::lit("recovery_client_id"),
                get(item, "client_id").clone(),
            );
        }
        if state_of(row) == Some(RecordState::Submitting) {
            let first = get(row, "first_queued_at");
            let first = if truthy(first) {
                first.clone()
            } else {
                Value::Float(host.clock())
            };
            changes.insert(Str::lit("first_queued_at"), first);
            return host
                .transition(
                    row,
                    RecordState::Queued.as_str(),
                    None,
                    Some(1.0),
                    Some("submitted"),
                    changes,
                )
                .map_err(Fault::from_class);
        }
        if !changes.is_empty() {
            host.watch_store()
                .update(&key_of(row), &changes, Some(host.clock()), None, 0)
                .map_err(Fault::from_class)?;
        }
        return Ok(());
    };
    if truthy(get(row, "withdraw_failures"))
        && queued
            .first()
            .is_some_and(|item| retry_pending(host, row, get(item, "id")))
    {
        return Ok(()); // the last delete failed; the next one is paced
    }
    let ids: Vec<Value> = queued
        .iter()
        .map(|item| ownership::deletion_id(item).clone())
        .collect();
    withdraw_checked(host, row, &ids, &reason, false, dispatch)
}

pub(super) fn withdraw_checked<H: Host>(
    host: &mut H,
    row: &Row,
    queue_ids: &[Value],
    reason: &str,
    strict: bool,
    mut dispatch: Dispatch<'_>,
) -> Result<(), Fault> {
    let (shown, reason) = (reason.to_owned(), stored_reason(reason)); // v0.6.16-beta.4 (tosession.py)
    let now = host.clock();
    let (thread, marker) = (thread_of(row), host.proof(row));
    let key = key_of(row);
    let Some((results, current)) = deleting(host, &key, &mut dispatch, |host| {
        queue_ids
            .iter()
            .map(|id| delete(host, row, &thread, id, strict))
            .collect::<Vec<_>>()
    })?
    else {
        return Ok(());
    };
    // A concurrent stop wins over a releasable reason, but can never
    // convert an uncertain or duplicate submission into a releasable one.
    let reason = if truthy(get(&current, "cancel_requested")) {
        "cancel".to_owned()
    } else if RELEASABLE_WITHDRAWALS.contains(&reason.as_str()) {
        held(&current).map_or(reason, str::to_owned)
    } else {
        reason
    };
    let row = &current;
    let told = |reason: &str| {
        let mut told = row.clone();
        told.insert(Str::lit("withdraw_reason"), Value::from(reason));
        told
    };
    if !results.is_empty() && results.iter().all(|done| *done) {
        let changes = row_of(vec![
            ("state", Value::from("withdrawn_unconfirmed")),
            ("withdraw_reason", Value::from(reason.as_str())),
            ("withdrawn_at", Value::Float(now)),
            ("withdraw_deleted", Value::Bool(true)),
            ("queue_id", queue_ids[0].clone()),
            ("last_error", Value::from(shown.as_str())),
            ("next_retry_at", Value::Float(now + 1.0)),
        ]);
        host.watch_store().update(
            &key,
            &changes,
            Some(now),
            Some("withdraw"),
            FLAG_WITHDRAW_DELETED,
        )?;
        // P14 is told why (v0.6.15-beta): a tripwire reads not_delivered_on_open there.
        host.moved(&told(&reason), RecordState::WithdrawnUnconfirmed.as_str());
        host.log(
            Some(&thread),
            "withdrawn_unconfirmed",
            Value::from(shown.as_str()),
        );
        return Ok(());
    }
    // A lost confirmation cannot establish that the item disappeared.
    // Keep the delay on the original claim and still report the failed read.
    let remaining = host.watch_source().queued_rows(&thread, &marker);
    if !matches!(&remaining, Ok(items) if items.is_empty()) {
        if let Ok(items) = &remaining {
            host.sighted(&key);
            stops::remember(host, row, items)?;
        }
        let now = host.clock();
        let attempts = plus_one(get(row, "withdraw_failures"))?;
        let pace = host.option("delete_retry_seconds");
        let over = number(&attempts).is_some_and(|n| n >= host.option("max_withdraw_attempts"));
        if over
            && state_of(row) != Some(RecordState::SubmissionUnknown)
            && let Ok(remaining) = &remaining
        {
            // Still watched on every pass while the row exists; only the deletes are paced.
            let extra = row_of(vec![
                ("withdraw_failures", attempts),
                ("queue_id", get(&remaining[0], "id").clone()),
            ]);
            host.transition(
                row,
                RecordState::SubmissionUnknown.as_str(),
                Some("queue_cleanup_unconfirmed"),
                Some(pace),
                None,
                extra,
            )?;
        } else {
            let changes = row_of(vec![
                ("withdraw_failures", attempts),
                ("next_retry_at", Value::Float(now + pace)),
            ]);
            host.watch_store()
                .update(&key, &changes, Some(now), None, 0)?;
        }
        return remaining.map(|_| ()).map_err(Fault::from_class);
    }
    // Gone, but not by our hand: dispatched, or removed in Codex.
    let changes = row_of(vec![
        ("state", Value::from("withdrawn_unconfirmed")),
        ("withdraw_reason", Value::from(reason.as_str())),
        ("withdrawn_at", Value::Float(now)),
        ("withdraw_deleted", Value::Bool(false)),
        ("last_error", Value::from(shown.as_str())),
        ("next_retry_at", Value::Float(now + 1.0)),
    ]);
    host.watch_store()
        .update(&key, &changes, Some(now), Some("withdraw"), 0)?;
    let mut receipt = told(&reason);
    if shown == "session_expired" {
        receipt.insert("session_delete_unknown".into(), Value::Bool(true));
    }
    host.moved(&receipt, RecordState::WithdrawnUnconfirmed.as_str());
    host.log(
        Some(&thread),
        "withdrawn_unconfirmed",
        Value::from(shown.as_str()),
    );
    Ok(())
}

pub(super) fn recent(age: f64, limit: f64) -> bool {
    (0.0..=limit).contains(&age)
}
#[test]
fn a_clock_rollback_does_not_extend_fast_watch() {
    assert!(!recent(-86000., 900.));
    assert!(recent(0., 900.) && recent(900., 900.));
    assert!(!recent(901., 900.));
}
