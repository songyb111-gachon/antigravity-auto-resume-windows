//! Seat nufix2 (v0.6.27 beta.3; REVIEW-nu11 NU11R-4, NU11-13-DESIGN 1.3): on the second route core's add carries a
//! fresh client id that core does not hold, and the unchanged watch copies the queued (and the delivered) item's client
//! id into `recovery_client_id`, as v0.6.26 does for every queued item that carries one. What is held here: no reader
//! takes such an id - one that is not the id core derives for the record (`ids::continuation_client_id`) - as a proof or
//! as a reason to send. The record's proof stays its marker (`proof_of`), and K8's resend window can only be refused by
//! it, never opened.

use car_engine::Engine;
use car_machine::domain::ids;
use car_machine::json::{Map, Str, Value};
use car_policy::classify::gates::{RESENDABLE, resend_candidate};

const KEY: &str = "00000000000000000000000000000000000000000000000000000000000000a1";
const MARKER: &str = "[codex-auto-resume:00000000a1]";
/// A uuid4 such as the route's add carries: not the id core derives for KEY.
const FRESH: &str = "0f1e2d3c-4b5a-4968-8776-655443322110";
const NOW: f64 = 1_790_000_000.0;

fn row(client: Option<&str>) -> Map {
    let mut row = Map::new();
    let mut put = |name: &str, value: Value| {
        row.insert(Str::from(name), value);
    };
    put("interruption_id", Value::from(KEY));
    put("marker", Value::from(MARKER));
    put("state", Value::from("submission_unknown"));
    put("last_error", Value::from(RESENDABLE[0]));
    put("queue_id", Value::Null);
    put("first_queued_at", Value::Null);
    put("submitted_at", Value::Float(NOW - 100.0));
    put("cancel_requested", Value::from(0));
    put("hold", Value::Null);
    put("gate_eval", Value::Null);
    put(
        "recovery_client_id",
        client.map_or(Value::Null, Value::from),
    );
    row
}

#[test]
fn a_fresh_client_id_in_the_record_is_never_its_proof() {
    assert_ne!(FRESH, ids::continuation_client_id(KEY));
    assert_eq!(Engine::proof_of(&row(None)), MARKER);
    assert_eq!(Engine::proof_of(&row(Some(FRESH))), MARKER);
    // Only the id core derives is a proof of its own (P15): the contrast that makes the case meaningful.
    let derived = ids::continuation_client_id(KEY);
    assert_eq!(Engine::proof_of(&row(Some(&derived))), derived);
}

#[test]
fn a_fresh_client_id_can_only_refuse_a_resend_never_open_one() {
    let window = (50.0, 200.0);
    // The same record without a client id is a candidate: the case is meaningful.
    assert!(resend_candidate(&row(None), NOW, window));
    assert!(!resend_candidate(&row(Some(FRESH)), NOW, window));
    // And never where the record is not one already: a queued record with the fresh id is no candidate either way.
    let mut queued = row(Some(FRESH));
    queued.insert(Str::from("first_queued_at"), Value::Float(NOW - 90.0));
    assert!(!resend_candidate(&queued, NOW, window));
}
