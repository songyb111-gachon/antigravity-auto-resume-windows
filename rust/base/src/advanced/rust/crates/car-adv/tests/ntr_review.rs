//! Seat ntr (v0.6.27 beta.2, a reproducing review of seats nt-a and nt-b; plans/v0627-rust/REVIEW-nt.md): each test
//! here is one finding, written to FAIL on the merged seats' code and to pass once the finding is fixed. The world is the
//! advusage probe's scripted one (seat nt-b's `narrowtry_credit` harness) over scratch homes under %TEMP%; nothing is
//! started, no real Codex is asked, no credit is spent and the real install is never read.
//!
//! Run: `cargo test --locked -p car-adv --test ntr_review` (in src/advanced/rust).

#[path = "../examples/advusage/world.rs"]
#[allow(dead_code)]
mod world;

use std::sync::{Arc, Mutex, PoisonError};

use car_adv::engine::credits::ResetCredit;
use car_adv::engine::localproof::LocalProof;
use car_adv::engine::narrowed::{self, Narrowing};
use car_adv::engine::usage;
use car_adv_policy::measured::Table;
use car_adv_policy::proof::{Outcome, Route, Standing};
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
const RESET_WEEK: i64 = 1_764_000_000 + 4 * 86_400;

#[derive(Debug)]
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

/// `account/rateLimits/read`: the five-hour window at `five` %, the weekly one at `week` %, `credits` left.
fn reply2(five: i64, five_at: i64, week: i64, week_at: i64, credits: i64, allowed: bool) -> String {
    format!(
        r#"{{"reply": {{"accountId": "acct_ExampleUser_1234", "planType": "pro", "ordinaryUsageAllowed": {allowed},
        "rateLimitsByLimitId": {{"codex": {{"limitId": "codex", "limitName": "ExampleUser's plan", "planType": "pro",
        "primary": {{"usedPercent": {five}, "windowDurationMins": 300, "resetsAt": {five_at}}},
        "secondary": {{"usedPercent": {week}, "windowDurationMins": 10080, "resetsAt": {week_at}}}}}}},
        "rateLimitResetCredits": {{"availableCount": {credits}, "credits": [{{"id": "rc_ExampleUser",
        "title": "Reset credit", "description": "x", "grantedAt": {granted}, "expiresAt": {expires},
        "resetType": "codexRateLimits", "status": "available"}}]}}}}}}"#,
        granted = 1_764_000_000 - 86_400,
        expires = 1_764_000_000 + 30 * 86_400,
    )
}

fn reply(used: i64, reset_at: i64, credits: i64, allowed: bool) -> String {
    reply2(used, reset_at, 10, RESET_WEEK, credits, allowed)
}

struct Home {
    paths: Paths,
    state: Arc<AdvancedState>,
    clock: Arc<Mutex<f64>>,
}

