//! Whether Codex is in a state worth reading: the app, the usage, the projection (`engine/freshness.py`).
//!
//! A projection that has fallen behind its rollout is the one that matters most - reading a turn from a history that
//! has not caught up is reading a past that is already wrong. v0.6.11 adds a PC that has just woken and one Windows
//! reports without internet (both off by default); v0.6.19 (issue #50) a person's Retry now and Rescan, served at the
//! next look or said not checked.

use std::collections::HashMap;

use crate::{RecordState, UNSENT};
use car_machine::domain::usage::windows_of;
use car_machine::json::{Map, Value};
use car_machine::pyval::{self, Py};
use car_machine::vocab_gen::domain_public::REASONS;
use car_policy::classify::failures::{self, ADMISSIBLE, USAGE_LIMIT};
use car_policy::classify::gates::{
    PASS, UNKNOWN, Vector, WAIT, gate, gate_schedule, usage_read_stopped,
};
use car_policy::classify::power;
use car_policy::plug::ReadFailed;

use crate::py::{self, field, get, row, s, text, text_of, truthy};
use crate::{Engine, Rec, Row};

/// v0.6.19: a person's request to read usage is served at the watcher's next look, or not at all: one older than
/// this at that look is not read, and the row says so.
pub const USAGE_CHECK_LONGEST: f64 = 120.0;

/// Older stores return timestamps (including NaN). The local store identifies the click itself.
fn same_request(one: &Value, other: &Value) -> bool {
    match (one, other) {
        (Value::Float(a), Value::Float(b)) => a.to_bits() == b.to_bits(),
        _ => one == other,
    }
}

/// A time of `row`, 0 where it has none.
fn time_in(row: &Row, name: &str) -> f64 {
    py::arithmetic(get(row, name)).unwrap_or(0.0)
}

enum Asked {
    Same,
    Read(Option<Rec>),
}

impl Engine {
    /// `engine._usage_cache = None`: the next look reads usage again (what a scenario does between two readings).
    pub fn clear_usage_cache(&mut self) {
        self.usage_cache = None;
    }

    /// `engine._usage_cache`: the time and the reading this engine reuses, if any.
    pub fn usage_cached(&self) -> Option<(f64, Value)> {
        self.usage_cache.clone().filter(|_| self.same_image())
    }

    /// `engine._usage_cache = (at, reading)`: what a scenario puts there (tests/test_power.py, through the engine proxy).
    pub fn set_usage_cache(&mut self, cached: Option<(f64, Value)>) {
        self.usage_since = (self.monotonic)();
        *self.usage_image.get_mut() = cached.as_ref().and_then(|_| self.backend.usage_image());
        self.usage_cache = cached;
    }

    pub(crate) fn same_image(&self) -> bool {
        let image = self.usage_image.borrow();
        image.is_some() && self.backend.usage_image() == *image
    }

    /// `engine._loaded_cache`: each conversation's last `loaded` answer and when it was read.
    pub fn loaded_cached(&self) -> &HashMap<String, (f64, Value)> {
        &self.loaded_cache
    }

    /// `engine._loaded_cache` as a scenario holds it (tests/test_power.py, through the engine proxy).
    pub fn set_loaded_cache(&mut self, cached: HashMap<String, (f64, Value)>) {
        self.loaded_cache = cached;
    }

    /// `_no_app_reason()`: why a record waits where the backend's last look paired no app (#58's follow-up).
    pub fn no_app_reason(&self) -> String {
        if !pyval::is(&self.backend.app_look(), "unmatched") {
            return "desktop_app_unavailable".into();
        }
        let named = self.backend.app_unmatched_reason();
        match text(&named) {
            Some(named)
                if REASONS.contains(&named) && named.starts_with("app_server_unmatched") =>
            {
                named.to_owned()
            }
            _ => "app_server_unmatched".into(),
        }
    }

    /// `usage()`: the backend's usage reading, reused for 30 seconds (C9). v0.6.18: a clock set back ends a reading.
    pub fn usage(&mut self) -> Py<Value> {
        self.usage_releasing(|| {})
    }

    /// The same for one conversation: an app can have more than one pool.
    pub(crate) fn usage_of(&mut self, thread: &str, unlock: impl FnOnce()) -> Py<Value> {
        self.backend.usage_about(thread);
        self.usage_releasing(unlock)
    }

