//! Seat GF5 (v0.6.27 beta, #70): m2b-try over a scratch fake Codex only - the goal, its database, the queue and
//! scripted deletes - never a real Codex and never the installation's `goaltries.json` (the tries are in memory).

#![cfg(test)]

use super::*;

const THREAD: &str = "0a1b2c3d-0005-7000-8000-0000000000aa";
const QUEUE_ID: &str = "00000000-0000-4000-8000-000000000101";
const ENGINE: &str = "codex-cli 0.170.0-alpha.1";
const T0: f64 = 1_790_000_000.0;

/// The fake Codex every session of a run talks to.
struct Codex {
    home: PathBuf,
    now: Arc<Mutex<f64>>,
    goal: Option<(String, String)>,
    queue: Vec<(String, f64)>,
    /// Seconds after the try's add at which Codex takes it (only while the goal is active).
    take_after: Option<f64>,
    /// Each delete's answer in turn (`deleted`); past the end, true. None: the call raises an adapter error.
    deletes: Vec<Option<bool>>,
    /// (seconds after the add, the goal then): what the person does to the goal while the item is queued.
    goal_change: Option<(f64, Option<(&'static str, &'static str)>)>,
    added_at: Option<f64>,
    calls: Vec<(String, f64)>,
    /// What was asked of Codex beside the reads: each call that writes, with its parameters.
    written: Vec<String>,
    /// The conversation's latest turn in the home's history (seat goalback): "turn-0" before the try's add, then each
    /// (seconds after the add, the latest turn then; None: the history cannot be read) once its moment came.
    history: Vec<(f64, Option<&'static str>)>,
}

type Shared = Arc<Mutex<Codex>>;

fn lock(codex: &Shared) -> std::sync::MutexGuard<'_, Codex> {
    codex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Codex {
    fn now(&self) -> f64 {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_goal(&self) {
        let connection = rusqlite::Connection::open(self.home.join("goals_1.sqlite")).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS thread_goals (thread_id TEXT PRIMARY KEY NOT NULL, \
                 goal_id TEXT NOT NULL, status TEXT NOT NULL, updated_at_ms INTEGER NOT NULL); \
                 DELETE FROM thread_goals;",
            )
            .unwrap();
        if let Some((id, status)) = &self.goal {
            connection
                .execute(
                    "INSERT INTO thread_goals VALUES (?1, ?2, ?3, 1000)",
                    rusqlite::params![THREAD, id, status],
                )
                .unwrap();
        }
    }

    /// Time passes for the fake: the person's change to the goal, and Codex taking the try's item.
    fn advance(&mut self) {
        let Some(added) = self.added_at else {
            return;
        };
        let since = self.now() - added;
        if let Some((after, goal)) = self.goal_change
            && since >= after
        {
            self.goal = goal.map(|(id, status)| (id.to_owned(), status.to_owned()));
            self.goal_change = None;
            self.write_goal();
        }
        let active = self
            .goal
            .as_ref()
            .is_some_and(|(_, status)| status == "active");
        if let Some(after) = self.take_after
            && since >= after
            && active
        {
            self.queue
                .retain(|(client, _)| client != SAMPLE_M2B_TRY_CLIENT_ID);
        }
        // The ordinary continuation is taken two seconds after it is queued.
        let now = self.now();
        self.queue
            .retain(|(client, at)| client != SAMPLE_ORDINARY_CLIENT_ID || now - at < 2.0);
    }

    fn call(&mut self, method: &str, params: Option<&Value>) -> Res<Value> {
        let now = self.now();
        self.calls.push((method.to_owned(), now));
        if !matches!(method, "thread/goal/get" | "thread/queue/list") {
            self.written.push(format!("{method} {params:?}"));
        }
        self.advance();
        match method {
            "thread/goal/get" => Ok(match &self.goal {
                Some((_, status)) => object(vec![("goal", object(vec![("status", text(status))]))]),
                None => object(vec![("goal", Value::Null)]),
            }),
            "thread/goal/set" => {
                if let Some(goal) = self.goal.as_mut() {
                    goal.1 = "active".to_owned();
                }
                self.write_goal();
                Ok(object(vec![]))
            }
            "thread/queue/add" => {
                let client = params
                    .and_then(|params| as_text(get(params, "clientUserMessageId")))
                    .unwrap_or_default();
                if client == SAMPLE_M2B_TRY_CLIENT_ID {
                    self.added_at = Some(now);
                }
                self.queue.push((client, now));
                Ok(object(vec![("queuedSubmissionId", text(QUEUE_ID))]))
            }
            "thread/queue/list" => Ok(object(vec![(
                "data",
                Value::Array(
                    self.queue
                        .iter()
                        .map(|(client, _)| object(vec![("clientUserMessageId", text(client))]))
                        .collect(),
                ),
            )])),
            "thread/queue/delete" => {
                let answer = if self.deletes.is_empty() {
                    Some(true)
                } else {
                    self.deletes.remove(0)
                };
                match answer {
                    None => Err(Raised::Adapter {
                        class: "AdapterError".into(),
                        method: None,
                        code: text("protocol_request_failed"),
                    }),
                    Some(deleted) => {
                        if deleted {
                            self.queue
                                .retain(|(client, _)| client != SAMPLE_M2B_TRY_CLIENT_ID);
                        }
                        Ok(object(vec![("deleted", Value::Bool(deleted))]))
                    }
                }
            }
            _ => Ok(object(vec![])),
        }
    }
}

struct FakeSession(Shared);

impl MeasureSession for FakeSession {
    fn enter(&mut self) -> Res<()> {
        Ok(())
    }
    fn call(&mut self, method: &str, params: Option<Value>) -> Res<Value> {
        lock(&self.0).call(method, params.as_ref())
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn declined_count(&mut self) -> Value {
        Value::Null
    }
    fn exit(&mut self) {}
}

struct Factory(Shared);

impl SessionFactory for Factory {
    fn open(
        &mut self,
        _measurement: Measurement,
        _home: Option<&Path>,
        _config: Option<Vec<(String, String)>>,
    ) -> Res<Box<dyn MeasureSession>> {
        Ok(Box::new(FakeSession(Arc::clone(&self.0))))
    }
    fn takes_home(&self) -> bool {
        false
    }
    fn takes_config(&self) -> bool {
        false
    }
    fn shared(&mut self) -> Option<SharedOpen> {
        let codex = Arc::clone(&self.0);
        Some(Arc::new(move |_measurement: Measurement| {
            Ok(Box::new(FakeSession(Arc::clone(&codex))) as Box<dyn MeasureSession + Send>)
        }))
    }
}

struct Clock(Arc<Mutex<f64>>, Option<Shared>);

impl World for Clock {
    fn time(&mut self) -> f64 {
        T0 + *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn monotonic(&mut self) -> f64 {
        1000.0 + *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn sleep(&mut self, seconds: f64) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += seconds;
    }
    fn uuid4(&mut self) -> String {
        "00000000-0000-4000-8000-0000000000ee".to_owned()
    }
    /// The history's latest turn as the fake has it (`Turns.latest`, read by m2b-try's release since seat goalback).
    fn patched(&self, helper: &str, _: &[Value]) -> Option<Res<Value>> {
        let codex = lock(self.1.as_ref().filter(|_| helper == "Turns.latest")?);
        let since = codex.added_at.map(|added| codex.now() - added);
        let latest = codex
            .history
            .iter()
            .rfind(|(after, _)| since.is_some_and(|since| since >= *after))
            .map_or(Some("turn-0"), |(_, latest)| *latest);
        Some(match latest {
            Some(turn) => Ok(object(vec![("turn_id", text(turn))])),
            None => Err(Raised::Other("OSError".into())),
        })
    }
}

/// One case: the scratch folder, the fake, and (where given) the engine that comes into force after so many
/// seconds.
struct Case {
    folder: PathBuf,
    codex: Shared,
    clock: Arc<Mutex<f64>>,
    engine_after: Option<(f64, &'static str)>,
}

fn case(name: &str, goal: Option<(&str, &str)>) -> Case {
    let folder = std::env::temp_dir().join(format!(
        "car-v0627-gf5-m2btry-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home")).unwrap();
    std::fs::create_dir_all(folder.join("evidence")).unwrap();
    let clock = Arc::new(Mutex::new(0.0));
    let codex = Codex {
        home: folder.join("home"),
        now: Arc::clone(&clock),
        goal: goal.map(|(id, status)| (id.to_owned(), status.to_owned())),
        queue: Vec::new(),
        take_after: None,
        deletes: Vec::new(),
        goal_change: None,
        added_at: None,
        calls: Vec::new(),
        written: Vec::new(),
        history: Vec::new(),
    };
    codex.write_goal();
    Case {
        folder,
        codex: Arc::new(Mutex::new(codex)),
        clock,
        engine_after: None,
    }
}

fn versions() -> Map {
    let mut versions = Map::new();
    for (name, value) in [
        ("product_version", "0.6.27"),
        ("codex_version", ENGINE),
        ("windows_build", "10.0.26100"),
    ] {
        versions.insert(key(name), text(value));
    }
    versions
}

impl Case {
    /// m2b-try over the fake: what it observed.
    fn run(&self) -> Map {
        let mut hands: BTreeMap<String, Hand> = BTreeMap::new();
        if let Some((after, other)) = self.engine_after {
            let clock = Arc::clone(&self.clock);
            hands.insert(
                "engine_in_force".into(),
                Box::new(move |_: &[Value]| {
                    let now = *clock.lock().unwrap_or_else(PoisonError::into_inner);
                    Ok(text(if now >= after { other } else { ENGINE }))
                }),
            );
        }
        let mut seams = Seams {
            session_factory: Some(Box::new(Factory(Arc::clone(&self.codex)))),
            backend: Some(BackendView {
                engine_version: text(ENGINE),
                codex_home: Some(self.folder.join("home")),
                ..BackendView::default()
            }),
            hands,
            ..Seams::default()
        };
        let thread = text(THREAD);
        let evidence = self.folder.join("evidence");
        let request = Request {
            versions: Some(versions()),
            product_version: "0.6.27",
            windows_build: Some("10.0.26100"),
            thread: Some(&thread),
            may_spend: false,
            directory: Some(&evidence),
            timing: Timing::default(),
        };
        let answer = run(
            Measurement::M2bTry,
            &mut seams,
            request,
            &mut Clock(Arc::clone(&self.clock), Some(Arc::clone(&self.codex))),
        )
        .unwrap();
        assert_eq!(answer.get(&key("verdict")), Some(&text("blocked")));
        let Some(Value::Object(seen)) = answer.get(&key("observed")) else {
            panic!("no observations: {answer:?}");
        };
        seen.clone()
    }

