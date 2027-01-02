//! What the engine is handed: its store, its reader of Codex, its backend, and the few things of the watcher's it asks.
//!
//! The reference engine is handed duck-typed objects (`Engine(store, source, backend, ...)`) and imports none of
//! their modules (`tests/test_stack.py` EDGES: engine reaches codex, machine, policy, scheduler and words only). Here
//! each is a trait, keyword for keyword the methods the engine calls, so that:
//!
//! * [`Store`] - car-store's `Store` is implemented over it by whoever holds both (the harness's `EngineStore` today,
//!   car-watcher at its seat): cargo gives car-engine no edge to car-store, as the reference has none.
//! * [`Source`] - car-codex's `LocalSource` as the engine reads it, with the two pure readers of a failure the reference's
//!   engine imports from `codex/payload.py` (`detect`, `admissible`): implemented over car-codex where the engine is
//!   wired (car-watcher's `join::codex::CodexSource`), and by any stand-in.
//! * [`Backend`] - the S3.3 seam (`codex/transport.py`, `appserver.py`, `pairing.py`). Every call and attribute the
//!   engine reads of the reference's `Backend` is a method here, an attribute the reference reads with
//!   `getattr(backend, name, default)` a method whose default is that default. car-watcher's `join::codex::Transport`
//!   implements it over car-codex's `transport::Backend`.
//!
//! B17 (seat a1b17): car-engine names no crate that reads Codex. The reference's engine imports `codex.payload`
//! (test_stack's EDGES allow engine -> codex); here those readers are asked of the [`Source`] the engine is handed, and
//! the adapters over car-codex live in the crate that wires the engine.
//! * [`OnceWords`] - `control/oncewords.py`'s file of a person's words for this time (car-control's, later).
//!
//! Every method answers `Py`: the class of the exception the reference would raise, caught where it catches one.

use std::collections::BTreeSet;

use car_machine::json::{Map, Str, Value};
use car_machine::lax::Fault;
use car_machine::pyval::Py;
use car_policy::classify::gates::{Limits, Vector};
use car_policy::plug::Point;

pub use car_scheduler::{Correlate, Row, Withdrawn};

/// `store.reserve_detailed(...)`'s keywords. `ledger` is the engine's plug - here `plugged`, whether it is not NULL's
/// (`not ledger.null`), which decides every plug branch of the claim - and `carried` what the send carries of its
/// answers, which its ledger pays for (P11, asked by car-store's `reserve_ledgered` for a plugged claim only).
#[derive(Clone, Debug)]
pub struct Claim {
    pub plugged: bool,
    pub limits: Limits,
    pub gates: Vector,
    pub carried: BTreeSet<Point>,
    pub quiet_until: Option<f64>,
    pub relaxed: Option<String>,
    pub resend: Option<(f64, f64)>,
    pub forced: bool,
    pub caps: (f64, f64),
}

/// `store.register(detection, now, ...)`'s keywords.
#[derive(Clone, Debug)]
pub struct Register {
    pub state: crate::RecordState,
    pub next_retry_at: f64,
    pub owner_id: Option<String>,
    pub failed_turn_progress: Value,
    pub legacy_carry: Value,
    pub limits: Limits,
    pub hold: Value,
    pub home_key: String,
    /// The default home's folder key where the record is the default home's, else empty.
    pub folder: String,
    pub task_print: Value,
    pub context_tokens: Value,
    /// The conversation's pool and the one that ran out, where the app has more than one. Else empty.
    pub pools: [String; 2],
}

/// The two pools of a failed row, each empty where the app does not tell of any.
pub(crate) fn pools_of(record: &Row) -> [String; 2] {
    ["conversation_pool", "blocked_pool"].map(|name| {
        crate::py::text_of(record, name)
            .unwrap_or_default()
            .to_owned()
    })
}

/// (claimed, refusing gate, reason).
pub type Claimed = (bool, Option<String>, Option<String>);

/// One record and its conversation's consent at a single admission check.
#[derive(Debug, PartialEq)]
pub struct RecordFacts {
    pub record: Option<Row>,
    pub thread_enabled: bool,
}

/// The store settings for one decision. Later checks read them again.
#[derive(Debug, PartialEq)]
pub struct Session {
    pub enabled: bool,
    pub observe_only: bool,
    pub armed_at: Value,
    pub poll_seconds: Value,
}