    pub(crate) fn usage_releasing(&mut self, unlock: impl FnOnce()) -> Py<Value> {
        let now = self.now();
        let elapsed = (self.monotonic)();
        if !self.usage_fresh(now, elapsed) {
            unlock();
            let read = self.backend.usage()?;
            self.set_usage_cache(Some((self.now(), read)));
        }
        Ok(self
            .usage_cache
            .as_ref()
            .map_or(Value::Null, |(_, read)| read.clone()))
    }

    pub(crate) fn usage_fresh(&self, now: f64, elapsed: f64) -> bool {
        (0.0..=30.0).contains(&(elapsed - self.usage_since))
            && self
                .usage_cache
                .as_ref()
                .is_some_and(|(at, _)| (0.0..=30.0).contains(&(now - at)))
            && self.same_image()
    }

    // History may report only whole seconds. A cache entry from the same
    // second cannot establish whether the failure had happened yet.
    pub(crate) fn usage_after(&mut self, completed: f64, probe: f64) {
        if self
            .usage_cache
            .as_ref()
            .is_some_and(|(at, _)| at.floor() <= completed.floor() || *at < probe)
        {
            self.clear_usage_cache();
        }
    }

    /// `_schedule_gate(row, vector, now, quiet_until)`: the schedule gate for `row`, and the record it is for.
    pub(crate) fn schedule_gate(
        &mut self,
        rec: &Rec,
        vector: &Vector,
        now: f64,
        quiet_until: Option<f64>,
    ) -> Py<((String, String), Option<Rec>)> {
        let row = rec.row();
        // A12: a reading for another conversation cannot lift a limit reached since it was taken.
        // Do this before both Retry now and the ordinary due-time gate.
        if text_of(row, "category") == Some(USAGE_LIMIT) {
            self.usage_after(time_in(row, "completed_at"), time_in(row, "usage_probe_at"));
        }
        let found = gate_schedule(row, now, quiet_until, false, false);
        let ahead = py::or_number(get(row, "reset_at"), 0.0).unwrap_or(0.0) > now;
        if !(found.1 == "waiting_reset" || (found.1 == "not_due" && ahead)) {
            return Ok((found, None));
        }
        match self.asked_usage(rec, vector, now, quiet_until)? {
            Asked::Same => Ok((found, None)),
            Asked::Read(None) => Ok((gate(WAIT, "not_due"), None)),
            Asked::Read(Some(next)) => Ok((
                gate_schedule(next.row(), now, quiet_until, false, false),
                Some(next),
            )),
        }
    }

    /// `_asked_usage(row, vector, now, quiet_until)`: a person's Retry now asked for usage to be read for `row`.
    fn asked_usage(
        &mut self,
        rec: &Rec,
        vector: &Vector,
        now: f64,
        quiet_until: Option<f64>,
    ) -> Py<Asked> {
        let key = rec.key();
        // A request can arrive after the tick's initial listing.
        let asked = self
            .store
            .usage_check_asked(key, now)
            .unwrap_or(Value::Null);
        if matches!(asked, Value::Null) {
            return Ok(Asked::Same);
        }
        let asked_at = py::arithmetic(&asked).unwrap_or(0.0);
        // Never consume another click in the end-of-tick sweep, even if the
        // clock gave it exactly the same time as the one served here.
        self.usage_unwritten.insert(key.to_owned());
        if self.store.usage_check_done(key, asked_at, now) {
            return Ok(Asked::Same);
        }
        // As it is now: a person can have taken a postponement back, and asked, since the tick listed its records.
        let current = self.store.get(key)?;
        let row = current.as_ref().unwrap_or(rec.row());
        if let Some(why) = self.not_served(row, now, quiet_until, Some(vector), &asked)? {
            return self
                .store
                .usage_not_checked(key, now, &why)
                .map(|()| Asked::Same);
        }
        // A reading of the last 30 seconds answers it (C9): a Rescan's requests, one per recovery, are one reading.
        let available = match self.usage_of(rec.thread(), || {}) {
            Ok(read) => field(&read, "available").cloned().unwrap_or(Value::Null),
            Err(_) => Value::Null,
        };
        let read = match available {
            Value::Bool(true) => "usage_available",
            Value::Bool(false) => "usage_unavailable",
            _ => "usage_unknown",
        };
        let answered = self.store.usage_answered(key, asked_at, now, read);
        answered.map(|row| Asked::Read(row.map(Rec::from_row)))
    }

