//! What an incoming Standard watcher cannot follow.
use super::*;
use std::time::{Duration, Instant};

impl car_policy::plug::Plug for OneMessage {
    fn delivery(&self, _: &Value) -> car_policy::plug::Hook<car_policy::plug::Alternative> {
        use car_policy::plug::{Alternative, Answer};
        Ok(if self.0.lock().unwrap().marker_free {
            Answer::Is(Alternative::ClientId)
        } else {
            Answer::Defer
        })
    }
    fn edition(&self) -> car_policy::plug::Edition {
        car_policy::plug::Edition::Advanced
    }
    fn wants(&self, point: car_policy::plug::Point) -> Result<bool, car_policy::plug::HookFailed> {
        Ok(matches!(
            point,
            car_policy::plug::Point::Records
                | car_policy::plug::Point::Moved
                | car_policy::plug::Point::Delivery
        ))
    }
    fn records(&self, view: &dyn car_policy::plug::View) -> car_policy::plug::Hook<Vec<Value>> {
        let one = self.0.lock().unwrap();
        let ended = ["handed_over", "delivered", "unproven"];
        if one.thread.is_empty()
            || one.told.iter().any(|each| ended.contains(&each.as_str()))
            || (one.told.last().is_some_and(|s| s == "withdrawn") && one.sent.is_some())
        {
            return Ok(car_policy::plug::Answer::Is(Vec::new()));
        }
        let (state, words, at, queue) = match &one.sent {
            None if view.watch_only() => return Ok(car_policy::plug::Answer::Is(Vec::new())),
            None => (
                "waiting",
                "Go on with the list".into(),
                Value::Null,
                Value::Null,
            ),
            Some((queue, at)) => ("in_flight", Value::Null, Value::Float(*at), queue.clone()),
        };
        let marker = car_machine::domain::ids::short_marker(MESSAGE);
        Ok(car_policy::plug::Answer::Is(vec![Value::Object(
            [
                ("record_id", MESSAGE.into()),
                ("thread_id", one.thread.as_str().into()),
                ("marker", marker.into()),
                ("purpose", "message".into()),
                ("ordinal", Value::Null),
                ("state", state.into()),
                ("words", words),
                ("sent_at", at),
                ("queue_id", queue),
                ("withdraw", Value::Bool(one.withdraw)),
            ]
            .into_iter()
            .map(|(name, value): (&str, Value)| (name.into(), value))
            .collect(),
        )]))
    }
    fn resumes_after_pause(&self, _: &str) -> Result<bool, car_policy::plug::HookFailed> {
        let one = self.0.lock().unwrap();
        Ok(!one.forgot_words && !one.withdraw)
    }
    fn moved(&self, record: &Value, state: &str) -> car_policy::plug::Hook<()> {
        let mut one = self.0.lock().unwrap();
        if let Value::Object(row) = record
            && row.get("record_id") == Some(&Value::from(MESSAGE))
        {
            if state == "sent" {
                one.sent = Some((row["queue_id"].clone(), BASE + 1.0));
            }
            if state != "waiting" {
                one.reason = row.get("reason").cloned();
                if state == "withdrawn"
                    && one.reason == Some("paused".into())
                    && !one.forgot_words
                    && !one.withdraw
                {
                    one.sent = None;
                }
                one.told.push(state.to_owned());
            }
        }
        Ok(car_policy::plug::Answer::Defer)
    }
}

fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(30)
}

