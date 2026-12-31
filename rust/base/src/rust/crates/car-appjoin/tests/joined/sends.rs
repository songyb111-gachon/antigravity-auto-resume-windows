//! One send, asked of the backend itself: it leaves whole and once, or the engine is told that it did not or may have.

use crate::table::{Both, MARKER, Stage};
use crate::world::*;
use car_appjoin::{Backend, LaunchGuard};
use car_machine::json::{Str, Value};
use car_machine::pyval::Py;
use std::cell::Cell;

/// The engine's guard, as it lets a send through.
struct Open {
    prepared: bool,
    permits: bool,
    entered: Cell<u32>,
}

impl LaunchGuard for Open {
    fn claim_clock(&self) -> Option<(f64, f64)> {
        Some((STOP, 0.0))
    }

    fn prepared(&self) -> bool {
        self.prepared
    }
    fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        self.entered.set(self.entered.get() + 1);
        Ok(body(self.permits))
    }
}

fn open() -> Open {
    Open {
        prepared: true,
        permits: true,
        entered: Cell::new(0),
    }
}

fn send(both: &Both, guard: &Open) -> (String, usize) {
    let words = Str::from(format!("Go on.\n{}", MARKER.as_str()));
    let answer = both.backend.send(&both.thread, &words, guard).unwrap();
    let Value::Object(answer) = &answer else {
        panic!("a send answers with a row");
    };
    let Some(Value::Str(word)) = answer.get("outcome") else {
        panic!("a send says how it went");
    };
    (word.as_str().unwrap().to_owned(), both.world.sent())
}

/// Nothing left: the app was not touched, nothing stays prepared, and the engine is told so.
fn untouched(both: &Both, guard: &Open, what: &str) {
    assert_eq!(send(both, guard), ("not_started".to_owned(), 0), "{what}");
    assert_eq!(both.world.prepared.get(), 0, "{what}");
}

#[test]
fn a_send_with_nothing_wrong_goes_out_once() {
    for stage in [Stage::Stopped, Stage::Recorded] {
        let (both, guard) = (Both::new(stage), open());
        assert_eq!(send(&both, &guard), ("accepted".to_owned(), 1), "{stage:?}");
        assert_eq!(guard.entered.get(), 1);
    }
}

#[test]
fn a_send_over_any_fault_does_not_leave_or_is_uncertain() {
    use Call::*;
    for call in Call::ALL {
        for kind in FAULTS {
            let both = Both::new(Stage::Stopped);
            both.world.faults.borrow_mut().insert(call, kind);
            let what = format!("{kind:?} of {call:?}");
            match call {
                Check | Probe | Prepare | Usage | Pending | List => {
                    untouched(&both, &open(), &what)
                }
                Receipt => {
                    assert_eq!(send(&both, &open()), ("unknown".to_owned(), 1), "{what}");
                }
                // Not asked on the way of a send.
                _ => assert_eq!(send(&both, &open()), ("accepted".to_owned(), 1), "{what}"),
            }
        }
    }
}

#[test]
fn a_send_without_a_fact_it_needs_does_not_leave() {
    for fact in [
        "kind",
        "reader",
        "sender",
        "meter",
        "pool",
        "current",
        "owner",
        "running",
        "later",
        "app_continues",
        "view",
        "evidence",
        "window_id",
        "remaining",
        "blocked",
        "live",
        "paid",
    ] {
        let both = Both::new(Stage::Stopped);
        both.world.blank.borrow_mut().insert(fact);
        untouched(&both, &open(), fact);
    }
    for stage in [Stage::Waiting, Stage::Running, Stage::Continued] {
        untouched(&Both::new(stage), &open(), &format!("{stage:?}"));
    }
}

#[test]
fn the_guard_decides_and_what_was_prepared_is_dropped() {
    let refuses = Open {
        prepared: false,
        ..open()
    };
    untouched(
        &Both::new(Stage::Stopped),
        &refuses,
        "the look before the lock",
    );
    assert_eq!(refuses.entered.get(), 0);
    let refuses = Open {
        permits: false,
        ..open()
    };
    untouched(
        &Both::new(Stage::Stopped),
        &refuses,
        "no permission in the lock",
    );
}

#[test]
fn only_words_of_this_very_stop_leave() {
    for words in [
        "Go on.".to_owned(),
        format!("Go on.\n{}00000000000000a2]", P.marker_prefix()),
        format!("{}\n{}", "x".repeat(4096), MARKER.as_str()),
        format!("Go\0on.\n{}", MARKER.as_str()),
    ] {
        let both = Both::new(Stage::Stopped);
        let sent = both.backend.send(&both.thread, &Str::from(words), &open());
        let Ok(Value::Object(answer)) = &sent else {
            panic!("a send answers with a row");
        };
        assert_eq!(answer.get("outcome"), Some(&Value::from("not_started")));
        assert_eq!(both.world.sent(), 0);
    }
}

/// A guard that runs the body twice, and says afterwards that it failed.
struct Twice;

impl LaunchGuard for Twice {
    fn claim_clock(&self) -> Option<(f64, f64)> {
        Some((STOP, 0.0))
    }

    fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value> {
        body(true);
        body(true);
        Err("OperationalError")
    }
}

#[test]
fn one_send_is_one_act_whatever_the_guard_does() {
    let both = Both::new(Stage::Stopped);
    let words = Str::from(format!("Go on.\n{}", MARKER.as_str()));
    let sent = both.backend.send(&both.thread, &words, &Twice).unwrap();
    assert_eq!(both.world.sent(), 1);
    let Value::Object(answer) = &sent else {
        panic!("a send answers with a row");
    };
    assert_eq!(answer.get("outcome"), Some(&Value::from("accepted")));
}

#[test]
fn an_unconditional_receiver_cannot_close_the_last_race() {
    let both = Both::new(Stage::Stopped);
    both.world.blank.borrow_mut().insert("conditional");
    untouched(&both, &open(), "no comparison at the receiver");
}

#[test]
fn preparation_gets_the_saved_reservation_time() {
    let both = Both::new(Stage::Stopped);
    assert_eq!(send(&both, &open()).1, 1);
    assert_eq!(both.world.reserved.get(), Some(STOP));
}

#[test]
fn no_pending_part_is_unknown_at_the_last_look() {
    let both = Both::new(Stage::Stopped);
    both.world.blank.borrow_mut().insert("pending_part");
    untouched(&both, &open(), "queue disappeared after the scan");
}