    /// `_not_served(row, now, quiet_until, vector, asked)`: why a person's request to read usage cannot be served.
    pub(crate) fn not_served(
        &self,
        row: &Row,
        now: f64,
        quiet_until: Option<f64>,
        vector: Option<&Vector>,
        asked: &Value,
    ) -> Py<Option<String>> {
        let settings = self.store.session()?;
        let stopped = usage_read_stopped(
            settings.enabled && !self.managed.disable_auto_resume,
            self.store.thread_enabled(&s(row, "thread_id"))?,
            self.observing_of(&settings),
            quiet_until.is_some(),
        );
        if let Some(stopped) = stopped {
            return Ok(Some(stopped.into()));
        }
        let consent = vector.map(|vector| vector.or_unknown("consent"));
        if consent.is_none_or(|consent| consent.0 != PASS)
            || text_of(row, "category") != Some(USAGE_LIMIT)
            || gate_schedule(row, now, None, true, false).0 != PASS
        {
            return Ok(Some("held".into()));
        }
        if self.offline() {
            return Ok(Some("offline".into()));
        }
        let fresh = py::arithmetic(asked)
            .is_some_and(|asked| (0.0..=USAGE_CHECK_LONGEST).contains(&(now - asked)));
        if !fresh {
            return Ok(Some("busy".into()));
        }
        Ok(None)
    }

    /// `_usage_checks_left(before)`: at the end of a tick, each request standing when it began that its looks did not
    /// serve, taken and said not checked, with why. The requests are of every home in one folder, and each home's engine
    /// looks in its turn: one for another home's recovery is left to that home's engine, or to the watcher where none
    /// runs (car-watcher's `Homes::requests_left`).
    /// One whose answer could not be written stands for the next look, which serves it or says the watcher was busy, and
    /// so does one made since, over the one that stood.
    pub(crate) fn usage_checks_left(&mut self, before: &Map) {
        let unwritten = std::mem::take(&mut self.usage_unwritten);
        if before.is_empty() {
            return;
        }
        let _ = (|| -> Py<()> {
            let now = self.now();
            let standing = self.store.usage_snapshot(now);
            for (name, token) in before {
                let Some(key) = name.as_str() else { continue };
                if unwritten.contains(key)
                    || !standing
                        .get(name)
                        .is_some_and(|now| same_request(now, token))
                {
                    continue;
                }
                let Some(row) = self.store.get(key)? else {
                    self.store
                        .usage_left(key, token, now, None)
                        .map_err(|err| err.class())?;
                    continue;
                };
                if text_of(&row, "home_key") != Some(self.home_key.as_str()) {
                    continue;
                }
                let quiet = self.quiet_until(now)?;
                let why = self
                    .not_served(&row, now, quiet, None, &Value::Null)?
                    .unwrap_or_else(|| "held".into());
                self.store
                    .usage_left(key, token, now, Some(&why))
                    .map_err(|err| err.class())?;
            }
            Ok(())
        })();
    }

    /// `last_usage()`: the last usage reading this engine made that had windows, as (time, windows).
    pub fn last_usage(&self) -> Option<(f64, Vec<Value>)> {
        let (at, read) = self.usage_cache.as_ref()?;
        if !self.same_image() {
            return None;
        }
        windows_of(read)
            .ok()
            .flatten()
            .map(|windows| (*at, windows))
    }

    /// `loaded(thread_id)`: the loaded state of one thread, re-read at most every few seconds.
    pub fn loaded(&mut self, thread_id: &str) -> Py<Value> {
        let now = self.now();
        if let Some((at, value)) = self.loaded_cache.get(thread_id)
            && (0.0..self.options.loaded_check_seconds).contains(&(now - at))
            // session_holder belongs to the backend's last look, possibly
            // at a different thread. Never pair it with cached "elsewhere".
            && (self.plug.is_null()
                || !pyval::is(value, "elsewhere")
                || (now == *at && self.session_holders.get(&format!("seen:{thread_id}"))
                    == Some(&self.backend.session_holder())))
        {
            return Ok(value.clone());
        }
        let app = self.backend.app_for_thread(thread_id)?;
        let value = if truthy(&app) {
            self.backend.loaded(thread_id, &app)?
        } else {
            Value::from("unknown")
        };
        if self.loaded_cache.len() > 512 {
            self.loaded_cache.clear();
            self.session_holders
                .retain(|key, _| !key.starts_with("seen:"));
        }
        if !self.plug.is_null() && pyval::is(&value, "elsewhere") {
            self.session_holders
                .insert(format!("seen:{thread_id}"), self.backend.session_holder());
        }
        self.loaded_cache
            .insert(thread_id.to_owned(), (now, value.clone()));
        Ok(value)
    }

