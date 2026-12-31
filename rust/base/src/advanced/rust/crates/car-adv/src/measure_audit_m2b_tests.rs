//! The audit's F21 and F22 (seat fixb, 2026-12-01): M2b confirms the goal it set - the same one, by the id Codex's
//! goals database holds (never written) - and queues nothing where the set did not leave the goal active.

#![cfg(test)]

use super::*;
use std::cell::RefCell;
use std::rc::Rc;

const THREAD: &str = "0a1b2c3d-0001-7000-8000-0000000000aa";

type Calls = Rc<RefCell<Vec<String>>>;

struct FakeSession {
    statuses: Vec<&'static str>,
    at: usize,
    calls: Calls,
    on_list: Option<Box<dyn FnMut()>>,
}

impl MeasureSession for FakeSession {
    fn enter(&mut self) -> Res<()> {
        Ok(())
    }
    fn call(&mut self, method: &str, _params: Option<Value>) -> Res<Value> {
        self.calls.borrow_mut().push(method.to_owned());
        match method {
            "thread/goal/get" => {
                let status = self.statuses[self.at.min(self.statuses.len() - 1)];
                self.at += 1;
                Ok(object(vec![(
                    "goal",
                    object(vec![("status", text(status))]),
                )]))
            }
            "thread/queue/list" => {
                if let Some(on_list) = self.on_list.as_mut() {
                    on_list();
                }
                Ok(object(vec![("data", Value::Array(vec![]))]))
            }
            _ => Ok(Value::Object(Map::new())),
        }
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn declined_count(&mut self) -> Value {
        Value::Null
    }
    fn exit(&mut self) {}
}

struct Factory(Option<Box<dyn MeasureSession>>);

impl SessionFactory for Factory {
    fn open(
        &mut self,
        _measurement: Measurement,
        _home: Option<&Path>,
        _config: Option<Vec<(String, String)>>,
    ) -> Res<Box<dyn MeasureSession>> {
        self.0.take().ok_or(Raised::Unavailable("opened twice"))
    }
    fn takes_home(&self) -> bool {
        false
    }
    fn takes_config(&self) -> bool {
        false
    }
}

struct Clock(f64);

impl World for Clock {
    fn time(&mut self) -> f64 {
        1_790_000_000.0 + self.0
    }
    fn monotonic(&mut self) -> f64 {
        1000.0 + self.0
    }
    fn sleep(&mut self, seconds: f64) {
        self.0 += seconds;
    }
    fn uuid4(&mut self) -> String {
        "00000000-0000-4000-8000-000000000001".to_owned()
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-adv-fixb-m2b-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home")).unwrap();
    std::fs::create_dir_all(folder.join("evidence")).unwrap();
    folder
}

fn set_goal(home: &Path, goal_id: &str, status: &str) {
    let connection = rusqlite::Connection::open(home.join("goals_1.sqlite")).unwrap();
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS thread_goals (thread_id TEXT PRIMARY KEY NOT NULL, \
                 goal_id TEXT NOT NULL, status TEXT NOT NULL, updated_at_ms INTEGER NOT NULL)",
        )
        .unwrap();
    connection
        .execute(
            "INSERT OR REPLACE INTO thread_goals VALUES (?1, ?2, ?3, 1000)",
            rusqlite::params![THREAD, goal_id, status],
        )
        .unwrap();
}

/// M2b over the fake: what it observed, and every method it called.
fn measure(
    folder: &Path,
    home: Option<PathBuf>,
    statuses: Vec<&'static str>,
    on_list: Option<Box<dyn FnMut()>>,
) -> (Map, Vec<String>) {
    let calls: Calls = Rc::default();
    let session = FakeSession {
        statuses,
        at: 0,
        calls: Rc::clone(&calls),
        on_list,
    };
    let mut seams = Seams {
        session_factory: Some(Box::new(Factory(Some(Box::new(session))))),
        backend: Some(BackendView {
            engine_version: text("0.155.0"),
            codex_home: home,
            ..BackendView::default()
        }),
        ..Seams::default()
    };
    let mut versions = Map::new();
    for (name, value) in [
        ("product_version", "0.6.27"),
        ("codex_version", "0.155.0"),
        ("windows_build", "10.0.26100"),
    ] {
        versions.insert(key(name), text(value));
    }
    let thread = text(THREAD);
    let evidence = folder.join("evidence");
    let request = Request {
        versions: Some(versions),
        product_version: "0.6.27",
        windows_build: Some("10.0.26100"),
        thread: Some(&thread),
        may_spend: false,
        directory: Some(&evidence),
        timing: Timing {
            m2b_queue: 3.0,
            ..Timing::default()
        },
    };
    let answer = run(Measurement::M2b, &mut seams, request, &mut Clock(0.0)).unwrap();
    let Some(Value::Object(seen)) = answer.get(&key("observed")) else {
        panic!("no observations: {answer:?}");
    };
    let calls = calls.borrow().clone();
    (seen.clone(), calls)
}

fn seen(observed: &Map, name: &str) -> Option<bool> {
    match observed.get(&key(name)) {
        Some(Value::Bool(found)) => Some(*found),
        _ => None,
    }
}

#[test]
fn f21_the_same_goal_active_after_holds() {
    let folder = scratch("same");
    let home = folder.join("home");
    set_goal(&home, "goal-one", "paused");
    let (observed, _) = measure(
        &folder,
        Some(home.clone()),
        vec!["paused", "active", "active"],
        None,
    );
    assert_eq!(seen(&observed, "goal_active_after"), Some(true));
    for entry in std::fs::read_dir(folder.join("evidence")).unwrap() {
        let body = std::fs::read_to_string(entry.unwrap().path()).unwrap();
        assert!(
            !body.contains("goal-one"),
            "the goal's id is written: {body}"
        );
    }
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn f21_a_goal_replaced_mid_run_is_not_confirmed() {
    let folder = scratch("replaced");
    let home = folder.join("home");
    set_goal(&home, "goal-one", "paused");
    let replaced = home.clone();
    let (observed, _) = measure(
        &folder,
        Some(home.clone()),
        vec!["paused", "active", "active"],
        Some(Box::new(move || set_goal(&replaced, "goal-two", "active"))),
    );
    assert_eq!(seen(&observed, "goal_set_active"), Some(true));
    assert_eq!(seen(&observed, "queued_turn_taken"), Some(true));
    assert_eq!(seen(&observed, "goal_active_after"), Some(false));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn f22_nothing_is_queued_where_the_set_left_the_goal_paused() {
    let folder = scratch("paused");
    let home = folder.join("home");
    set_goal(&home, "goal-one", "paused");
    let (observed, calls) = measure(
        &folder,
        Some(home),
        vec!["paused", "paused", "paused"],
        None,
    );
    assert!(
        !calls.iter().any(|method| method == "thread/queue/add"),
        "no turn queued: {calls:?}"
    );
    assert_eq!(seen(&observed, "goal_set_active"), Some(false));
    assert_eq!(seen(&observed, "queue_add_accepted"), None);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn f21_a_goal_whose_identity_cannot_be_read_is_not_confirmed() {
    let folder = scratch("unread");
    let (observed, _) = measure(&folder, None, vec!["paused", "active", "active"], None);
    assert_eq!(seen(&observed, "goal_active_after"), Some(false));
    let empty = folder.join("home");
    let (observed, _) = measure(
        &folder,
        Some(empty),
        vec!["paused", "active", "active"],
        None,
    );
    assert_eq!(seen(&observed, "goal_active_after"), Some(false));
    let _ = std::fs::remove_dir_all(&folder);
}
