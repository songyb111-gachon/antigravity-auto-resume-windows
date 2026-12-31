//! The one send, and the taking back of what still waits.
//!
//! The order is the boundary's ([`car_machine::app::traits::Sender`]): prepare, the engine's guard before the lock, a last look
//! of our own, the lock with what the engine asks there, the act once, and with no lock held the reply. Until the act
//! everything prepared is dropped again. After it only a refusal or a proven withdrawal can release the wait.

use crate::fill::Words;
use crate::hands::{Delivery, Did};
use crate::join::{Join, UNREAD};
use crate::memory::Stop;
use crate::rows::row;
use crate::waiting::queue_key;
use car_engine::seam::LaunchGuard;
use car_machine::app::error::Answer;
use car_machine::app::evidence::{Check, Occurrence, Position};
use car_machine::app::ids::{HistoryId, ReceiptId, Time};
use car_machine::app::traits::{
    Cause, PrepareRequest, Prepared, Proof, Receipt, Timing, WireReply, Withdrawal,
};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use std::time::Duration;

/// How often a send may be prepared anew, and looked at anew once prepared. After that the next tick tries.
const TRIES: u32 = 3;

pub(crate) enum Sent {
    Accepted(Option<ReceiptId>),
    /// Nothing left, by this code of the engine's, for this reason.
    NotStarted(&'static str, &'static str),
    /// It may have left. The engine never sends it again.
    Unclear(&'static str),
}

impl Sent {
    pub(crate) fn into_row(self) -> Map {
        match self {
            Self::Accepted(item) => row(vec![
                ("outcome", Value::from("accepted")),
                (
                    "queue_id",
                    item.map_or(Value::Null, |item| Value::from(queue_key(&item))),
                ),
            ]),
            Self::NotStarted(code, why) => row(vec![
                ("outcome", Value::from("not_started")),
                ("error_code", Value::from(code)),
                ("reason", Value::from(why)),
            ]),
            Self::Unclear(why) => row(vec![
                ("outcome", Value::from("unknown")),
                ("reason", Value::from(why)),
            ]),
        }
    }
}

/// Our own reason to wait. The claim costs nothing then.
fn waits(why: &'static str) -> Sent {
    Sent::NotStarted("local_refusal", why)
}

/// What one passage through the lock came to.
enum Passage {
    Did(Did),
    Refused,
    Again(Timing),
    /// The guard never let us in.
    Outside,
}

fn holds(answer: Answer<bool>, why: &'static str) -> Result<(), &'static str> {
    if answer.holds(|yes| *yes) {
        Ok(())
    } else {
        Err(why)
    }
}

impl Join {
    /// `send(thread, prompt, guard)`. Never an error: an error would be read as a send that may have left.
    pub(crate) fn launch(&self, thread: &str, prompt: &Str, guard: &dyn LaunchGuard) -> Sent {
        if let Some(why) = self.shut() {
            return Sent::NotStarted("engine_incompatible", why);
        }
        let ready = self.ready(thread, prompt);
        let Some(reserved_at) = guard.claim_clock().and_then(|(at, _)| Time::new(at)) else {
            return waits("no_reservation_time");
        };
        let (text, stop, proof) = match ready {
            Ok(ready) => ready,
            Err(why) => return waits(why),
        };
        for _ in 0..TRIES {
            let prepared = match self.prepare(thread, &stop, &proof, reserved_at) {
                Ok(prepared) => prepared,
                Err(why) => return waits(why),
            };
            match self.one(thread, &text, &stop, &proof, prepared, guard) {
                Some(sent) => return sent,
                None => continue,
            }
        }
        waits("no_time_left")
    }

    /// What can be refused before anything is asked of the app: words the route cannot carry, and words that are not this
    /// stop's.
    fn ready(&self, thread: &str, prompt: &Str) -> Result<(String, Stop, Proof), &'static str> {
        let text = prompt.as_str().ok_or("words_unreadable")?;
        let token = text.rsplit(['\n', ' ']).next().unwrap_or_default();
        let proof = self.proof(token).map_err(|_| "no_proof_in_the_words")?;
        let longest = usize::try_from(self.route.max_chars).unwrap_or(0);
        if text.chars().count() > longest {
            return Err("words_too_long");
        }
        if text.contains('\0') || (self.route.as_argument && text.starts_with('-')) {
            return Err("words_not_carried");
        }
        let stop = self
            .memory
            .borrow()
            .proved(thread, token)
            .cloned()
            .ok_or("words_of_another_stop")?;
        let stop = if stop.step {
            let (current, _) = self.look(thread)?;
            if !stop.matches(thread, current.identity_at)
                || !current.proofs.iter().any(|proof| proof == token)
            {
                return Err("words_of_another_step");
            }
            current
        } else {
            stop
        };
        Ok((text.to_owned(), stop, proof))
    }

    fn open(&self, thread: &str, stop: &Stop) -> Result<Check, &'static str> {
        let seen = self.look_at(thread, stop).map_err(|_| "unread")?;
        holds(seen.still_stopped(), "not_known_stopped")?;
        if stop.step
            && !self
                .app
                .step_identity(&seen)
                .holds(|id| id.seconds() == stop.identity_at)
        {
            return Err("step_changed");
        }
        holds(seen.open_to(self.route.owner), "not_open")?;
        holds(seen.app_continues.map(|goes_on| !goes_on), "app_may_go_on")?;
        Ok(seen)
    }

