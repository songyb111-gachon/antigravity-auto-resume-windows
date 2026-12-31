//! Usage and token analytics (`usage_analytics`, v0.6.20): how many tokens each project used a day, and at what pace a
//! usage window fills - shown on the Advanced features page, never acted on (seat S7.2e2, `engine/analytics.py`).
//!
//! At P8, at most every INGEST_EVERY and only as an errand, it reads what the watched Codex homes' rollouts added since
//! the last pass (`codex::tokens`): at most FILE_BYTES of one file and PASS_BYTES in all, no longer than PASS_SECONDS,
//! newest first. What it read goes into token_days and token_files under the conversation's project key: core's own
//! (Codex's project id, else the folder) cut to 16 hex digits, else the digest of the folder the rollout's first line
//! names, else none. Where MTOK failed on the Codex in force no rollout is read (the narrower route: lifetime totals,
//! read when the Dashboard asks). The pace is the meter's samples' (`pace`). Nothing about recovery changes (E11).
//!
//! v0.6.27 beta.2 (seat nt-c; NARROW-TRY-DESIGN 2.6 "UA", DECISIONS.md "The seven narrowed capabilities" Q-A/Q-B): in a
//! world that keeps local evidence ([`ProofSeam`]: the product's, never a v0.6.26 diff's), MTOK narrows only where it
//! FAILED on the Codex in force (`crate::proof::standing`'s FailHere); a FAIL made on another Codex reads as unsettled and
//! the rollouts are read. Each pass then checks what it read as MTOK's automatic half would ([`tokens::Check`]) and
//! keeps the outcome in `localproof.json` for `usage_analytics.per_day` on that engine: a pass with a clean file
//! VERIFIED; a pass whose files held token counts and none held up UNKNOWN the first time and CONTRADICTED from the
//! second in a row ([`pass_outcome`]) - the card shows lifetime totals while the last outcome is CONTRADICTED (the
//! narrower route, decided at runtime) and per day again after a clean pass. A pass that read no token count keeps
//! nothing. Written after the pass, outside every state transaction.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use car_config::Paths;
use car_machine::json::{Map, Value};
use car_machine::localclock::LocalClock;
use car_policy::plug::{Errand, Guards, HookFailed, View};

use super::localproof::LocalProof;
use super::supervise::{Bound, lock, raised, word};
use crate::capabilities::{Binding, Code, Raised, Said, Spoke};
use crate::codex::tokens;
use crate::control::analytics::rules::{MTOK, ROUTE, watched};
use crate::proof::{Outcome, Record, Standing};
use crate::vocabulary::OptionKey;

pub const CAPABILITY: &str = crate::control::analytics::CAPABILITY;
pub const INGEST_EVERY: f64 = 600.0;
pub const PASS_SECONDS: f64 = 2.0;
pub const INGESTED: &str = "ingested";
pub const CAPPED: &str = "capped";
pub const UNREADABLE: &str = "unreadable";
/// How long a rollout must have been left unwritten before its idle conversation's last total is compared with
/// `tokens_used` (beta.6, seat ntc): Codex stores the count beside the rollout, not in the same write.
pub const IDLE_SECONDS: f64 = 60.0;

// ---------------------------------------------------------------------------------------------- the seams
/// Core's reader of one home, for a conversation's project key (`LocalSource(home).project_key(thread)`).
pub trait ProjectSource {
    fn project_key(&mut self, thread: &str) -> Result<Value, Raised>;

    /// Codex's own count of the conversation, `threads.tokens_used` as core's `task_facts` reads it - the number the
    /// lifetime route shows (beta.6, seat ntc); None where it cannot be read. Asked only by the runtime check.
    fn tokens_used(&mut self, _thread: &str) -> Option<i64> {
        None
    }
}

impl ProjectSource for car_codex::source::LocalSource {
    fn project_key(&mut self, thread: &str) -> Result<Value, Raised> {
        match car_codex::source::LocalSource::project_key(self, thread) {
            Ok(found) => Ok(found.map_or(Value::Null, |key| word(&key))),
            Err(_) => Err(Raised::new("CodexError")),
        }
    }

    fn tokens_used(&mut self, thread: &str) -> Option<i64> {
        match car_codex::source::LocalSource::task_facts(self, thread, false, true)
            .ok()?
            .get("tokens")
        {
            Some(Value::Int(count)) => count.as_i64(),
            _ => None,
        }
    }
}

/// Whether one read's idle conversation is compared with its `tokens_used` (beta.6, seat ntc): the check found it idle
/// ([`tokens::Check::idle`]), the pass read the file to its end, and the file was last written at least
/// [`IDLE_SECONDS`] before `now`.
pub fn compares(check: &tokens::Check, read_to: i64, rollout: &tokens::Rollout, now: f64) -> bool {
    check.idle()
        && read_to >= rollout.size
        && now - (rollout.changed_ns as f64) / 1e9 >= IDLE_SECONDS
}

