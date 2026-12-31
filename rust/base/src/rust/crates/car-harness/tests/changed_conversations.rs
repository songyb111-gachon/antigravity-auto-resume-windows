//! Real, isolated SQLite history and session headers. Only the clock and watcher world are scripted.
use car_codex::source::LocalSource;
use car_engine::seam::Source;
use car_machine::json::{Map, Value, from_str};
use car_policy::classify::selfcheck::all_wait_view;
use car_store::Store;
use car_watcher::join::codex::CodexSource;
use rusqlite::Connection;
use serde_json::json;
use std::path::{Path, PathBuf};

#[path = "repeat/world.rs"]
mod world;
mod meter {
    pub fn passed(_: &str) {}
}
use std::sync::Arc;

const NOW: i64 = 1_800_000_000;
const ID: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const TURN: &str = "0a1b2c3d-0001-7000-8000-000000000002";
const NEXT: &str = "0a1b2c3d-0001-7000-8000-000000000003";

struct Home(PathBuf);

impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

impl Home {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("car-change-{}-{name}", std::process::id()));
        std::fs::create_dir(&path).unwrap();
        let home = Home(path);
        std::fs::create_dir(home.0.join("sessions")).unwrap();
        std::fs::create_dir(home.0.join("config")).unwrap();
        home.store().set_enabled(true, (NOW - 500) as f64).unwrap();
        home.state().execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY, rollout_path, source, thread_source, archived, history_mode)").unwrap();
        home.history().execute_batch("CREATE TABLE thread_turns(thread_id, turn_id, status, error_json, started_at, completed_at, rollout_ordinal, first_user_item_id);
            CREATE TABLE thread_items(thread_id, turn_id, item_id, item_type, item_json)").unwrap();
        home.write("vscode", "user", "Codex Desktop", "paginated", 0);
        home.fail(TURN, 1);
        home
    }

    fn store(&self) -> Store {
        Store::open(&self.0.join("config"), car_harness::links::for_store()).unwrap()
    }

    fn state(&self) -> Connection {
        Connection::open(self.0.join("state_5.sqlite")).unwrap()
    }

    fn history(&self) -> Connection {
        Connection::open(self.0.join("thread_history_1.sqlite")).unwrap()
    }

    fn source(&self) -> CodexSource {
        CodexSource(
            LocalSource::new(
                Arc::new(car_control::host::PlatformOs),
                self.0.to_str().unwrap(),
                None,
            )
            .unwrap(),
        )
    }

    fn write(&self, source: &str, kind: &str, author: &str, mode: &str, archived: i64) {
        let path = self.0.join("sessions").join(format!("rollout-{ID}.jsonl"));
        let meta = json!({"type":"session_meta","payload":{"id":ID,"source":source,"thread_source":kind,"originator":author}});
        std::fs::write(&path, format!("{meta}\n")).unwrap();
        self.state()
            .execute(
                "INSERT OR REPLACE INTO threads VALUES (?,?,?,?,?,?)",
                rusqlite::params![ID, path.to_str().unwrap(), source, kind, archived, mode],
            )
            .unwrap();
    }

    fn fail(&self, turn: &str, ordinal: i64) {
        self.history().execute("INSERT INTO thread_turns VALUES (?,?,'failed','{\"codexErrorInfo\":\"usageLimitExceeded\"}',?,?,?,NULL)",
            rusqlite::params![ID,turn,NOW-200+ordinal,NOW-100+ordinal,ordinal]).unwrap();
    }

    fn accept(&self) {
        self.accept_in("");
    }

    fn accept_in(&self, key: &str) {
        let rows = self
            .source()
            .latest_failures((NOW - 500) as f64, &[], false, false)
            .unwrap();
        assert_eq!(rows.len(), 1);
        let mut record = rows[0].clone();
        record.shift_remove("status");
        record.insert("reset_at".into(), Value::Null);
        record.insert("limit_type".into(), Value::lit("unknown"));
        record.insert("uncertain".into(), Value::Bool(false));
        assert!(
            self.store()
                .register(
                    &record,
                    (NOW - 90) as f64,
                    &car_store::records::Register {
                        home_key: Value::from(key),
                        ..Default::default()
                    }
                )
                .unwrap()
        );
        self.fail(NEXT, 2);
    }

    fn run(&self, source: &CodexSource, after: &[i64], enabled: bool) -> (Value, Vec<String>) {
        let since = (NOW - 86400) as f64;
        let passed = source
            .passed_over_remembered(since, since, &Default::default())
            .unwrap();
        Self::watch(
            &self.0,
            NOW,
            passed["passed"].clone(),
            after,
            enabled,
            false,
        )
    }

    fn watch(
        home: &Path,
        now: i64,
        passed: Value,
        after: &[i64],
        enabled: bool,
        restart: bool,
    ) -> (Value, Vec<String>) {
        let mut waits: Vec<_> = after
            .iter()
            .map(|t| json!({"fired":null,"after":t}))
            .collect();
        waits.push(json!({"fired":"stop"}));
        let script = json!({"name":"change","clock":now,"version":"1.0",
            "values":{"notifications":enabled},"waits":waits,"poll":5});
        let mut script = from_str(&script.to_string())
            .unwrap()
            .into_object()
            .unwrap();
        if restart {
            script.insert("restart".into(), Value::Bool(true));
        }
        script.insert("passed".into(), passed);
        let req = Map::from([
            ("home".into(), Value::from(home.to_str().unwrap())),
            ("script".into(), Value::Object(script)),
        ]);
        let done = car_harness::watcher::run_loop(&req).into_object().unwrap();
        let Value::Array(calls) = &done["calls"] else {
            panic!()
        };
        let notices = calls
            .iter()
            .filter_map(|c| match c {
                Value::Array(parts) if parts[0] == Value::from("notice") => {
                    car_machine::pyval::text(&parts[1]).map(str::to_owned)
                }
                _ => None,
            })
            .collect();
        let note = from_str(&std::fs::read_to_string(home.join("config/selfcheck.json")).unwrap())
            .unwrap()
            .into_object()
            .unwrap();
        (all_wait_view(&note), notices)
    }

    fn warning(&self, source: &CodexSource) {
        assert!(
            source
                .latest_failures((NOW - 500) as f64, &[], false, false)
                .unwrap()
                .is_empty()
        );
        let (wait, notices) = self.run(source, &[5, 5, 51, 61, 61], true);
        let wait = wait
            .into_object()
            .expect("an unreadable conversation must reach all_wait");
        let line = car_surface::all_wait::line("en", &wait, NOW).unwrap();
        assert_eq!(line.reason, "This cannot be read right now");
        assert!(line.summary.starts_with("Conversation · 1 · "));
        assert_eq!(wait["cause"], Value::from("conversation_unreadable"));
        assert_eq!(wait["count"], Value::from(1));
        assert_eq!(notices, ["all_wait"]);
    }
}