    fn prepare(
        &self,
        thread: &str,
        stop: &Stop,
        proof: &Proof,
        reserved_at: Time,
    ) -> Result<Prepared, &'static str> {
        let seen = self.open(thread, stop)?;
        if !self.proven(Some(&seen)) {
            return Err("route_not_proven_here");
        }
        let history = match &seen.history {
            Answer::Known(history) => history.clone(),
            Answer::Unknown(_) => HistoryId::of(seen.conversation.id()),
        };
        let place = Position {
            history,
            index: stop.anchor.index,
        };
        let occurrence = Occurrence::new(
            seen.conversation.clone(),
            stop.anchor.event.clone(),
            stop.initiated_by.clone(),
            place,
            Time::new(stop.identity_at).ok_or("no_time_of_the_stop")?,
            stop.stopped_at,
        );
        let occurrence = occurrence.ok_or("stop_not_whole")?;
        let now = self.now().map_err(|_| "no_clock")?;
        let request = PrepareRequest {
            check: &seen,
            cause: Cause::Stop(&occurrence),
            route: self.route,
            proof,
            reserved_at,
            not_before: now,
            now,
        };
        let prepared = self.ask(|app| {
            let sender = app.sender.ok_or(UNREAD)?;
            let prepared = sender.prepare(&request).map_err(|_| UNREAD)?;
            if !sender.conditional(&prepared) {
                sender.drop_prepared(prepared);
                return Err(UNREAD);
            }
            Ok(prepared)
        });
        let prepared = prepared.map_err(|_| "not_prepared")?;
        if *prepared.conversation() != seen.conversation || *prepared.route() != self.route.id {
            self.drop_prepared(prepared);
            return Err("prepared_something_else");
        }
        Ok(prepared)
    }

    fn drop_prepared(&self, prepared: Prepared) {
        let mut prepared = Some(prepared);
        let _ = self.ask(|app| {
            if let (Some(sender), Some(prepared)) = (app.sender, prepared.take()) {
                sender.drop_prepared(prepared);
            }
            Ok(())
        });
    }

    /// The last look: the conversation first, since its age counts, then what is left, then what waits.
    fn last_look(&self, thread: &str, stop: &Stop) -> Result<Check, &'static str> {
        let seen = self.open(thread, stop)?;
        self.subject.replace(Some(thread.to_owned()));
        let usage = self
            .usage(thread, stop, &seen)
            .map_err(|_| "usage_unread")?;
        let left = matches!(&usage, Value::Object(usage)
            if usage.get("available") == Some(&Value::Bool(true)));
        if !left {
            return Err("no_usage_left");
        }
        let pending = self.pending(thread).map_err(|_| "queue_unread")?;
        holds(pending.any(|_| true).map(|any| !any), "something_waits")?;
        // Slow meter and queue reads can span a person's turn or a change of model.
        // Keep the first timestamp so this second look cannot rejuvenate the reading.
        if self.permitted(thread) != Ok(true) {
            return Err("kind_not_permitted");
        }
        let current = self.open(thread, stop)?;
        let same_pool = current.pool.agree(seen.pool.clone()).holds(|_| true);
        let same_account = matches!(
            (&current.account, &seen.account),
            (Answer::Unknown(_), Answer::Unknown(_))
        ) || current.account.agree(seen.account.clone()).holds(|_| true);
        if !same_pool || !same_account {
            return Err("conversation_changed");
        }
        Ok(seen)
    }

    /// One prepared act, to its end or until it is too late for it. `None`: prepare again.
    fn one(
        &self,
        thread: &str,
        text: &str,
        stop: &Stop,
        proof: &Proof,
        prepared: Prepared,
        guard: &dyn LaunchGuard,
    ) -> Option<Sent> {
        let ends = |prepared, sent| {
            self.drop_prepared(prepared);
            Some(sent)
        };
        let words = Words {
            text,
            marker: match proof {
                Proof::Marker(marker) => Some(marker.as_str()),
                _ => None,
            },
            client: match proof {
                Proof::Client(client) => Some(client.as_str()),
                _ => None,
            },
        };
        let Some(filled) = words.fill(prepared.act()) else {
            return ends(prepared, waits("words_not_carried"));
        };
        if matches!(filled, crate::Filled::Publish { .. }) && !self.app.safe_relay_cleanup() {
            return ends(prepared, waits("unverified_relay_cleanup"));
        }
        if !guard.prepared() {
            return ends(prepared, waits("engine_look_refused"));
        }
        for _ in 0..TRIES {
            let Some((_, since)) = guard.claim_clock() else {
                return ends(prepared, waits("no_elapsed_clock"));
            };
            let look = match self.last_look(thread, stop) {
                Ok(look) => look,
                Err(why) => return ends(prepared, waits(why)),
            };
            let mut passage = Passage::Outside;
            let entered = guard.enter(&mut |permitted| {
                // Whatever the guard does, there is one act.
                if matches!(passage, Passage::Did(_)) {
                    return Value::Bool(false);
                }
                passage = match self.now() {
                    _ if !permitted => Passage::Refused,
                    Err(_) => Passage::Refused,
                    Ok(_)
                        if !guard.claim_clock().is_some_and(|(_, end)| {
                            self.route.look_age.is_some_and(|limit| {
                                (0.0..=limit.as_secs_f64()).contains(&(end - since))
                            })
                        }) =>
                    {
                        Passage::Again(Timing::LookAgain)
                    }
                    Ok(now) => match prepared.timing(&look, now) {
                        Timing::Act => Passage::Did(self.hands.act(&filled)),
                        again => Passage::Again(again),
                    },
                };
                Value::Bool(matches!(passage, Passage::Did(_)))
            });
            return match passage {
                Passage::Did(did) => self.after(did, prepared),
                Passage::Again(Timing::LookAgain) if entered.is_ok() => continue,
                Passage::Again(_) if entered.is_ok() => {
                    self.drop_prepared(prepared);
                    None
                }
                Passage::Refused if entered.is_ok() => ends(
                    prepared,
                    Sent::NotStarted("queue_consent_refused", "not_permitted"),
                ),
                _ => ends(prepared, waits("store_not_entered")),
            };
        }
        ends(prepared, waits("no_time_left"))
    }

    /// What came of the act. It is read with no lock held, and not longer than the route waits.
    fn after(&self, did: Did, prepared: Prepared) -> Option<Sent> {
        let answering = match did {
            Did::Untouched(why) => {
                self.drop_prepared(prepared);
                return Some(Sent::NotStarted("not_done", why));
            }
            Did::Unclear(why) => return Some(Sent::Unclear(why)),
            Did::Done(answering) => answering,
        };
        let reply = match answering.finish(self.wait()) {
            Delivery::Reply(reply) => reply,
            Delivery::Claimed if self.rules.exclusive_claim && self.app.safe_relay_cleanup() => {
                return Some(Sent::NotStarted("not_done", "withdrawn_before_delivery"));
            }
            Delivery::Claimed | Delivery::Unclear => return Some(Sent::Unclear("no_reply")),
        };
        let wire = WireReply {
            bytes: &reply.bytes,
            exit: reply.exit,
        };
        let receipt = self.ask(|app| {
            let sender = app.sender.ok_or(UNREAD)?;
            Ok(sender.receipt(&prepared, &wire))
        });
        Some(match receipt {
            Ok(Answer::Known(Receipt::Accepted(item))) => {
                let other = prepared.request().zip(item.as_ref());
                let invalid = item.as_ref().is_some_and(|id| {
                    self.spec.identities.receipt(id.as_str()).as_ref() != Some(id)
                });
                if invalid || other.is_some_and(|(asked, told)| asked != told) {
                    Sent::Unclear("receipt_of_another")
                } else {
                    Sent::Accepted(item)
                }
            }
            Ok(Answer::Known(Receipt::Began(_))) => Sent::Accepted(None),
            Ok(Answer::Known(Receipt::Refused { reason, .. })) => {
                Sent::NotStarted("app_refused", reason.as_str())
            }
            Ok(Answer::Unknown(why)) => Sent::Unclear(why.as_str()),
            Err(_) => Sent::Unclear("receipt_unread"),
        })
    }

    fn wait(&self) -> Duration {
        self.route.reply_wait.unwrap_or(Duration::ZERO)
    }

    /// `delete_queue(thread, id)`: take our waiting message back. Only confirmed cancellation can release the claim.
    pub(crate) fn take_out(&self, thread: &str, id: &str) -> Py<bool> {
        let found = self.pending(thread)?;
        let item = match found.only(|item| queue_key(&item.id) == id) {
            Answer::Known(Some(item)) => item.clone(),
            Answer::Known(None) => return Ok(false),
            Answer::Unknown(_) => return Err(UNREAD),
        };
        // Only what carries a proof of ours is ours to take, and only while the app has not begun it.
        let ours = {
            let memory = self.memory.borrow();
            let marker = match &item.marker {
                Answer::Known(Some(marker)) => Some(marker.as_str()),
                _ => None,
            };
            let client = item.client_id.as_ref().map(|client| client.as_str());
            let mut proofs = marker.into_iter().chain(client);
            proofs.any(|proof| memory.proved(thread, proof).is_some())
        };
        if !ours || !item.taken.holds(|taken| !*taken) {
            return Ok(false);
        }
        let withdrawal: Withdrawal = self.ask(|app| {
            let pending = app.pending.ok_or(UNREAD)?;
            pending.withdraw(&item).map_err(|_| UNREAD)
        })?;
        let id = item.id;
        let same = withdrawal.item() == &id && *withdrawal.conversation() == item.conversation;
        let file = matches!(
            withdrawal.undo(),
            car_machine::app::traits::Undo::Claim { .. }
        );
        let cancelled = same
            && (!file || self.app.safe_relay_cleanup())
            && self.hands.cancel(withdrawal.undo(), self.wait());
        let mut done = Some(withdrawal);
        let _ = self.ask(|app| {
            if let (Some(pending), Some(withdrawal)) = (app.pending, done.take()) {
                pending.drop_withdrawal(withdrawal);
            }
            Ok(())
        });
        let left = self.pending(thread)?;
        match left.any(|item| item.id == id) {
            Answer::Known(there) => Ok(cancelled && !there),
            Answer::Unknown(_) => Err(UNREAD),
        }
    }
}
