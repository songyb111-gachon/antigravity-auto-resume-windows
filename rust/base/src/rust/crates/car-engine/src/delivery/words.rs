use super::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

const GRACE: f64 = 300.;

#[derive(Clone, Copy, PartialEq)]
enum Refusal {
    Read,
    Write,
    Spent,
}

#[derive(Clone, Copy)]
struct Failure {
    since: f64,
    draft: Option<[u8; 32]>,
    at: Refusal,
    told: bool,
}

/// Shared by the watcher, with one deadline per waiting recovery.
#[derive(Default, Clone)]
pub struct WordWait(Rc<RefCell<HashMap<String, Failure>>>);

fn fingerprint(words: &Value) -> Option<[u8; 32]> {
    match words {
        Value::Str(s) => Some(car_machine::hash::sha256(s.as_bytes())),
        _ => None,
    }
}

impl Engine {
    fn blocked(&self, key: &str, at: Refusal) -> bool {
        let now = (self.monotonic)();
        let mut waits = self.word_wait.0.borrow_mut();
        let run = waits.entry(key.into()).or_insert_with(|| Failure {
            since: now,
            draft: self.once_seen.get(key).and_then(fingerprint),
            at,
            told: false,
        });
        run.at = at;
        now - run.since >= GRACE
    }

    fn kept_plain(&self, key: &str) -> bool {
        let mut waits = self.word_wait.0.borrow_mut();
        let Some(run) = waits.get_mut(key) else {
            return false;
        };
        if (self.monotonic)() - run.since < GRACE {
            return false;
        }
        if !run.told {
            run.told = true;
            self.kept_notice.set(true);
        }
        true
    }

    pub(crate) fn word_delay(&self, key: &str) -> f64 {
        let poll = self.options.state_poll_seconds;
        if let Some(run) = self.word_wait.0.borrow().get(key) {
            let left = GRACE - ((self.monotonic)() - run.since);
            if left > 0. {
                return poll.min(left);
            }
        }
        poll
    }

    fn plain_before_launch(&self, key: &str) -> bool {
        self.word_wait
            .0
            .borrow()
            .get(key)
            .is_some_and(|run| run.at == Refusal::Spent && (self.monotonic)() - run.since >= GRACE)
    }

    pub(crate) fn words_ready(&self, key: &str) -> bool {
        let (Some(seen), Some(file)) = (self.once_seen.get(key), self.once_words.as_ref()) else {
            return true;
        };
        let spent = self.once_sent.contains_key(key);
        // When the draft could not be taken off, compare it in place.
        // A definite edit wins even after the deadline.
        if !spent && seen != &Value::Null {
            return match file.unchanged(key, seen) {
                Ok(Value::Bool(false)) => false,
                Ok(Value::Bool(true)) => {
                    let kept = self.kept_plain(key);
                    if self.plain_before_launch(key) {
                        self.word_wait.0.borrow_mut().remove(key);
                    }
                    kept
                }
                _ => self.blocked(key, Refusal::Read) && self.kept_plain(key),
            };
        }
        match file.ready(key, spent) {
            Ok(ready) => {
                if spent
                    || !self
                        .word_wait
                        .0
                        .borrow()
                        .get(key)
                        .is_some_and(|run| run.at == Refusal::Write)
                {
                    self.word_wait.0.borrow_mut().remove(key);
                }
                ready
            }
            Err(_) if spent => {
                self.blocked(key, Refusal::Spent);
                false
            }
            Err(_) => self.blocked(key, Refusal::Read) && self.kept_plain(key),
        }
    }

    /// `_once_words(row, message, limits)`: (the continuation with this interruption's words for this time after it,
    /// the words), or (`message`, None).
    pub(crate) fn draft(
        &mut self,
        rec: &crate::Rec,
        message: String,
        limits: &LimitsMap,
        resend: bool,
    ) -> Py<Option<(String, Option<Value>)>> {
        let row = rec.row();
        let key = s(row, "interruption_id");
        self.once_seen.remove(&key);
        if resend || !rec.state().is_some_and(RecordState::is_waiting) {
            return Ok(Some((message, None)));
        }
        let Some(once) = self.once_words.as_ref() else {
            return Ok(Some((message, None)));
        };
        // A copied turn and the first default-home note prove no ownership.
        let proven = || {
            Ok(!self.home_key.is_empty()
                || self.store.default_owner(row)?.as_deref()
                    == Some(self.default_home_key.as_str()))
        };
        let folder = if self.home_key.is_empty() {
            &self.default_home_key
        } else {
            &self.home_key
        };
        let words = match once.preparing(&key, folder, &proven) {
            Ok(Some(words)) => words,
            Err(_) if self.blocked(&key, Refusal::Read) => {
                self.kept_plain(&key);
                return Ok(Some((message, None)));
            }
            result => {
                let (event, delay) = if result.is_ok() {
                    ("once_words_kept", 300.)
                } else {
                    ("once_words_unavailable", self.word_delay(&key))
                };
                self.log(Some(rec.thread()), event, Value::Null);
                self.transition(
                    row,
                    "waiting_retry",
                    Some("released_before_send"),
                    Some(delay),
                    None,
                    Row::new(),
                )?;
                return Ok(None);
            }
        };
        // Restoring spent words can change the save time. Match their
        // content, so a replacement never inherits a plain fallback.
        if self
            .word_wait
            .0
            .borrow()
            .get(&key)
            .is_some_and(|run| run.draft != fingerprint(&words))
        {
            self.word_wait.0.borrow_mut().remove(&key);
        }
        self.once_seen.insert(key, words.clone()); // what the file held as this one was built
        let environ = continuation::Environ {
            variable: &|name: &str| (self.environ)(name),
            windows: &|| (self.windows_languages)(),
        };
        let values = self.policy();
        let at = Settings {
            values: &values,
            row: rec.whole(),
            limits: &Value::Object(limits.clone()),
            environ: &environ,
            clock: self.local.as_ref(),
        };
        let joined = continuation::with_once_words(
            &Value::from(message.as_str()),
            &words,
            get(row, "category"),
            &at,
        );
        Ok(Some(match &joined {
            Ok(Value::Str(joined)) => {
                let joined = String::from_utf8_lossy(joined.as_bytes()).into_owned();
                // A valid template can expand to nothing (for example
                // {attempt} at a usage limit). Spend that draft too.
                (joined, (words != Value::Null).then_some(words))
            }
            _ => (message, None),
        }))
    }