#[test]
fn new_desktop_history_mode_warns_once_even_without_a_record() {
    let h = Home::new("mode");
    h.write("vscode", "user", "codex_work_desktop", "future", 0);
    h.warning(&h.source());
}

#[test]
fn previous_record_survives_reader_restart_and_new_labels() {
    for (i, (source, kind, author)) in [
        ("future", "user", "Codex Desktop"),
        ("vscode", "future", "Codex Desktop"),
        ("vscode", "user", "Future Desktop"),
    ]
    .into_iter()
    .enumerate()
    {
        let h = Home::new(&format!("known-{i}"));
        h.accept();
        h.write(source, kind, author, "paginated", 0);
        h.warning(&h.source());
    }
}

#[test]
fn earlier_accepted_turn_without_a_saved_record() {
    let h = Home::new("earlier");
    let s = h.source();
    assert_eq!(
        s.latest_failures((NOW - 500) as f64, &[], false, false)
            .unwrap()
            .len(),
        1
    );
    h.fail(NEXT, 2);
    h.write("vscode", "user", "codex_next", "paginated", 0);
    h.warning(&s);
}

#[test]
fn ordinary_exclusions_stay_quiet_even_on_a_known_id() {
    let h = Home::new("ordinary");
    h.accept();
    for (src, kind, author, mode, archived) in [
        ("exec", "user", "codex_exec", "paginated", 0),
        ("cli", "user", "codex-tui", "paginated", 0),
        ("vscode", "subagent", "Codex Desktop", "paginated", 0),
        ("vscode", "guardian_review", "Codex Desktop", "paginated", 0),
        (
            "vscode",
            "memory_consolidation",
            "Codex Desktop",
            "paginated",
            0,
        ),
        (
            "vscode",
            "agent_created_thread",
            "Codex Desktop",
            "paginated",
            0,
        ),
        ("vscode", "user", "codex_vscode", "paginated", 0),
        ("vscode", "user", "vscode_agent_host", "future", 0),
        ("vscode", "user", "codex_exec", "future", 0),
        ("future", "user", "Codex Desktop", "paginated", 1),
        ("vscode", "user", "Codex Desktop", "paginated", 1),
    ] {
        h.write(src, kind, author, mode, archived);
        let s = h.source();
        assert!(
            s.latest_failures((NOW - 500) as f64, &[], false, false)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            h.run(&s, &[61, 61, 61], true),
            (Value::Null, vec![]),
            "{src} {kind} {author}"
        );
    }
}

