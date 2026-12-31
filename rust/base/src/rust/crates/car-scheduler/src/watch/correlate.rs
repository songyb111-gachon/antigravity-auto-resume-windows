//! Correlating a marker to the exact turn it started.

use super::*;

fn pending(row: &Row, reason: &str, now: f64, delay: f64) -> bool {
    let left = or_zero(get(row, "next_retry_at")) - now;
    state_of(row) == Some(RecordState::SubmissionUnknown)
        && text_of(row, "last_error") == Some(reason)
        && left > 0.
        && left <= delay
}

/// The uncertain decision is durable before dropping dispatch. A later
/// receipt, a different claim or a corrected history invalidates the work.
/// Re-read the queued items here so a slow delete never holds dispatch.
pub(super) fn duplicates<H: Host>(
    host: &mut H,
    row: &Row,
    checked_empty: bool,
    held: Option<std::sync::MutexGuard<'_, ()>>,
) -> Result<(), Fault> {
    // Stops were checked first. Pace only cleanup, independently of the
    // longer wait for an ambiguous receipt to become attributable.
    let pace = host.option("delete_retry_seconds");
    if pending(row, "duplicate_marker", host.clock(), pace) {
        return Ok(());
    }
    let repeated = state_of(row) == Some(RecordState::SubmissionUnknown)
        && text_of(row, "last_error") == Some("duplicate_marker");
    uncertain(host, row, "duplicate_marker", pace)?;
    if checked_empty {
        return Ok(());
    }
    drop(held);
    let thread = thread_of(row);
    let proof = host.proof(row);
    let queued = host.watch_source().queued_rows(&thread, &proof)?;
    if queued.is_empty() || host.watch_source().marker_rows(&thread, &proof)?.len() < 2 {
        return Ok(());
    }
    let key = key_of(row);
    let same_claim = |host: &H, current: &Row| {
        state_of(current) == Some(RecordState::SubmissionUnknown)
            && text_of(current, "last_error") == Some("duplicate_marker")
            && get(current, "submitted_at") == get(row, "submitted_at")
            && host.proof(current) == proof
            && thread_of(current) == thread
    };
    let mut failed = false;
    for (index, item) in queued.iter().enumerate() {
        let Some(current) = host
            .watch_store()
            .get(&key)?
            .filter(|r| same_claim(host, r))
        else {
            return Ok(());
        };
        if index == 0 {
            if repeated && pending(&current, "duplicate_marker", host.clock(), pace) {
                return Ok(());
            }
            stops::remember(host, &current, &queued)?;
        }
        failed |= !delete(host, &current, &thread, ownership::deletion_id(item), false);
    }
    // Dispatch was released for deletion. Never push back a different claim.
    if failed
        && let Some(current) = host
            .watch_store()
            .get(&key)?
            .filter(|r| same_claim(host, r))
    {
        let now = host.clock();
        let deadline = Value::Float(now + pace);
        if get(&current, "next_retry_at") != &deadline {
            let wait = row_of(vec![("next_retry_at", deadline)]);
            host.watch_store().update(&key, &wait, Some(now), None, 0)?;
        }
    }
    Ok(())
}

/// An uncertain receipt still needs watching, but only an existing queue row
/// can keep the conversation occupied after the reconciliation window.
fn uncertain<H: Host>(host: &mut H, row: &Row, reason: &str, delay: f64) -> Py<()> {
    let mut extra = Row::new();
    // During reconciliation keep watching on every pass: neither a delayed
    // receipt nor a second copy may let a new send overtake this one.
    let now = host.clock();
    if let Some(id) = text_of(row, "queue_id")
        && now - submitted_or(row, now)? > host.option("unknown_reconcile_window_seconds")
    {
        let proof = host.proof(row);
        let item = host.watch_source().queue_row(&thread_of(row), id, &proof)?;
        if matches!(get(&item, "exists"), Value::Bool(false)) {
            extra.insert("queue_id".into(), Value::Null);
        }
    }
    if extra.is_empty()
        && state_of(row) == Some(RecordState::SubmissionUnknown)
        && text_of(row, "last_error") == Some(reason)
        && (reason == "duplicate_marker" || pending(row, reason, now, delay))
    {
        return Ok(());
    }
    host.transition(
        row,
        "submission_unknown",
        Some(reason),
        Some(delay),
        None,
        extra,
    )
}

