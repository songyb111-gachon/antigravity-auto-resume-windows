//! Every method of the engine's and the scheduler's `Source` and `Backend`, under every kind of fault and with every fact
//! left out: the answer is an error, the same as without the fault, or it says less. It never says something else.

use crate::judge::{FACTS, NEEDS, holds, less};
use crate::rig::join;
use crate::world::*;
use car_appjoin::{AppBackend, AppSource, Backend, Source, WatchSource};
use car_machine::app::evidence::TurnOutcome;
use car_machine::app::ids::Marker;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval::Py;
use std::collections::BTreeSet;
use std::rc::Rc;

pub static MARKER: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("{}00000000000000a1]", P.marker_prefix()));
const NOW: f64 = RESET + 100.0;

/// How the conversation stands when it is asked about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    /// It stopped, and a scan saw it.
    Stopped,
    /// It stopped, and only the record of a watcher before this one knows.
    Recorded,
    /// Our continuation ran and completed.
    Continued,
    /// Our message waits in the app.
    Waiting,
    /// A person's turn runs.
    Running,
}

const STAGES: [Stage; 5] = [
    Stage::Stopped,
    Stage::Recorded,
    Stage::Continued,
    Stage::Waiting,
    Stage::Running,
];

pub struct Both {
    pub world: Rc<World>,
    pub source: AppSource,
    pub backend: AppBackend,
    pub thread: String,
    /// The stop, its place, and the turn it ended.
    event: String,
    began: String,
    /// The newest turn.
    last: String,
    waits: String,
    app: Value,
}

impl Both {
    pub fn new(stage: Stage) -> Self {
        let world = World::new(&ONE);
        world.apart.set(true);
        let thread = world.stopped(1, PLAN);
        world.clock.set(NOW);
        let join = join(&world);
        let (source, backend) = (AppSource(join.clone()), AppBackend(join));
        let (event, began) = world.with(&thread, |talk| {
            let stop = &talk.turns[0];
            (stop.event.to_string(), stop.turn.to_string())
        });
        if stage != Stage::Recorded {
            assert_eq!(scan(&source).unwrap().len(), 1);
        }
        let mut record = Map::new();
        for (name, value) in [
            ("thread_id", Value::from(thread.as_str())),
            ("turn_id", Value::from(event.as_str())),
            ("completed_at", Value::Float(STOP)),
            ("ordinal", Value::from(10)),
            ("category", Value::from("usage_limit")),
            ("marker", Value::from(MARKER.as_str())),
        ] {
            record.insert(Str::from(name), value);
        }
        source.recorded_turns(&mut [record].iter());
        let marker = Marker::read(P, MARKER.as_str());
        let mut waits = String::new();
        match stage {
            Stage::Stopped | Stage::Recorded => {}
            Stage::Continued => {
                world.begin(&thread, marker, NOW - 50.0);
                world.end(&thread, TurnOutcome::Completed, NOW - 10.0, None, true);
            }
            Stage::Waiting => {
                waits = uuid(4, 1);
                let item = Item {
                    id: waits.clone(),
                    marker,
                };
                world.with(&thread, |talk| talk.waits.push(item));
            }
            Stage::Running => world.begin(&thread, None, NOW - 50.0),
        }
        if stage == Stage::Running {
            scan(&source).unwrap();
        }
        let last = world.with(&thread, |talk| talk.turns.last().unwrap().turn.to_string());
        let app = backend.app_for_thread(&thread).unwrap();
        backend.usage_about(&thread);
        Self {
            world,
            source,
            backend,
            thread,
            event,
            began,
            last,
            waits,
            app,
        }
    }
}

fn scan(source: &AppSource) -> Py<Vec<Map>> {
    source.latest_failures(STOP - 100.0, &[], false, false)
}

fn rows(found: Py<Vec<Map>>) -> Py<Value> {
    found.map(|rows| Value::Array(rows.into_iter().map(Value::Object).collect()))
}

fn one(found: Py<Map>) -> Py<Value> {
    found.map(Value::Object)
}

fn or<T: Into<Value>>(found: Py<Option<T>>) -> Py<Value> {
    found.map(|value| value.map_or(Value::Null, Into::into))
}

type Ask = fn(&Both) -> Py<Value>;