#[test]
fn a_permanently_different_offset_is_told_at_half_an_hour() {
    let path = std::env::temp_dir().join(format!("car-offset-{}", std::process::id()));
    std::fs::create_dir(&path).unwrap();
    let root = Home(path);
    let mut w = world::World::at(&root.0, NOW as f64, &|_, _, _| {
        Arc::new(car_policy::plug::Guarded::null())
    });
    let id = w.new_conversation();
    w.codex(|home| home.fail_usage(&id, NOW as f64, NOW as f64 + 60.));
    let db = w.codex(|home| Connection::open(home.root.join("thread_history_1.sqlite")).unwrap());
    assert_eq!(w.engine.projection_now(&id), Some(true));
    assert_eq!(db.execute("UPDATE thread_history_projection_state SET next_rollout_byte_offset=next_rollout_byte_offset+1 WHERE thread_id=?", [&id]).unwrap(),1);
    w.tick(1.);
    w.tick(130.);
    let start = w.clock.now() as i64;
    for minute in 0..=30 {
        if minute > 0 {
            w.tick(60.);
        }
        assert_eq!(w.engine.projection_now(&id), Some(false));
        assert_eq!(w.sim.sends.load(std::sync::atomic::Ordering::SeqCst), 0);
        let mut reasons = Vec::new();
        w.store
            .visit_due_waits(w.clock.now(), w.engine.options.reset_grace_seconds, |why| {
                reasons.push(why.to_owned())
            })
            .unwrap();
        assert_eq!(reasons, ["projection_stale"], "minute {minute}");
    }
    drop(w);
    let check = |after: &[i64]| {
        Home::watch(
            &root.0.join("home"),
            start,
            Value::Array(vec![]),
            after,
            true,
            false,
        )
    };
    assert_eq!(check(&[1799]), (Value::Null, vec![]));
    let (wait, notices) = check(&[1800, 60]);
    let wait = wait.into_object().unwrap();
    assert_eq!(wait["cause"], Value::from("projection_stale"));
    assert_eq!(wait["since"], Value::from(start));
    assert_eq!(wait["count"], Value::from(1));
    assert_eq!(notices, ["all_wait"]);
}

#[test]
fn fast_ticks_do_not_supply_samples_and_muting_keeps_the_diagnostic() {
    let h = Home::new("muted");
    h.write("vscode", "user", "Codex Desktop", "future", 0);
    let s = h.source();
    assert_eq!(h.run(&s, &[5, 5, 5, 60], true), (Value::Null, vec![]));
    let (wait, notices) = h.run(&s, &[60, 60, 60], false);
    assert_ne!(wait, Value::Null);
    assert!(notices.is_empty());
    assert_eq!(s.0.owners_looked_up(), 1);
}