    /// `_identity_waits(row, vector, fresh, poll)`: the identity gate, once the projection table is there.
    pub(crate) fn identity_waits(
        &mut self,
        row: &Row,
        vector: &mut Vector,
        fresh: bool,
        poll: f64,
    ) -> Py<bool> {
        vector.set(
            "identity",
            if fresh {
                gate(PASS, "ok")
            } else {
                gate(UNKNOWN, "projection_stale")
            },
        );
        if !fresh {
            self.wait(
                row,
                "waiting_for_loaded_thread",
                Some("projection_stale"),
                poll,
                vector,
            )?;
            return Ok(true);
        }
        if self.newer_than_engine(row) {
            vector.set("identity", gate(WAIT, "version_newer_than_engine"));
            self.wait(
                row,
                "waiting_for_loaded_thread",
                Some("version_newer_than_engine"),
                poll,
                vector,
            )?;
            return Ok(true);
        }
        Ok(false)
    }

    /// `_projection_now(thread_id)`: exactly current right now - True, False, or None when the projection table itself
    /// is missing - and what was seen recorded, so a lag is measured from when it began.
    pub fn projection_now(&mut self, thread_id: &str) -> Option<bool> {
        let found = self.source.projection(thread_id);
        self.lags.fold(thread_id, &found, self.clock.as_ref())
    }

    /// `valid_interruption(row)`: whether the record is still its conversation's latest failure.
    pub fn valid_interruption(&self, row: &Row) -> Py<bool> {
        let Some(latest) = self.source.latest(&s(row, "thread_id"))? else {
            return Ok(false);
        };
        self.valid_latest(row, latest).map_err(|err| err.0)
    }

    pub(crate) fn valid_latest(&self, row: &Row, latest: Map) -> Result<bool, ReadFailed> {
        if latest.is_empty() {
            return Ok(false);
        }
        if self.compacted_since(row, &latest).map_err(ReadFailed)? {
            // v0.6.16-beta.4: still the one (engine/compaction.rs).
            return Ok(true);
        }
        let whole = Value::Object(latest);
        let found = if text_of(row, "category").is_some_and(|c| ADMISSIBLE.contains(&c)) {
            self.source.admissible(&whole).map_err(ReadFailed)?
        } else if failures::is_corroborated(row) {
            // NU6: a usage limit corroborated from an unknown tag, whose turn Codex's history still calls unknown.
            match self.source.detect(&whole).map_err(ReadFailed)? {
                Some(found) => Some(found),
                None => self
                    .source
                    .needing(&whole, &[failures::UNKNOWN])
                    .map_err(ReadFailed)?,
            }
        } else {
            self.source.detect(&whole).map_err(ReadFailed)?
        };
        let Some(found) = found else { return Ok(false) };
        let same = |found: &Map| py::eq(get(found, "interruption_id"), get(row, "interruption_id"));
        // A role change routes the original record to its folder. Its id,
        // proof in Codex and key in the person's words file never change.
        if same(&found)
            && (self.home_key.is_empty()
                || text_of(row, "home_key") == Some(self.home_key.as_str()))
        {
            return Ok(true);
        }
        let folder = if self.home_key.is_empty() {
            &self.default_home_key
        } else {
            &self.home_key
        };
        Ok(!folder.is_empty()
            && Self::in_home(Some(found), folder)?
                .as_ref()
                .is_some_and(same))
    }

    /// Why this failure may not be continued now - the state it goes to, the reason and the delay, none for an end - or
    /// None where it may. A history that is behind or being rebuilt does not close a failure it does not show: it waits
    /// as any lag does (A18). One that is current is believed, and a conversation that is archived or gone has no history
    /// to wait for: both end as they always did.
    pub(crate) fn unsendable(&mut self, row: &Row) -> Py<Option<crate::delivery::Problem>> {
        if self.valid_interruption(row)? {
            return Ok(None);
        }
        let thread = s(row, "thread_id");
        if !self.source.gone(&thread).ok_or("SourceError")? {
            if self.projection_now(&thread) != Some(true) {
                let poll = self.options.state_poll_seconds;
                let (state, reason) = ("waiting_for_loaded_thread", "projection_stale");
                return Ok(Some((state.into(), reason.into(), poll)));
            }
            // It can have caught up between the two reads.
            if self.valid_interruption(row)? {
                return Ok(None);
            }
        }
        let (state, reason) = self.supersede_reason(row);
        Ok(Some((state, reason, 0.0)))
    }