/// The Codex homes to read (`tokens.watched_homes(paths)`).
pub type Homes = Box<dyn Fn() -> Result<Vec<String>, Raised> + Send + Sync>;
/// `source(home)`: core's reader of that home.
pub type Source = Box<dyn Fn(&str) -> Result<Box<dyn ProjectSource>, Raised> + Send + Sync>;
/// The clock a pass measures its own time by (`time.monotonic`).
pub type Clock = Box<dyn Fn() -> f64 + Send + Sync>;
/// The local clock a rollout's days are read by (`time.localtime`).
pub type Local = Box<dyn LocalClock + Send + Sync>;
/// The file system the rollouts are found on.
pub type Os = Arc<dyn car_policy::settings::os::Os + Send + Sync>;

/// The product's source: car-codex's `LocalSource` of that home.
pub fn local_source(home: &str) -> Result<Box<dyn ProjectSource>, Raised> {
    car_codex::source::LocalSource::new(Arc::new(car_codex::system::PolicyOs), home, None)
        .map(|source| Box::new(source) as Box<dyn ProjectSource>)
        .map_err(|_| Raised::new("CodexError"))
}

/// `time.monotonic()`.
pub fn monotonic() -> f64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_secs_f64()
}

// ---------------------------------------------------------------------------------------------- the code
struct Inner {
    bound: Mutex<Option<Bound>>,
    homes: Homes,
    source: Source,
    clock: Clock,
    local: Local,
    os: Os,
    looked: Mutex<Option<f64>>,
    /// The bytes one pass reads in all where a harness hands them (test seam, seat proxy5g: a test's patch of the
    /// module's PASS_BYTES); `tokens::PASS_BYTES` otherwise.
    pass_bytes: Option<PassBytes>,
    /// The local evidence (beta.2, seat nt-c); None: v0.6.26's narrowing and nothing kept.
    proof: Option<ProofSeam>,
}

/// `tokens.PASS_BYTES` as a harness has it now (test seam, seat proxy5g).
pub type PassBytes = Box<dyn Fn() -> i64 + Send + Sync>;

/// How MTOK stands for the Codex in force, and that Codex (`crate::proof::standing` over the view and the table in
/// force); asked once a pass.
pub type StandingNow = Arc<dyn Fn() -> (Option<String>, Standing) + Send + Sync>;

/// v0.6.27 beta.2 (seat nt-c): the local evidence a pass reads its narrowing from and writes its check to - the
/// product's world only ([`make_with`]); without it every answer is v0.6.26's.
#[derive(Clone)]
pub struct ProofSeam {
    pub proof: Arc<LocalProof>,
    pub standing: StandingNow,
}

/// What a pass's checks came to, given the files that held token counts (`checks`) and the engine's record so far:
/// VOID where no file held one; VERIFIED where any held up; else UNKNOWN the first time and CONTRADICTED where the last
/// pass on that engine failed too (its outcome UNKNOWN or CONTRADICTED) - "two such passes in a row".
pub fn pass_outcome(checks: &[tokens::Check], record: Option<&Record>) -> Outcome {
    let counted: Vec<&tokens::Check> = checks.iter().filter(|each| each.events > 0).collect();
    if counted.is_empty() {
        return Outcome::Void;
    }
    if counted.iter().any(|each| each.clean()) {
        return Outcome::Verified;
    }
    match record.and_then(|record| record.last) {
        Some(Outcome::Unknown | Outcome::Contradicted) => Outcome::Contradicted,
        _ => Outcome::Unknown,
    }
}

/// `UsageAnalytics(paths, homes=..., source=..., clock=..., local=...)`: its P8 errand, a pass over the rollouts.
#[derive(Clone)]
pub struct UsageAnalytics {
    inner: Arc<Inner>,
}

impl UsageAnalytics {
    pub fn new(homes: Homes, source: Source, clock: Clock, local: Local, os: Os) -> UsageAnalytics {
        UsageAnalytics {
            inner: Arc::new(Inner {
                bound: Mutex::new(None),
                homes,
                source,
                clock,
                local,
                os,
                looked: Mutex::new(None),
                pass_bytes: None,
                proof: None,
            }),
        }
    }

