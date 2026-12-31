//! Local evidence, its persisted form and the rules for each route.

use car_machine::json::{Map, Value};

use crate::vocabulary::Measurement;

/// The file's name, in the installation's advanced folder (the purge takes it with the folder's other files).
pub const FILE: &str = car_config::names::LOCALPROOF;
/// What the file says it is.
pub const FORMAT: &str = "car-local-proof/1";
/// At most this many engines' records (every route of an engine goes together, the engine moved longest ago first).
pub const ENGINES_LIMIT: usize = 8;
/// At most this many attempts in flight; past it `LocalProof::begin` refuses and nothing in flight is ever dropped.
pub const IN_FLIGHT_LIMIT: usize = 32;
/// An attempt's life: core's `unknown_reconcile_window_seconds`. One older is UNKNOWN.
pub const ENTRY_LIFE_SECONDS: f64 = 86_400.0;
/// A file larger than this is read as damaged.
pub const MAX_BYTES: u64 = 131_072;
/// The verified outcomes in a row an evidence-gated route needs where the design names no other number (NO-UPKEEP-PLAN
/// question 1's recommendation, K = 3 per route per engine, taken by the maintainer's Q-A).
pub const K: u32 = 3;

/// How a narrowed route widens on an engine its measurement did not pass on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    /// After `k` verified outcomes in a row on the engine, none unknown, none contradicted (Q-A).
    Evidence { k: u32 },
    /// Seat rcnow (maintainer 2026-12-04, Q-C revised "일단 우리 앱이 바로 시도"): wide on an engine with nothing recorded
    /// (UNTRIED - the route's first use there is the try, verified as it goes), wide after one verified outcome in a row
    /// (PROVEN), narrow after a contradiction or an unknown until the next verified one (NARROWED).
    Tried,
    /// The capability checks itself on every look (or a person starts it and its outcome is read back): it widens at
    /// once on an unsettled engine (Q-B, Q-E); the records are shown, never decide.
    SelfChecked,
}

/// One narrowed route: the closed list the store knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Route {
    /// reset_credit (MR): a due rule spends on its own (Q-C revised 2026-12-04: tried at once on an untried engine,
    /// verified; a contradiction or an unknown narrows it until a verified spend - a person's own - opens it again).
    ResetCreditAutoSpend,
    /// keep_going (MK): the person's count instead of three (KG).
    KeepGoingFullCount,
    /// parallel_dispatch (MQ): the person's Workers at once (Q-E, not the ramp).
    ParallelWorkers,
    /// prompt_queue (MT): After this turn without the "unproven" mark (PQ; the route already runs).
    PromptQueueAfterTurn,
    /// subagent_parent (MS): 5b, the follow-up of its own (SP).
    SubagentFollowUp,
    /// usage_analytics (MTOK): rollouts per day (UA).
    AnalyticsPerDay,
    /// account_switch (MALR): the Sign out / Sign in / Restart button (AS).
    AccountSwitchButton,
    /// goal_continuation (M2b): #70's Goal channel try (GF2; Q-B "and M2b").
    GoalChannel,
}

/// One route's place: its capability, the measurement that narrows it, its gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteDef {
    pub route: Route,
    pub name: &'static str,
    pub capability: &'static str,
    pub measurement: Measurement,
    pub gate: Gate,
}