#[test]
fn a_new_label_alone_and_a_superseded_failure_never_start_a_common_wait() {
    let h = Home::new("unproved");
    for (src, kind, author) in [
        ("future", "user", "Codex Desktop"),
        ("vscode", "user", "future_app"),
        ("vscode", "future", "Codex Desktop"),
    ] {
        h.write(src, kind, author, "paginated", 0);
        assert_eq!(h.run(&h.source(), &[60, 60, 60], true).0, Value::Null);
    }
    h.write("vscode", "user", "Codex Desktop", "future", 0);
    h.history()
        .execute(
            "INSERT INTO thread_turns VALUES (?,?,'completed',NULL,?,?,2,NULL)",
            rusqlite::params![ID, NEXT, NOW - 10, NOW - 1],
        )
        .unwrap();
    assert_eq!(
        h.run(&h.source(), &[60, 60, 60], true),
        (Value::Null, vec![])
    );
}

#[test]
fn a_known_desktop_handoff_with_only_the_mode_changed_is_not_lost() {
    let h = Home::new("adopted");
    h.write("cli", "user", "codex-tui", "paginated", 0);
    h.state()
        .execute("UPDATE threads SET source='vscode'", [])
        .unwrap();
    h.accept();
    h.state()
        .execute("UPDATE threads SET history_mode='future'", [])
        .unwrap();
    h.warning(&h.source());
}

#[test]
fn no_second_notice_from_an_exec_label_on_an_app_row() {
    let h = Home::new("exec");
    h.accept();
    h.write("vscode", "exec", "codex_exec", "paginated", 0);
    assert_eq!(
        h.run(&h.source(), &[60, 60, 60], true),
        (Value::Null, vec![])
    );
}

#[test]
fn twenty_thousand_threads_only_one_failed_owner_and_no_repeat_lookup() {
    let h = Home::new("size");
    h.state().execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<19999)
        INSERT INTO threads SELECT printf('0a1b2c3d-0004-7000-8000-%012x',i), '', 'vscode','user',0,'paginated' FROM n").unwrap();
    h.history().execute_batch("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<19999)
        INSERT INTO thread_turns SELECT printf('0a1b2c3d-0004-7000-8000-%012x',i),printf('0a1b2c3d-0005-7000-8000-%012x',i),'completed',NULL,1799999000,1799999010,1,NULL FROM n").unwrap();
    let since = (NOW - 86400) as f64;
    for mode in ["paginated", "future"] {
        h.write("vscode", "user", "Codex Desktop", mode, 0);
        let old = h.source();
        let new = h.source();
        for _ in 0..2 {
            let ordinary = old
                .0
                .passed_over_remembered(
                    &Value::Float(since),
                    &Value::Float(since),
                    &Default::default(),
                )
                .unwrap();
            let check = new
                .passed_over_remembered(since, since, &Default::default())
                .unwrap();
            assert_eq!(ordinary["seen"], Value::from(1));
            if mode == "paginated" {
                assert_eq!(ordinary, check);
            }
            assert_eq!(old.0.owners_looked_up(), 1);
            assert_eq!(new.0.owners_looked_up(), 1);
        }
    }
}

#[test]
fn prior_acceptance_belongs_to_the_home_and_a_manual_exclusion_wins() {
    let h = Home::new("scoped");
    let home_key = "a".repeat(64);
    h.accept_in(&home_key);
    let store = h.store();
    // Put the known id after several full batches.
    let others: Vec<_> = (0..20000)
        .map(|n| format!("00000000-0001-7000-8000-{n:012x}"))
        .collect();
    let mut ids: std::collections::BTreeMap<_, _> =
        others.iter().map(|s| (s.as_str(), false)).collect();
    ids.insert(ID, false);
    store.check_changed_threads("", &mut ids).unwrap();
    assert!(!ids[ID], "the default home cannot borrow a record");
    store.check_changed_threads(&home_key, &mut ids).unwrap();
    assert!(ids[ID]);
    assert_eq!(ids.values().filter(|v| **v).count(), 1);
    store
        .set_thread_enabled(ID, false, "user", Some(NOW as f64))
        .unwrap();
    store.check_changed_threads(&home_key, &mut ids).unwrap();
    assert!(!ids[ID]);
}

#[path = "changed_conversations/current.rs"]
mod current;