/// The engine's store: the reference's `Store` methods the engine calls, beyond the watch's.
pub trait Store: car_scheduler::Store {
    fn queue_digest(&self, _id: &str, _save: Option<&str>) -> Py<Option<String>> {
        Ok(None)
    }

    /// A transient store has no prior session. A persisted journal can recognize repeat results.
    fn entered_before(&self, _id: &str, _state: &str) -> Py<bool> {
        Ok(false)
    }

    /// Bind a watcher engine to its physical folder before its first read.
    fn bind_home(&self, _home: &str, _default: &str) -> Result<(), Fault> {
        Ok(())
    }

    /// A row handed to dispatch can predate a change of default. `steps`: [`Source::reusable_steps`].
    fn owns_record(&self, _id: &str, _folder: &str, _steps: bool) -> Result<bool, Fault> {
        Ok(true)
    }

    /// No snapshot or a failed snapshot means the caller asks for consent
    /// first and reads the record only if it still needs it.
    fn record_facts(&self, _interruption_id: &str, _thread_id: &str) -> Option<Py<RecordFacts>> {
        None
    }

    /// One request as it stands now, including a zero time for an unreadable request.
    fn usage_check_asked(&self, interruption_id: &str, now: f64) -> Py<Value> {
        let requests = self.usage_checks_asked(now)?;
        Ok(requests
            .get(interruption_id)
            .cloned()
            .unwrap_or(Value::Null))
    }

    fn session(&self) -> Py<Session> {
        use crate::py::{get, truthy};
        let settings = self.settings()?;
        Ok(Session {
            enabled: truthy(get(&settings, "enabled")),
            observe_only: truthy(get(&settings, "observe_only")),
            armed_at: get(&settings, "armed_at").clone(),
            poll_seconds: get(&settings, "poll_seconds").clone(),
        })
    }

