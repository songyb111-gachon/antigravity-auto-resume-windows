//! Seat auditbugs (REVRACE-FINDINGS, inherited 1; v0.6.26 `hook/handler.py:213`): the Stop hook's handler gives its
//! worker a budget, and once the budget is over with no claim begun it passes and the process ends. The worker checked
//! the budget, then said it was claiming: a worker that stalled between the two (a busy PC) found the handler already gone
//! past its budget and still began the claim. The claim could commit - the shared claim taken for that turn - while the
//! handler had written nothing and ended, so Codex ended the turn and the watcher, finding the turn claimed, did not
//! continue it either.
//!
//! The proof is ordered: the stand-in's clock reads a time inside the budget and then waits for the test, which lets it go
//! only after `main_within` has passed and returned. The claim must not begin after that.

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use car_adv_hook::hook::handler::{Budget, Hands, main_within};
use car_adv_machine::vocabulary::HookOutcome;
use car_machine::json::{Map, Str, Value};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const TURN: &str = "0a1b2c3d-0002-7000-8000-000000000001";

fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
}

fn stop() -> Vec<u8> {
    format!(
        r#"{{"hook_event_name": "Stop", "session_id": "{THREAD}", "turn_id": "{TURN}", "stop_hook_active": false}}"#
    )
    .into_bytes()
}

/// A Stop the hook may continue: the capability on, the defaults, a server-overloaded failure of the named turn.
struct Gated {
    /// The time the clock answers: one inside the budget.
    at: f64,
    /// Where the clock waits after reading (None: it does not wait), and where it says it is waiting.
    gate: Mutex<Option<(Sender<()>, Receiver<()>)>>,
    claimed: Arc<AtomicBool>,
    gone: Mutex<Sender<()>>,
}

impl Drop for Gated {
    fn drop(&mut self) {
        let _ = self.gone.lock().unwrap().send(());
    }
}

impl Hands for Gated {
    fn armed(&self) -> Result<bool, String> {
        Ok(true)
    }
    fn settings(&self) -> Result<Value, String> {
        let mut values = car_policy::settings::defaults();
        values.insert(Str::from("continuation_language"), Value::from("en"));
        Ok(Value::Object(values))
    }
    fn latest(&self, _thread: &str) -> Result<Value, String> {
        let mut row = Map::new();
        for (key, value) in [
            ("thread_id", Value::from(THREAD)),
            ("turn_id", Value::from(TURN)),
            ("status", Value::from("failed")),
            ("started_at", Value::Float(1_763_999_900.0)),
            ("completed_at", Value::Float(1_763_999_910.0)),
            ("ordinal", Value::from(4)),
            (
                "error_json",
                Value::from(r#"{"codexErrorInfo": "serverOverloaded", "message": "x"}"#),
            ),
        ] {
            row.insert(Str::from(key), value);
        }
        Ok(Value::Object(row))
    }
    fn claim(
        &self,
        _failure: &Map,
        _turn_key: &str,
        _now: f64,
    ) -> Result<Option<HookOutcome>, String> {
        self.claimed.store(true, Ordering::SeqCst);
        Ok(Some(HookOutcome::Blocked))
    }
    fn clock(&self) -> f64 {
        let at = self.at;
        if let Some((waiting, go)) = self.gate.lock().unwrap().take() {
            waiting.send(()).unwrap();
            go.recv().unwrap();
        }
        at
    }
    fn variable(&self, _name: &str) -> Option<String> {
        None
    }
    fn languages(&self) -> Vec<String> {
        vec!["en-US".to_owned()]
    }
}

struct Made {
    hands: Arc<dyn Hands>,
    claimed: Arc<AtomicBool>,
    gone: Receiver<()>,
}

fn made(gate: Option<(Sender<()>, Receiver<()>)>) -> Made {
    let claimed = Arc::new(AtomicBool::new(false));
    let (gone_tx, gone) = channel();
    let hands: Arc<dyn Hands> = Arc::new(Gated {
        at: now(),
        gate: Mutex::new(gate),
        claimed: claimed.clone(),
        gone: Mutex::new(gone_tx),
    });
    Made {
        hands,
        claimed,
        gone,
    }
}

fn argv() -> Vec<String> {
    vec!["--home".to_owned(), "C:\\nowhere".to_owned()]
}

#[test]
fn with_nothing_stalled_the_stand_in_is_claimed_and_blocked() {
    // The control: the same case, no stall, a budget it keeps - the claim is made and the block written.
    let Made {
        hands,
        claimed,
        gone,
    } = made(None);
    let mut out = Vec::new();
    let limits = Budget {
        budget: 30.0,
        margin: 0.6,
        grace: 3.0,
    };
    let code = main_within(
        &argv(),
        Box::new(Cursor::new(stop())),
        &mut out,
        Some(hands),
        None,
        limits,
    );
    assert_eq!(code, 0);
    gone.recv().unwrap();
    assert!(
        claimed.load(Ordering::SeqCst),
        "the stand-in reaches the claim"
    );
    assert!(
        String::from_utf8_lossy(&out).contains("\"block\""),
        "{:?}",
        String::from_utf8_lossy(&out)
    );
}

#[test]
fn a_worker_that_stalled_past_the_budget_before_its_claim_does_not_claim() {
    let (waiting_tx, waiting) = channel();
    let (go, go_rx) = channel();
    let Made {
        hands,
        claimed,
        gone,
    } = made(Some((waiting_tx, go_rx)));
    let mut out = Vec::new();
    let limits = Budget {
        budget: 0.2,
        margin: 0.1,
        grace: 3.0,
    };
    // The worker reads its clock inside the budget and stalls there; the handler waits its budget, finds no claim begun,
    // and passes.
    let code = main_within(
        &argv(),
        Box::new(Cursor::new(stop())),
        &mut out,
        Some(hands),
        None,
        limits,
    );
    assert_eq!(code, 0);
    assert!(out.is_empty(), "the handler passed: nothing written");
    waiting.recv().unwrap();
    // Only now does the worker go on - the handler has already passed and its process would end here.
    go.send(()).unwrap();
    gone.recv().unwrap();
    assert!(
        !claimed.load(Ordering::SeqCst),
        "the claim began after the handler had passed: the turn is claimed and nobody continues it"
    );
}
