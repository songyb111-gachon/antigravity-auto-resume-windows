//! Seat nt-b (v0.6.27 beta.2; NARROW-TRY-DESIGN 2.1 RC, DECISIONS.md "The seven narrowed capabilities" Q-C): reset_credit
//! where MR did not pass on the Codex in force. A person's Use now there spends as in v0.6.26 and its effect is read
//! back once - the count down by exactly one, the window moved, ordinary usage allowed - into the local evidence; after
//! one such spend a due rule spends on its own (unless Ask me first); anything else keeps v0.6.26's "ask first".
//!
//! The world is the advusage probe's scripted one (a session of scripted replies, core's view, core's errand guard) over
//! a scratch home; nothing is started and no real Codex is asked.
//!
//! Run: `cargo test --locked -p car-adv --test narrowtry_credit` (in src/advanced/rust).

#[path = "../examples/advusage/world.rs"]
#[allow(dead_code)]
mod world;

use std::sync::{Arc, Mutex, PoisonError};

use car_adv::engine::credits::ResetCredit;
use car_adv::engine::localproof::LocalProof;
use car_adv::engine::narrowed::Narrowing;
use car_adv::engine::usage;
use car_adv_machine::vocabulary::{Measurement, Verdict};
use car_adv_policy::measured::Table;
use car_adv_policy::proof::{Outcome, Route};
use car_adv_policy::registry;
use car_adv_policy::statement::Catalogs;
use car_adv_store::state::AdvancedState;
use car_adv_store::state::calls;
use car_adv_store::state::calls::Call;
use car_adv_store::state::scoped::Scoped;
use car_adv_store::state::seam::Tokens;
use car_config::Paths;
use car_machine::json::{Map, Value};

const NOW: f64 = 1_764_000_000.0;
const ENGINE: &str = "0.170.0";
const RESET5: i64 = 1_764_000_000 + 3 * 3600;

#[derive(Debug)]
/// No links here (the advusage world reaches for `crate::Links`).
struct Links;

impl car_config::Links for Links {
    fn is_symlink(&self, _path: &std::path::Path) -> bool {
        false
    }
}

struct Counter(Mutex<u64>);

impl Tokens for Counter {
    fn hex(&self, count: usize) -> String {
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *held += 1;
        format!("{:0>width$x}", *held, width = count * 2)
    }
}

fn json(text: &str) -> Value {
    car_machine::compat::loads(text).expect("JSON")
}

/// Codex's `account/rateLimits/read` reply: the five-hour window at `used` %, resetting at `reset_at`, `credits` left.
fn reply(used: i64, reset_at: i64, credits: i64, allowed: bool) -> String {
    format!(
        r#"{{"reply": {{"accountId": "acct_ExampleUser_1234", "planType": "pro", "ordinaryUsageAllowed": {allowed},
        "rateLimitsByLimitId": {{"codex": {{"limitId": "codex", "limitName": "ExampleUser's plan", "planType": "pro",
        "primary": {{"usedPercent": {used}, "windowDurationMins": 300, "resetsAt": {reset_at}}}}}}},
        "rateLimitResetCredits": {{"availableCount": {credits}, "credits": [{{"id": "rc_ExampleUser",
        "title": "Reset credit", "description": "x", "grantedAt": {granted}, "expiresAt": {expires},
        "resetType": "codexRateLimits", "status": "available"}}]}}}}}}"#,
        granted = 1_764_000_000 - 86_400,
        expires = 1_764_000_000 + 30 * 86_400,
    )
}

struct Home {
    paths: Paths,
    state: Arc<AdvancedState>,
    clock: Arc<Mutex<f64>>,
    verdicts: Arc<Mutex<Map>>,
}