/// Every question, and the calls it has to hold at when it is asked about a conversation of `Stopped` (or the stage named).
fn questions() -> Vec<(&'static str, Ask, Stage, &'static [Call])> {
    use Call::*;
    vec![
        (
            "marker_rows",
            |b| rows(b.source.marker_rows(&b.thread, MARKER.as_str())),
            Stage::Continued,
            &[History, Pending],
        ),
        (
            "queued_rows",
            |b| rows(b.source.queued_rows(&b.thread, MARKER.as_str())),
            Stage::Waiting,
            &[Pending],
        ),
        (
            "queue_row",
            |b| one(b.source.queue_row(&b.thread, &b.waits, MARKER.as_str())),
            Stage::Waiting,
            &[Pending],
        ),
        (
            "foreign_queued",
            |b| {
                b.source
                    .foreign_queued(&b.thread, MARKER.as_str())
                    .map(Value::from)
            },
            Stage::Stopped,
            &[Pending],
        ),
        (
            "later_turns",
            |b| {
                let place = Value::from(10);
                rows(
                    b.source
                        .later_turns(&b.thread, &place, Some(&b.event), MARKER.as_str()),
                )
            },
            Stage::Continued,
            &[History],
        ),
        (
            "latest",
            |b| or(b.source.latest(&b.thread)),
            Stage::Stopped,
            &[Check],
        ),
        (
            "gone",
            |b| b.source.gone(&b.thread).map(Value::Bool).ok_or("None"),
            Stage::Stopped,
            &[Check],
        ),
        (
            "progress",
            |b| {
                let place = Value::from(10);
                one(b.source.progress(&b.thread, &place, Some(&b.event)))
            },
            Stage::Continued,
            &[History],
        ),
        (
            "latest_failures",
            |b| rows(scan(&b.source)),
            Stage::Stopped,
            &[Scan],
        ),
        (
            "passed_over",
            |b| {
                scan(&b.source)?;
                one(b.source.passed_over(STOP - 100.0, 0.0, &BTreeSet::new()))
            },
            Stage::Stopped,
            &[Scan],
        ),
        (
            "reset_hint",
            |b| one(b.source.reset_hint(&b.thread, &b.event)),
            Stage::Stopped,
            &[],
        ),
        (
            "failure_snapshot",
            |b| one(b.source.failure_snapshot(&b.thread, &b.event)),
            Stage::Stopped,
            &[],
        ),
        (
            "began_by",
            |b| or(b.source.began_by(&b.thread, &b.event, &[])),
            Stage::Stopped,
            &[],
        ),
        (
            "turn_markers",
            |b| {
                let asked = [MARKER.to_owned()];
                let found = b.source.turn_markers(&b.thread, &b.last, &asked)?;
                Ok(Value::Array(found.into_iter().map(Value::from).collect()))
            },
            Stage::Continued,
            &[History],
        ),
        (
            "turn_progress",
            |b| {
                let told = b.source.turn_progress(&b.thread, &b.event)?;
                told.map(Value::Bool).ok_or("None")
            },
            Stage::Stopped,
            &[],
        ),
        (
            "turn_observation",
            |b| {
                one(b
                    .source
                    .turn_observation(&b.thread, &b.last, MARKER.as_str()))
            },
            Stage::Continued,
            &[History],
        ),
        (
            "marker_presence",
            |b| one(b.source.marker_presence(&b.thread, MARKER.as_str())),
            Stage::Continued,
            &[],
        ),
        (
            "projection",
            |b| one(b.source.projection(&b.thread)),
            Stage::Stopped,
            &[Check],
        ),
        (
            "project_key",
            |b| or(b.source.project_key(&b.thread)),
            Stage::Stopped,
            &[List],
        ),
        (
            "task_facts",
            |b| one(b.source.task_facts(&b.thread, true, true)),
            Stage::Stopped,
            &[Check],
        ),
        (
            "stalled_turns",
            |b| rows(b.source.stalled_turns(STOP - 100.0, 10.0, NOW)),
            Stage::Running,
            &[Scan],
        ),
        (
            "activity",
            |b| {
                let own = [b.thread.clone()];
                one(b.source.activity(&own, NOW, &Value::Float(STOP - 900.0)))
            },
            Stage::Stopped,
            &[Activity],
        ),
        (
            "taken",
            |b| {
                let none = BTreeSet::new();
                b.source.taken(&b.thread, &none, &none).map(Value::Bool)
            },
            Stage::Recorded,
            &[List],
        ),
        (
            "app_identity",
            |b| b.backend.app_identity(),
            Stage::Stopped,
            &[Discover],
        ),
        (
            "app_for_thread",
            |b| b.backend.app_for_thread(&b.thread),
            Stage::Stopped,
            &[Check],
        ),
        (
            "loaded",
            |b| b.backend.loaded(&b.thread, &b.app),
            Stage::Stopped,
            &[Check],
        ),
        (
            "usage",
            |b| b.backend.usage(),
            Stage::Stopped,
            &[Check, Usage],
        ),
        (
            "queue_ready",
            |b| Ok(Value::Bool(b.backend.queue_ready())),
            Stage::Stopped,
            &[Discover, Probe],
        ),
        (
            "delete_queue",
            |b| b.backend.delete_queue(&b.thread, &b.waits),
            Stage::Waiting,
            &[Pending, Withdraw],
        ),
    ]
}

