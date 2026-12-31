//! car-store's `Store` as car-engine and car-scheduler hold it (moved here from car-harness by S6.2b2: the product's
//! engine is built over it now, and the harness re-exports it).

use std::rc::Rc;

use car_engine::seam::{Claimed, Correlate, Withdrawn};
use car_engine::{Claim, RecordFacts, Register, Session};
use car_machine::domain::{
    ids,
    newtypes::{HomeKey, InterruptionId, ThreadId},
    record::Record,
    states::RecordState,
};
use car_machine::json::{Map, Value};
use car_machine::lax::Fault;
use car_machine::pyval::Py;
use car_policy::classify::gates::Vector;
use car_store::Store;
use car_store::records::Update;

fn py<T>(found: car_store::Result<T>) -> Py<T> {
    found.map_err(|error| error.class())
}

/// car-store's `Store` as the engine holds it, shared with the loop (the reference hands the engine the loop's own
/// `Store`). The second field is a test's hook: every claim told to it first (the harness's scripted plug says what
/// it was told of the plug's answers, `note.claim`, which nothing else of a trace shows); the product passes None.
pub struct EngineStore(pub Rc<Store>, pub Option<fn(&Claim)>);

// Plain scalar reads differ only in the store method and its successful answer.
macro_rules! reads {
    ($(fn $name:ident($($arg:ident: $ty:ty),*) -> $out:ty;)+) => {
        $(fn $name(&self, $($arg: $ty),*) -> Py<$out> {
            py(self.0.$name($($arg),*))
        })+
    };
}

impl car_scheduler::Store for EngineStore {
    fn record(&self, id: &InterruptionId) -> Result<Option<Record>, Fault> {
        self.0
            .record(id)
            .map_err(|error| Fault::from_class(error.class()))
    }

    fn records_with(
        &self,
        states: &[RecordState],
        home: Option<&HomeKey>,
    ) -> Result<Vec<Record>, Fault> {
        self.0
            .records_with(states, home)
            .map_err(|error| Fault::from_class(error.class()))
    }

    fn followed_records(
        &self,
        states: &[RecordState],
        home: Option<&HomeKey>,
        time: &dyn Fn() -> (f64, f64),
    ) -> Result<Vec<Record>, Fault> {
        self.0
            .records_at(states, home, Some(time()))
            .map_err(|error| Fault::from_class(error.class()))
    }

    reads! {
        fn get(interruption_id: &str) -> Option<Map>;
        fn thread_enabled(thread_id: &str) -> bool;
        fn settings() -> Map;
    }

    fn update(
        &self,
        interruption_id: &str,
        changes: &Map,
        at: Option<f64>,
        event: Option<&str>,
        flags: i64,
    ) -> Py<()> {
        let options = Update {
            at,
            actor: "engine".into(),
            event: event.map(str::to_owned),
            flags,
        };
        py(self.0.update(interruption_id, changes, &options))
    }
    fn correlate(
        &self,
        interruption_id: &str,
        recovery_turn_id: &str,
        now: f64,
        options: &Correlate,
    ) -> Py<bool> {
        let options = car_store::claims::Correlate {
            client_id: options.client_id.clone(),
            status: options.status.clone(),
            state: options.state.clone(),
            reason: options.reason.clone(),
            after_user_work: options.after_user_work,
            user_joined: options.user_joined,
            extra_event: options.extra_event.clone(),
        };
        py(self
            .0
            .correlate(interruption_id, recovery_turn_id, now, &options))
    }
    fn release_withdrawn(&self, interruption_id: &str, now: f64, proofs: &Withdrawn) -> Py<bool> {
        let proofs = car_store::claims::Withdrawn {
            window: proofs.window,
            later_turn: proofs.later_turn,
            marker_rows: proofs.marker_rows,
            row_present: proofs.row_present,
            fresh: proofs.fresh,
            target: proofs.target.clone(),
            next_retry_at: proofs.next_retry_at,
        };
        py(self.0.release_withdrawn(interruption_id, now, &proofs))
    }
    fn records_where(
        &self,
        states: &[&str],
        home_key: Option<&str>,
        wanted: &mut dyn FnMut(&Map) -> bool,
    ) -> Py<Vec<Map>> {
        py(self.0.records_where(states, home_key, wanted))
    }
}