fn scratch_paths(name: &str) -> Paths {
    let folder = std::env::temp_dir().join(format!("car-v0627-ntr-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch home");
    let text = folder.to_string_lossy().into_owned();
    Paths::new(
        Some(&text),
        &text,
        &|_| None,
        car_config::Os::here(false, Arc::new(Links)),
    )
    .expect("the home's paths")
}

fn home(name: &str) -> Home {
    let paths = scratch_paths(name);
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

    /// On, armed for nothing, `mu` passed and MR with no verdict (as nt-b's harness).
    fn bound(&self) -> usage::Bound {
        let state = Arc::clone(&self.state);
        usage::Bound::new(Arc::new(move |act: &mut dyn FnMut(&Scoped<'_>)| {
            let on = || true;
            let verdict = move |measurement: &Value| {
                if car_machine::pytext::py_str(measurement) == "mu" {
                    Value::from("pass")
                } else {
                    Value::Null
                }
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

    fn rule(&self, minutes: i64, ordinal: i64) {
        let mut kwargs = Map::new();
        kwargs.insert("ask_first".into(), Value::Bool(false));
        self.call(
            "add_reset_rule",
            vec![
                Value::from("reset_credit"),
                Value::from("codex"),
                Value::from(minutes),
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
}

fn narrowing_over(proof: Arc<LocalProof>) -> Narrowing {
    Narrowing {
        engine: Arc::new(|| Some(ENGINE.to_owned())),
        table: Arc::new(|_| Some(Table::new())),
        proof,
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

fn code(home: &Home, shared: &Arc<world::Shared>, narrowed: Narrowing) -> ResetCredit {
    let made = shared.world_of();
    let mut code = ResetCredit::new(home.paths.clone(), made.open.clone(), made.keys.clone());
    code.bind_to(home.bound());
    code.narrow_with(narrowed);
    code
}

fn look(code: &ResetCredit, shared: &Arc<world::Shared>) -> Value {
    let view = world::ScriptView(shared);
    let mut guards = shared.guards();
    code.look(&view, &mut guards).expect("the look")
}

const LOOKS: [f64; 3] = [0.0, 301.0, 901.0];

/// A five-hour rule (ordinal 1) that falls due at the third look and, where it spends, is answered `reset` and read
/// back as having worked (nt-b's `due_rule`).
fn due_rule(home: &Home, narrowed: Narrowing) -> Arc<world::Shared> {
    home.rule(300, 1);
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

fn rc_wide(proof: &LocalProof) -> bool {
    proof
        .decide(
            Route::ResetCreditAutoSpend,
            Standing::Unsettled,
            Some(ENGINE),
            NOW + 9_999.0,
        )
        .wide
}

// ---------------------------------------------------------------------------------------------------- finding NTR-1

/// Brief item (5): nt-a's `product::worlds::local_proof` and nt-b's `engine::narrowed::shared` are two "one per
/// process" helpers - two statics, keyed one by `advanced_dir`, the other by `home` - so the merged product holds TWO
/// `LocalProof`s over one `localproof.json` (keep_going/subagent_parent through the first, reset_credit through the
/// second). Each reads the file once and writes it whole.
#[test]
fn ntr1_the_merged_product_has_one_evidence_writer_per_home() {
    let paths = scratch_paths("ntr1-one");
    let looks = car_adv::product::worlds::local_proof(&paths);
    let credits = narrowed::shared(&paths);
    assert!(
        Arc::ptr_eq(&looks, &credits),
        "keep_going/subagent_parent and reset_credit hold two LocalProofs over one localproof.json"
    );
}

/// NTR-1's effect on a person (brief item 1, "after a contradicted outcome"): keep_going's store writes its stale copy
/// over reset_credit's contradiction, so after the next restart (a logon, an update) the contradicted engine reads
/// "verified" again and a due rule spends a credit on its own.
#[test]
fn ntr1_a_contradiction_lost_to_the_other_store_reopens_spending_after_a_restart() {
    let home = home("ntr1-contra");
    // Before this process: the person's own Use now was seen to work (nt-b's k = 1 opens the route).
    LocalProof::real(&home.paths).record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 600.0,
    );
    // This process: keep_going's first look reads the file through nt-a's helper ...
    let looks = car_adv::product::worlds::local_proof(&home.paths);
    assert!(looks.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, NOW));
    // ... reset_credit's automatic spend is read back CONTRADICTED through nt-b's helper (the route closes here) ...
    let credits = narrowed::shared(&home.paths);
    assert!(credits.record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Contradicted,
        NOW + 60.0
    ));
    assert!(!rc_wide(&credits), "closed in the process that saw it");
    // ... and keep_going's next plan reading writes its own copy, which never saw the contradiction.
    assert!(looks.record_outcome(
        Route::KeepGoingFullCount,
        ENGINE,
        Outcome::Verified,
        NOW + 120.0
    ));
    // The watcher restarts: the file is all a new process has.
    let after_restart = Arc::new(LocalProof::real(&home.paths));
    let reopened = rc_wide(&after_restart);
    // And so a due rule spends on its own.
    due_rule(&home, narrowing_over(after_restart));
    let spends = home.spends();
    assert!(
        !reopened && spends.is_empty(),
        "after a restart the contradicted engine reads as verified again (wide: {reopened}) and a reset credit was \
         spent on its own: {spends:?}"
    );
}

/// NTR-1, "after a restart mid-spend": reset_credit begins its attempt (written before the consume, so that a restart
/// counts it UNKNOWN), keep_going's store then writes the file without it, and the restart finds nothing to orphan - the
/// route stays open after a spend whose outcome nobody knows.
#[test]
fn ntr1_an_attempt_erased_by_the_other_store_is_not_unknown_after_a_restart() {
    let paths = scratch_paths("ntr1-orphan");
    LocalProof::real(&paths).record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 600.0,
    );
    let looks = car_adv::product::worlds::local_proof(&paths);
    assert!(looks.record_outcome(Route::KeepGoingFullCount, ENGINE, Outcome::Verified, NOW));
    let credits = narrowed::shared(&paths);
    assert!(credits.begin("spend-key", Route::ResetCreditAutoSpend, ENGINE, NOW + 10.0));
    // keep_going's next reading, while the consume is out.
    assert!(looks.record_outcome(
        Route::KeepGoingFullCount,
        ENGINE,
        Outcome::Verified,
        NOW + 20.0
    ));
    // The PC restarts before the answer is read.
    let after_restart = LocalProof::real(&paths);
    let record = after_restart
        .record(Route::ResetCreditAutoSpend, ENGINE, NOW + 30.0)
        .expect("the record");
    assert_eq!(
        record.unknown, 1,
        "the attempt in flight was erased by the other store's write: {record:?}"
    );
    assert!(!rc_wide(&after_restart));
}

// ---------------------------------------------------------------------------------------------------- finding NTR-2

/// Brief item (1), "after an unknown outcome": an automatic spend whose consume answer cannot be read stays in flight
/// for ten minutes (`spend_unknown` settles it), and the route stays OPEN meanwhile - so a second rule, on the weekly
/// window, spends a second credit on its own in the very same look. NARROW-TRY-DESIGN 2.1: "an unknown outcome ->
/// UNPROVEN".
#[test]
fn ntr2_an_unknown_spend_does_not_leave_the_route_open_for_another_window() {
    let home = home("ntr2-unknown");
    let proof = Arc::new(LocalProof::real(&home.paths));
    proof.record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 600.0,
    );
    home.rule(300, 1);
    home.rule(10_080, 1);
    let both = |five: i64, week: i64| reply2(five, RESET5, week, RESET_WEEK, 3, false);
    let shared = world(&[
        both(50, 50),
        both(100, 100),
        // the five-hour rule's detailed reading, then its consume: an answer of no known shape (unknown)
        both(100, 100),
        r#"{"reply": {}}"#.to_owned(),
        // the weekly rule's detailed reading, its consume, the reading after
        both(100, 100),
        r#"{"reply": {"outcome": "reset"}}"#.to_owned(),
        reply2(100, RESET5, 5, RESET_WEEK + 604_800, 2, true),
        both(100, 100),
        both(100, 100),
    ]);
    let code = code(&home, &shared, narrowing_over(Arc::clone(&proof)));
    for at in LOOKS {
        home.at(at);
        look(&code, &shared);
    }
    let spends = home.spends();
    let log = car_machine::json::to_string(&shared.take_log(), &car_machine::json::Options::new())
        .unwrap_or_default();
    assert!(
        !spends.is_empty(),
        "the scene did not reach a spend at all: {log}"
    );
    assert_eq!(
        spends.len(),
        1,
        "a second credit was spent on its own while the first spend's outcome was unknown: {spends:?}\n{log}"
    );
}

// ---------------------------------------------------------------------------------------------------- finding NTR-3

fn english(key: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/codex_auto_resume_advanced/locales/en.json");
    let text = std::fs::read_to_string(&path).expect("en.json");
    let table = car_machine::compat::loads(&text).expect("en.json is JSON");
    match &table {
        Value::Object(map) => match map.get(key) {
            Some(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
            _ => panic!("{key} missing"),
        },
        _ => panic!("en.json is no object"),
    }
}

/// Brief item (1), "spending ON ITS OWN when it should not": the statement a person agrees to when arming reset_credit
/// still promises v0.6.26's narrowing - "Until measurement MR has passed on this Codex it never spends on its own" -
/// while nt-b's code now spends on its own on such a Codex after one verified Use now (this test's own run shows it).
#[test]
fn ntr3_reset_credits_statement_does_not_promise_what_the_code_no_longer_keeps() {
    let home = home("ntr3-words");
    let proof = Arc::new(LocalProof::real(&home.paths));
    proof.record_outcome(
        Route::ResetCreditAutoSpend,
        ENGINE,
        Outcome::Verified,
        NOW - 600.0,
    );
    due_rule(&home, narrowing_over(proof));
    let spent_on_its_own = home.spends().len() == 1;
    assert!(spent_on_its_own, "the scene must show the automatic spend");
    let does = english("statement.reset_credit.does");
    assert!(
        !does.contains("never spends on its own"),
        "the person's statement says it never spends on its own until MR passed: {does}"
    );
}

/// The same for parallel_dispatch ("never more than 2" until MQ) and account_switch ("the card says how to switch in
/// Codex instead of offering the button" until MALR): both now do the wider thing on an unmeasured Codex.
#[test]
fn ntr3_parallel_and_account_statements_match_the_narrowed_routes() {
    let parallel = english("statement.parallel_dispatch.does");
    let account = english("statement.account_switch.does");
    let mut wrong = Vec::new();
    if parallel.contains("never more than 2") {
        wrong.push("parallel_dispatch: never more than 2");
    }
    if account.contains("instead of offering the button") {
        wrong.push("account_switch: instead of offering the button");
    }
    assert!(
        wrong.is_empty(),
        "statements still promise v0.6.26's narrowing: {wrong:?}"
    );
}