fn home(name: &str) -> Home {
    let folder = std::env::temp_dir().join(format!(
        "car-v0627-nt-b-credit-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch home");
    let text = folder.to_string_lossy().into_owned();
    let paths = Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths");
    let clock = Arc::new(Mutex::new(NOW));
    let reading = Arc::clone(&clock);
    let state = Arc::new(AdvancedState::new(
        paths.clone(),
        Arc::new(registry::shipped(false).expect("the shipped registry")),
        Box::new(move || *reading.lock().unwrap_or_else(PoisonError::into_inner)),
        Arc::new(Counter(Mutex::new(0))) as Arc<dyn Tokens>,
    ));
    Home {
        paths,
        state,
        clock,
        verdicts: Arc::new(Mutex::new(Map::new())),
    }
}

impl Home {
    fn call(&self, method: &str, args: Vec<Value>, kwargs: Map) -> Value {
        calls::call(
            &self.state,
            method,
            Call {
                args: &args,
                kwargs: &kwargs,
            },
        )
        .expect(method)
    }

    fn verdict(&self, measurement: &str, word: &str) {
        self.verdicts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(measurement.into(), Value::from(word));
    }

    /// The code's scope: on, armed for nothing, the verdicts this home holds (`mu` passed, as the tag's own tests).
    fn bound(&self) -> usage::Bound {
        let state = Arc::clone(&self.state);
        let verdicts = Arc::clone(&self.verdicts);
        usage::Bound::new(Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
            let held = verdicts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let on = || true;
            let verdict = move |measurement: &Value| {
                held.get(car_machine::pytext::py_str(measurement).as_str())
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            let armed = |_: &Value| false;
            act(&Scoped {
                state: &state,
                capability: Value::from("reset_credit"),
                on: Some(&on),
                verdict: Some(&verdict),
                armed: Some(&armed),
            });
            true
        }))
    }

    fn at(&self, seconds: f64) {
        *self.clock.lock().unwrap_or_else(PoisonError::into_inner) = NOW + seconds;
    }

    fn rule(&self, ordinal: i64, ask_first: bool) {
        let mut kwargs = Map::new();
        kwargs.insert("ask_first".into(), Value::Bool(ask_first));
        self.call(
            "add_reset_rule",
            vec![
                Value::from("reset_credit"),
                Value::from("codex"),
                Value::from(300),
                Value::from(ordinal),
            ],
            kwargs,
        );
    }

    fn spends(&self) -> Vec<Value> {
        self.call("credit_spends", Vec::new(), Map::new())
            .into_array()
            .expect("credit_spends")
    }

    fn reasons(&self) -> Vec<String> {
        let mut kwargs = Map::new();
        kwargs.insert("pending".into(), Value::Null);
        match &self.call("reset_rules", Vec::new(), kwargs) {
            Value::Array(items) => items
                .iter()
                .map(|rule| match rule {
                    Value::Object(map) => {
                        car_machine::pytext::py_str(map.get("reason").unwrap_or(&Value::Null))
                    }
                    _ => String::new(),
                })
                .collect(),
            other => panic!("reset_rules: {other:?}"),
        }
    }

    fn proof(&self) -> LocalProof {
        LocalProof::real(&self.paths)
    }

    fn file(&self) -> std::path::PathBuf {
        std::path::Path::new(&self.paths.advanced_dir).join("localproof.json")
    }

    /// A fresh advanced state on the same PC: this home's evidence file carried to a new home (the scripted windows
    /// of a second scenario then start from nothing, as the tag's own scenario does).
    fn carried(&self, name: &str) -> Home {
        let next = home(name);
        std::fs::create_dir_all(&next.paths.advanced_dir).unwrap();
        if self.file().exists() {
            std::fs::copy(self.file(), next.file()).unwrap();
        }
        *next.verdicts.lock().unwrap() = self.verdicts.lock().unwrap().clone();
        next
    }
}

fn table(entries: &[(Measurement, Verdict, &str)]) -> Table {
    entries
        .iter()
        .map(|(measurement, verdict, on)| (*measurement, (*verdict, (*on).to_owned())))
        .collect()
}

fn narrowing(home: &Home, engine: Option<&str>, table: Table) -> Narrowing {
    let engine = engine.map(str::to_owned);
    Narrowing {
        engine: Arc::new(move || engine.clone()),
        table: Arc::new(move |_| Some(table.clone())),
        proof: Arc::new(home.proof()),
    }
}

fn world(replies: &[String]) -> Arc<world::Shared> {
    let text = format!(
        r#"{{"view": {{"records": [{{"category": "usage_limit", "state": "waiting_reset", "detected_at": {detected}}}]}},
        "session": {{"replies": [{replies}]}}}}"#,
        detected = 1_764_000_000 - 50,
        replies = replies.join(", ")
    );
    world::Shared::new(
        json(&text),
        Arc::new(Catalogs::new(String::new(), Box::new(|| "en".to_owned()))),
    )
}