    /// The same for a record that falls due: None where it ended here, else whether the history shows its failure.
    pub(crate) fn shown_still(&mut self, row: &Row) -> Py<Option<bool>> {
        match self.unsendable(row)? {
            None => Ok(Some(true)),
            Some((_, _, delay)) if delay > 0.0 => Ok(Some(false)),
            Some((state, reason, _)) => {
                self.transition(row, &state, Some(&reason), None, None, Row::new())?;
                Ok(None)
            }
        }
    }

    /// `projection_fresh(thread_id)`: current enough to decide from; a short lag passes.
    pub fn projection_fresh(&mut self, thread_id: &str) -> Option<bool> {
        let current = self.projection_now(thread_id);
        if current != Some(false) {
            return current;
        }
        let since = self.lags.since(thread_id).unwrap_or(0.0);
        Some(self.now() - since < self.options.projection_grace_seconds)
    }

    /// `fresh_throughout(thread_id, since)`: exactly current now, and not seen behind at any point since `since`. One
    /// nothing is remembered of may be one of the forgotten, behind as late as any of them.
    pub fn fresh_throughout(&mut self, thread_id: &str, since: f64) -> bool {
        if self.projection_now(thread_id) != Some(true) {
            return false;
        }
        self.lags.last_seen(thread_id) < since
    }

    /// `activity(threads)`: what may still run in Codex, for the power action (v0.6.12).
    pub fn activity(&self, threads: &[String]) -> Map {
        let booted = match self.store.watcher_status() {
            Ok(Some(status)) => get(&status, "booted_at").clone(),
            _ => Value::Null,
        };
        match self.source.activity(threads, self.now(), &booted) {
            Ok(found) => row(vec![
                ("history", get(&found, "history").clone()),
                ("running", get(&found, "running").clone()),
                ("queued", get(&found, "queued").clone()),
            ]),
            Err(_) => row(vec![
                ("history", Value::Null),
                ("running", Value::Null),
                ("queued", Value::Null),
            ]),
        }
    }