    /// The code with the local evidence it narrows by and keeps its checks in (beta.2, seat nt-c): the product's.
    pub fn with_proof(mut self, proof: ProofSeam) -> UsageAnalytics {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.proof = Some(proof);
        }
        self
    }

    /// The code with a pass's bytes asked of a harness (test seam, seat proxy5g); the product never hands any.
    pub fn with_pass_bytes(mut self, pass_bytes: PassBytes) -> UsageAnalytics {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.pass_bytes = Some(pass_bytes);
        }
        self
    }

    /// `bind(scoped)` with a harness's own state.
    pub fn bind_to(&self, bound: Bound) {
        *lock(&self.inner.bound) = Some(bound);
    }

    /// P8: the errand, at most every INGEST_EVERY (by its own memory and its stamp); DEFER otherwise.
    pub fn ticked(&self) -> Spoke {
        let Some(bound) = lock(&self.inner.bound).clone() else {
            return Ok(Said::Defer);
        };
        let looked = *lock(&self.inner.looked);
        let due = bound.with(|scoped| -> Result<bool, ()> {
            let now = scoped.now();
            if let Some(looked) = looked
                && 0.0 <= now - looked
                && now - looked < INGEST_EVERY
            {
                return Ok(false);
            }
            let last = scoped
                .stamped(&word(OptionKey::LastIngest.as_str()))
                .map_err(|_| ())?;
            if let Value::Int(last) = &last
                && let Some(last) = last.as_i64()
                && 0.0 <= now - last as f64
                && now - (last as f64) < INGEST_EVERY
            {
                return Ok(false);
            }
            Ok(true)
        });
        match due {
            Some(Ok(true)) => Ok(Said::Errand(Box::new(AnalyticsErrand(self.clone())))),
            _ => Ok(Said::Defer),
        }
    }

    /// `_project(home, thread, fallback)`: core's key cut to 16, else the rollout's own, else None.
    fn project(&self, home: &str, thread: &str, fallback: &Option<String>) -> Option<String> {
        let key = (self.inner.source)(home)
            .and_then(|mut source| source.project_key(thread))
            .unwrap_or(Value::Null);
        match &key {
            Value::Str(text) => {
                let text = text.as_str().unwrap_or_default().to_owned();
                if text.chars().count() >= 16 {
                    Some(text.chars().take(16).collect())
                } else {
                    fallback.clone()
                }
            }
            _ => fallback.clone(),
        }
    }

    /// `ingest()`: the errand's pass.
    pub fn ingest(&self) -> Result<(), Raised> {
        let bound = lock(&self.inner.bound)
            .clone()
            .ok_or_else(|| Raised::new("AttributeError"))?;
        let on = bound
            .with(|scoped| scoped.handle().analytics_on())
            .ok_or_else(|| Raised::new("StateError"))?
            .map_err(|error| raised(&error))?;
        if !on {
            return Ok(());
        }
        let now = bound.now()?;
        *lock(&self.inner.looked) = Some(now);
        // beta.2 (seat nt-c, Q-B): where the world keeps local evidence, only a FAIL made on the Codex in force narrows.
        let here = self
            .inner
            .proof
            .as_ref()
            .map(|seam| (Arc::clone(&seam.proof), (seam.standing)()));
        let failed = match &here {
            // Evidence that cannot be read or kept: v0.6.26's narrowing (a FAIL made anywhere narrows).
            Some((proof, (engine, standing))) => {
                *standing == Standing::FailHere
                    || (*standing == Standing::FailElsewhere && {
                        let _ = engine
                            .as_deref()
                            .map(|engine| proof.record(ROUTE, engine, now));
                        !proof.readable()
                    })
            }
            None => bound
                .with(|scoped| scoped.failed(&word(MTOK)))
                .unwrap_or(false),
        };
        let stamp_last = |bound: &Bound| {
            let whole = super::anchor::whole(now).map_err(Raised::new)?;
            bound
                .read(|scoped| {
                    scoped.stamp(
                        &word(OptionKey::LastIngest.as_str()),
                        &Value::Int(whole.max(1).into()),
                    )
                })
                .map(|_| ())
        };
        if failed {
            // The narrower route (MTOK failed): no rollout is read.
            return stamp_last(&bound);
        }
        let started = (self.inner.clock)();
        let mut budget = self
            .inner
            .pass_bytes
            .as_ref()
            .map_or(tokens::PASS_BYTES, |asked| asked());
        let known = bound.read(|scoped| scoped.handle().analytics_files())?;
        let mut projects: HashMap<String, Option<String>> = HashMap::new();
        let (mut capped, mut unreadable, mut ingested) = (false, false, false);
        let mut checks: Vec<tokens::Check> = Vec::new();
        let checking = matches!(
            &here,
            Some((_, (Some(_), Standing::FailElsewhere | Standing::Unsettled)))
        );
        let homes = (self.inner.homes)()?;
        let found = tokens::rollouts(self.inner.os.as_ref(), &homes, now, tokens::KEEP_DAYS)
            .map_err(Raised::new)?;
        for rollout in found {
            let row = match known.get(rollout.key.as_str()) {
                Some(Value::Object(map)) => Some(map.clone()),
                _ => None,
            };
            if tokens::unchanged(&rollout, row.as_ref()).map_err(Raised::new)? {
                continue;
            }
            if budget <= 0 || (self.inner.clock)() - started >= PASS_SECONDS {
                capped = true;
                break;
            }
            let read = tokens::read(&rollout, row.as_ref(), budget, self.inner.local.as_ref())
                .map_err(Raised::new)?;
            budget -= read.consumed;
            // beta.6 (seat ntc): an idle conversation's last total against its tokens_used, only where the pass's check
            // is kept (an unsettled MTOK on a known Codex).
            let mut check = read.check;
            if checking
                && compares(&check, read.offset, &rollout, now)
                && let Some(thread) = read.thread_id.as_deref()
            {
                let used = (self.inner.source)(&rollout.home)
                    .ok()
                    .and_then(|mut source| source.tokens_used(thread));
                check.compare_used(used);
            }
            checks.push(check);
            let Some(thread) = read
                .thread_id
                .clone()
                .filter(|_| read.outcome != tokens::UNREADABLE)
            else {
                // Tried again once it changes, or at the next pass.
                unreadable = true;
                continue;
            };
            if read.outcome == tokens::CAPPED {
                capped = true;
            }
            let mut key = projects.get(&thread).cloned().flatten();
            if key.is_none() && !read.days.is_empty() {
                key = self.project(&rollout.home, &thread, &read.project_key);
                projects.insert(thread.clone(), key.clone());
            }
            let mut days = Map::new();
            for (day, numbers) in &read.days {
                days.insert(
                    day.as_str().into(),
                    Value::Array(numbers.iter().map(|n| Value::Int((*n).into())).collect()),
                );
            }
            let written = bound.with(|scoped| -> Result<i64, crate::state::Error> {
                scoped.handle().analytics_ingest()?;
                scoped.state.ingest_file(
                    &word(&rollout.key),
                    &word(&thread),
                    &Value::Int(read.size.into()),
                    &Value::Int(read.offset.into()),
                    &Value::Int((read.changed_ns as i64).into()),
                    &Value::Object(days),
                    &key.as_deref().map_or(Value::Null, word),
                    &Value::Float(now),
                )
            });
            if !matches!(written, Some(Ok(_))) {
                unreadable = true;
                continue;
            }
            ingested = ingested || !read.days.is_empty();
        }
        stamp_last(&bound)?;
        for (flag, code) in [
            (ingested, INGESTED),
            (capped, CAPPED),
            (unreadable, UNREADABLE),
        ] {
            if flag {
                let _ = bound.with(|scoped| scoped.count(&word(code)));
            }
        }
        if let Some((proof, (Some(engine), standing))) = here
            && matches!(standing, Standing::FailElsewhere | Standing::Unsettled)
        {
            // The pass's check, kept outside every state transaction (the store holds only its own lock).
            let record = proof.record(ROUTE, &engine, now);
            let outcome = pass_outcome(&checks, record.as_ref());
            proof.record_outcome(ROUTE, &engine, outcome, now);
        }
        Ok(())
    }
}