    fn record_gates(&self, interruption_id: &str, gates: &Vector, now: f64) -> Py<()>;
    fn record_would_send(
        &self,
        interruption_id: &str,
        gates: &Vector,
        now: f64,
        next_retry_at: f64,
    ) -> Py<bool>;
    /// `with store.submission_guard(key) as permitted:` - `body` runs inside the write lock.
    fn submission_guard(
        &self,
        interruption_id: &str,
        body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value>;
    fn submission_consent(
        &self,
        id: &str,
        body: &mut dyn FnMut(Option<bool>) -> Value,
    ) -> Py<Value> {
        self.submission_guard(id, &mut |allowed| body(Some(allowed)))
    }
    fn recent_claims(&self, thread_id: &str, since: f64) -> Py<Vec<Value>>;
    fn recent_claim_count(&self, thread_id: &str, since: f64) -> Py<i64>;
    fn others_in_flight(&self, thread_id: &str, exclude: &str) -> Py<i64>;
    fn reserve_detailed(&self, interruption_id: &str, now: f64, claim: &Claim) -> Py<Claimed>;
    fn refund_launch(
        &self,
        before: &Row,
        _submitted: &Value,
        target: &str,
        reason: &str,
        now: f64,
        next: f64,
    ) -> Py<bool> {
        let key = crate::py::text_of(before, "interruption_id").ok_or("KeyError")?;
        // Older stores cannot release a resend to submission_unknown.
        // Restore only the previous submission fields, never a stop flag.
        if target == "submission_unknown" {
            let mut changes = Row::new();
            for field in [
                "state",
                "last_error",
                "submitted_at",
                "last_claim_at",
                "attempt_count",
                "gate_eval",
                "gate_eval_at",
            ] {
                changes.insert(field.into(), crate::py::get(before, field).clone());
            }
            self.update(key, &changes, Some(now), None, 0)?;
            return Ok(true);
        }
        self.release_claim(key, target, reason, now, Some(next))
    }
    fn release_claim(
        &self,
        interruption_id: &str,
        target: &str,
        reason: &str,
        now: f64,
        next_retry_at: Option<f64>,
    ) -> Py<bool>;
    fn default_owner(&self, _row: &Row) -> Py<Option<String>> {
        Ok(None)
    }
    fn claimed_on_thread(&self, thread_id: &str) -> Py<Vec<Row>>;
    fn chain_parent(
        &self,
        thread_id: &str,
        turn_id: &str,
        owner_id: Option<&str>,
    ) -> Py<Option<Row>>;
    fn register(&self, detection: &Row, now: f64, options: &Register) -> Py<bool>;
    fn thread_tier(&self, thread_id: &str) -> Py<Value>;
    fn enrol_conversation(&self, thread_id: &str, tier: &str, now: f64) -> Py<bool>;
    fn hold_changed(&self, interruption_id: &str, task_print: &Value, now: f64) -> Py<bool>;
    fn hold_waiting(&self, interruption_ids: &[String], hold: &str, now: f64) -> Py<i64>;
    fn cancel_waiting(&self, interruption_ids: &[String], now: f64, reason: &str)
    -> Py<Vec<Value>>;
    fn open_objection_window(&self, interruption_id: &str, until: f64, now: f64) -> Py<bool>;
    fn raise_notice(&self, notice_key: &str, thread_id: &str, kind: &str, now: f64) -> Py<bool>;
    fn watcher_status(&self) -> Py<Option<Row>>;
    fn usage_checks_asked(&self, now: f64) -> Py<Row>;
    fn usage_snapshot(&self, now: f64) -> Row {
        self.usage_checks_asked(now).unwrap_or_default()
    }
    fn usage_left(
        &self,
        key: &str,
        _token: &Value,
        now: f64,
        why: Option<&str>,
    ) -> Result<(), Fault> {
        match why {
            Some(why) => self.usage_not_checked(key, now, why),
            None => self.usage_check_taken(key).map(|_| ()),
        }
        .map_err(Fault::from_class)
    }
    fn usage_not_checked(&self, interruption_id: &str, now: f64, why: &str) -> Py<()>;
    fn usage_check_taken(&self, interruption_id: &str) -> Py<Value>;
    /// What a reading said, written of the record, and the request of `asked` it answers taken once it is: the
    /// product's store keeps the request while the answer cannot be written, and one made since.
    fn usage_answered(
        &self,
        interruption_id: &str,
        asked: f64,
        now: f64,
        read: &str,
    ) -> Py<Option<Row>>;
    /// Whether the request of `asked` was answered before, its file left behind: it is taken, and nothing is read.
    fn usage_check_done(&self, _interruption_id: &str, _asked: f64, _now: f64) -> bool {
        false
    }
    /// An unreadable click time defers the wake decision.
    fn retried_at(
        &self,
        _interruption_id: &str,
        _at: f64,
    ) -> Result<bool, car_machine::lax::Fault> {
        Ok(false)
    }
    fn early_check_asked(&self, now: f64) -> Py<bool>;
    fn early_check_taken(&self) -> Py<()>;
    /// `with store.errand_guard(held=held) as permitted:` (P8's errand, store/plugclaims.py): `body` runs inside the
    /// write lock; `held` is asked there only where the store permits. A store that has none raises AttributeError,
    /// which the errand meets as the reference's raise.
    fn errand_guard(
        &self,
        _held: &mut dyn FnMut() -> Py<bool>,
        _body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value> {
        Err("AttributeError")
    }
    /// `reserve_detailed(..., ledger=plug)`: the claim with the plug's ledger asked last (P11). A store that cannot
    /// ask it claims as with a ledger that defers.
    fn reserve_ledgered(
        &self,
        interruption_id: &str,
        now: f64,
        claim: &Claim,
        _ledger: &car_policy::plug::Guarded,
    ) -> Py<Claimed> {
        self.reserve_detailed(interruption_id, now, claim)
    }
    /// `reserve_record(record, now, ledger=plug, quiet_until=...)` (P2, store/plugclaims.py). AttributeError where the
    /// store has none: the record costs itself (`plug_record_check_failed`).
    fn reserve_record(
        &self,
        _record: &Map,
        _now: f64,
        _ledger: &car_policy::plug::Guarded,
        _quiet_until: Option<f64>,
    ) -> Py<Claimed> {
        Err("AttributeError")
    }
    /// `with store.record_guard(record, plug, now) as permitted:` - `body` runs inside the write lock.
    fn record_guard(
        &self,
        _record: &Map,
        _ledger: &car_policy::plug::Guarded,
        _now: f64,
        _body: &mut dyn FnMut(bool) -> Value,
    ) -> Py<Value> {
        Err("AttributeError")
    }
}

/// The first look borrows the source and its list until the readings are dropped.
pub type Projections<'a> = Box<dyn Iterator<Item = Py<Map>> + 'a>;

/// The engine's reader of Codex: `LocalSource`'s methods the engine calls, beyond the watch's.
pub trait Source: car_scheduler::Source {
    /// True for joins where a request can still arrive after a whole, current,
    /// empty history and queue. Wrappers must forward this answer.
    fn delivery_may_be_in_transit(&self) -> bool {
        false
    }

    /// True where a turn id can name the same position again after a person edits a message: only the time then tells
    /// two attempts apart. Wrappers must forward this answer.
    fn reusable_steps(&self) -> bool {
        false
    }

    /// Only a reader able to keep the whole decision on one witnessed
    /// history can authorize launch while either file is unavailable.
    /// `queued` is set where the conversation's queue held anything.
    fn launch_clear(
        &self,
        _id: &str,
        _proof: &str,
        _marker: &str,
        _valid: &mut dyn FnMut(&Map) -> bool,
        _queued: &mut bool,
    ) -> bool {
        false
    }

    fn discard_snapshot(&self, _thread: &str) {}

    /// Whether a waiting conversation's file stands still, seen without a question to Codex.
    fn watch_rollout(&self, _thread: &str) {}

    /// The last look before a send begins: where Codex is asked, with time of its own.
    fn begin_last_look(&self) {}

    /// The next part of a tick begins: where Codex is asked, with time and an order of its own.
    fn begin_next_part(&self) {}

    fn queue_read_only(&self) -> bool {
        false
    }

    /// A full history look was intentionally put off. Some says whether
    /// the shorter queue watch is due instead.
    fn deferred_watch(&self) -> Option<bool> {
        None
    }

    fn documented_service(&self) -> (Option<String>, bool) {
        (None, false)
    }
    fn page_limit(&self, _thread: &str) -> Option<&'static str> {
        None
    }

    /// Detection cannot list new failures, but a recorded turn can still be checked.
    fn history_fallback(&self) -> bool {
        false
    }

    /// One reading per conversation, in order, for the tick's first look.
    /// A final check before a send always uses a new scalar reading.
    fn projections<'a>(&'a self, thread_ids: &'a [String]) -> Projections<'a> {
        Box::new(thread_ids.iter().map(move |id| self.projection(id)))
    }

    fn latest(&self, thread_id: &str) -> Py<Option<Map>>;
    /// Whether the conversation is archived, deleted or otherwise none this product recovers, so that no history of it
    /// will come; None where that cannot be read now. A reader that cannot tell says so of each: a failure its history
    /// does not show has then ended (v0.6.26).
    fn gone(&self, _thread_id: &str) -> Option<bool> {
        Some(true)
    }
    /// As in later_turns, the id and ordinal must come from the same turn.
    fn progress(&self, thread_id: &str, after_ordinal: &Value, after_turn: Option<&str>)
    -> Py<Map>;
    /// `latest_failures(since, needs_you=..., admissible=..., shapes=...)`.
    fn latest_failures(
        &self,
        since: f64,
        needs_you: &[&str],
        admissible: bool,
        shapes: bool,
    ) -> Py<Vec<Map>>;
    /// Diagnostic evidence only. Never feed these rows into detection.
    fn health_failures(&self, since: f64) -> Py<Vec<Map>> {
        self.latest_failures(since, &[], true, true)
    }
    fn passed_over(&self, since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map>;
    /// b2fix (beta.2 review): `passed_over` for a look that comes back every minute (NU5's unknown labels): Codex's
    /// reader remembers each failed turn's owner for the watcher's run (`LocalSource::passed_over_remembered`); a
    /// source that keeps nothing answers `passed_over`'s.
    fn passed_over_remembered(&self, since: f64, before: f64, known: &BTreeSet<String>) -> Py<Map> {
        self.passed_over(since, before, known)
    }
    fn reset_hint(&self, thread_id: &str, turn_id: &str) -> Py<Map>;
    /// v0.6.27 beta (seat nu-a, NU6): `LocalSource::failure_snapshot` - the rate-limit snapshot before a failed turn
    /// whose error tag this version does not know. A source that keeps no rollouts (the proxy's, the reference's
    /// stand-ins) answers the unknown hint (car-codex's `payload::unknown_reset()`), so nothing is ever corroborated
    /// there and its traces stay v0.6.26's. No default: the hint is car-codex's value, which the engine does not name
    /// (B17), so each source answers it (seat intodev).
    fn failure_snapshot(&self, thread_id: &str, turn_id: &str) -> Py<Map>;
    /// Seat b2red: whether this source can say what the usage was at a failure's time (`failure_snapshot`), and so
    /// whether NU6 may corroborate a failure it brings. Only the product's reader can (`Codex`); a source that answers
    /// the unknown hint is never asked for `unknown` failures or their shapes, so at the defaults it is asked v0.6.26's
    /// read exactly (`latest_failures(since)`, the tag's test_needs_you, test_plug_points and test_engine test_06).
    fn corroborates(&self) -> bool {
        false
    }
    /// Where a stop has a name of its own, apart from the turn it ended: that turn, so that a stop of our own continuation
    /// is found by it. `claimed` are the conversation's claimed records. None where both are one name, as in Codex.
    fn began_by(&self, _thread: &str, _turn: &str, _claimed: &[Row]) -> Py<Option<String>> {
        Ok(None)
    }
    fn turn_markers(&self, thread_id: &str, turn_id: &str, markers: &[String]) -> Py<Vec<String>>;
    fn turn_progress(&self, thread_id: &str, turn_id: &str) -> Py<Option<bool>>;
    fn turn_observation(&self, thread_id: &str, turn_id: &str, marker: &str) -> Py<Map>;
    fn marker_presence(&self, thread_id: &str, marker: &str) -> Py<Map>;
    fn projection(&self, thread_id: &str) -> Py<Map>;
    fn project_key(&self, thread_id: &str) -> Py<Option<String>>;
    fn task_facts(&self, thread_id: &str, fingerprint: bool, tokens: bool) -> Py<Map>;
    fn stalled_turns(&self, since: f64, quiet_seconds: f64, now: f64) -> Py<Vec<Map>>;
    fn activity(&self, threads: &[String], now: f64, booted: &Value) -> Py<Map>;
    fn newer_than_engine(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        engine_version: &Value,
    ) -> Py<bool>;
    fn taken(
        &self,
        thread_id: &str,
        kinds: &BTreeSet<String>,
        widened: &BTreeSet<String>,
    ) -> Py<bool>;
    /// `source.session_kinds = kinds; source.widened = widened` (engine/kinds.py).
    fn set_kinds(&mut self, kinds: &BTreeSet<String>, widened: &BTreeSet<String>);
    /// `codex.payload.detect(row)`: the failure a row of `latest`/`latest_failures` records, or None. Pure: it reads
    /// the row it is handed and nothing of Codex.
    fn detect(&self, row: &Value) -> Py<Option<Map>>;
    /// `codex.payload.admissible(row)`: the failure of a row that P17's admission may take up, or None. Pure.
    fn admissible(&self, row: &Value) -> Py<Option<Map>>;
    /// `codex.payload.needing(row, kinds)`: the failure of a row whose category is one of `kinds`, or None (NU6 reads
    /// a corroborated failure's turn, which Codex's history still calls unknown, with it). Pure.
    fn needing(&self, row: &Value, kinds: &[&str]) -> Py<Option<Map>>;
}

/// The launch guard a send is handed (`store.submission_guard(key)`): entered once, `body` run with whether the
/// launch is permitted, inside the store's write lock. The launch itself is the body: a backend starts `codex queue`
/// inside it, as codex/transport.py does inside `with launch_guard as permitted:`, so a Cancel, a Pause or a
/// conversation switched off that commits a moment before cannot be launched past. A backend that reads the permission
/// and launches after `enter` returns sends under a doubt the reference holds.
pub trait LaunchGuard {
    /// Saved claim time and current monotonic seconds for routes with a bounded look.
    /// Only the app join asks. Without a witnessed reservation it cannot launch.
    fn claim_clock(&self) -> Option<(f64, f64)> {
        None
    }

    /// Recheck external state after slow transport preparation, before taking the write lock.
    fn prepared(&self) -> bool {
        true
    }
    fn enter(&self, body: &mut dyn FnMut(bool) -> Value) -> Py<Value>;
    /// The record whose `store.submission_guard(key)` this is, where there is one: what a backend that is handed the
    /// reference's own guard object (the scenario proxy's, asked back over a pipe) builds it from.
    fn key(&self) -> Option<&str> {
        None
    }
}

/// A backend without an executable (such as a script) has no image.
#[derive(PartialEq)]
pub enum UsageImage {
    Script,
    File((String, u64, u64)),
}

/// The Codex processes: `codex queue`, the App Server's queue delete, the loaded-thread inventory and the usage probe
/// (`codex/transport.py` `Backend`, S3.3's). The defaults are what `getattr(backend, name, default)` reads of a backend
/// without that attribute.
pub trait Backend {
    /// `app_identity()`: the app's process identity, or `None` (`Value::Null`).
    fn app_identity(&self) -> Py<Value>;
    /// Offer a conversation for a later writer lookup. Never prepare or send here.
    fn seek_writer(&self, _thread_id: &str) -> Py<()> {
        Ok(())
    }
    /// A home may need its own writer lock to establish which app serves it.
    fn app_for_thread(&self, _thread_id: &str) -> Py<Value> {
        self.app_identity()
    }
    /// Also say whether identifying the app just proved this thread loaded.
    /// Only for an immediate loaded check. Launch still asks independently.
    fn app_with_writer(&self, thread_id: &str) -> Py<(Value, bool)> {
        Ok((self.app_for_thread(thread_id)?, false))
    }
    /// `loaded(thread_id, app_identity)`: "loaded", "notLoaded", "elsewhere" or "unknown".
    fn loaded(&self, thread_id: &str, app_identity: &Value) -> Py<Value>;
    fn usage_image(&self) -> Option<UsageImage> {
        Some(UsageImage::Script)
    }
    /// The conversation the next `usage()` is for. Codex has one usage for all; a backend with more than one pool reads
    /// this one's, and its [`Backend::usage_image`] differs for each, so that no reading serves another.
    fn usage_about(&self, _thread_id: &str) {}
    /// `usage()`: `{"available", "reset_at", "limit_type", "reason"}`.
    fn usage(&self) -> Py<Value>;
    /// Whether the whole message is one command-line argument.
    fn as_argument(&self) -> bool {
        false
    }
    /// A refresh is running. The product chooses when the next look is useful.
    fn pending_poll(&self, _limits: &Value) -> Option<f64> {
        None
    }
    /// A known routing refusal should not spend a daily claim. Recheck at launch.
    fn queue_ready(&self) -> bool {
        true
    }
    /// `send(thread_id, prompt, launch_guard=...)`: `{"outcome", ...}` (anything else is unknown).
    fn send(&self, thread_id: &str, prompt: &Str, launch_guard: &dyn LaunchGuard) -> Py<Value>;
    /// `delete_queue(thread_id, queue_id)`: only `True` is a delete.
    fn delete_queue(&self, thread_id: &str, queue_id: &str) -> Py<Value>;
    /// `app_look` (#58's follow-up): "unmatched" where the last look found the app's process and no server.
    fn app_look(&self) -> Value {
        Value::Null
    }
    /// `app_unmatched_reason` (v0.6.26).
    fn app_unmatched_reason(&self) -> Value {
        Value::Null
    }
    /// `protocol_results` (v0.6.26): method -> (result, time) of the helper's last answers.
    fn protocol_results(&self) -> Value {
        Value::Null
    }
    /// `session_holder` (v0.6.16-beta.4): the pid and creation time of the session `loaded` found holding a
    /// conversation elsewhere.
    fn session_holder(&self) -> Value {
        Value::Null
    }
    /// `engine_version`: the engine's `codex --version`.
    fn engine_version(&self) -> Value {
        Value::Null
    }
    /// `holder(thread_id)`, or `None` for a backend with no such call (then "unknown").
    fn holder(&self, _thread_id: &str) -> Option<Py<Value>> {
        None
    }
    /// `send` as a worker may call it beside others (P12, engine/launches.rs): the backend's send bound so that it can
    /// run on another thread. None where this backend's send cannot leave the tick thread: its sends go inline.
    fn worker_send(&self) -> Option<WorkerSend> {
        None
    }
}

/// The backend's send as a worker calls it: `send(thread_id, prompt, launch_guard=...)`.
pub type WorkerSend =
    std::sync::Arc<dyn Fn(&str, &Str, &dyn LaunchGuard) -> Py<Value> + Send + Sync>;

/// One backend held by the engine and by whoever built it (the watcher's App keeps `self._backend` beside the engine
/// that drives it: the evaluator, the layout watch and `engine_moved` read the same object).
impl<T: Backend + ?Sized> Backend for std::sync::Arc<T> {
    fn app_identity(&self) -> Py<Value> {
        (**self).app_identity()
    }
    fn seek_writer(&self, thread_id: &str) -> Py<()> {
        (**self).seek_writer(thread_id)
    }
    fn app_for_thread(&self, thread_id: &str) -> Py<Value> {
        (**self).app_for_thread(thread_id)
    }
    fn app_with_writer(&self, thread_id: &str) -> Py<(Value, bool)> {
        (**self).app_with_writer(thread_id)
    }
    fn loaded(&self, thread_id: &str, app_identity: &Value) -> Py<Value> {
        (**self).loaded(thread_id, app_identity)
    }
    fn as_argument(&self) -> bool {
        (**self).as_argument()
    }
    fn pending_poll(&self, limits: &Value) -> Option<f64> {
        (**self).pending_poll(limits)
    }
    fn usage_image(&self) -> Option<UsageImage> {
        (**self).usage_image()
    }
    fn usage_about(&self, thread_id: &str) {
        (**self).usage_about(thread_id)
    }
    fn usage(&self) -> Py<Value> {
        (**self).usage()
    }
    fn send(&self, thread_id: &str, prompt: &Str, launch_guard: &dyn LaunchGuard) -> Py<Value> {
        (**self).send(thread_id, prompt, launch_guard)
    }
    fn delete_queue(&self, thread_id: &str, queue_id: &str) -> Py<Value> {
        (**self).delete_queue(thread_id, queue_id)
    }
    fn app_look(&self) -> Value {
        (**self).app_look()
    }
    fn app_unmatched_reason(&self) -> Value {
        (**self).app_unmatched_reason()
    }
    fn protocol_results(&self) -> Value {
        (**self).protocol_results()
    }
    fn session_holder(&self) -> Value {
        (**self).session_holder()
    }
    fn engine_version(&self) -> Value {
        (**self).engine_version()
    }
    fn holder(&self, thread_id: &str) -> Option<Py<Value>> {
        (**self).holder(thread_id)
    }
    fn worker_send(&self) -> Option<WorkerSend> {
        (**self).worker_send()
    }
}

/// A person's words for this time (`control/oncewords.py`'s `OnceWords`).
pub trait OnceWords {
    fn words(&self, interruption_id: &str) -> Py<Value>;
    fn preparing(
        &self,
        key: &str,
        folder: &str,
        proven: &dyn Fn() -> Py<bool>,
    ) -> Py<Option<Value>> {
        let words = self.words(key)?;
        Ok((words == Value::Null || folder.is_empty() || proven()?).then_some(words))
    }
    /// True, False, or None for a file that cannot be had.
    fn unchanged(&self, interruption_id: &str, seen: &Value) -> Py<Value>;
    /// A file-backed sender also checks the revocable spending ticket.
    fn ready(&self, _key: &str, _spent: bool) -> Py<bool> {
        Ok(true)
    }
    /// Consume only if the entry under the writer lock still matches the words being sent.
    fn remove(&self, interruption_id: &str, seen: &Value) -> Py<Value>;
    fn forget(&self, _interruption_id: &str) -> Py<()> {
        Ok(())
    }
    fn restore(&self, interruption_id: &str, words: &Value) -> Py<()>;
    /// `prune(keep)`: every entry `keep` refuses is deleted; an error of `keep` ends the prune with it.
    fn prune(&self, keep: &mut dyn FnMut(&str) -> Py<bool>) -> Py<()>;
}

pub(crate) fn detection(record: &Row, hint: &Row, category: &str) -> Row {
    use crate::py::{get, row};
    use car_machine::pyval::truthy;
    // store.register accepts only these exact detection fields.
    let mut detection = row(vec![
        ("thread_id", get(record, "thread_id").clone()),
        ("turn_id", get(record, "turn_id").clone()),
        ("completed_at", get(record, "completed_at").clone()),
        ("started_at", get(record, "started_at").clone()),
        ("ordinal", get(record, "ordinal").clone()),
        ("interruption_id", get(record, "interruption_id").clone()),
        ("reset_at", get(hint, "reset_at").clone()),
        ("limit_type", get(hint, "limit_type").clone()),
        ("uncertain", Value::Bool(truthy(get(hint, "uncertain")))),
        ("category", Value::from(category)),
    ]);
    if let Some(at) = record.get("step_identity_at") {
        detection.insert("step_identity_at".into(), at.clone());
    }
    detection
}