/// `correlate(row, found)`: our marker is in history; record the exact turn it started.
///
/// That turn is the turn of the row holding the marker - never the thread's latest turn, which may already be
/// somebody else's.
pub fn correlate<H: Host>(host: &mut H, row: &Row, found: &Map) -> Py<()> {
    let now = host.clock();
    let thread = thread_of(row);
    let key = key_of(row);
    let ambiguous = |host: &mut H| uncertain(host, row, "ambiguous_receipt", 900.0);
    let ordinal = get(found, "ordinal");
    let (own, theirs) = (get(row, "recovery_client_id"), get(found, "client_id"));
    if truthy(own) && truthy(theirs) && !pyval::eq(own, theirs) {
        return ambiguous(host);
    }
    if truthy(get(found, "first_unset")) || matches!(get(found, "turn_id"), Value::Null) {
        // Codex has not yet recorded who started that turn. Wait - bounded.
        let submitted = submitted_or(row, now)?;
        if now - submitted > host.option("unknown_reconcile_window_seconds") {
            ambiguous(host)?;
        }
        return Ok(());
    }
    let client = if truthy(theirs) {
        theirs.clone()
    } else {
        own.clone()
    };
    let turn_id = required(get(found, "turn_id"), text_of(found, "turn_id"))
        .map_err(|fault| fault.class())?
        .to_owned();
    // A split file's slot identifies it for life. Only later_turns is in time order.
    let proof = host.proof(row);
    let turns = host.watch_source().later_turns(
        &thread,
        get(row, "ordinal"),
        text_of(row, "turn_id"),
        &proof,
    )?;
    let Some(at) = turns.iter().position(|turn| {
        text_of(turn, "turn_id") == Some(turn_id.as_str())
            && pyval::eq(get(turn, "ordinal"), ordinal)
    }) else {
        return ambiguous(host);
    };
    let status = get(found, "status").clone();
    if !truthy(get(found, "starts_turn")) {
        // Our text landed inside a turn somebody else started. That turn is theirs.
        let options = Correlate {
            client_id: client,
            status,
            state: RecordState::HandedOver.as_str().into(),
            reason: Value::from("marker_not_turn_initiator"),
            user_joined: true,
            ..Correlate::default()
        };
        if host
            .watch_store()
            .correlate(&key, &turn_id, now, &options)?
        {
            host.moved(row, RecordState::HandedOver.as_str());
            host.log(
                Some(&thread),
                "handed_over",
                Value::from("marker_not_turn_initiator"),
            );
            return Ok(());
        }
        return ambiguous(host);
    }
    let before_ours = turns[..at].iter().any(|turn| host.foreign(row, turn));
    let withdrawn = state_of(row) == Some(RecordState::WithdrawnUnconfirmed);
    let reason = get(row, "withdraw_reason");
    let after_user = before_ours || has_value(SUPERSEDE_WITHDRAWALS, reason);
    // v0.6.27 beta: a channel's continuation taken back (P23) that ran all the same ran despite our delete, as one taken
    // back for any other reason of core's - not while paused or observing, which its stored word would otherwise say.
    let extra = if withdrawn
        && has_value(RELEASABLE_WITHDRAWALS, reason)
        && !host.to_session(row)
        && !channel_taken_back(row)
    {
        Some(if pyval::is(reason, "paused") {
            "dispatched_while_paused"
        } else {
            "dispatched_while_observing"
        })
    } else if withdrawn && truthy(get(row, "withdraw_deleted")) {
        Some("dispatched_despite_delete")
    } else if before_ours {
        Some("continuation_after_user_turn")
    } else {
        None
    };
    let options = Correlate {
        client_id: client,
        status,
        after_user_work: after_user,
        extra_event: extra.map(str::to_owned),
        ..Correlate::default()
    };
    if !host
        .watch_store()
        .correlate(&key, &turn_id, now, &options)?
    {
        return ambiguous(host);
    }
    host.moved(row, RecordState::TurnStarted.as_str());
    host.log(
        Some(&thread),
        "turn_started",
        extra.map_or(Value::Null, Value::from),
    );
    let detail = row_of(vec![
        ("state", Value::from("turn_started")),
        ("reason", Value::Null),
    ]);
    host.announce("result", row, detail);
    Ok(())
}

/// Private evidence attached to the gate vector of an Agents submission.
pub fn session_owner(gates: &Value) -> Option<(String, i64)> {
    let Value::Object(map) = &car_machine::json::from_str(text(gates)?).ok()? else {
        return None;
    };
    let Value::Array(pair) = map.get("session_owner")? else {
        return None;
    };
    let [Value::Str(identity), Value::Int(version)] = pair.as_slice() else {
        return None;
    };
    Some((identity.as_str()?.to_owned(), version.as_i64()?))
}