/// Every route the store knows, in the order the statement lists them.
pub const ROUTES: &[RouteDef] = &[
    RouteDef {
        route: Route::ResetCreditAutoSpend,
        name: "reset_credit.auto_spend",
        capability: "reset_credit",
        measurement: Measurement::Mr,
        // Q-C revised (maintainer 2026-12-04, "일단 우리 앱이 바로 시도"): the app tries the automatic spend itself on a Codex
        // where nothing is recorded, and that spend is verified as a person's is (seat rcnow; 12-02's "after the person's
        // own first spend" replaced).
        gate: Gate::Tried,
    },
    RouteDef {
        route: Route::KeepGoingFullCount,
        name: "keep_going.full_count",
        capability: "keep_going",
        measurement: Measurement::Mk,
        gate: Gate::Evidence { k: K },
    },
    RouteDef {
        route: Route::ParallelWorkers,
        name: "parallel_dispatch.workers",
        capability: "parallel_dispatch",
        measurement: Measurement::Mq,
        gate: Gate::SelfChecked,
    },
    RouteDef {
        route: Route::PromptQueueAfterTurn,
        name: "prompt_queue.after_turn",
        capability: "prompt_queue",
        measurement: Measurement::Mt,
        gate: Gate::SelfChecked,
    },
    RouteDef {
        route: Route::SubagentFollowUp,
        name: "subagent_parent.follow_up",
        capability: "subagent_parent",
        measurement: Measurement::Ms,
        gate: Gate::SelfChecked,
    },
    RouteDef {
        route: Route::AnalyticsPerDay,
        name: "usage_analytics.per_day",
        capability: "usage_analytics",
        measurement: Measurement::Mtok,
        gate: Gate::SelfChecked,
    },
    RouteDef {
        route: Route::AccountSwitchButton,
        name: "account_switch.button",
        capability: "account_switch",
        measurement: Measurement::Malr,
        gate: Gate::SelfChecked,
    },
    RouteDef {
        route: Route::GoalChannel,
        name: "goal_continuation.goal_channel",
        capability: "goal_continuation",
        measurement: Measurement::M2b,
        gate: Gate::SelfChecked,
    },
];

/// The routes whose outcomes something writes into [`FILE`]: Diagnostics' `local_proof` has an entry for these alone (seat
/// b6fix, "hide what cannot work"), so it never says "none yet" of a route that is never counted. Absent, as nothing
/// records them: the account switch's button (the Dashboard runs it; the watcher is the file's only writer) and parallel
/// workers (a self-checked stand, read on every look, never recorded). The Goal channel keeps its tries in
/// `goaltries.json` and has an entry only where the file holds a record of it. A route that starts recording joins here.
pub const RECORDING: &[Route] = &[
    Route::ResetCreditAutoSpend,
    Route::KeepGoingFullCount,
    Route::PromptQueueAfterTurn,
    Route::SubagentFollowUp,
    Route::AnalyticsPerDay,
];

impl Route {
    /// The route's definition.
    pub fn def(self) -> &'static RouteDef {
        ROUTES
            .iter()
            .find(|each| each.route == self)
            .unwrap_or(&ROUTES[0])
    }

    pub fn as_str(self) -> &'static str {
        self.def().name
    }

    pub fn parse(text: &str) -> Option<Route> {
        ROUTES
            .iter()
            .find(|each| each.name == text)
            .map(|each| each.route)
    }

    /// The routes of one capability, in [`ROUTES`]' order.
    pub fn of(capability: &str) -> Vec<Route> {
        ROUTES
            .iter()
            .filter(|each| each.capability == capability)
            .map(|each| each.route)
            .collect()
    }
}

/// What one look, send or reading came to on a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Its effect was seen, as the measurement would have seen it.
    Verified,
    /// Its effect was seen NOT to hold (the measurement would have failed).
    Contradicted,
    /// Its effect could not be told.
    Unknown,
    /// No result (cancelled, paused, taken back by a person): nothing is counted.
    Void,
}

impl Outcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Outcome::Verified => "verified",
            Outcome::Contradicted => "contradicted",
            Outcome::Unknown => "unknown",
            Outcome::Void => "void",
        }
    }

    fn parse(text: &str) -> Option<Outcome> {
        [Outcome::Verified, Outcome::Contradicted, Outcome::Unknown]
            .into_iter()
            .find(|outcome| outcome.as_str() == text)
    }
}

/// One route on one engine.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub route: Route,
    pub engine: String,
    pub verified: i64,
    pub contradicted: i64,
    pub unknown: i64,
    /// Verified outcomes since the last contradiction or unknown (what opens an evidence-gated route).
    pub streak: i64,
    pub last: Option<Outcome>,
    pub last_at: Option<f64>,
}

/// One attempt in flight: a route taken whose outcome is awaited.
#[derive(Clone, Debug, PartialEq)]
pub struct Attempt {
    pub key: String,
    pub route: Route,
    pub engine: String,
    pub at: f64,
}

/// The whole file. `records` are kept in the order their engine last moved (the newest last).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proofs {
    pub records: Vec<Record>,
    pub pending: Vec<Attempt>,
}