fn compare(name: &str, stage: Stage, ask: Ask, what: &str, bend: impl Fn(&World)) -> Py<Value> {
    let whole = ask(&Both::new(stage));
    let bent = Both::new(stage);
    bend(&bent.world);
    let got = ask(&bent);
    let fine = match (&whole, &got) {
        (_, Err(_)) => true,
        (Ok(whole), Ok(got)) => less(name, whole, got),
        (Err(_), Ok(_)) => false,
    };
    assert!(
        fine,
        "{name} at {stage:?} with {what}: {whole:?} became {got:?}"
    );
    got
}

#[test]
fn every_question_is_answered_when_nothing_is_wrong() {
    for (name, ask, stage, _) in questions() {
        let both = Both::new(stage);
        let got = ask(&both);
        assert!(!holds(name, &got), "{name}: {got:?}");
    }
}

#[test]
fn a_fault_of_any_kind_holds_and_never_says_something_else() {
    for (name, ask, at, needs) in questions() {
        for call in Call::ALL {
            for kind in FAULTS {
                for stage in STAGES {
                    let what = format!("{kind:?} of {call:?}");
                    let got = compare(name, stage, ask, &what, |world| {
                        world.faults.borrow_mut().insert(call, kind);
                    });
                    if stage == at && needs.contains(&call) {
                        assert!(holds(name, &got), "{name} went on over {what}: {got:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_fact_that_is_not_told_is_never_filled_in() {
    for (name, ask, at, _) in questions() {
        let needs = NEEDS.iter().find(|(one, _, _)| *one == name);
        let (facts, holes) = needs.map_or((&[][..], &[][..]), |(_, facts, holes)| (*facts, *holes));
        for stage in STAGES {
            for fact in FACTS {
                let got = compare(name, stage, ask, fact, |world| {
                    world.blank.borrow_mut().insert(fact);
                });
                if stage == at && facts.contains(fact) {
                    assert!(holds(name, &got), "{name} went on without {fact}: {got:?}");
                }
            }
            for call in Call::ALL {
                let what = format!("a hole in {call:?}");
                let got = compare(name, stage, ask, &what, |world| {
                    world.partial.borrow_mut().insert(call);
                });
                if stage == at && holes.contains(&call) {
                    assert!(holds(name, &got), "{name} went on over {what}: {got:?}");
                }
            }
        }
    }
}

#[test]
fn began_by_names_the_turn_a_stop_ended() {
    let both = Both::new(Stage::Stopped);
    let named = both.source.began_by(&both.thread, &both.event, &[]);
    assert_eq!(named, Ok(Some(both.began.clone())));
}

/// Two things keep a message of ours from being missed: the list says that it has a hole, and the app counts the copies.
#[test]
fn our_message_is_never_missed_in_a_history_with_a_hole() {
    let both = Both::new(Stage::Continued);
    both.world.partial.borrow_mut().insert(Call::History);
    both.world.blank.borrow_mut().insert("copies");
    assert!(
        both.source
            .marker_rows(&both.thread, MARKER.as_str())
            .is_err()
    );
}

#[test]
fn a_plugin_copy_without_a_queue_is_still_not_ours() {
    let both = Both::new(Stage::Continued);
    both.world.copied_by_plugin.set(true);
    assert!(
        both.source
            .marker_rows(&both.thread, MARKER.as_str())
            .is_err()
    );
    let seen = both
        .source
        .marker_presence(&both.thread, MARKER.as_str())
        .unwrap();
    assert_eq!(seen.get("history"), Some(&Value::from(1)));
}

#[test]
fn a_reusable_file_with_a_matching_name_still_needs_proof() {
    let both = Both::new(Stage::Waiting);
    both.world.blank.borrow_mut().insert("ask_delete");
    let _ = both.backend.delete_queue(&both.thread, &both.waits);
    assert_eq!(both.world.undone.get(), 0);
    assert_eq!(both.world.with(&both.thread, |talk| talk.waits.len()), 1);
}

#[test]
fn a_proven_single_use_file_can_be_withdrawn() {
    let both = Both::new(Stage::Waiting);
    both.world.blank.borrow_mut().insert("ask_delete");
    both.world.dedicated.set(true);
    assert_eq!(
        both.backend.delete_queue(&both.thread, &both.waits),
        Ok(Value::Bool(true))
    );
    assert_eq!(both.world.undone.get(), 1);
}