fn code(home: &Home, shared: &Arc<world::Shared>, narrowed: Option<Narrowing>) -> ResetCredit {
    let made = shared.world_of();
    let mut code = ResetCredit::new(home.paths.clone(), made.open.clone(), made.keys.clone());
    code.bind_to(home.bound());
    if let Some(narrowed) = narrowed {
        code.narrow_with(narrowed);
    }
    code
}

fn look(code: &ResetCredit, shared: &Arc<world::Shared>) -> Value {
    let view = world::ScriptView(shared);
    let mut guards = shared.guards();
    code.look(&view, &mut guards).expect("the look")
}

/// The person's Use now on a full window: one look spends (as v0.6.26) - the replies: the look's reading, the spend's
/// detailed reading, the consume's answer, then (`after`) the reading the narrowing asks right after a `reset`.
fn use_now(
    home: &Home,
    narrowed: Option<Narrowing>,
    answer: &str,
    after: &str,
) -> Arc<world::Shared> {
    home.rule(0, false);
    let shared = world(&[
        reply(100, RESET5, 2, false),
        reply(100, RESET5, 2, false),
        answer.to_owned(),
        after.to_owned(),
    ]);
    let code = code(home, &shared, narrowed);
    look(&code, &shared);
    // b2fix: the check 30 s on, where a window that lagged at the reading right after is read once more.
    home.at(30.0);
    look(&code, &shared);
    shared
}

/// A rule waiting for the next filling (ordinal 1): looks at 0 (half full) and 301 (full: due); where it spends, the
/// consume answers `reset` and the reading after shows it worked.
fn due_rule(home: &Home, narrowed: Option<Narrowing>, ask_first: bool) -> Arc<world::Shared> {
    home.rule(1, ask_first);
    let shared = world(&[
        reply(50, RESET5, 2, false),
        reply(100, RESET5, 2, false),
        reply(100, RESET5, 2, false),
        r#"{"reply": {"outcome": "reset"}}"#.to_owned(),
        reply(5, RESET5 + 18_000, 1, true),
    ]);
    let code = code(home, &shared, narrowed);
    for at in LOOKS {
        home.at(at);
        look(&code, &shared);
    }
    shared
}

/// The first three looks of the tag's own scenario (diffs_advusage_codes `CreditDiff`): the rule adopts its base, sees
/// the window fill, and is due at the third.
const LOOKS: [f64; 3] = [0.0, 301.0, 901.0];

const RESET: &str = r#"{"reply": {"outcome": "reset"}}"#;

fn record(home: &Home) -> Option<(i64, i64, i64, i64)> {
    home.proof()
        .record(Route::ResetCreditAutoSpend, ENGINE, NOW + 9_999.0)
        .map(|found| {
            (
                found.verified,
                found.contradicted,
                found.unknown,
                found.streak,
            )
        })
}

#[test]
fn rf1_a_persons_spend_that_worked_is_kept_as_evidence() {
    let home = home("rf1");
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    let shared = use_now(
        &home,
        Some(narrowed),
        RESET,
        &reply(5, RESET5 + 18_000, 1, true),
    );
    assert_eq!(home.spends().len(), 1, "the spend itself is v0.6.26's");
    assert_eq!(record(&home), Some((1, 0, 0, 1)));
    // The one reading after the reset is the only call added: the look's, the detailed one, the consume, then it.
    let log = shared.take_log();
    let calls = car_machine::json::to_string(&log, &car_machine::json::Options::new()).unwrap();
    assert_eq!(
        calls.matches("account/rateLimits/read").count(),
        3,
        "{calls}"
    );
    // Content-free: no key, no account, no credit id.
    let kept = std::fs::read_to_string(home.file()).unwrap();
    for planted in [
        "acct_ExampleUser",
        "rc_ExampleUser",
        "00000000-0000-4000-8000",
    ] {
        assert!(!kept.contains(planted), "{planted} in {kept}");
    }
}