/// `sha256(text)` as hex, its first `count` digits.
fn digest(text: &str, count: usize) -> String {
    let mut found = car_machine::hash::hex(&car_machine::hash::sha256(text.as_bytes()));
    found.truncate(count);
    found
}

/// An attempt's key: the first 32 hex digits of sha-256 of `"local-proof:" + token`. The caller's token is never kept.
pub fn key_of(token: &str) -> String {
    digest(&format!("local-proof:{token}"), 32)
}

fn hexes(text: &str, count: usize) -> bool {
    text.len() == count
        && text
            .bytes()
            .all(|each| each.is_ascii_digit() || (b'a'..=b'f').contains(&each))
}

fn text_of<'a>(map: &'a Map, name: &str) -> Option<&'a str> {
    match map.get(name) {
        Some(Value::Str(text)) => text.as_str(),
        _ => None,
    }
}

fn number_of(map: &Map, name: &str) -> Option<f64> {
    let found = match map.get(name) {
        Some(Value::Float(number)) => *number,
        Some(Value::Int(number)) => number.as_i64()? as f64,
        _ => return None,
    };
    found.is_finite().then_some(found)
}

fn count_of(map: &Map, name: &str) -> Option<i64> {
    match map.get(name) {
        Some(Value::Int(number)) => number.as_i64().filter(|count| *count >= 0),
        _ => None,
    }
}

/// An engine as the file may hold it: a version line, short, no control character.
pub fn engine_text(text: &str) -> bool {
    !text.is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
}

impl Record {
    fn new(route: Route, engine: &str) -> Record {
        Record {
            route,
            engine: engine.to_owned(),
            verified: 0,
            contradicted: 0,
            unknown: 0,
            streak: 0,
            last: None,
            last_at: None,
        }
    }

    fn read(value: &Value) -> Option<Record> {
        let Value::Object(map) = value else {
            return None;
        };
        let last = match map.get("last") {
            None | Some(Value::Null) => None,
            Some(Value::Str(text)) => Some(Outcome::parse(text.as_str()?)?),
            _ => return None,
        };
        let last_at = match map.get("last_at") {
            None | Some(Value::Null) => None,
            Some(_) => Some(number_of(map, "last_at")?),
        };
        let record = Record {
            route: Route::parse(text_of(map, "route")?)?,
            engine: text_of(map, "engine")
                .filter(|engine| engine_text(engine))?
                .to_owned(),
            verified: count_of(map, "verified")?,
            contradicted: count_of(map, "contradicted")?,
            unknown: count_of(map, "unknown")?,
            streak: count_of(map, "streak")?,
            last,
            last_at,
        };
        // A streak longer than the verified outcomes it counts is no record this module wrote.
        (record.streak <= record.verified).then_some(record)
    }

    fn value(&self) -> Value {
        let mut map = Map::new();
        map.insert("route".into(), Value::from(self.route.as_str()));
        map.insert("engine".into(), Value::from(self.engine.as_str()));
        map.insert("verified".into(), Value::from(self.verified));
        map.insert("contradicted".into(), Value::from(self.contradicted));
        map.insert("unknown".into(), Value::from(self.unknown));
        map.insert("streak".into(), Value::from(self.streak));
        map.insert(
            "last".into(),
            self.last
                .map_or(Value::Null, |outcome| Value::from(outcome.as_str())),
        );
        map.insert(
            "last_at".into(),
            self.last_at.map_or(Value::Null, Value::Float),
        );
        Value::Object(map)
    }

    /// One more outcome (VOID: nothing).
    fn count(&mut self, outcome: Outcome, now: f64) {
        match outcome {
            Outcome::Verified => {
                self.verified += 1;
                self.streak += 1;
            }
            Outcome::Contradicted => {
                self.contradicted += 1;
                self.streak = 0;
            }
            Outcome::Unknown => {
                self.unknown += 1;
                self.streak = 0;
            }
            Outcome::Void => return,
        }
        self.last = Some(outcome);
        self.last_at = Some(now);
    }
}