#[test]
fn an_outgoing_message_does_not_hold_dispatch_while_waiting_for_codex() {
    let plug = OneMessage::default();
    let mut w = World::new("message-lock", &|_, _, _| {
        Arc::new(Guarded::new(Box::new(plug.clone())))
    });
    let lock = Arc::new(std::sync::Mutex::new(()));
    w.engine.dispatch_lock = Some(lock.clone());
    let free = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = free.clone();
    meter::during("backend.send", move || seen.set(lock.try_lock().is_ok()));
    plug.0.lock().unwrap().thread = w.conversation();
    w.tick(1.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    assert!(free.get());
}

#[test]
fn a_replacement_never_discards_a_message_that_cannot_resume() {
    let (mut w, plug) = message("no-copy");
    plug.0.lock().unwrap().forgot_words = true;
    restarted(&mut w, &plug);
    assert!(!w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
}

#[test]
fn two_items_with_the_same_proof_do_not_authorize_replacement() {
    let (mut w, plug) = message("leave-twins");
    queue_db(&w)
        .execute(
            "INSERT INTO queued_items SELECT '00000000-0000-4000-8000-0000000000ff', thread_id,
        payload_json, queue_order+1, NULL, NULL FROM queued_items",
            [],
        )
        .unwrap();
    restarted(&mut w, &plug);
    assert!(!w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 2);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
}

#[test]
fn leaving_the_edition_takes_back_its_queue_without_a_send_or_a_pause() {
    let (mut w, plug) = message("leave");
    restarted(&mut w, &plug);
    assert!(w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 0);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdrawn"]);
    assert_eq!(plug.0.lock().unwrap().reason, Some("paused".into()));
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
    assert!(car_machine::pyval::truthy(
        &w.store.settings().unwrap()["enabled"]
    ));
    restarted(&mut w, &plug);
    w.tick(5.);
    w.tick(5.);
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdrawn", "sent"]);
}

#[test]
fn losing_the_queue_refuses_the_change_until_the_outgoing_edition_can_finish() {
    let (mut w, plug) = message("leave-busy");
    restarted(&mut w, &plug);
    assert!(!w.engine.finish_records(Instant::now()));
    assert_eq!(queued(&w), 1);
    let lock = queue_db(&w);
    lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(!w.engine.finish_records(deadline()));
    lock.execute_batch("ROLLBACK").unwrap();
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
    assert!(w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 0);
}

#[test]
fn an_edit_survives_the_outgoing_watchers_restart() {
    let (mut w, plug) = message("leave-edit");
    edit_queued(&w, "Go on with the list", "Only the first of the list");
    restarted(&mut w, &plug);
    assert!(w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "handed_over"]);
}

#[test]
fn a_marker_without_comparable_words_keeps_the_original_in_flight() {
    let (mut w, plug) = message("leave-multipart");
    // Two text parts keep the marker, but no longer yield a single digest.
    let db = queue_db(&w);
    db.execute(
        "UPDATE queued_items SET payload_json=json_insert(payload_json,
         '$.UserInput.content[#]',json_object('type','text','text','extra'))",
        [],
    )
    .unwrap();
    restarted(&mut w, &plug);
    assert!(!w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
    db.execute(
        "UPDATE queued_items SET payload_json=json_remove(payload_json,'$.UserInput.content[#-1]')",
        [],
    )
    .unwrap();
    assert!(w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 0);
}

#[test]
fn a_damaged_receipt_is_not_evidence_of_an_edit() {
    let (mut w, plug) = message("leave-damaged");
    let original = w.store.queue_digest(MESSAGE, None).unwrap().unwrap();
    w.store.queue_digest(MESSAGE, Some("truncated")).unwrap();
    restarted(&mut w, &plug);
    assert!(!w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
    w.store.queue_digest(MESSAGE, Some(&original)).unwrap();
    assert!(w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 0);
    assert_eq!(plug.0.lock().unwrap().reason, Some("paused".into()));
}

#[test]
fn a_missing_comparison_never_authorizes_automatic_deletion() {
    let (mut w, plug) = message("leave-unknown");
    let proof = w.store.state_dir.join("usage-answers.sqlite");
    if proof.exists() {
        std::fs::rename(&proof, proof.with_extension("missing")).unwrap();
    }
    restarted(&mut w, &plug);
    assert!(!w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 1);
    assert_eq!(plug.0.lock().unwrap().told, ["sent"]);
    std::fs::rename(proof.with_extension("missing"), &proof).unwrap();
    assert!(w.engine.finish_records(deadline()));
    assert_eq!(queued(&w), 0);
    assert_eq!(plug.0.lock().unwrap().told, ["sent", "withdrawn"]);
}