    fn calls(&self, method: &str) -> Vec<f64> {
        lock(&self.codex)
            .calls
            .iter()
            .filter(|(each, _)| each == method)
            .map(|(_, at)| *at)
            .collect()
    }

    /// The record as written: never an id, a client id, the goal's id or the words.
    fn record_is_content_free(&self, goal_ids: &[&str]) {
        let body = std::fs::read_to_string(
            self.folder
                .join("evidence")
                .join("measurement-m2b-try.json"),
        )
        .unwrap();
        for planted in [
            THREAD,
            QUEUE_ID,
            SAMPLE_M2B_TRY_CLIENT_ID,
            SAMPLE_ORDINARY_CLIENT_ID,
            M2B_PROMPT,
            "00000000-0000-4000-8000-0000000000ee",
        ]
        .iter()
        .chain(goal_ids)
        {
            assert!(!body.contains(planted), "{planted} is written: {body}");
        }
        assert!(body.contains("\"step\": \"m2b-try\"") || body.contains("\"step\":\"m2b-try\""));
    }

    fn complete(&self, verdict: Verdict) -> Res<Map> {
        let evidence = self.folder.join("evidence");
        complete(
            Measurement::M2bTry,
            verdict,
            "as_expected",
            None,
            Request {
                versions: Some(versions()),
                product_version: "0.6.27",
                windows_build: Some("10.0.26100"),
                thread: None,
                may_spend: false,
                directory: Some(&evidence),
                timing: Timing::default(),
            },
            &mut Clock(Arc::clone(&self.clock), None),
        )
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn word(observed: &Map, name: &str) -> Option<Value> {
    observed.get(&key(name)).cloned()
}

fn yes(observed: &Map, name: &str) -> bool {
    word(observed, name) == Some(Value::Bool(true))
}

#[test]
fn taken_in_time_worked_and_nothing_is_taken_back() {
    let case = case("taken", Some(("goal-one", "paused")));
    lock(&case.codex).take_after = Some(5.0);
    let seen = case.run();
    assert!(yes(&seen, "tried"));
    assert!(yes(&seen, "goal_set_active"));
    assert!(yes(&seen, "queue_add_accepted"));
    assert!(yes(&seen, "queued_turn_taken"));
    assert_eq!(word(&seen, "taken_seconds"), Some(Value::from(5i64)));
    assert!(yes(&seen, "came_worked"));
    assert!(!yes(&seen, "taken_back"));
    assert_eq!(word(&seen, "deletes"), Some(Value::from(0i64)));
    assert!(!yes(&seen, "ordinary_sent"));
    assert!(yes(&seen, "goal_active_after"));
    assert!(!yes(&seen, "engine_changed"));
    assert_eq!(case.calls("thread/queue/add").len(), 1);
    assert!(case.calls("thread/queue/delete").is_empty());
    let (set, add) = (
        case.calls("thread/goal/set"),
        case.calls("thread/queue/add"),
    );
    assert!(
        set.len() == 1 && set[0] <= add[0],
        "the goal set before the add"
    );
    case.record_is_content_free(&["goal-one"]);
    // O3: the try taken with the same goal active after it - a person's PASS is taken.
    assert!(case.complete(Verdict::Pass).is_ok());
}

#[test]
fn not_taken_is_taken_back_at_150_seconds_then_the_ordinary_continuation_goes_once() {
    let case = case("not-taken", Some(("goal-one", "paused")));
    let seen = case.run();
    assert!(yes(&seen, "tried"));
    assert!(!yes(&seen, "queued_turn_taken"));
    assert_eq!(word(&seen, "taken_seconds"), None);
    assert!(yes(&seen, "taken_back") && yes(&seen, "window_passed"));
    assert_eq!(word(&seen, "deletes"), Some(Value::from(1i64)));
    assert!(yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "came_did_not") && !yes(&seen, "came_worked"));
    assert!(yes(&seen, "ordinary_sent"));
    assert!(yes(&seen, "ordinary_taken"));
    let adds = case.calls("thread/queue/add");
    let deletes = case.calls("thread/queue/delete");
    assert_eq!(adds.len(), 2, "the try and one ordinary continuation");
    assert_eq!(deletes.len(), 1);
    assert_eq!(
        deletes[0] - adds[0],
        150.0,
        "taken back at the window, not before"
    );
    assert!(
        adds[1] - deletes[0] >= 300.0,
        "the ordinary continuation only after core's delivery window"
    );
    case.record_is_content_free(&["goal-one"]);
    // O3: the try's turn was not taken - a PASS is refused, a FAIL taken.
    assert!(case.complete(Verdict::Pass).is_err());
    assert!(case.complete(Verdict::Fail).is_ok());
}

#[test]
fn withdrawn_on_a_later_delete_once_one_says_deleted() {
    let case = case("withdrawn", Some(("goal-one", "paused")));
    lock(&case.codex).deletes = vec![Some(false), None, Some(true)];
    let seen = case.run();
    assert_eq!(word(&seen, "deletes"), Some(Value::from(3i64)));
    assert!(yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "came_did_not") && !yes(&seen, "came_worked"));
    assert!(yes(&seen, "ordinary_sent"));
    let deletes = case.calls("thread/queue/delete");
    assert_eq!(deletes.len(), 3);
    assert_eq!(deletes[1] - deletes[0], 10.0, "core's pace between deletes");
    assert_eq!(deletes[2] - deletes[1], 10.0);
    assert_eq!(case.calls("thread/queue/add").len(), 2);
}

#[test]
fn a_withdrawal_refused_five_times_ends_unknown_and_sends_nothing_more() {
    let case = case("refused", Some(("goal-one", "paused")));
    lock(&case.codex).deletes = vec![
        Some(false),
        None,
        Some(false),
        Some(false),
        None,
        Some(true),
    ];
    let seen = case.run();
    assert_eq!(word(&seen, "deletes"), Some(Value::from(5i64)));
    assert!(!yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "came_unknown") && !yes(&seen, "came_did_not"));
    assert!(!yes(&seen, "ordinary_sent"));
    assert_eq!(word(&seen, "ordinary_taken"), None);
    assert_eq!(case.calls("thread/queue/delete").len(), 5);
    assert_eq!(
        case.calls("thread/queue/add").len(),
        1,
        "never a second continuation"
    );
}

#[test]
fn a_goal_replaced_while_queued_is_taken_back_at_once_and_counts_nothing() {
    let case = case("replaced", Some(("goal-one", "paused")));
    lock(&case.codex).goal_change = Some((20.0, Some(("goal-two", "active"))));
    let seen = case.run();
    assert!(yes(&seen, "goal_changed") && !yes(&seen, "window_passed"));
    assert!(
        !yes(&seen, "came_worked") && !yes(&seen, "came_did_not") && !yes(&seen, "came_unknown")
    );
    assert!(!yes(&seen, "queued_turn_taken"));
    assert!(
        !yes(&seen, "goal_active_after"),
        "another goal is not M2b's"
    );
    let (adds, deletes) = (
        case.calls("thread/queue/add"),
        case.calls("thread/queue/delete"),
    );
    assert!(deletes[0] - adds[0] < 30.0, "taken back before the window");
    assert!(yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "ordinary_sent"));
    case.record_is_content_free(&["goal-one", "goal-two"]);
    assert!(case.complete(Verdict::Pass).is_err());
}

#[test]
fn the_engine_changed_while_queued_is_taken_back_and_counts_for_neither() {
    let mut case = case("engine", Some(("goal-one", "paused")));
    case.engine_after = Some((30.0, "codex-cli 0.171.0-alpha.1"));
    let seen = case.run();
    assert!(yes(&seen, "engine_changed") && !yes(&seen, "goal_changed"));
    assert!(
        !yes(&seen, "came_worked") && !yes(&seen, "came_did_not") && !yes(&seen, "came_unknown")
    );
    let (adds, deletes) = (
        case.calls("thread/queue/add"),
        case.calls("thread/queue/delete"),
    );
    assert!(deletes[0] - adds[0] < 60.0, "taken back before the window");
}

#[test]
fn no_goal_or_a_goal_not_paused_makes_no_try() {
    let none = case("no-goal", None);
    let seen = none.run();
    assert_eq!(word(&seen, "goal_found"), Some(Value::Bool(false)));
    assert!(none.calls("thread/queue/add").is_empty());
    assert!(none.calls("thread/goal/set").is_empty());
    let running = case("active", Some(("goal-one", "active")));
    let seen = running.run();
    assert!(yes(&seen, "goal_found"));
    assert_eq!(word(&seen, "tried"), Some(Value::Bool(false)));
    assert!(running.calls("thread/queue/add").is_empty());
    assert!(running.calls("thread/goal/set").is_empty());
    assert!(running.complete(Verdict::Pass).is_err());
}

/// Seat a1b17's pin (A1: the try's send moves into car-engine's dispatch): every case's whole run - each Codex call
/// with its moment, everything observed and the record as written - is exactly what it was before the move.
#[test]
fn every_case_is_pinned_call_by_call() {
    let mut cases: Vec<(&str, Case)> = Vec::new();
    let taken = case("pin-taken", Some(("goal-one", "paused")));
    lock(&taken.codex).take_after = Some(5.0);
    cases.push(("taken", taken));
    cases.push((
        "not-taken",
        case("pin-not-taken", Some(("goal-one", "paused"))),
    ));
    let withdrawn = case("pin-withdrawn", Some(("goal-one", "paused")));
    lock(&withdrawn.codex).deletes = vec![Some(false), None, Some(true)];
    cases.push(("withdrawn", withdrawn));
    let replaced = case("pin-replaced", Some(("goal-one", "paused")));
    lock(&replaced.codex).goal_change = Some((20.0, Some(("goal-two", "active"))));
    cases.push(("replaced", replaced));
    let mut engine = case("pin-engine", Some(("goal-one", "paused")));
    engine.engine_after = Some((30.0, "codex-cli 0.171.0-alpha.1"));
    cases.push(("engine", engine));
    cases.push(("no-goal", case("pin-no-goal", None)));
    cases.push(("active", case("pin-active", Some(("goal-one", "active")))));
    let mut runs = Vec::new();
    for (name, case) in &cases {
        let seen = case.run();
        // Each call with its moment, a run of one method in one item (`method@first..last xN`).
        let mut calls: Vec<(String, f64, f64, usize)> = Vec::new();
        for (method, at) in &lock(&case.codex).calls {
            match calls.last_mut() {
                Some(run) if run.0 == *method => {
                    run.2 = *at;
                    run.3 += 1;
                }
                _ => calls.push((method.clone(), *at, *at, 1)),
            }
        }
        let calls: Vec<String> = calls
            .into_iter()
            .map(|(method, first, last, count)| match count {
                1 => format!("{method}@{first}"),
                _ => format!("{method}@{first}..{last} x{count}"),
            })
            .collect();
        let written = lock(&case.codex).written.join(" ; ");
        let record = std::fs::read_to_string(
            case.folder
                .join("evidence")
                .join("measurement-m2b-try.json"),
        )
        .unwrap_or_default();
        let mut digest: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in record.bytes() {
            digest = (digest ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
        runs.push(format!(
            "{name}: {} | {written} | {seen:?} | record {digest:016x}",
            calls.join(" ")
        ));
    }
    let got = runs.join("\n") + "\n";
    assert_eq!(got, PINNED_RUNS, "\n{got}");
}

/// The runs as they were on origin/dev 192e56166, before the move: what each call asked of Codex and when, what
/// was observed, and a digest of the record written. Seat goalback changed them once, on purpose: every confirmed
/// take-back observes `turn_after_try`, and the completion's note names a turn after the try; no call moved.
const PINNED_RUNS: &str = include_str!("../tests/data/m2b_try_pinned.txt");

// Seat goalback's cases (beta.2's L2, finding A), in a test-only file of their own: I15 holds this one under 700 lines.
#[path = "measure_try_goalback_tests.rs"]
mod goalback;

#[test]
fn m2b_try_is_a_measurement_of_its_own_beside_the_tags() {
    assert_eq!(Measurement::parse("m2b-try"), Some(Measurement::M2bTry));
    assert_eq!(Measurement::M2bTry.as_str(), "m2b-try");
    assert!(ported().contains(&Measurement::M2bTry));
    assert_eq!(
        crate::evidence::prerequisites(Measurement::M2bTry),
        crate::evidence::prerequisites(Measurement::M2b)
    );
    let allowed = methods_for(Measurement::M2bTry);
    for method in [
        "thread/goal/get",
        "thread/goal/set",
        "thread/queue/add",
        "thread/queue/list",
        "thread/queue/delete",
    ] {
        assert!(allowed.contains(method), "{method}");
    }
    // The tag's members first, in the tag's order, then the beta's alone (`m2b-try` of GF5, `mqr` of seat nu11p).
    let tag: Vec<&str> = crate::vocabulary_gen::Measurement::ALL
        .iter()
        .map(|each| each.as_str())
        .collect();
    let ours: Vec<&str> = Measurement::ALL.iter().map(|each| each.as_str()).collect();
    assert_eq!(&ours[..tag.len()], &tag[..]);
    assert_eq!(&ours[tag.len()..], &["m2b-try", "mqr"]);
    assert_eq!(Measurement::BETA, &[Measurement::M2bTry, Measurement::Mqr]);
    let listed = crate::vocabulary::ENUMS
        .iter()
        .find(|(name, _)| *name == "Measurement")
        .map(|(_, words)| words.to_vec());
    assert_eq!(listed, Some(ours));
    assert_eq!(
        crate::vocabulary::parse_member("Measurement", "m2b-try"),
        Some(Some("m2b-try"))
    );
    assert_eq!(
        crate::vocabulary::parse_member("Measurement", "mqr"),
        Some(Some("mqr"))
    );
}
