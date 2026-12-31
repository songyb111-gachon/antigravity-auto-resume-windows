//! Real engine, scratch SQLite databases, simulated clock and launch guard.
#[path = "repeat/world.rs"]
mod world;
mod meter {
    pub fn passed(_: &str) {}
}
use car_machine::json::Value;
use car_policy::plug::Guarded;
use rusqlite::Connection;
use std::sync::{Arc, atomic::Ordering};
use world::{BASE, World};

fn fixture(name: &str) -> World {
    World::new(name, &|_, _, _| Arc::new(Guarded::null()))
}
fn failure(w: &mut World, trigger: &str, age: f64) -> String {
    let id = w.new_conversation();
    w.codex(|h| {
        h.fail_usage(&id, BASE - age, BASE + 60.);
        Connection::open(h.root.join("state_5.sqlite"))
            .unwrap()
            .execute("UPDATE threads SET thread_source='agent_created_thread' WHERE id=?", [&id])
            .unwrap();
        let db = Connection::open(h.root.join("thread_history_1.sqlite")).unwrap();
        let turn: String = db.query_row(
            "SELECT turn_id FROM thread_turns WHERE thread_id=?", [&id], |r| r.get(0),
        ).unwrap();
        let path = h.root.join(format!("sessions/rollout-{id}.jsonl"));
        let data = std::fs::read_to_string(&path).unwrap().replace("\"user\"", "\"agent_created_thread\"");
        let (head, rest) = data.split_once('\n').unwrap();
        let start = serde_json::json!({"type":"event_msg","payload":{
            "type":"task_started","turn_id":turn,"turn_attribution":{"turn_trigger":trigger}
        }});
        let data=format!("{head}\n{start}\n{rest}");
        std::fs::write(path,&data).unwrap();
        db.execute("UPDATE thread_turns SET rollout_end_byte_offset=? WHERE thread_id=?",rusqlite::params![data.len() as i64,id]).unwrap();
        db.execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=? WHERE thread_id=?",rusqlite::params![data.len() as i64,id]).unwrap();
    });
    id
}
fn switch(w: &mut World, on: bool) {
    let mut values = car_policy::settings::defaults();
    values.insert("allow_agent_created_threads".into(), Value::Bool(on));
    w.engine.apply_policy(&Value::Object(values), None);
}
#[test]
fn ordinary_day() {
    let mut w = fixture("ordinary87");
    let own = failure(&mut w, "composer", 0.);
    let queue = failure(&mut w, "queue", 0.);
    w.tick(1.);
    assert!(!w.record(&own).is_empty());
    assert!(w.record(&queue).is_empty());
}
#[test]
fn discovery_respects_arming() {
    let mut w = fixture("age87");
    let old = failure(&mut w, "goal", 21601.);
    let fresh = failure(&mut w, "queue", 0.);
    w.tick(1.);
    switch(&mut w, true);
    w.tick(1.);
    assert!(w.record(&old).is_empty());
    assert!(!w.record(&fresh).is_empty());
    w.tick(960.);
    assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1);
}
#[test]
fn only_agent_created_desktop_threads_in_this_home() {
    let mut w = fixture("scope87");
    switch(&mut w, true);
    let goal = failure(&mut w, "goal", 0.);
    let archived = failure(&mut w, "queue", 0.);
    w.codex(|h| h.archive(&archived));
    let terminal = failure(&mut w, "queue", 0.);
    w.codex(|h| {
        Connection::open(h.root.join("state_5.sqlite"))
            .unwrap()
            .execute("UPDATE threads SET source='cli' WHERE id=?", [&terminal])
            .unwrap();
    });
    let mut other = fixture("other87");
    // Generate distinct ids, as the two fixture generators start at the same id.
    for _ in 0..20 {
        other.new_conversation();
    }
    let elsewhere = failure(&mut other, "queue", 0.);
    w.tick(1.);
    assert!(!w.record(&goal).is_empty());
    for excluded in [archived, terminal, elsewhere] {
        assert!(w.record(&excluded).is_empty());
    }
}

#[test]
fn withdrawing_permission() {
    for when in [
        "between", "waiting", "paused", "restart", "during", "launch",
    ] {
        let mut w = fixture(when);
        switch(&mut w, true);
        let id = failure(&mut w, "queue", 0.);
        let own = failure(&mut w, "composer", 0.);
        w.tick(1.);
        assert!(!w.record(&id).is_empty(), "{when}");
        let key = w.record(&own);
        assert!(!key.is_empty());
        match when {
            "waiting" => w.tick(30.),
            "paused" => {
                w.store.set_enabled(false, w.clock.now()).unwrap();
            }
            "restart" => {
                let root = w.codex(|h| h.root.parent().unwrap().to_owned());
                let home = world::CodexHome::lived(&root.join("codex"), 100);
                let side = world::Side::over(&root, w.clock.now(), home, vec![]);
                w.engine = side.engine(
                    &w.store,
                    Arc::new(Guarded::null()),
                    Box::new(|_, _, _| {}),
                    Box::new(|_, _| Ok(())),
                );
                w.clock = side.clock;
                w.sim = side.sim;
            }
            "during" | "launch" => {
                let changed = std::rc::Rc::new(std::cell::Cell::new(false));
                let seen = changed.clone();
                w.engine.stop_pending = Box::new(move |launching| {
                    if when == "during" || launching {
                        seen.set(true);
                    }
                    launching && seen.get()
                });
                w.tick(960.);
                assert!(changed.get());
                assert_eq!(w.sim.sends.load(Ordering::SeqCst), 0);
                w.engine.stop_pending = Box::new(|_| false);
            }
            _ => {}
        }
        switch(&mut w, false);
        if when == "paused" {
            w.tick(1.);
            w.store.set_enabled(true, w.clock.now()).unwrap();
        }
        w.tick(1.);
        w.tick(960.);
        let rows = w.store.all_records().unwrap();
        let rec = rows
            .iter()
            .find(|r| r["thread_id"] == Value::from(id.as_str()))
            .unwrap();
        assert_eq!(rec["state"], Value::from("cancelled"), "{when}");
        assert_eq!(rec["last_error"], Value::from("session_kind_off"), "{when}");
        assert_eq!(w.record(&own), key);
        assert_ne!(w.state(&own).0, "cancelled");
        assert_eq!(w.sim.sends.load(Ordering::SeqCst), 1, "{when}");
    }
}
