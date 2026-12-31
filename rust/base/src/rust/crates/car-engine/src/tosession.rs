//! A continuation sent to a conversation another Codex session holds (v0.6.16-beta.4, P16's TO_SESSION)
//! (`engine/tosession.py`).
//!
//! Where `loaded()` says "elsewhere" and the plug answers TO_SESSION at P16, core sends its own words with its marker
//! through its own backend, under the one claim, the thread_available gate passed with the word `session` - and only
//! while the same session, by pid and creation time, still holds it at the re-check under the dispatch lock.

use car_machine::hash::{hex, sha256};
use car_machine::json::{self, Options, Value};
use car_machine::pyval;
use car_policy::classify::gates::{PASS, SESSION, Vector, decode_gates, gate};
use car_policy::plug::{Alternative, UnloadedAnswer};

use crate::dispatch::Route;
use crate::py::{self, get, s, with};
use crate::{Engine, Row};

/// The cache version's existing private stamp (1 means no readable version).
pub fn sdk_stamp(version: &str) -> i64 {
    if version.is_empty() {
        return 1;
    }
    let bytes = sha256(version.as_bytes());
    (i64::from_le_bytes(bytes[..8].try_into().expect("eight bytes")) & (i64::MAX >> 1)) + 2
}

fn owner(held: &Value) -> String {
    let encoded = json::to_string(held, &Options::new()).expect("process identity");
    hex(&sha256(encoded.as_bytes()))
}

/// A private member alongside the session gate. Both gate readers ignore extra
/// names. The next claim replaces the whole vector, including this binding.
pub fn session_gates(gates: &str, held: &Value) -> Option<String> {
    let Value::Array(identity) = held else {
        return None;
    };
    let sdk = sdk_stamp(py::text(identity.get(2)?)?);
    let prefix = gates.strip_suffix('}')?;
    Some(format!(
        r#"{prefix},"session_owner":["{}",{sdk}]}}"#,
        owner(held)
    ))
}

pub use car_scheduler::watch::session_owner;

impl Engine {
    /// Only the dispatch that passed the final checks can bind the queue.
    /// No external send can start before this write, even on the pool.
    pub(crate) fn bind_session(&mut self, claim: &Row) -> pyval::Py<()> {
        let thread = s(claim, "thread_id");
        let held = self.session_holders.remove(&thread).ok_or("ValueError")?;
        let gates = py::text_of(claim, "gate_eval").ok_or("ValueError")?;
        if let Some(bound) = session_gates(gates, &held) {
            self.store.update(
                &s(claim, "interruption_id"),
                &py::row(vec![("gate_eval", Value::from(bound.as_str()))]),
                None,
                None,
                0,
            )?;
        }
        // Keep ordinary sessions' v0.6.26 rows byte for byte.
        if self.session_holders.len() >= 4096 {
            self.session_holders.clear();
        }
        self.session_holders.insert(submission(claim), held);
        self.loaded_cache.remove(&thread);
        Ok(())
    }

    /// `to_session(row)`: whether `row` was sent to a conversation another Codex session held.
    pub fn to_session(row: &Row) -> bool {
        decode_gates(get(row, "gate_eval")).get("thread_available")
            == Some(&(PASS.to_string(), SESSION.to_string()))
    }

    /// `_session(row, loaded, vector)`: P16 for a conversation another Codex session holds - TO_SESSION, with the
    /// holder's identity kept for the re-check under the lock; or None, core's own wait.
    pub(crate) fn session(
        &mut self,
        row: &Row,
        loaded: &Value,
        vector: &mut Vector,
    ) -> Option<Route> {
        let held = self.backend.session_holder();
        if !pyval::is(loaded, "elsewhere")
            || self.plug.is_null()
            || vector.or_unknown("consent").0 != PASS
            || matches!(held, Value::Null)
        {
            return None;
        }
        let mut told = with(
            row,
            vec![
                ("holder", Value::from("session")),
                ("app", Value::Bool(true)),
            ],
        );
        if let Value::Array(identity) = &held
            && let Some(version @ Value::Str(_)) = identity.get(2)
        {
            told.insert("agent_host_version".into(), version.clone());
        }
        let answer = self.plug.unloaded(&Value::Object(told));
        if !matches!(answer, UnloadedAnswer::Queued(Alternative::ToSession)) {
            return None;
        }
        self.session_holders.insert(s(row, "thread_id"), held);
        vector.set("thread_available", gate(PASS, SESSION));
        Some(Route::Queued(Alternative::ToSession))
    }

    /// `_session_reason(row, loaded, now)`: why a continuation sent to another session is taken back now, or None.
    pub fn session_reason(&self, row: &Row, loaded: &Value, now: f64) -> Option<String> {
        let submitted = py::or_number(get(row, "submitted_at"), now).unwrap_or(now);
        let due = now - submitted >= self.options.delivery_timeout_seconds;
        // A standard watcher may open a store left by the advanced edition.
        // It must make no additional backend calls, even on such a row.
        if self.plug.is_null() {
            return if pyval::is(loaded, "notLoaded") {
                Some("session_ended".into())
            } else {
                due.then(|| {
                    if pyval::is(loaded, "loaded") {
                        "expired"
                    } else {
                        "session_expired"
                    }
                    .into()
                })
            };
        }
        let stamped = session_owner(get(row, "gate_eval"));
        let kept = self.session_holders.get(&submission(row));
        let present = if pyval::is(loaded, "elsewhere") {
            let held = self.backend.session_holder();
            if matches!(held, Value::Null) {
                None
            } else if stamped.is_none()
                && kept.is_none()
                && matches!(&held, Value::Array(identity) if matches!(identity.get(2), Some(Value::Str(_))))
            {
                // A pre-binding Agents item cannot prove a match after upgrade.
                // At its deadline take it back as a changed holder, without a miss.
                due.then_some(false)
            } else if let Some((expected, _)) = &stamped {
                Some(*expected == owner(&held))
            } else {
                kept.map(|expected| py::eq(&held, expected))
            }
        } else if pyval::is(loaded, "notLoaded")
            || pyval::is(loaded, "loaded")
            || self
                .backend
                .holder(&s(row, "thread_id"))
                .and_then(Result::ok)
                .is_some_and(|word| pyval::is(&word, "none") || pyval::is(&word, "ours"))
        {
            Some(false)
        } else {
            None
        };
        let uncertain = crate::rec::state_of(row) == Some(crate::RecordState::SubmissionUnknown);
        if present == Some(false) && !uncertain {
            return Some("session_ended".into());
        }
        if !due && present != Some(false) {
            return None;
        }
        Some(if present == Some(true) && !uncertain {
            "session_expired".into()
        } else {
            // No proof of the same owner. Take back without blaming a
            // session or releasing an uncertain delivery for another send.
            "expired".into()
        })
    }
}

fn submission(row: &Row) -> String {
    format!(
        "sent:{}:{:?}",
        s(row, "interruption_id"),
        get(row, "submitted_at")
    )
}
