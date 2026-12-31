//! `control/account.py` (seat S7.3a): the account card (account_switch, v0.6.20) - which account is signed in, and
//! Codex's own sign-out and sign-in started on a thread of its own, then Restart or Not now. The Dashboard's alone.
//! What it asks of Codex - the account read, the switch, the restart and why Codex is busy - is the entry points'
//! [`crate::surfaces::World`]; the switch's and the restart's states live for the life of the process, per home.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use car_machine::json::{Map, Str, Value};

use super::context::Context;
use super::kit::{field, object, text};
use super::resets::{Result, refusal, standing, verdict};
use crate::codex::account::{
    self as codex_account, CANCELLED, FAILED, OUTCOMES, SIGNED_IN, TIMED_OUT,
};
use crate::codex::restart as restarts;
use crate::vocabulary::{ArmingState, Measurement, Refusal};

pub const CAPABILITY: &str = codex_account::CAPABILITY;
pub const WAITING: &str = "waiting";
pub const ASK: &str = "ask";
pub const NOT_NOW: &str = "not_now";
pub const RESTARTING: &str = "restarting";
/// v0.6.27 beta.2 (seat nt-b, AS): a restart that ended with Codex signed in, but not as the account the sign-in read -
/// Codex did not take up the new account. Not restartable: no second restart is offered on its own.
pub const NOT_FOLLOWED: &str = "not_followed";
/// The states Restart may be pressed in.
pub const RESTARTABLE: [&str; 5] = [
    ASK,
    NOT_NOW,
    restarts::NOT_ENDED,
    restarts::NOT_STARTED,
    restarts::FAILED,
];

/// `COUNTED[outcome]`.
fn counted(outcome: &str) -> &'static str {
    match outcome {
        SIGNED_IN => "signed_in",
        CANCELLED => "not_signed_in",
        TIMED_OUT | FAILED => "switch_failed",
        _ => "switch_failed",
    }
}

/// `RESTART_COUNTED[outcome]`.
fn restart_counted(outcome: &str) -> &'static str {
    match outcome {
        restarts::RESTARTED | restarts::SIGNED_OUT => "restarted",
        restarts::NOT_RUNNING => "restart_not_needed",
        _ => "restart_failed",
    }
}

/// `ENDED_COUNTED.get(how)`.
fn ended_counted(how: Option<&str>) -> Option<&'static str> {
    match how {
        Some(restarts::CLOSED) => Some("codex_closed"),
        Some(restarts::ENDED) => Some("codex_ended"),
        _ => None,
    }
}

#[derive(Default)]
struct Held {
    switches: HashMap<String, String>,
    restarts: HashMap<String, String>,
    shown: HashMap<String, Value>,
    /// b2fix: the identity (`codex::account::identity`) of the account the sign-in read, in this process only - what
    /// the restart's read-back is judged by (the card's view holds a plan word that may change and a mask two
    /// addresses may share).
    signed: HashMap<String, Value>,
    // Seat acctmask (#74): the address the kept `shown` was read with, for the card's display alone (memory only).
    addresses: HashMap<String, Value>,
    /// Seat v23w2 (V26): the card's last account read Codex answered, with what it was read from and when.
    reads: HashMap<String, Read>,
}

/// One account read the card keeps ([`card_read`]).
struct Read {
    stamp: String,
    at: std::time::Instant,
    read: Value,
}

/// Seat v23w2 (v0.6.27-beta.6 live acceptance V26): how long the card shows an account read again. The same time the
/// installation's Codex is kept for (`codex::kept::KEPT_FOR`).
pub const READ_KEPT_FOR: std::time::Duration = crate::codex::kept::KEPT_FOR;