#[test]
fn rf2_a_spend_whose_reading_does_not_show_it_is_a_contradiction() {
    for (label, after) in [
        ("two", reply(5, RESET5 + 18_000, 0, true)),
        ("unmoved", reply(100, RESET5, 1, true)),
        ("not allowed", reply(5, RESET5 + 18_000, 1, false)),
    ] {
        let home = home(&format!("rf2-{}", label.replace(' ', "-")));
        let narrowed = narrowing(&home, Some(ENGINE), Table::new());
        use_now(&home, Some(narrowed), RESET, &after);
        assert_eq!(record(&home), Some((0, 1, 0, 0)), "{label}");
        let next = home.carried(&format!("rf2b-{}", label.replace(' ', "-")));
        due_rule(
            &next,
            Some(narrowing(&next, Some(ENGINE), Table::new())),
            false,
        );
        assert!(next.spends().is_empty(), "{label}: the due rule asks first");
        assert!(next.reasons().contains(&"ask_first".to_owned()), "{label}");
    }
}

#[test]
fn a_reading_that_cannot_tell_is_unknown() {
    let home = home("unread");
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    use_now(
        &home,
        Some(narrowed),
        RESET,
        r#"{"raise": "adapter", "code": "protocol_timeout"}"#,
    );
    assert_eq!(record(&home), Some((0, 0, 1, 0)));
}

#[test]
fn rc_after_one_verified_spend_a_due_rule_spends_on_its_own() {
    let home = home("rc");
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 60.0,
    );
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    due_rule(&home, Some(narrowed), false);
    let spends = home.spends();
    assert_eq!(spends.len(), 1, "spent on its own");
    assert!(!home.reasons().contains(&"ask_first".to_owned()));
    // The automatic spend was read back too, and kept.
    assert_eq!(record(&home), Some((2, 0, 0, 2)));
    assert_eq!(home.proof().in_flight(NOW + 400.0), 0);
}

#[test]
fn v0626_without_the_narrowing_every_such_rule_asks_first() {
    let home = home("tag");
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 60.0,
    );
    due_rule(&home, None, false);
    assert!(home.spends().is_empty());
    assert!(home.reasons().contains(&"ask_first".to_owned()));
}

#[test]
fn ask_me_first_still_asks_on_a_proven_engine() {
    let home = home("askfirst");
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 60.0,
    );
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    due_rule(&home, Some(narrowed), true);
    assert!(home.spends().is_empty());
    assert!(home.reasons().contains(&"ask_first".to_owned()));
}

#[test]
fn rf7_another_engines_evidence_opens_nothing() {
    // Seat rcnow (Q-C revised 2026-12-04): an engine with nothing recorded is UNTRIED and its due rule tries on its own
    // (rcnow_credit's rt7), so here the engine in force was NARROWED by a contradicted spend; another engine's verified
    // one does not open it.
    let home = home("rf7");
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        "0.169.0",
        Outcome::Verified,
        NOW - 60.0,
    );
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Contradicted,
        NOW - 30.0,
    );
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    due_rule(&home, Some(narrowed), false);
    assert!(home.spends().is_empty());
    let blind = home.carried("rf7b");
    let none = narrowing(&blind, None, Table::new());
    use_now(
        &blind,
        Some(none),
        RESET,
        &reply(5, RESET5 + 18_000, 1, true),
    );
    assert_eq!(blind.spends().len(), 1, "the person's spend goes");
    // No engine: nothing kept (the record is the planted contradiction alone).
    assert_eq!(
        record(&blind),
        Some((0, 1, 0, 0)),
        "no engine: nothing kept"
    );
}

#[test]
fn rf9_mr_failed_here_never_learns_and_never_spends_on_its_own() {
    let home = home("rf9");
    let failed = table(&[(Measurement::Mr, Verdict::Fail, ENGINE)]);
    home.verdict("mr", "fail");
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 60.0,
    );
    let narrowed = narrowing(&home, Some(ENGINE), failed.clone());
    use_now(
        &home,
        Some(narrowed),
        RESET,
        &reply(5, RESET5 + 18_000, 1, true),
    );
    assert_eq!(
        record(&home),
        Some((1, 0, 0, 1)),
        "the person's spend is not read back"
    );
    assert_eq!(home.spends().len(), 1, "the person's spend happened");
    let next = home.carried("rf9b");
    due_rule(&next, Some(narrowing(&next, Some(ENGINE), failed)), false);
    assert!(next.spends().is_empty(), "the due rule asks first");
}