impl Attempt {
    fn read(value: &Value) -> Option<Attempt> {
        let Value::Object(map) = value else {
            return None;
        };
        Some(Attempt {
            key: text_of(map, "key").filter(|key| hexes(key, 32))?.to_owned(),
            route: Route::parse(text_of(map, "route")?)?,
            engine: text_of(map, "engine")
                .filter(|engine| engine_text(engine))?
                .to_owned(),
            at: number_of(map, "at")?,
        })
    }

    fn value(&self) -> Value {
        let mut map = Map::new();
        map.insert("key".into(), Value::from(self.key.as_str()));
        map.insert("route".into(), Value::from(self.route.as_str()));
        map.insert("engine".into(), Value::from(self.engine.as_str()));
        map.insert("at".into(), Value::Float(self.at));
        Value::Object(map)
    }
}

impl Proofs {
    /// The file's form, or None where it is damaged in any way: the wrong format, a list that is no list, any record or
    /// attempt out of shape, a (route, engine) twice, a key twice.
    pub fn parse(value: &Value) -> Option<Proofs> {
        let Value::Object(map) = value else {
            return None;
        };
        if text_of(map, "format") != Some(FORMAT) {
            return None;
        }
        let (Some(Value::Array(records)), Some(Value::Array(pending))) =
            (map.get("records"), map.get("pending"))
        else {
            return None;
        };
        let records: Vec<Record> = records
            .iter()
            .map(Record::read)
            .collect::<Option<Vec<Record>>>()?;
        let pending: Vec<Attempt> = pending
            .iter()
            .map(Attempt::read)
            .collect::<Option<Vec<Attempt>>>()?;
        for (at, record) in records.iter().enumerate() {
            if records[..at]
                .iter()
                .any(|seen| seen.route == record.route && seen.engine == record.engine)
            {
                return None;
            }
        }
        for (at, attempt) in pending.iter().enumerate() {
            if pending[..at].iter().any(|seen| seen.key == attempt.key) {
                return None;
            }
        }
        if pending.len() > IN_FLIGHT_LIMIT {
            return None;
        }
        let mut proofs = Proofs { records, pending };
        proofs.cap();
        Some(proofs)
    }

    /// The file's form.
    pub fn value(&self) -> Value {
        let mut map = Map::new();
        map.insert("format".into(), Value::from(FORMAT));
        map.insert(
            "records".into(),
            Value::Array(self.records.iter().map(Record::value).collect()),
        );
        map.insert(
            "pending".into(),
            Value::Array(self.pending.iter().map(Attempt::value).collect()),
        );
        Value::Object(map)
    }

    /// The engines in the order they last moved, the newest last.
    pub fn engines(&self) -> Vec<&str> {
        let mut engines: Vec<&str> = Vec::new();
        for record in &self.records {
            engines.retain(|each| *each != record.engine);
            engines.push(&record.engine);
        }
        engines
    }

    /// At most [`ENGINES_LIMIT`] engines: the one moved longest ago goes whole (every route of it closes). Attempts in
    /// flight are never dropped here. Seat rcnow: a [`Gate::Tried`] route reads a dropped record as UNTRIED - wide again -
    /// so an engine holding one NARROWED (a contradiction or an unknown since its last verified outcome) is kept while any
    /// other engine can go; only where every engine holds one does the oldest go anyway (it may then be tried once more,
    /// verified as before).
    fn cap(&mut self) {
        loop {
            let engines = self.engines();
            if engines.len() <= ENGINES_LIMIT {
                return;
            }
            let narrowed = |engine: &str| {
                self.records.iter().any(|record| {
                    record.engine == engine
                        && record.route.def().gate == Gate::Tried
                        && record.last.is_some()
                        && record.streak == 0
                })
            };
            let gone = engines
                .iter()
                .find(|engine| !narrowed(engine))
                .unwrap_or(&engines[0])
                .to_string();
            self.records.retain(|record| record.engine != gone);
        }
    }

    /// The record of `route` on `engine`.
    pub fn record(&self, route: Route, engine: &str) -> Option<&Record> {
        self.records
            .iter()
            .find(|record| record.route == route && record.engine == engine)
    }

    /// One more outcome for `route` on `engine`, the record moved last; false for VOID (nothing changed).
    pub fn count(&mut self, route: Route, engine: &str, outcome: Outcome, now: f64) -> bool {
        if outcome == Outcome::Void {
            return false;
        }
        let mut record = match self
            .records
            .iter()
            .position(|record| record.route == route && record.engine == engine)
        {
            Some(at) => self.records.remove(at),
            None => Record::new(route, engine),
        };
        record.count(outcome, now);
        self.records.push(record);
        self.cap();
        true
    }