fn held() -> std::sync::MutexGuard<'static, Held> {
    static HELD: OnceLock<Mutex<Held>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(Held::default()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn home(runtime: &dyn Context) -> String {
    runtime.paths().home.clone()
}

/// `switching(runtime)`: WAITING while a switch waits, else the last one's outcome word, or None.
pub fn switching(runtime: &dyn Context) -> Option<String> {
    held().switches.get(&home(runtime)).cloned()
}

/// `restarting(runtime)`.
pub fn restarting(runtime: &dyn Context) -> Option<String> {
    held().restarts.get(&home(runtime)).cloned()
}

fn armed(runtime: &dyn Context) -> bool {
    runtime.states(true, &[]).state_of(CAPABILITY) == ArmingState::Armed
}

/// `offered(runtime)`: the capability on and MALR passed on the Codex in force - or, in the v0.6.27 beta.2 (seat nt-b,
/// NARROW-TRY-DESIGN 2.7 AS, DECISIONS.md "The seven narrowed capabilities"), MALR not failed there ([`unmeasured`]).
pub fn offered(runtime: &dyn Context) -> bool {
    // D15 (seat d15f): `try: ... except Exception: return False` - a panic is that raise.
    car_machine::caught::catch(|| {
        armed(runtime)
            && (verdict(runtime, Measurement::Malr) == Some("pass") || unmeasured(runtime))
    })
    .unwrap_or(false)
}

/// Seat nt-b (AS): whether the button is offered although MALR did not pass on the Codex in force - in a world that
/// keeps local evidence (the product's), on a known engine where MALR neither passed nor failed (a FAIL made on another
/// Codex no longer narrows, Q-B). The person starts it every time and its outcome is read back (the sign-in's read, the
/// restart's [`NOT_FOLLOWED`]). False in v0.6.26's world and on an engine that cannot be told (AF6).
pub fn unmeasured(runtime: &dyn Context) -> bool {
    use crate::assessment::{Standing, standing};
    let arming = runtime.arming();
    if !arming.keeps_local_proof() {
        return false;
    }
    let view = arming.view();
    let Some(engine) = crate::arming::engine_version(&view) else {
        return false;
    };
    let table = arming.measured(Some(&view));
    matches!(
        standing(Measurement::Malr, Some(&engine), &table),
        Standing::Unsettled | Standing::FailElsewhere
    )
}

/// `failed(runtime)`: MALR failed.
pub fn failed(runtime: &dyn Context) -> bool {
    // D15 (seat d15f): `try: ... except Exception: return False`.
    car_machine::caught::catch(|| verdict(runtime, Measurement::Malr) == Some("fail"))
        .unwrap_or(false)
}

/// `_shown(found)`: {present, plan, kind, mask} - never the address.
pub fn shown_of(found: &Value) -> Value {
    let present = match found {
        Value::Object(_) => field(found, "present"),
        _ => Value::Null,
    };
    let on = car_machine::pyval::truthy(&present);
    object(vec![
        ("present", present),
        (
            "plan",
            if on {
                field(found, "plan_word")
            } else {
                Value::Null
            },
        ),
        (
            "kind",
            if on {
                field(found, "kind")
            } else {
                Value::Null
            },
        ),
        (
            "mask",
            if on {
                codex_account::mask(&field(found, "email"))
            } else {
                Value::Null
            },
        ),
    ])
}

fn word(found: Option<&str>) -> Value {
    found.map_or(Value::Null, text)
}

/// Whether Codex answered a read: `present` is said (true or false), not None (Codex could not be asked).
fn answered(read: &Value) -> bool {
    matches!(field(read, "present"), Value::Bool(_))
}

/// The card's account read at `now`: `World::account_read`, or - seat v23w2 (v0.6.27-beta.6 live V26: the Advanced
/// page reads the open card again with every read of the window's, and each read started an App Server, a short
/// codex.exe about every 5 s while the card was on screen) - the last read Codex answered for this home, while
/// `World::account_stamp` says the same of what the account comes from (the Codex home, the stamps of its sign-in file
/// and its config) and it is younger than [`READ_KEPT_FOR`]. A sign-in or sign-out in Codex rewrites the sign-in file,
/// so the card shows it at the next read, as v0.6.26's did; a read Codex did not answer is never kept, and a world that
/// cannot say the stamp (the bare one) asks Codex every time. The switch and the restart read Codex themselves.
pub fn card_read(runtime: &dyn Context, now: std::time::Instant) -> Value {
    let world = crate::surfaces::world();
    let paths = runtime.paths();
    // D15: a stamp that panicked is one that cannot be told - the read asks Codex.
    let stamp = world
        .account_stamp
        .as_ref()
        .and_then(|stamp| car_machine::caught::catch(|| stamp(paths)).ok().flatten());
    let home = home(runtime);
    if let Some(stamp) = &stamp
        && let Some(kept) = held().reads.get(&home)
        && kept.stamp == *stamp
        && now
            .checked_duration_since(kept.at)
            .is_some_and(|age| age < READ_KEPT_FOR)
    {
        return kept.read.clone();
    }
    let read = (world.account_read)(paths);
    let mut held = held();
    match stamp {
        Some(stamp) if answered(&read) => {
            held.reads.insert(
                home,
                Read {
                    stamp,
                    at: now,
                    read: read.clone(),
                },
            );
        }
        _ => {
            held.reads.remove(&home);
        }
    }
    read
}

/// `view(runtime)`: advanced-account.
pub fn view(runtime: &dyn Context) -> Result<Value> {
    if !standing(runtime, CAPABILITY) {
        return Ok(refusal(Refusal::NotOn));
    }
    let state = switching(runtime);
    let asked = restarting(runtime);
    let world = crate::surfaces::world();
    let restartable = asked
        .as_deref()
        .is_some_and(|asked| RESTARTABLE.contains(&asked));
    let mut address = Value::Null;
    let shown = if state.as_deref() == Some(WAITING) {
        shown_of(&codex_account::parse(&Value::Null))
    } else if restartable || asked.as_deref() == Some(RESTARTING) {
        let held = held();
        let kept = held.shown.get(&home(runtime)).cloned();
        address = held
            .addresses
            .get(&home(runtime))
            .cloned()
            .unwrap_or(Value::Null);
        kept.filter(car_machine::pyval::truthy)
            .unwrap_or_else(|| shown_of(&codex_account::parse(&Value::Null)))
    } else {
        let read = card_read(runtime, std::time::Instant::now());
        address = field(&read, "email");
        shown_of(&read)
    };
    // D15 (seat d15f): the button is v0.6.26's `offered(runtime)`, whose `except Exception: return False` offers none.
    let (tried, button) = car_machine::caught::catch(|| {
        let measured = verdict(runtime, Measurement::Malr) == Some("pass");
        let tried = !measured && armed(runtime) && unmeasured(runtime);
        (tried, armed(runtime) && (measured || tried))
    })
    .unwrap_or((false, false));
    let mut found = Map::new();
    found.insert(Str::new("done"), Value::Bool(true));
    found.insert(Str::new("refusal"), Value::Null);
    if let Ok(shown) = shown.into_object() {
        // Seat acctmask (#74): the card's address as the saved accounts' list shows it (masked among them, or whole
        // where Show full email addresses is on); `shown` itself keeps v0.6.26's mask, which the restart compares.
        let masked = !matches!(shown.get("mask"), None | Some(Value::Null));
        found.extend(shown);
        if masked {
            found.insert(
                Str::new("mask"),
                super::autoswitch::shown_address(runtime, &address),
            );
        }
    }
    found.insert(Str::new("button"), Value::Bool(button));
    if tried {
        // Seat nt-b (AS): the card says the button is not measured on this Codex (only where it is offered so).
        found.insert(Str::new("unmeasured"), Value::Bool(true));
    }
    found.insert(Str::new("measurement_failed"), Value::Bool(failed(runtime)));
    found.insert(Str::new("switch"), word(state.as_deref()));
    found.insert(
        Str::new("restart"),
        if button {
            word(asked.as_deref())
        } else {
            Value::Null
        },
    );
    found.insert(Str::new("busy"), Value::Array(Vec::new()));
    if button && restartable {
        let busy = (world.restart_busy)(runtime.paths());
        found.insert(
            Str::new("busy"),
            Value::Array(busy.into_iter().map(text).collect()),
        );
    }
    Ok(Value::Object(found))
}

/// `_count(runtime, code)`: the journal's count, a failure costing nothing.
fn count(shared: &std::sync::Weak<dyn super::context::Owner>, code: &str) {
    if let Some(shared) = shared.upgrade() {
        shared.enter(&mut |runtime| {
            // D15 (seat d15f): `try: runtime.state.counted(...) except Exception: pass`.
            let _ = car_machine::caught::catch(|| {
                super::resets::call(runtime, "counted", &[text(CAPABILITY), text(code)], &[])
            });
        });
    }
}

fn not_offered(runtime: &dyn Context) -> Value {
    if !armed(runtime) {
        refusal(Refusal::NotOn)
    } else {
        refusal(Refusal::SwitchUnmeasured)
    }
}

/// `switch(runtime)`: advanced-account-switch.
pub fn switch(runtime: &dyn Context) -> Result<Value> {
    if !offered(runtime) {
        return Ok(not_offered(runtime));
    }
    let home = home(runtime);
    {
        let mut held = held();
        if held.switches.get(&home).map(String::as_str) == Some(WAITING) {
            return Ok(refusal(Refusal::SwitchRunning));
        }
        held.switches.insert(home.clone(), WAITING.into());
        held.restarts.remove(&home);
        held.shown.remove(&home);
        held.signed.remove(&home);
        held.addresses.remove(&home);
        held.reads.remove(&home);
    }
    let me = runtime.owner();
    count(&me, "switch_asked");
    let world = crate::surfaces::world();
    let paths = runtime.paths().clone();
    let job_home = home.clone();
    let job_world = world.clone();
    let job = Box::new(move || {
        // D15: `try: outcome = work(paths) except Exception: outcome = account.FAILED` - a panic is that raise.
        let outcome =
            car_machine::caught::catch(|| (job_world.account_switch)(&paths)).unwrap_or(FAILED);
        let outcome = if OUTCOMES.contains(&outcome) {
            outcome
        } else {
            FAILED
        };
        // D15: the sign-in's read, `except Exception: shown = _shown(account.parse(None))`.
        let found = (outcome == SIGNED_IN).then(|| {
            car_machine::caught::catch(|| (job_world.account_read)(&paths))
                .unwrap_or_else(|_| codex_account::parse(&Value::Null))
        });
        {
            let mut held = held();
            held.switches.insert(job_home.clone(), outcome.into());
            if let Some(found) = found {
                if let Ok(Some(signed)) = codex_account::identity(&found) {
                    held.signed.insert(job_home.clone(), signed);
                }
                held.addresses
                    .insert(job_home.clone(), field(&found, "email"));
                held.shown.insert(job_home.clone(), shown_of(&found));
                held.restarts.insert(job_home.clone(), ASK.into());
            }
        }
        count(&me, counted(outcome));
    });
    // D15 (seat d15f): `try: start(target) except Exception:` - a start that panicked did not start.
    if !car_machine::caught::catch(|| (world.spawn)(job)).unwrap_or(false) {
        held().switches.insert(home, FAILED.into());
        return Ok(refusal(Refusal::StateUnavailable));
    }
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("switch", text(WAITING)),
    ]))
}