    /// `_spend_once_words(claim, words)`: the words taken off the file as the continuation carrying them is handed to
    /// Codex, so they are never sent twice.
    pub(crate) fn spend_once_words<T>(
        &mut self,
        before: &Row,
        claim: &Row,
        once: Option<Value>,
        message: T,
        plain: T,
    ) -> Py<Option<T>> {
        let key = s(claim, "interruption_id");
        let Some(seen) = self.once_seen.get(&key) else {
            return Ok(Some(plain));
        };
        let file = self.once_words.as_ref().ok_or("OSError")?;
        match file.unchanged(&key, seen) {
            Ok(Value::Bool(false)) => (),
            Ok(Value::Bool(true)) => {
                let Some(words) = once else {
                    return Ok(Some(message));
                };
                // A revoked payload cannot be changed inside the guard.
                // Only rebuild a refused send. A newly due record still
                // gets its own readable words, even after another's stop.
                if text_of(before, "last_error") == Some("released_before_send")
                    && self.plain_before_launch(&key)
                {
                    return Ok(Some(plain));
                }
                if file.remove(&key, &words) == Ok(Value::Bool(true)) {
                    self.once_sent.insert(key, words);
                    self.log(Some(&s(claim, "thread_id")), "once_words_sent", Value::Null);
                    return Ok(Some(message));
                }
                if file.unchanged(&key, &Value::Null) == Ok(Value::Bool(true)) {
                    self.once_seen.insert(key, Value::Null);
                    return Ok(Some(plain));
                }
                if file.unchanged(&key, seen) != Ok(Value::Bool(false))
                    && self.blocked(&key, Refusal::Write)
                {
                    return Ok(Some(plain));
                }
            }
            _ if self.blocked(&key, Refusal::Read) => return Ok(Some(plain)),
            _ => (),
        }
        self.refund_launch(before, claim, "waiting_retry", "released_before_send")?;
        Ok(None)
    }

    pub(crate) fn finish_once_words(&mut self, key: &str, not_started: bool) {
        if let Some(words) = self.once_sent.remove(key)
            && let Some(once) = self.once_words.as_ref()
        {
            if !not_started {
                let _ = once.forget(key);
            } else if once.restore(key, &words).is_err() {
                self.once_back.insert(key.to_owned(), words); // put back at the next look
            }
        }
    }

    /// Words of a send that never started which could not be put back then (a busy file): tried until they are.
    fn restore_once_words(&mut self) {
        if let Some(once) = &self.once_words {
            self.once_back
                .retain(|key, words| once.restore(key, words).is_err());
        }
    }

    /// `_prune_once_words()`: words of an interruption no longer waiting, deleted (the default home's engine only).
    pub(crate) fn prune_once_words(&mut self) {
        self.restore_once_words();
        // What a file held as a continuation was built is asked for in that same look: one whose claim was refused, or
        // given back before, leaves it behind.
        self.once_seen.clear();
        // The main folder's engine: its key is empty, or the default's own in a product that gives that folder one.
        if self.once_words.is_none()
            || !(self.home_key.is_empty() || self.home_key == self.default_home_key)
        {
            return;
        }
        let store = self.store.as_ref();
        let mut keep = |key: &str| -> Py<bool> {
            Ok(store
                .get(key)?
                .as_ref()
                .and_then(crate::rec::state_of)
                .is_some_and(|state| state.is_waiting() || state.is_claimed()))
        };
        self.word_wait
            .0
            .borrow_mut()
            .retain(|key, _| keep(key).unwrap_or(true));
        let pruned = self
            .once_words
            .as_ref()
            .map_or(Ok(()), |once| once.prune(&mut keep));
        if pruned.is_err() {
            self.log(None, "once_words_unavailable", Value::Null);
        }
    }
}
