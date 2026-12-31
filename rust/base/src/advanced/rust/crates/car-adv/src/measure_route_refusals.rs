//! MQR's refused adds: R4's refusal of a malformed add and R4b's in the throwaway conversation itself.

use super::*;

/// Whether Codex answered with one of the errors of design 1.3's row. Core takes -32601 and -32602 as refused before
/// acting; -32600 it does not since v0.6.30, because the handler gives it too. What it leaves behind is still measured.
fn in_the_row(answer: &AddAnswer) -> bool {
    let AddAnswer::Error(error) = answer else {
        return false;
    };
    matches!(get(error, "code"), Some(Value::Int(code)) if matches!(code.as_i64(), Some(-32602..=-32600)))
}

// ------------------------------------------------------------------------------------------------ R4 - an add refused
/// R4: an add to a conversation no one has, by the helper's own request so the refusal's number is seen, its answer
/// read by core's own rule (`add_receipt`). Decides only design 1.3's error row.
pub(super) fn refused(
    ctx: &mut Context<'_>,
    backend: &mut Backend,
    source: Option<&LocalSource>,
    thread: &str,
) -> Map {
    let mut seen = Map::new();
    let marker = marker_of(&ctx.world.uuid4());
    let words = format!("{M2B_PROMPT}\n\n{marker}");
    let client = ctx.world.uuid4();
    let answered = Protocol::open_helper(backend)
        .ok()
        .and_then(|helper| helper.queue_add(ABSENT_THREAD, &words, &client).ok())
        .map(car_codex::appserver::PendingAdd::answer);
    let Some(answered) = answered else {
        put(&mut seen, "refusal_seen", flag(false));
        put(&mut seen, "error_row_holds", flag(false));
        return seen;
    };
    put(&mut seen, "refusal_seen", flag(true));
    let receipt = car_codex::transport::add_receipt(answered.clone());
    let code = match &answered {
        AddAnswer::Error(error) => get(error, "code").cloned(),
        _ => None,
    };
    if let Some(code @ Value::Int(_)) = code {
        put(&mut seen, "refusal_code", code);
    }
    let by_core = is_str_eq(receipt.get("error_code"), "queue_add_refused");
    put(&mut seen, "refused_before_acting", flag(by_core));
    if let AddAnswer::Result(result) = &answered
        && let Some(id) = car_codex::transport::added_queue_id(result)
    {
        // The add to nobody's conversation was accepted: our own item is withdrawn again, and the row does not hold.
        put(&mut seen, "accepted_for_absent", flag(true));
        let _ = backend.delete_queue(ABSENT_THREAD, &id);
    }
    // Any row under that id or with the probe's marker, in the absent conversation or in the throwaway.
    let queued = |id: &str| source.and_then(|source| source.queued_rows(id, &marker).ok());
    let (under_absent, under_thread) = (queued(ABSENT_THREAD), queued(thread));
    let checked = under_absent.is_some() && under_thread.is_some();
    put(&mut seen, "refusal_checked", flag(checked));
    let queued_after = under_absent.is_some_and(|rows| !rows.is_empty())
        || under_thread.is_some_and(|rows| !rows.is_empty());
    if checked {
        put(&mut seen, "queued_after_refusal", flag(queued_after));
    }
    put(
        &mut seen,
        "error_row_holds",
        flag(in_the_row(&answered) && checked && !queued_after),
    );
    seen
}

// ------------------------------------------------------------------------------------------------ R4b - a refusal in the conversation
/// R4b: does an add that Codex refuses on a conversation that exists ever leave a queued row? Codex's App Server also
/// answers -32600 for an error raised inside the add's handler, after which a row may already be written. R4 asks a
/// conversation nobody has (refused at the lookup); R4b asks the throwaway one: two adds through the helper, the second
/// repeating the first's client id (a well-formed add the handler itself may refuse), then every row holding R4b's own
/// marker is read and withdrawn by core's `delete_queue`. It runs only where nothing takes the queue at once (R2's and
/// R3's states), so no turn is spent. Decides only `r4b_error_row_holds`, never the verdict; an item of its own that
/// cannot be withdrawn ends the run (a FAIL where it is still queued, blocked where the queue cannot be read).
pub(super) fn refused_in_thread(
    ctx: &mut Context<'_>,
    backend: &mut Backend,
    source: Option<&LocalSource>,
    thread: &str,
) -> (Map, Option<End>) {
    let mut seen = Map::new();
    put(&mut seen, "r4b_ran", flag(true));
    let marker = marker_of(&ctx.world.uuid4());
    let words = format!("{M2B_PROMPT}\n\n{marker}");
    let reads = Reads {
        source,
        thread,
        marker: &marker,
    };
    let client = ctx.world.uuid4();
    let ask = |backend: &mut Backend| {
        Protocol::open_helper(backend)
            .ok()
            .and_then(|helper| helper.queue_add(thread, &words, &client).ok())
            .map(PendingAdd::answer)
    };
    let accepted_id = |answer: &Option<AddAnswer>| match answer {
        Some(AddAnswer::Result(result)) => car_codex::transport::added_queue_id(result),
        _ => None,
    };
    let first = ask(backend);
    let mut answered: Vec<String> = accepted_id(&first).into_iter().collect();
    put(&mut seen, "r4b_first_accepted", flag(!answered.is_empty()));
    if !answered.is_empty() {
        let second = ask(backend);
        if let Some(AddAnswer::Error(error)) = &second
            && let Some(code @ Value::Int(_)) = get(error, "code")
        {
            put(&mut seen, "r4b_refusal_code", code.clone());
        }
        let refused = second.clone().is_some_and(|answer| {
            let receipt = car_codex::transport::add_receipt(answer);
            is_str_eq(receipt.get("error_code"), "queue_add_refused")
        });
        put(&mut seen, "r4b_refused_by_core", flag(refused));
        let refused = second.as_ref().is_some_and(in_the_row);
        if let Some(id) = accepted_id(&second) {
            put(&mut seen, "r4b_duplicate_accepted", flag(true));
            answered.push(id);
        }
        // Any row holding R4b's marker under an id no add answered is the refused add's.
        let rows = reads.queued();
        put(&mut seen, "r4b_checked", flag(rows.is_some()));
        let left_by_refusal = rows
            .as_ref()
            .map(|rows| rows.iter().any(|id| !answered.contains(id)));
        if refused && let Some(left) = left_by_refusal {
            put(&mut seen, "r4b_queued_after_refusal", flag(left));
        }
        put(
            &mut seen,
            "r4b_error_row_holds",
            flag(refused && left_by_refusal == Some(false)),
        );
    }
    let withdrawn = withdraw_ours(backend, &reads, &answered);
    note_withdrawn(&mut seen, "r4b_", withdrawn);
    let end = match withdrawn {
        Some(true) => None,
        Some(false) => Some(End::Fail(
            "core's delete did not withdraw R4b's item, which is still queued",
        )),
        None => Some(End::Blocked(
            "Codex's queue could not be read after R4b withdrew its items: look at the throwaway conversation's queue, then run mqr again",
        )),
    };
    (seen, end)
}