/// `restart(runtime, argument)`: advanced-account-restart.
pub fn restart(runtime: &dyn Context, argument: &Map) -> Result<Value> {
    let Some(Value::Bool(now)) = argument.get("now").cloned() else {
        return Ok(refusal(Refusal::InvalidRequest));
    };
    if !offered(runtime) {
        return Ok(not_offered(runtime));
    }
    let home = home(runtime);
    {
        let mut held = held();
        let asked = held.restarts.get(&home).cloned();
        if asked.as_deref() == Some(RESTARTING) {
            return Ok(refusal(Refusal::RestartRunning));
        }
        if !asked
            .as_deref()
            .is_some_and(|asked| RESTARTABLE.contains(&asked))
        {
            return Ok(refusal(Refusal::NothingToRestart));
        }
        if !now {
            held.restarts.insert(home, NOT_NOW.into());
            return Ok(object(vec![
                ("done", Value::Bool(true)),
                ("refusal", Value::Null),
                ("restart", text(NOT_NOW)),
            ]));
        }
    }
    let world = crate::surfaces::world();
    if !(world.restart_busy)(runtime.paths()).is_empty() {
        return Ok(refusal(Refusal::RestartBusy));
    }
    {
        let mut held = held();
        if !held
            .restarts
            .get(&home)
            .is_some_and(|asked| RESTARTABLE.contains(&asked.as_str()))
        {
            return Ok(refusal(Refusal::RestartRunning));
        }
        held.restarts.insert(home.clone(), RESTARTING.into());
    }
    let me = runtime.owner();
    count(&me, "restart_asked");
    let paths = runtime.paths().clone();
    let job_home = home.clone();
    let job_world = world.clone();
    let tried = verdict(runtime, Measurement::Malr) != Some("pass") && unmeasured(runtime);
    let job = Box::new(move || {
        // D15: `try: outcome, how = work(paths) except Exception: outcome, how = restarts.FAILED, None`.
        let (outcome, how) = car_machine::caught::catch(|| (job_world.restart_run)(&paths))
            .unwrap_or((restarts::FAILED, None));
        let outcome = if restarts::OUTCOMES.contains(&outcome) {
            outcome
        } else {
            restarts::FAILED
        };
        // Seat nt-b (AS): where the button was offered unmeasured, the restart is read back - signed in, but not as
        // the account the sign-in read, is NOT_FOLLOWED (the card says to restart Codex yourself). b2fix: told apart by
        // the account's identity, not by the card's view (the same account's plan word may change at Codex's start).
        let shown = if tried && outcome == restarts::RESTARTED {
            let before = held().signed.get(&job_home).cloned();
            // D15: a read-back that panicked is one that failed (as the sign-in's read above): no account found.
            let after = car_machine::caught::catch(|| (job_world.account_read)(&paths))
                .unwrap_or_else(|_| codex_account::parse(&Value::Null));
            // REVIEW-nt NTR-4: only a read that found an account is judged; one that failed or read none is unknown and
            // the restart stays `restarted` (nothing showed the old account).
            let found = car_machine::pyval::truthy(&field(&after, "present"));
            let after = codex_account::identity(&after).ok().flatten();
            match (before, after) {
                (Some(before), Some(after)) if found => Some(before != after),
                _ => None,
            }
        } else {
            None
        };
        let ended = if shown == Some(true) {
            NOT_FOLLOWED
        } else {
            outcome
        };
        held().restarts.insert(job_home, ended.into());
        if let Some(code) = ended_counted(how) {
            count(&me, code);
        }
        count(&me, restart_counted(outcome));
    });
    // D15 (seat d15f): `try: start(target) except Exception:` - a start that panicked did not start.
    if !car_machine::caught::catch(|| (world.spawn)(job)).unwrap_or(false) {
        held().restarts.insert(home, restarts::FAILED.into());
        return Ok(refusal(Refusal::StateUnavailable));
    }
    Ok(object(vec![
        ("done", Value::Bool(true)),
        ("refusal", Value::Null),
        ("restart", text(RESTARTING)),
    ]))
}