    /// Attempts older than [`ENTRY_LIFE_SECONDS`] end UNKNOWN (a clock that moved back keeps them: their life runs again
    /// from the new clock's view). True where any ended.
    pub fn expire(&mut self, now: f64) -> bool {
        let (old, kept): (Vec<Attempt>, Vec<Attempt>) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition(|attempt| now - attempt.at >= ENTRY_LIFE_SECONDS);
        self.pending = kept;
        let ended = !old.is_empty();
        for attempt in old {
            self.count(attempt.route, &attempt.engine, Outcome::Unknown, now);
        }
        ended
    }

    /// Every attempt an earlier process left (its outcome never written) ends UNKNOWN. True where any did.
    pub fn orphans(&mut self, now: f64) -> bool {
        let left = std::mem::take(&mut self.pending);
        let ended = !left.is_empty();
        for attempt in left {
            self.count(attempt.route, &attempt.engine, Outcome::Unknown, now);
        }
        ended
    }
}

// ------------------------------------------------------------------------------------------------- the maintainer's rules

pub use crate::assessment::{Standing, standing};

/// Why a route is wide or narrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Because {
    /// A PASS on the engine in force (v0.6.26's).
    Measured,
    /// A FAIL on the engine in force (v0.6.26's; never overridden).
    FailedHere,
    /// The capability checks itself; no evidence needed (Q-B, Q-E).
    SelfChecked,
    /// `k` verified outcomes in a row on this engine (Q-A).
    Verified,
    /// Not yet `k` verified outcomes in a row on this engine (or none at all); for a [`Gate::Tried`] route, a
    /// contradiction or an unknown since the last verified outcome (NARROWED).
    NotYet,
    /// A [`Gate::Tried`] route with nothing recorded on this engine: its next use is the try (seat rcnow).
    Untried,
    /// The engine in force cannot be told: no evidence can be keyed to it.
    NoEngine,
    /// The file is there but cannot be read, or a write failed in this process.
    Unreadable,
}

impl Because {
    pub const fn as_str(self) -> &'static str {
        match self {
            Because::Measured => "measured",
            Because::FailedHere => "failed_here",
            Because::SelfChecked => "self_checked",
            Because::Verified => "verified_here",
            Because::NotYet => "not_yet",
            Because::Untried => "untried",
            Because::NoEngine => "no_engine",
            Because::Unreadable => "unreadable",
        }
    }
}

/// What [`decide`] answers: the wide route or the narrow one, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub wide: bool,
    pub because: Because,
}

/// The maintainer's rules as a pure function: whether `route` takes its wider route on `engine`, given how its measurement
/// stands there ([`standing`]), its record on that engine, and whether the evidence can be trusted at all (`readable`:
/// the file not refused, no write failed).
pub fn decide(
    route: Route,
    standing: Standing,
    engine: Option<&str>,
    record: Option<&Record>,
    readable: bool,
) -> Decision {
    let answer = |wide, because| Decision { wide, because };
    match standing {
        Standing::Pass => return answer(true, Because::Measured),
        Standing::FailHere => return answer(false, Because::FailedHere),
        Standing::FailElsewhere | Standing::Unsettled => {}
    }
    let k = match route.def().gate {
        Gate::SelfChecked => return answer(true, Because::SelfChecked),
        Gate::Evidence { k } => k,
        Gate::Tried => 1,
    };
    let Some(engine) = engine else {
        return answer(false, Because::NoEngine);
    };
    if !readable {
        return answer(false, Because::Unreadable);
    }
    match record.filter(|record| record.route == route && record.engine == engine) {
        Some(record) if record.streak >= i64::from(k) => answer(true, Because::Verified),
        // Seat rcnow: nothing ever counted on this engine - UNTRIED, the use itself is the try.
        found
            if route.def().gate == Gate::Tried
                && found.is_none_or(|record| record.last.is_none()) =>
        {
            answer(true, Because::Untried)
        }
        _ => answer(false, Because::NotYet),
    }
}