#[test]
fn qb_a_fail_on_another_codex_is_unsettled() {
    let home = home("qb");
    home.verdict("mr", "fail");
    let elsewhere = table(&[(Measurement::Mr, Verdict::Fail, "0.160.0")]);
    let narrowed = narrowing(&home, Some(ENGINE), elsewhere.clone());
    use_now(
        &home,
        Some(narrowed),
        RESET,
        &reply(5, RESET5 + 18_000, 1, true),
    );
    assert_eq!(record(&home), Some((1, 0, 0, 1)));
    let next = home.carried("qbb");
    due_rule(
        &next,
        Some(narrowing(&next, Some(ENGINE), elsewhere)),
        false,
    );
    assert_eq!(next.spends().len(), 1, "spent on its own");
    assert_eq!(record(&next), Some((2, 0, 0, 2)));
}

#[test]
fn rf10_mr_passed_here_never_reads_or_writes_the_evidence() {
    let home = home("rf10");
    home.verdict("mr", "pass");
    let passed = table(&[(Measurement::Mr, Verdict::Pass, ENGINE)]);
    let narrowed = narrowing(&home, Some(ENGINE), passed.clone());
    use_now(
        &home,
        Some(narrowed),
        RESET,
        &reply(5, RESET5 + 18_000, 1, true),
    );
    let next = home.carried("rf10b");
    due_rule(&next, Some(narrowing(&next, Some(ENGINE), passed)), false);
    assert_eq!((home.spends().len(), next.spends().len()), (1, 1));
    assert!(!home.file().exists(), "the file was written on a PASS");
    assert!(!next.file().exists(), "the file was written on a PASS");
}

#[test]
fn rf8_a_damaged_file_is_refused_kept_and_asks_first() {
    let home = home("rf8");
    std::fs::create_dir_all(&home.paths.advanced_dir).unwrap();
    std::fs::write(home.file(), b"{not json").unwrap();
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    use_now(
        &home,
        Some(narrowed),
        RESET,
        &reply(5, RESET5 + 18_000, 1, true),
    );
    assert_eq!(home.spends().len(), 1, "the person's spend still goes");
    assert_eq!(std::fs::read(home.file()).unwrap(), b"{not json");
    let next = home.carried("rf8b");
    due_rule(
        &next,
        Some(narrowing(&next, Some(ENGINE), Table::new())),
        false,
    );
    assert!(next.spends().is_empty(), "the due rule asks first");
    assert_eq!(std::fs::read(next.file()).unwrap(), b"{not json");
}

#[test]
fn rf4_an_unknown_outcome_closes_the_route_when_it_is_settled() {
    let home = home("rf4");
    home.proof().record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 60.0,
    );
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    home.rule(1, false);
    let shared = world(&[
        reply(50, RESET5, 2, false),
        reply(100, RESET5, 2, false),
        reply(100, RESET5, 2, false),
        r#"{"reply": {}}"#.to_owned(),
        reply(100, RESET5, 2, false),
    ]);
    let code = code(&home, &shared, Some(narrowed.clone()));
    for at in LOOKS {
        home.at(at);
        look(&code, &shared);
    }
    assert_eq!(home.spends().len(), 1);
    assert_eq!(
        narrowed.proof.in_flight(NOW + 902.0),
        1,
        "begun before the consume"
    );
    // Ten minutes on, MR not passed: the spend ends unknown (and the capability trips), and so does the attempt.
    home.at(901.0 + 601.0);
    let tripped = look(&code, &shared);
    assert!(
        car_machine::json::to_string(&tripped, &car_machine::json::Options::new())
            .unwrap()
            .contains("submission_unknown")
    );
    // Settled in this very process (a new one would end a left attempt unknown on its own, nu2's orphan rule).
    assert_eq!(narrowed.proof.in_flight(NOW + 1_503.0), 0);
    let seen = narrowed
        .proof
        .record(Route::ResetCreditAutoSpend, ENGINE, NOW + 1_503.0)
        .map(|found| (found.verified, found.unknown, found.streak));
    assert_eq!(seen, Some((1, 1, 0)));
    assert_eq!(record(&home), Some((1, 0, 1, 0)));
}