    /// `observe_projections()`: look at the history of every thread with something pending.
    pub fn observe_projections(&mut self) -> Py<()> {
        let mut states = UNSENT.to_vec();
        states.extend([
            RecordState::Queued,
            RecordState::SubmissionUnknown,
            RecordState::Submitting,
            RecordState::WithdrawnUnconfirmed,
        ]);
        let rows = self.records_of(&states)?;
        self.source
            .recorded_turns(&mut rows.iter().map(|rec| rec.row()));
        self.for_open_kept(&rows);
        // Where Codex is asked, only what was sent: a record still to be sent is read by its own look once it is due, and
        // until then only its file is watched.
        let asked = self.source.history_fallback();
        let mut threads = std::collections::BTreeSet::new();
        for rec in &rows {
            if asked && rec.state().is_some_and(|state| UNSENT.contains(&state)) {
                self.source.watch_rollout(rec.thread());
            } else {
                threads.insert(rec.thread().to_owned());
            }
        }
        // Settle may already see a caught-up projection. Record the first
        // observation on each releasable withdrawal before another look.
        let mut withdrawals: HashMap<&str, Vec<&str>> = HashMap::new();
        for rec in &rows {
            if rec.state() == Some(RecordState::WithdrawnUnconfirmed)
                && truthy(get(rec.row(), "withdraw_deleted"))
                && text_of(rec.row(), "withdraw_reason").is_some_and(|why| {
                    car_machine::vocab_gen::domain_public::RELEASABLE_WITHDRAWALS.contains(&why)
                })
            {
                withdrawals.entry(rec.thread()).or_default().push(rec.key());
            }
        }
        let remember = |id: &str, current: Option<bool>| -> Py<()> {
            if current != Some(true) {
                for key in withdrawals.get(id).into_iter().flatten() {
                    self.store.update(
                        key,
                        &row(vec![("withdraw_reason", "projection_stale".into())]),
                        Some((self.clock)()),
                        None,
                        0,
                    )?;
                }
            }
            Ok(())
        };
        if threads.len() < 2 {
            if let Some(id) = threads.first() {
                remember(
                    id,
                    self.lags
                        .fold(id, &self.source.projection(id), self.clock.as_ref()),
                )?;
            }
        } else {
            // Only this first look can share rows. Fold before asking for
            // the next item and drop the iterator before watch begins.
            let mut ids: Vec<_> = threads.into_iter().collect();
            self.in_turn(&mut ids, |id| id);
            for (id, reading) in ids.iter().zip(self.source.projections(&ids)) {
                remember(id, self.lags.fold(id, &reading, self.clock.as_ref()))?;
                if self.source.documented_service().1 {
                    break;
                }
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ sleep and the network (v0.6.11)
    /// `offline()`: whether Windows reports no internet, asked only while Wait for an internet connection is on.
    pub fn offline(&self) -> bool {
        if !power::waits_for_network(&self.policy()) {
            return false;
        }
        matches!((self.connectivity)(), Ok(Value::Bool(false)))
    }

    /// `_offline(row, vector, now)`: just before usage would be read for a due record, True if it waits offline.
    pub(crate) fn offline_wait(&mut self, row: &Row, vector: &mut Vector, now: f64) -> Py<bool> {
        if !self.offline() {
            return Ok(false);
        }
        vector.set("usage", gate(WAIT, power::OFFLINE));
        if !self.parked(row, vector)? {
            self.store
                .record_gates(&s(row, "interruption_id"), vector, now)?;
            let poll = self.options.state_poll_seconds;
            self.transition(
                row,
                "waiting_for_usage",
                Some(power::OFFLINE),
                Some(poll),
                None,
                py::row(vec![("usage_probe_at", Value::Null)]),
            )?;
        }
        Ok(true)
    }

    /// This PC has woken: what was read before it says nothing of now.
    pub fn woken(&mut self) {
        self.usage_cache = None;
        self.loaded_cache.clear();
    }

    /// `after_sleep(since, slept)`: this PC has woken (v0.6.11). Returns how many were held. It is told once, by one
    /// engine, and the PC slept for every home: the recoveries of all of them are looked at, and one notice counts them.
    /// `woke` is when it woke: what falls due from there on, the PC awake again, waits for nobody.
    pub fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Py<i64> {
        self.woken();
        let Some(threshold) = power::sleep_threshold(&self.policy()) else {
            return Ok(0);
        };
        if !past_sleep_limit(slept, threshold) {
            return Ok(0);
        }
        let now = self.now();
        let mut due = Vec::new();
        for record in self
            .store
            .records_with(UNSENT, None)
            .map_err(|err| err.class())?
        {
            let rec = Rec::of(record);
            let row = rec.row();
            let whole = rec.whole();
            let asleep = if power::fell_due(whole, &Value::Float(since), &Value::Float(woke))? {
                true
            } else {
                // Retry now, pressed since the wake, wrote its own time over the one the task had, which may have come
                // while the PC slept - not where its reset or a person's postponement was still to come then.
                power::fell_due(whole, &Value::Float(woke), &Value::Float(now))?
                    && time_in(row, "not_before") <= woke
                    && match time_in(row, "reset_at") {
                        0.0 => true,
                        reset => reset + self.options.reset_grace_seconds <= woke,
                    }
                    && self
                        .store
                        .retried_at(rec.key(), time_in(row, "next_retry_at"))
                        .map_err(|error| error.class())?
            };
            if asleep {
                due.push(s(row, "interruption_id"));
            }
        }
        let held = if due.is_empty() {
            0
        } else {
            self.store.hold_waiting(&due, power::HOLD, now)?
        };
        if held != 0 {
            self.log(None, "held_after_sleep", Value::from(held));
            let payload = row(vec![
                ("slept", Value::Float(slept)),
                ("count", Value::from(held)),
            ]);
            if (self.notify_sink)("after_sleep", &payload).is_err() {
                self.log(None, "notification_failed", Value::from("after_sleep"));
            }
        }
        Ok(held)
    }
}

fn past_sleep_limit(slept: f64, threshold: i64) -> bool {
    slept > threshold as f64
}

#[test]
fn sleep_must_last_longer_than_the_selected_interval() {
    assert!(!past_sleep_limit(1799.99, 1800));
    assert!(!past_sleep_limit(1800., 1800));
    assert!(past_sleep_limit(1800.01, 1800));
}
