//! An edit can leave both the marker and the queue id intact (A17). The claim's digest of its words is there to see that,
//! and for nothing else: an item is a person's only where the digest is known and the item's words are known to be others.
//! A claim with none (v0.6.28 queued it) and an item that cannot be compared are ours by marker and queue id, as they were.
use super::*;

fn original(row: &Row) -> Option<String> {
    let gates = text_of(row, "gate_eval")?;
    let fields = car_machine::json::from_str(gates)
        .ok()?
        .into_object()
        .ok()?;
    text_of(&fields, "words_hash").map(str::to_owned)
}

fn others(item: &Map, sent: &str) -> bool {
    text_of(item, "words_hash").is_some_and(|now| now != sent)
}

/// A reduced receipt may identify an item, but never supplies a deletion
/// target. Keep its id for correlation even after a failed or repaired open.
pub(super) fn deletion_id(item: &Map) -> &Value {
    if truthy(get(item, "read_only")) {
        &car_machine::json::NULL
    } else {
        get(item, "id")
    }
}

/// `_delete(thread, queue_id)`: whether the backend said the delete happened (`is True`); a failure is no.
pub(super) fn delete<H: Host>(
    host: &mut H,
    row: &Row,
    thread: &str,
    queue_id: &Value,
    strict: bool,
) -> bool {
    let Some(queue_id) = text(queue_id) else {
        // Codex's queue ids are text; any other value could not name a row to delete.
        return false;
    };
    if (strict || host.watch_source().queue_fingerprints())
        && !unchanged(host, row, thread, queue_id, strict)
    {
        return false;
    }
    matches!(host.delete_queue(thread, queue_id), Ok(Value::Bool(true)))
}

/// Asked again at the delete, including duplicate receipts and items that returned after a withdrawal: a person can have
/// written over the words since the look that decided it.
fn unchanged<H: Host>(host: &H, row: &Row, thread: &str, id: &str, strict: bool) -> bool {
    let Some(sent) = original(row) else {
        return true;
    };
    let proof = host.proof(row);
    host.watch_source()
        .queued_rows(thread, &proof)
        .map_or(!strict, |items| {
            // An explicit stop still wins when a digest cannot be read. An installation can wait.
            items.iter().any(|item| {
                text(deletion_id(item)) == Some(id)
                    && if strict {
                        text_of(item, "words_hash") == Some(&sent)
                    } else {
                        !others(item, &sent)
                    }
            })
        })
}

pub(super) fn edited<H: Host>(host: &mut H, row: &Row, items: &[Map]) -> Result<bool, Fault> {
    let Some(sent) = original(row) else {
        return Ok(false);
    };
    if items.is_empty() || !items.iter().all(|item| others(item, &sent)) {
        return Ok(false);
    }
    host.transition(
        row,
        "handed_over",
        Some("queued_item_edited"),
        None,
        None,
        Row::new(),
    )?;
    Ok(true)
}

/// A reader which knows only the marker cannot safely take over this claim.
pub fn fingerprinted(row: &Row) -> bool {
    original(row).is_some()
}

/// One look, never a send. Give an edit to its author. For an unchanged item use the ordinary
/// withdrawal window, including its protection against a late delivery, without changing Pause.
pub fn handover<H: Host>(host: &mut H, row: &Row) -> Py<bool> {
    let Some(sent) = original(row) else {
        return Ok(true);
    };
    let (thread, proof) = (thread_of(row), host.proof(row));
    let items = host.watch_source().queued_rows(&thread, &proof)?;
    if items.is_empty() {
        if state_of(row) == Some(RecordState::WithdrawnUnconfirmed)
            && truthy(get(row, "withdraw_deleted"))
        {
            return Ok(true);
        }
        if let Some(id) = text_of(row, "queue_id") {
            let known = host.watch_source().queue_row(&thread, id, &proof)?;
            if truthy(get(&known, "exists")) {
                if truthy(get(&known, "has_marker")) {
                    return Ok(false);
                }
                host.transition(
                    row,
                    "handed_over",
                    Some("queued_item_edited"),
                    None,
                    None,
                    Row::new(),
                )?;
                return Ok(true);
            }
        }
        let history = host.watch_source().marker_rows(&thread, &proof)?;
        if let [one] = &history[..] {
            correlate(host, row, one)?;
            return Ok(true);
        }
        // A launch with no receipt may still turn up. Let this watcher follow it first.
        return Ok(state_of(row) == Some(RecordState::SubmissionUnknown)
            && !stops::following(host, row, host.clock()).map_err(|e| e.class())?);
    }
    if edited(host, row, &items).map_err(|fault| fault.class())? {
        return Ok(true);
    }
    let [item] = &items[..] else { return Ok(false) };
    if text_of(item, "words_hash") != Some(&sent) {
        return Ok(false);
    }
    // A second deletion must never start a fresh release window.
    if stops::settling(row) {
        return Ok(stops::returned_checked(host, row, &items, true, None)
            .map_err(|e| e.class())?
            && host.watch_source().queued_rows(&thread, &proof)?.is_empty());
    }
    let reason = stops::requested(host, row)
        .map_err(|e| e.class())?
        .unwrap_or_else(|| {
            if state_of(row) == Some(RecordState::Queued) && !was_resent(row) {
                "paused"
            } else {
                "paused_unknown"
            }
            .to_owned()
        });
    stops::withdraw_checked(
        host,
        row,
        std::slice::from_ref(deletion_id(item)),
        &reason,
        true,
        None,
    )
    .map_err(|fault| fault.class())?;
    Ok(host.watch_store().get(&key_of(row))?.is_some_and(|after| {
        state_of(&after) == Some(RecordState::WithdrawnUnconfirmed)
            && truthy(get(&after, "withdraw_deleted"))
    }) && host.watch_source().queued_rows(&thread, &proof)?.is_empty())
}