#[test]
fn rf5_an_attempt_a_restart_left_closes_the_route() {
    let home = home("rf5");
    let narrowed = narrowing(&home, Some(ENGINE), Table::new());
    narrowed.proof.record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 60.0,
    );
    assert!(
        narrowed
            .proof
            .begin("a-key", Route::ResetCreditAutoSpend, ENGINE, NOW)
    );
    // A new process over the same home: the attempt left ends unknown at its first read.
    assert_eq!(record(&home), Some((1, 0, 1, 0)));
    let after = narrowing(&home, Some(ENGINE), Table::new());
    due_rule(&home, Some(after), false);
    assert!(home.spends().is_empty(), "the route closed");
}

/// Core's view of the one waiting recovery, `after` called at each read of it with how many there were before.
struct Going<'a> {
    asked: std::cell::Cell<usize>,
    gone_at: usize,
    after: &'a dyn Fn(usize),
}

impl car_policy::plug::View for Going<'_> {
    fn records_in(&self, _states: &[&str]) -> Result<Vec<Value>, car_policy::plug::ReadFailed> {
        let nth = self.asked.replace(self.asked.get() + 1);
        (self.after)(nth);
        Ok(if nth >= self.gone_at {
            Vec::new()
        } else {
            vec![json(&format!(
                r#"{{"category": "usage_limit", "state": "waiting_reset", "detected_at": {}}}"#,
                1_764_000_000 - 50
            ))]
        })
    }
}

/// v0.6.29 (the bug hunt's suspected item): the detailed reading before a spend can take long. A credit is not spent when
/// the last recovery it was for, or the rule itself, went during it; nothing gone, it is spent as before.
#[test]
fn no_credit_is_spent_for_a_recovery_or_a_rule_that_went_during_the_reading() {
    let run = |name: &str, gone_at: usize, cancel: bool| {
        let home = home(name);
        home.rule(0, false);
        let shared = world(&[
            reply(100, RESET5, 2, false),
            reply(100, RESET5, 2, false),
            r#"{"reply": {"outcome": "reset"}}"#.to_owned(),
        ]);
        let code = code(&home, &shared, None);
        let after = |nth: usize| {
            if cancel && nth == 1 {
                home.call("cancel_reset_rule", vec![Value::from(1)], Map::new());
            }
        };
        let view = Going {
            asked: std::cell::Cell::new(0),
            gone_at,
            after: &after,
        };
        code.look(&view, &mut shared.guards()).expect("the look");
        let Value::Array(log) = &shared.take_log() else {
            panic!("the log");
        };
        log.iter()
            .filter(|entry| {
                matches!(entry, Value::Array(entry) if entry[0] == Value::from("session.submit"))
            })
            .count()
    };
    assert_eq!(run("going-stays", usize::MAX, false), 1);
    assert_eq!(run("going-went", 2, false), 0);
    assert_eq!(run("going-rule", usize::MAX, true), 0);
}

fn submits(shared: &world::Shared) -> usize {
    let Value::Array(log) = &shared.take_log() else {
        panic!("the log");
    };
    log.iter()
        .filter(|entry| {
            matches!(entry, Value::Array(entry) if entry[0] == Value::from("session.submit"))
        })
        .count()
}

/// A person's Cancel written while the errand waits for core's guard: it came first, and nothing is spent.
#[test]
fn a_rule_cancelled_before_the_guard_spends_nothing() {
    let home = home("guard-cancel");
    home.rule(0, false);
    let shared = world(&[
        reply(100, RESET5, 2, false),
        reply(100, RESET5, 2, false),
        RESET.to_owned(),
    ]);
    let code = code(&home, &shared, None);
    let mut inner = shared.guards();
    let mut guards = |body: &mut dyn FnMut(bool) -> Value| {
        home.call("cancel_reset_rule", vec![Value::from(1)], Map::new());
        inner(body)
    };
    code.look(&world::ScriptView(&shared), &mut guards)
        .expect("the look");
    assert_eq!(submits(&shared), 0);
    assert!(home.spends().is_empty());
}