struct AnalyticsErrand(UsageAnalytics);

impl Errand for AnalyticsErrand {
    fn run(&self, _view: &dyn View, _guards: &mut Guards<'_>) -> Result<Value, HookFailed> {
        self.0
            .ingest()
            .map(|()| Value::Null)
            .map_err(crate::capabilities::errand_failed)
    }
}

impl Code for UsageAnalytics {
    fn bind(&mut self, binding: Binding) -> Option<Result<(), Raised>> {
        self.bind_to(Bound::of(binding));
        Some(Ok(()))
    }

    fn tick(&mut self, _view: &dyn View) -> Spoke {
        self.ticked()
    }
}

/// A state error as the reference raises it (for the probe).
pub fn class_of(error: &crate::state::Error) -> Raised {
    raised(error)
}

/// `make(paths)`.
pub fn make(paths: &Paths) -> Option<Box<dyn Code>> {
    Some(Box::new(made(paths)))
}

fn made(paths: &Paths) -> UsageAnalytics {
    let homes = paths.clone();
    UsageAnalytics::new(
        Box::new(move || Ok(watched(&homes))),
        Box::new(local_source),
        Box::new(monotonic),
        Box::new(car_platform::localclock::Crt),
        Arc::new(car_codex::system::PolicyOs),
    )
}

/// The installed edition's `make(paths)` (beta.2, seat nt-c): v0.6.26's code with the local evidence it narrows by
/// and keeps its checks in.
pub fn make_with(paths: &Paths, proof: ProofSeam) -> Option<Box<dyn Code>> {
    Some(Box::new(made(paths).with_proof(proof)))
}

#[cfg(test)]
#[path = "analytics_ntc_tests.rs"]
mod ntc_tests;

#[cfg(test)]
#[path = "analytics_ntc6_tests.rs"]
mod ntc6_tests;
