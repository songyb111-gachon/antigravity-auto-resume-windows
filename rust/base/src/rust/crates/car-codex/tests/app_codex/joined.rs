//! The native reader beside car-appjoin over this crate's boundary, on the same made homes, method by method. Codex keeps
//! its native join: this is the proof that the adapter means the same by each word, and where it says less.
use super::*;
use car_appjoin::{
    App, AppBackend, AppSource, Backend as _, Join, Parts, Source as _, WatchSource as _,
    hands::SystemHands,
};
use car_machine::{json::Str, pyval::Py};
use std::{collections::BTreeSet, rc::Rc};

struct Lent(Rc<LocalSource>);
impl App for Lent {
    fn with(&self, ask: &mut dyn FnMut(&Application<'_>)) {
        let mut replies = Replies;
        ask(&bind(&self.0, &mut replies).application());
    }
}

const SINCE: f64 = (DONE - 1000) as f64;

/// One home, and its conversation 1 (or `asked`) after a stop at turn 1.
struct Home {
    name: &'static str,
    asked: i64,
    _disk: Disk,
    native: Rc<LocalSource>,
    source: AppSource,
    backend: AppBackend,
}

fn item(disk: &Disk, name: &str, kind: &str, body: &str, place: i64) {
    disk.db(HISTORY)
        .execute(
            "INSERT INTO thread_items VALUES(?,?,?,?,?,?,?)",
            (id(1), turn(11), name, kind, body, place, DONE * 1000),
        )
        .unwrap();
}

fn message(words: &str) -> String {
    format!(
        r#"{{"type":"userMessage","content":[{{"type":"text","text":"{words}"}}],"clientId":"{CLIENT}"}}"#
    )
}

fn home(name: &'static str, test: &str) -> Home {
    let (disk, native) = Disk::new(&format!("joined-{test}-{name}"));
    let mut asked = 1;
    let limit = "usageLimitExceeded";
    match name {
        "limit" => disk.stopped(1, limit),
        "passing" => disk.stopped(1, "serverOverloaded"),
        "person" => {
            disk.stopped(1, limit);
            disk.later(1, "inProgress");
            item(&disk, "first", "userMessage", &message("my own words"), 7);
        }
        "ours" => {
            disk.stopped(1, limit);
            disk.later(1, "completed");
            item(&disk, "first", "userMessage", &message(MARK), 7);
            item(&disk, "work", "agentMessage", "{}", 8);
        }
        "waits" => {
            disk.stopped(1, limit);
            disk.queue(1, 50, MARK);
            disk.queue(1, 51, "my own words");
        }
        "unowned" => {
            disk.stopped(4, limit);
            asked = 4;
        }
        _ => unreachable!(),
    }
    let native = Rc::new(native);
    let join = Join::new(Parts {
        spec: &tables::SPEC,
        scope: Scope {
            surface: DESKTOP,
            root: RootId::standard(PRODUCT),
        },
        edition: Edition::Standard,
        route: RouteId::lit("queue"),
        app: Box::new(Lent(native.clone())),
        hands: Box::new(SystemHands { folder: None }),
        clock: Box::new(|| now().seconds()),
    })
    .map_err(|why| format!("{why:?}"))
    .unwrap();
    let source = AppSource(join.clone());
    let mut record = Map::new();
    for (name, value) in [
        ("thread_id", Value::from(id(asked))),
        ("turn_id", Value::from(turn(asked))),
        ("completed_at", Value::Float(DONE as f64)),
        ("ordinal", Value::from(5)),
        ("category", Value::from("usage_limit")),
        ("marker", Value::from(MARK)),
    ] {
        record.insert(Str::from(name), value);
    }
    source.recorded_turns(&mut [record].iter());
    Home {
        name,
        asked,
        _disk: disk,
        native,
        source,
        backend: AppBackend(join),
    }
}

fn told<T>(found: crate::errors::Result<T>, of: impl FnOnce(T) -> Value) -> Py<Value> {
    found.map(of).map_err(|error| error.class())
}
fn rows(rows: Vec<Map>) -> Value {
    Value::Array(rows.into_iter().map(Value::Object).collect())
}
fn or<T: Into<Value>>(value: Option<T>) -> Value {
    value.map_or(Value::Null, Into::into)
}

/// Every method that both can answer from a home: its name, the native answer, the adapter's.
fn both(home: &Home) -> Vec<(&'static str, Py<Value>, Py<Value>)> {
    let (old, new, app) = (&*home.native, &home.source, &home.backend);
    let (thread, event, later) = (id(home.asked), turn(home.asked), turn(11));
    let (thread, event) = (thread.as_str(), event.as_str());
    let (place, since) = (Value::from(5), Value::Float(SINCE));
    let none = BTreeSet::new();
    let asked = [MARK.to_owned()];
    let waiting = id(50);
    let words = |found: Vec<String>| Value::Array(found.into_iter().map(Value::from).collect());
    vec![
        (
            "latest_failures",
            told(old.latest_failures(&since, &none, false, false), rows),
            new.latest_failures(SINCE, &[], false, false).map(rows),
        ),
        (
            "latest",
            told(old.latest(thread), or),
            new.latest(thread).map(or),
        ),
        (
            "gone",
            told(old.gone(thread), Value::Bool),
            new.gone(thread).map(Value::Bool).ok_or("None"),
        ),
        (
            "progress",
            told(
                old.progress_after(thread, &place, Some(event)),
                Value::Object,
            ),
            new.progress(thread, &place, Some(event)).map(Value::Object),
        ),
        (
            "reset_hint",
            told(old.reset_hint(thread, event), Value::Object),
            new.reset_hint(thread, event).map(Value::Object),
        ),
        (
            "marker_rows",
            told(old.marker_rows(thread, MARK), rows),
            new.marker_rows(thread, MARK).map(rows),
        ),
        (
            "queued_rows",
            told(old.watched_queue(thread, MARK), rows),
            new.queued_rows(thread, MARK).map(rows),
        ),
        (
            "queue_row",
            told(old.queue_row(thread, &waiting, MARK), Value::Object),
            new.queue_row(thread, &waiting, MARK).map(Value::Object),
        ),
        (
            "foreign_queued",
            told(old.foreign_queued(thread, MARK), Value::from),
            new.foreign_queued(thread, MARK).map(Value::from),
        ),
        (
            "later_turns",
            told(
                old.later_turns_after(thread, &place, Some(event), MARK),
                rows,
            ),
            new.later_turns(thread, &place, Some(event), MARK).map(rows),
        ),
        (
            "turn_markers",
            told(old.turn_markers(thread, &later, &asked), words),
            new.turn_markers(thread, &later, &asked).map(words),
        ),
        (
            "turn_progress",
            told(old.turn_progress(thread, event), or),
            new.turn_progress(thread, event).map(or),
        ),
        (
            "turn_observation",
            told(old.turn_observation(thread, &later, MARK), Value::Object),
            new.turn_observation(thread, &later, MARK)
                .map(Value::Object),
        ),
        (
            "marker_presence",
            told(old.marker_presence(thread, MARK), Value::Object),
            new.marker_presence(thread, MARK).map(Value::Object),
        ),
        (
            "projection",
            told(old.projection(thread), Value::Object),
            new.projection(thread).map(Value::Object),
        ),
        (
            "project_key",
            told(old.project_key(thread), or),
            new.project_key(thread).map(or),
        ),
        (
            "task_facts",
            told(old.task_facts(thread, false, true), Value::Object),
            new.task_facts(thread, false, true).map(Value::Object),
        ),
        (
            "taken",
            told(old.taken(thread, &none, Some(&none)), Value::Bool),
            new.taken(thread, &none, &none).map(Value::Bool),
        ),
        (
            "usage",
            Replies.limits().map(Value::Object).map_err(|_| "OSError"),
            {
                app.usage_about(thread);
                app.usage()
            },
        ),
    ]
}

/// What the adapter says otherwise than the native reader: a word that is missing, doubted, refused, or another.
fn differences(name: &str, old: &Py<Value>, new: &Py<Value>, out: &mut Vec<String>) {
    match (old, new) {
        (Err(_), Err(_)) => {}
        (Ok(_), Err(_)) => out.push(format!("{name}: refused")),
        (Err(_), Ok(new)) => out.push(format!("{name}: PERMITS {new:?}")),
        (Ok(old), Ok(new)) => apart(name, old, new, out),
    }
}

fn apart(name: &str, old: &Value, new: &Value, out: &mut Vec<String>) {
    match (old, new) {
        (Value::Object(old), Value::Object(new)) => {
            for (key, value) in new {
                let key = key.as_str().unwrap();
                match old.get(key) {
                    Some(old) => apart(&format!("{name}.{key}"), old, value, out),
                    None => out.push(format!("{name}.{key}: more")),
                }
            }
            for key in old
                .keys()
                .filter(|key| new.get(key.as_str().unwrap()).is_none())
            {
                out.push(format!("{name}.{}: not told", key.as_str().unwrap()));
            }
        }
        (Value::Array(old), Value::Array(new)) if old.len() == new.len() => {
            for (old, new) in old.iter().zip(new) {
                apart(name, old, new, out);
            }
        }
        _ if old == new || car_machine::pyval::eq(old, new) => {}
        (_, Value::Null) => out.push(format!("{name}: null")),
        (_, Value::Array(_)) => out.push(format!("{name}: other")),
        _ => out.push(format!("{name}: {new:?}")),
    }
}

#[test]
fn the_adapter_over_the_boundary_says_what_the_native_reader_says_or_less() {
    let mut found = Vec::new();
    for name in ["limit", "passing", "person", "ours", "waits", "unowned"] {
        let home = home(name, "both");
        for (method, old, new) in both(&home) {
            let mut here = Vec::new();
            differences(method, &old, &new, &mut here);
            here.sort();
            here.dedup();
            found.extend(here.into_iter().map(|one| format!("{} {one}", home.name)));
        }
    }
    let known: Vec<&str> = KNOWN
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert_eq!(found, known, "found:\n{}", found.join("\n"));
}

/// Neither of Codex's routes has a measured age of the last look, so nothing leaves over the boundary: Codex sends by its
/// native join alone.
#[test]
fn codex_is_seen_as_loaded_over_the_boundary_and_its_routes_stay_shut() {
    let home = home("limit", "shut");
    let (app, thread) = (&home.backend, id(home.asked));
    let serving = app.app_for_thread(&thread).unwrap();
    assert_ne!(serving, Value::Null);
    assert_eq!(app.loaded(&thread, &serving), Ok(Value::from("loaded")));
    assert_eq!(
        app.0.shut(),
        tables::CLI.unmeasured().map(|why| why.as_str())
    );
    assert!(app.0.shut().is_some() && !app.queue_ready());
}

/// Every difference there is, for each home. The usage's own words and windows are only shown to a person. `retry_after` is
/// the first wait of the product's table, and the id is made by `detect` for every row. All others refuse or say less:
/// a stop that something came after is no stop, whatever it was, and a conversation nobody knows the owner of is unread.
const KNOWN: &str = r#"
    limit latest_failures.interruption_id: not told
    limit latest_failures.retry_after: more
    limit latest.retry_after: more
    limit turn_observation: refused
    limit task_facts.tokens: null
    limit usage.available: null
    limit usage.limit_type: Str("codex")
    limit usage.reason: Str("window_not_read")
    limit usage.windows: other
    passing latest_failures.interruption_id: not told
    passing latest_failures.retry_after: more
    passing latest.retry_after: more
    passing turn_observation: refused
    passing task_facts.tokens: null
    passing usage.limit_type: Str("codex")
    passing usage.reason: null
    passing usage.windows: other
    person latest.category: not told
    person latest.completed_at: null
    person latest.ordinal: null
    person latest.started_at: null
    person latest.status: Str("moved_on")
    person reset_hint.limit_type: Str("unknown")
    person reset_hint.reset_at: null
    person turn_progress: null
    person task_facts.tokens: null
    person usage.limit_type: Str("codex")
    person usage.reason: null
    person usage.windows: other
    ours latest.category: not told
    ours latest.completed_at: null
    ours latest.ordinal: null
    ours latest.started_at: null
    ours latest.status: Str("moved_on")
    ours progress.assistant_reply: Bool(true)
    ours reset_hint.limit_type: Str("unknown")
    ours reset_hint.reset_at: null
    ours turn_progress: null
    ours task_facts.tokens: null
    ours usage.limit_type: Str("codex")
    ours usage.reason: null
    ours usage.windows: other
    waits latest_failures.interruption_id: not told
    waits latest_failures.retry_after: more
    waits latest.retry_after: more
    waits queued_rows.read_only: more
    waits turn_observation: refused
    waits task_facts.tokens: null
    waits usage.available: null
    waits usage.limit_type: Str("codex")
    waits usage.reason: Str("window_not_read")
    waits usage.windows: other
    unowned latest_failures.interruption_id: not told
    unowned latest_failures.retry_after: more
    unowned latest: refused
    unowned gone: refused
    unowned turn_observation: refused
    unowned task_facts.tokens: null
    unowned usage.available: null
    unowned usage.limit_type: Str("codex")
    unowned usage.reason: Str("window_not_read")
    unowned usage.windows: other"#;