/// The watcher ends between writing a spend down and asking for it. Its rule cancelled, the next watcher never asks for
/// it, whatever other rule waits; its rule still there, it is looked at like any other and spends once.
#[test]
fn a_spend_never_asked_for_is_not_asked_for_after_a_restart() {
    let run = |name: &str, cancel: bool| {
        let home = home(name);
        home.verdict("mu", "pass");
        home.verdict("mr", "pass");
        let more = |used: i64| reply(used, RESET5, 2, false);
        home.rule(1, false);
        let first = world(&[more(50), more(100), more(100), RESET.to_owned()]);
        let ended = code(&home, &first, None);
        for at in LOOKS {
            home.at(at);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut guards = |_: &mut dyn FnMut(bool) -> Value| panic!("the watcher ended");
                ended.look(&world::ScriptView(&first), &mut guards)
            }));
        }
        assert_eq!(home.spends().len(), 1, "written down");
        assert_eq!(submits(&first), 0);
        drop(ended);
        if cancel {
            home.call("cancel_reset_rule", vec![Value::from(1)], Map::new());
            home.rule(9, false);
        }
        let second = world(&[more(100), RESET.to_owned(), more(100)]);
        let next = code(&home, &second, None);
        let mut trips = Vec::new();
        for at in [LOOKS[2] + 601.0, LOOKS[2] + 1_300.0] {
            home.at(at);
            trips.push(look(&next, &second));
        }
        assert_eq!(trips, [Value::Null, Value::Null]);
        submits(&second)
    };
    assert_eq!(run("unasked-cancelled", true), 0);
    assert_eq!(run("unasked-stands", false), 1);
}

/// The answer of a spend that was asked for is not seen, and its rule is cancelled: it is not asked again.
#[test]
fn a_cancelled_rules_unknown_spend_is_not_asked_again() {
    let run = |name: &str, cancel: bool| {
        let home = home(name);
        home.verdict("mu", "pass");
        home.verdict("mr", "pass");
        home.rule(1, false);
        let full = || reply(100, RESET5, 2, false);
        let shared = world(&[
            reply(50, RESET5, 2, false),
            full(),
            full(),
            r#"{"raise": "adapter", "code": "protocol_timeout"}"#.to_owned(),
            full(), // Fresh credit and limit check before the retry.
            RESET.to_owned(),
        ]);
        let code = code(&home, &shared, None);
        for at in LOOKS {
            home.at(at);
            look(&code, &shared);
        }
        assert_eq!(submits(&shared), 1);
        if cancel {
            home.call("cancel_reset_rule", vec![Value::from(1)], Map::new());
            home.rule(9, false);
        }
        home.at(LOOKS[2] + 601.0);
        look(&code, &shared);
        let Some(Value::Object(spend)) = &home.spends().pop() else {
            panic!("the spend is kept: it may have been made");
        };
        let ended = car_machine::pytext::py_str(&spend["outcome"]);
        (submits(&shared), ended)
    };
    assert_eq!(run("unknown-cancelled", true), (0, "unknown".to_owned()));
    assert_eq!(run("unknown-stands", false), (1, "reset".to_owned()));
}

#[test]
fn a_retry_that_could_be_the_first_spend_checks_what_still_waits() {
    for (name, gone, used, count) in [
        ("case-gone", true, 100, 2),
        ("case-reset", false, 30, 2),
        ("case-empty", false, 100, 0),
    ] {
        let home = home(name);
        home.verdict("mu", "pass");
        home.verdict("mr", "pass");
        home.rule(1, false);
        let full = || reply(100, RESET5, 2, false);
        let first = world(&[reply(50, RESET5, 2, false), full(), full()]);
        let ended = code(&home, &first, None);
        for at in LOOKS {
            home.at(at);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut guards = |_: &mut dyn FnMut(bool) -> Value| panic!("watcher ended");
                ended.look(&world::ScriptView(&first), &mut guards)
            }));
        }
        assert_eq!(submits(&first), 0);
        let Some(Value::Object(spend)) = &home.spends().pop() else {
            panic!()
        };
        // Exactly the state after mark_asked and before submit.
        let key = format!(
            "unasked:{}",
            car_machine::pytext::py_str(&spend["spend_id"])
        );
        assert!(home.state.mark("reset_credit", &key).unwrap().is_some());
        home.state.set_mark("reset_credit", &key, None).unwrap();
        drop(ended);
        home.at(LOOKS[2] + 601.0);
        let second = world(&[
            reply(used, RESET5, count, false),
            reply(used, RESET5, count, false),
            RESET.to_owned(),
        ]);
        let view = Going {
            asked: std::cell::Cell::new(0),
            gone_at: if gone { 0 } else { usize::MAX },
            after: &|_| {},
        };
        code(&home, &second, None)
            .look(&view, &mut second.guards())
            .unwrap();
        assert_eq!(submits(&second), 0, "{name}");
    }
}