impl EngineStore {
    /// `reserve_detailed(...)`, told to the test's hook first, with the plug's ledger where the engine hands it.
    fn claim_with(
        &self,
        interruption_id: &str,
        now: f64,
        claim: &Claim,
        ledger: Option<&car_policy::plug::Guarded>,
    ) -> Py<Claimed> {
        if let Some(note) = self.1 {
            note(claim);
        }
        let options = car_store::claims::Claim {
            plugged: claim.plugged,
            carried: claim.carried.clone(),
            limits: Some(claim.limits.clone()),
            gates: Some(claim.gates.clone()),
            quiet_until: claim.quiet_until,
            relaxed: claim.relaxed.clone(),
            resend: claim.resend,
            forced: claim.forced,
            caps: Some(claim.caps),
        };
        py(self
            .0
            .reserve_ledgered(interruption_id, now, &options, ledger))
    }
}

impl car_engine::Store for EngineStore {
    fn bind_home(&self, home: &str, default: &str) -> Result<(), Fault> {
        self.0
            .bind_home(home, default)
            .map_err(|error| Fault::from_class(error.class()))
    }

    fn owns_record(&self, id: &str, folder: &str, steps: bool) -> Result<bool, Fault> {
        self.0
            .owns_record(id, folder, steps)
            .map_err(|error| Fault::from_class(error.class()))
    }

    fn record_facts(&self, id: &str, thread: &str) -> Option<Py<RecordFacts>> {
        let key = InterruptionId::new(id.into());
        let conversation = ThreadId::new(thread.into());
        if !ids::is_digest(&key.to_value()) || !ids::is_uuid(&conversation.to_value()) {
            return None;
        }
        match self.0.read_facts(&[key], &[conversation]) {
            Ok(mut facts) => Some(Ok(RecordFacts {
                record: facts.records.pop()?.map(Record::into_row),
                thread_enabled: facts.thread_enabled.pop()?,
            })),
            Err(error) => Some(Err(error.class())),
        }
    }

    fn session(&self) -> Py<Session> {
        let facts = py(self.0.settings_facts())?;
        Ok(Session {
            enabled: facts.enabled,
            observe_only: facts.observe_only,
            armed_at: facts.armed_at,
            poll_seconds: Value::from(facts.poll_seconds),
        })
    }

    fn usage_check_asked(&self, id: &str, _now: f64) -> Py<Value> {
        Ok(self
            .0
            .usage_check_asked(id)
            .map_or(Value::Null, Value::Float))
    }

    fn default_owner(&self, row: &Map) -> Py<Option<String>> {
        py(self.0.checked_owner(row))
    }

    reads! {
        fn claimed_on_thread(thread_id: &str) -> Vec<Map>;
        fn queue_digest(id: &str, save: Option<&str>) -> Option<String>;
        fn thread_tier(thread_id: &str) -> Value;
        fn watcher_status() -> Option<Map>;
        fn entered_before(id: &str, state: &str) -> bool;
        fn usage_checks_asked(now: f64) -> Map;
    }

