//! `control/steer.py` (seat S7.3a): the Dashboard's steer (v0.6.20, issue #50 item 2 - steer_send) - one line asked to
//! be added to the turn running in a conversation, and the steers shown in History. `request` sends nothing: it
//! writes one row `requested` and wakes the watcher, whose errand alone writes it (`engine/steer.rs`).

use std::cmp::Ordering;

use car_machine::domain::ids;
use car_machine::json::{Map, Value};
use car_machine::pyval;

use super::context::Context;
use super::kit::{among, get, int, length, list, shown, text, with};
use super::resets::{Result, arg, call, codex_home, on, refused_here, stale, switched_off, wake};
use crate::vocabulary::{Refusal, SteerState};

pub const CAPABILITY: &str = "steer_send";
/// The steers one conversation and all of them may take in a DAY.
pub const PER_CONVERSATION: i64 = 60;
pub const PER_DAY: i64 = 120;
pub const DAY: f64 = 86400.0;
/// Codex's word for a turn that runs.
pub const RUNNING: &str = "inProgress";
pub const SHOWN: &[&str] = &[
    "steer_id",
    "thread_id",
    "words",
    "state",
    "reason",
    "created_at",
    "finished_at",
];
/// How long History shows a steer.
pub const KEPT: f64 = 30.0 * DAY;
/// `state.steers.WAITING`.
pub const WAITING: &[&str] = &[SteerState::Requested.as_str(), SteerState::Sending.as_str()];

/// `rows(runtime)`: every steer of the last 30 days, newest first; empty where none is or none can be read.
pub fn rows(runtime: &dyn Context) -> Vec<Value> {
    let since = (runtime.now() - KEPT).max(0.0);
    let Ok(found) = call(runtime, "steers", &[Value::Float(since)], &[]) else {
        return Vec::new();
    };
    let mut shown_rows: Vec<Map> = list(&found).iter().map(|row| shown(row, SHOWN)).collect();
    shown_rows.sort_by(|a, b| {
        let key = |row: &Map| (get(row, "created_at"), get(row, "steer_id"));
        let (a, b) = (key(a), key(b));
        let first = pyval::order(&b.0, &a.0)
            .ok()
            .flatten()
            .unwrap_or(Ordering::Equal);
        first.then_with(|| {
            pyval::order(&b.1, &a.1)
                .ok()
                .flatten()
                .unwrap_or(Ordering::Equal)
        })
    });
    shown_rows.into_iter().map(Value::Object).collect()
}

/// `waiting(runtime)`: how many steers wait for the watcher.
pub fn waiting(runtime: &dyn Context) -> i64 {
    match call(runtime, "waiting_steers", &[], &[]) {
        Ok(found) => list(&found)
            .iter()
            .filter(|row| among(&get(row, "state"), WAITING))
            .count() as i64,
        Err(_) => 0,
    }
}

/// `engine.steer.latest_status(home, thread)`: the status of the conversation's latest turn, or None.
pub fn latest_status(home: &str, thread: &Value) -> Option<String> {
    let turns = crate::codex::turns::Turns::new(home, crate::codex::home::codex_os());
    match turns.latest(thread) {
        Ok(Some(turn)) => Some(turn.status),
        _ => None,
    }
}

/// `request(runtime, argument)`: advanced-steer.
pub fn request(runtime: &dyn Context, argument: &Map) -> Result<Value> {
    if stale(runtime, &arg(argument, "generation")) {
        return Ok(refused_here(Refusal::StaleGeneration, runtime));
    }
    let (thread, words) = (arg(argument, "thread_id"), arg(argument, "words"));
    if !ids::is_uuid(&thread) {
        return Ok(refused_here(Refusal::InvalidRequest, runtime));
    }
    if !on(runtime, CAPABILITY) {
        return Ok(refused_here(Refusal::NotOn, runtime));
    }
    if switched_off(runtime, &thread) {
        return Ok(refused_here(Refusal::ConversationOff, runtime));
    }
    if car_policy::classify::continuation::validate_prompt(&words).is_err()
        || length(&words) > super::prompts::words_limit(runtime)
    {
        return Ok(refused_here(Refusal::PromptRefused, runtime));
    }
    let now = runtime.now();
    let Ok(recent) = call(
        runtime,
        "steers",
        &[Value::Float((now - DAY).max(0.0))],
        &[],
    ) else {
        return Ok(refused_here(Refusal::StateUnavailable, runtime));
    };
    let recent = list(&recent);
    let mine = |row: &&Map| pyval::eq(&get(row, "thread_id"), &thread);
    if recent
        .iter()
        .filter(mine)
        .any(|row| among(&get(row, "state"), WAITING))
    {
        return Ok(refused_here(Refusal::BeingSent, runtime));
    }
    if recent.len() as i64 >= PER_DAY
        || recent.iter().filter(mine).count() as i64 >= PER_CONVERSATION
    {
        return Ok(refused_here(Refusal::QueueFull, runtime));
    }
    // The audit's F20 (seat fixb): a Codex home that cannot be named refuses with state_unavailable, as the card's
    // own unreadable turns do; the reference asked `inuse.home` outside its try and the bridge's hook raised. A test's
    // asker below is still asked first with None (seat proxy5f3), as before the merge (seat beta1).
    let home = codex_home(runtime);
    // A test's patch of the reference's `steer.latest_status` answers first (crate::asked; never in the product).
    // Where car-adv names no Codex home here (the advanced proxy refuses a default one), the patch is asked with None
    // and the asker hands it the reference's own `inuse.home(runtime.paths)`, or says its raise (seat proxy5f3);
    // car-adv reads no home then. Without an asker, no home is F20's state_unavailable (the reference raised).
    let target = match crate::asked::ask(
        "control.steer.latest_status",
        &[home.as_deref().map_or(Value::Null, text), thread.clone()],
    ) {
        Some(Ok(found)) => pyval::eq(&found, &text(RUNNING)).then(car_platform::ipc_pipe::uuid4),
        Some(Err(class)) => {
            return Err(crate::state::Error::python(
                super::resets::class_of(&class),
                "the test's latest_status raised",
            ));
        }
        None => {
            let Ok(home) = home else {
                return Ok(refused_here(Refusal::StateUnavailable, runtime));
            };
            crate::codex::turns::Turns::new(&home, crate::codex::home::codex_os())
                .latest(&thread)
                .ok()
                .flatten()
                .filter(|turn| turn.status == RUNNING && ids::is_uuid(&text(&turn.turn_id)))
                .map(|turn| turn.turn_id)
        }
    };
    let Some(target) = target else {
        return Ok(refused_here(Refusal::NoTurnRunning, runtime));
    };
    let bounds = Value::Array(vec![int(DAY as i64), int(PER_DAY), int(PER_CONVERSATION)]);
    // A steer is claimed only once. Keep the turn UUID in the existing private UUID slot
    // until that claim. The watcher generates the pipe message UUID when it writes.
    let made = super::resets::state(runtime, "add_steer")
        .and_then(|state| {
            state.add_current_steer(
                &thread,
                &words,
                &text(&target),
                &Value::Float(now),
                &bounds,
                &arg(argument, "generation"),
            )
        })
        .map(int);
    let steer = match made {
        Ok(steer) => steer,
        Err(error) if error.class() == "SteerRefused" => {
            let refusal = if error.word() == Some("being_sent") {
                Refusal::BeingSent
            } else {
                Refusal::QueueFull
            };
            return Ok(refused_here(refusal, runtime));
        }
        Err(error) => return Ok(refused_here(super::kit::unwritten(&error), runtime)),
    };
    wake(runtime);
    Ok(with(
        super::prompts::view(runtime),
        vec![("done", Value::Bool(true)), ("steer", steer)],
    ))
}

/// Only the exact running turn the person chose can accept this steer.
pub fn same_turn(expected: &Value, latest: Option<(&str, &str)>) -> bool {
    matches!(latest, Some((id, RUNNING)) if ids::is_uuid(expected) && *expected==text(id))
}

#[test]
fn a_turn_started_in_the_same_second_is_still_a_different_turn() {
    let first = "11111111-1111-4111-8111-111111111111";
    let next = "22222222-2222-4222-8222-222222222222";
    let expected = text(first);
    assert!(same_turn(&expected, Some((first, RUNNING))));
    assert!(!same_turn(&expected, Some((next, RUNNING))));
    assert!(!same_turn(&expected, Some((first, "completed"))));
    assert!(!same_turn(&expected, None));
}