    fn record_gates(&self, interruption_id: &str, gates: &Vector, now: f64) -> Py<()> {
        py(self.0.record_gates(interruption_id, gates, now))
    }
    fn record_would_send(
        &self,
        interruption_id: &str,
        gates: &Vector,
        now: f64,
        next_retry_at: f64,
    ) -> Py<bool> {
        py(self
            .0
            .record_would_send(interruption_id, gates, now, next_retry_at))
    }
    fn submission_guard(
        &self,
        interruption_id: &str,
        body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value> {
        py(self.0.submission_guard(interruption_id, body))
    }
    fn submission_consent(
        &self,
        id: &str,
        body: &mut dyn FnMut(Option<bool>) -> Value,
    ) -> Py<Value> {
        py(self.0.submission_consent(id, body))
    }
    fn errand_guard(
        &self,
        held: &mut dyn FnMut() -> Py<bool>,
        body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value> {
        py(self.0.errand_guard(Some(held), body))
    }
    fn recent_claims(&self, thread_id: &str, since: f64) -> Py<Vec<Value>> {
        py(self.0.recent_claims(thread_id, since))
    }
    fn recent_claim_count(&self, thread_id: &str, since: f64) -> Py<i64> {
        py(self.0.recent_claim_count(thread_id, since))
    }
    fn others_in_flight(&self, thread_id: &str, exclude: &str) -> Py<i64> {
        py(self.0.others_in_flight(thread_id, exclude))
    }
    fn reserve_detailed(&self, interruption_id: &str, now: f64, claim: &Claim) -> Py<Claimed> {
        self.claim_with(interruption_id, now, claim, None)
    }
    fn reserve_ledgered(
        &self,
        interruption_id: &str,
        now: f64,
        claim: &Claim,
        ledger: &car_policy::plug::Guarded,
    ) -> Py<Claimed> {
        self.claim_with(interruption_id, now, claim, Some(ledger))
    }
    fn reserve_record(
        &self,
        record: &Map,
        now: f64,
        ledger: &car_policy::plug::Guarded,
        quiet_until: Option<f64>,
    ) -> Py<Claimed> {
        py(self.0.reserve_record(record, now, ledger, quiet_until))
    }
    fn record_guard(
        &self,
        record: &Map,
        ledger: &car_policy::plug::Guarded,
        now: f64,
        body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value> {
        py(self.0.record_guard(record, ledger, now, body))
    }
    fn refund_launch(
        &self,
        before: &Map,
        submitted: &Value,
        target: &str,
        reason: &str,
        now: f64,
        next: f64,
    ) -> Py<bool> {
        py(self
            .0
            .refund_launch(before, submitted, target, reason, now, next))
    }
    fn release_claim(
        &self,
        interruption_id: &str,
        target: &str,
        reason: &str,
        now: f64,
        next_retry_at: Option<f64>,
    ) -> Py<bool> {
        py(self.0.release_claim(
            interruption_id,
            target,
            reason,
            now,
            next_retry_at,
            "engine",
        ))
    }
    fn chain_parent(
        &self,
        thread_id: &str,
        turn_id: &str,
        owner_id: Option<&str>,
    ) -> Py<Option<Map>> {
        py(self.0.chain_parent(thread_id, turn_id, owner_id))
    }
    fn register(&self, detection: &Map, now: f64, options: &Register) -> Py<bool> {
        let options = car_store::records::Register {
            state: options.state.as_str().into(),
            next_retry_at: Some(options.next_retry_at),
            owner_id: options.owner_id.clone(),
            failed_turn_progress: options.failed_turn_progress.clone(),
            legacy_carry: options.legacy_carry.clone(),
            limits: Some(options.limits.clone()),
            hold: options.hold.clone(),
            task_print: options.task_print.clone(),
            context_tokens: options.context_tokens.clone(),
            home_key: Value::from(options.home_key.as_str()),
            folder: options.folder.clone(),
            pools: options.pools.clone(),
        };
        if let Some(identity) = detection.get("step_identity_at") {
            let mut row = detection.clone();
            row.shift_remove("step_identity_at");
            return py(self.0.register_step(&row, now, &options, identity));
        }
        py(self.0.register(detection, now, &options))
    }
    fn enrol_conversation(&self, thread_id: &str, tier: &str, now: f64) -> Py<bool> {
        py(self
            .0
            .enrol_conversation(thread_id, &Value::from(tier), now))
    }
    fn hold_changed(&self, interruption_id: &str, task_print: &Value, now: f64) -> Py<bool> {
        py(self
            .0
            .hold_changed(interruption_id, task_print, now, "engine"))
    }
    fn hold_waiting(&self, interruption_ids: &[String], hold: &str, now: f64) -> Py<i64> {
        py(self.0.hold_waiting(interruption_ids, hold, now, "engine"))
    }
    fn cancel_waiting(
        &self,
        interruption_ids: &[String],
        now: f64,
        reason: &str,
    ) -> Py<Vec<Value>> {
        let keys: Vec<Value> = interruption_ids
            .iter()
            .map(|key| Value::from(key.as_str()))
            .collect();
        py(self.0.cancel_waiting(&keys, now, reason))
    }
    fn open_objection_window(&self, interruption_id: &str, until: f64, now: f64) -> Py<bool> {
        py(self.0.open_objection_window(interruption_id, until, now))
    }
    fn raise_notice(&self, notice_key: &str, thread_id: &str, kind: &str, now: f64) -> Py<bool> {
        py(self.0.raise_notice(notice_key, thread_id, kind, now))
    }
    fn usage_snapshot(&self, _: f64) -> Map {
        self.0.usage_snapshot().unwrap_or_default()
    }
    fn usage_left(
        &self,
        key: &str,
        token: &Value,
        now: f64,
        why: Option<&str>,
    ) -> Result<(), Fault> {
        self.0
            .usage_left(key, token, now, why)
            .map_err(|error| Fault::from_class(error.class()))
    }
    fn usage_not_checked(&self, interruption_id: &str, now: f64, why: &str) -> Py<()> {
        py(self.0.usage_not_checked(interruption_id, now, why))
    }
    fn usage_check_taken(&self, interruption_id: &str) -> Py<Value> {
        Ok(self
            .0
            .usage_check_taken(interruption_id)
            .map_or(Value::Null, |source| Value::from(source.as_str())))
    }
    fn usage_answered(
        &self,
        interruption_id: &str,
        asked: f64,
        now: f64,
        read: &str,
    ) -> Py<Option<Map>> {
        py(self.0.usage_answered(interruption_id, asked, now, read))
    }
    fn usage_check_done(&self, interruption_id: &str, asked: f64, now: f64) -> bool {
        self.0
            .usage_check_done(interruption_id, asked, now)
            .unwrap_or(false)
    }
    fn retried_at(&self, interruption_id: &str, at: f64) -> Result<bool, Fault> {
        self.0
            .retried_at(interruption_id, at)
            .map_err(|error| Fault::from_class(error.class()))
    }
    fn early_check_asked(&self, now: f64) -> Py<bool> {
        Ok(self.0.early_check_asked(now))
    }
    fn early_check_taken(&self) -> Py<()> {
        self.0.early_check_taken();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_engine::Store as _;
    use car_machine::json::NULL;
    use car_scheduler::Store as _;
    use car_store::records::Register;
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::Arc,
    };

    const NOW: f64 = 1_700_000_100.0;
    const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

    struct Home(PathBuf);
    impl Home {
        fn new(label: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("car-v0629-r6-{label}-{}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Home {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    struct Links;
    impl car_store::session::Links for Links {
        fn is_symlink(&self, path: &Path) -> bool {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.len() == 64 && name.bytes().all(|b| b == b'd'))
        }
    }

    #[test]
    fn a_failed_retry_lookup_is_never_a_click() {
        let home = Home::new("retry");
        let mut store = Store::open(&home.0, Arc::new(Links)).unwrap();
        store.close();
        let answer = EngineStore(Rc::new(store), None).retried_at(&"a".repeat(64), NOW);
        assert_eq!(answer.unwrap_err().class(), "StoreError");
    }

    #[test]
    fn record_and_settings_reads_match_scalars_and_see_changes() {
        let home = Home::new("facts");
        let store = EngineStore(
            Rc::new(Store::open(&home.0, Arc::new(Links)).unwrap()),
            None,
        );
        let id = "a".repeat(64);
        let key = InterruptionId::new(id.as_str().into());
        let detection = car_engine::py::row(vec![
            ("thread_id", Value::from(THREAD)),
            (
                "turn_id",
                Value::from("0a1b2c3d-0002-7000-8000-000000000001"),
            ),
            ("completed_at", Value::Float(110.0)),
            ("started_at", Value::Float(105.0)),
            ("ordinal", Value::from(1_i64)),
            ("interruption_id", Value::from(id.as_str())),
            ("reset_at", Value::Null),
            ("limit_type", Value::from("x")),
            ("uncertain", Value::Bool(false)),
            ("category", Value::from("server_5xx")),
        ]);
        store.0.set_enabled(true, NOW).unwrap();
        let state = RecordState::WaitingReset;
        assert!(
            store
                .0
                .register(&detection, NOW, &Register::new(state))
                .unwrap()
        );
        let record = store.record(&key).unwrap().unwrap();
        assert_eq!(record.to_row(), &store.get(&id).unwrap().unwrap());
        let rows = store
            .records_with(&[state], Some(&HomeKey::lit("")))
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].to_row(), record.to_row());
        assert!(store.record_facts("invalid", THREAD).is_none());
        assert!(store.record_facts(&id, "invalid").is_none());
        for enabled in [true, false] {
            if !enabled {
                store
                    .0
                    .set_thread_enabled(THREAD, false, "gui", Some(NOW))
                    .unwrap();
                store.0.set_enabled(false, NOW + 1.0).unwrap();
            }
            let session = store.session().unwrap();
            let settings = store.settings().unwrap();
            assert_eq!(session.enabled, enabled);
            assert_eq!(settings["enabled"], Value::Bool(session.enabled));
            assert_eq!(settings["observe_only"], Value::Bool(session.observe_only));
            assert_eq!(settings["armed_at"], session.armed_at);
            assert_eq!(settings["poll_seconds"], session.poll_seconds);
            for candidate in [&id, &"b".repeat(64)] {
                let facts = store.record_facts(candidate, THREAD).unwrap().unwrap();
                assert_eq!(facts.thread_enabled, enabled);
                assert_eq!(facts.thread_enabled, store.thread_enabled(THREAD).unwrap());
                assert_eq!(facts.record, store.get(candidate).unwrap());
                assert_eq!(facts.record.is_some(), candidate == &id);
            }
        }
    }

    #[test]
    fn one_request_preserves_exact_spelling_links_and_unreadable_times() {
        let home = Home::new("requests");
        let store = EngineStore(
            Rc::new(Store::open(&home.0, Arc::new(Links)).unwrap()),
            None,
        );
        let folder = home.0.join("usage-checks");
        let id = "a".repeat(64);
        assert!(store.0.ask_usage_check(&id, NOW, "retry").unwrap());
        fs::create_dir(folder.join("c".repeat(64))).unwrap();
        fs::write(folder.join("d".repeat(64)), "10").unwrap();
        fs::write(folder.join("E".repeat(64)), "12").unwrap();
        let map = store.usage_checks_asked(NOW).unwrap();
        for (digit, expected) in [
            ("a", Value::Float(NOW)),
            ("b", Value::Null),
            ("c", Value::Float(0.0)),
            ("d", Value::Null),
            ("e", Value::Null),
        ] {
            let key = digit.repeat(64);
            assert_eq!(store.usage_check_asked(&key, NOW).unwrap(), expected);
            assert_eq!(map.get(key.as_str()).unwrap_or(&NULL), &expected);
        }
        fs::write(folder.join(&id), "14.5 rescan").unwrap();
        assert_eq!(store.usage_check_asked(&id, NOW), Ok(Value::Float(14.5)));
    }
}
