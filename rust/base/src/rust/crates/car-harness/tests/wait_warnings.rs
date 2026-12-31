//! A scripted watcher, isolated store and clock. No desktop or notification worker.
use car_machine::json::{Map, Value, from_str, to_string};
use serde_json::{Value as Json, json};

const NOW: i64 = 1_800_000_000;

struct Home(std::path::PathBuf);
impl Drop for Home {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}
impl Home {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("car-waits-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        std::fs::create_dir(dir.join("config")).unwrap();
        let home = Home(dir);
        home.store().set_enabled(true, (NOW - 500) as f64).unwrap();
        home
    }
    fn store(&self) -> car_store::Store {
        car_store::Store::open(&self.0.join("config"), car_harness::links::for_store()).unwrap()
    }
    fn run(&self, after: &[i64], extra: Json) -> (Vec<Json>, Json) {
        let mut waits: Vec<_> = after
            .iter()
            .map(|t| json!({"fired":null,"after":t}))
            .collect();
        waits.push(json!({"fired":"stop"}));
        let mut script = json!({"clock":NOW,"version":"1.0","values":{"notifications":true},"waits":waits,"poll":5});
        script
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let req = Map::from([
            ("home".into(), Value::from(self.0.to_str().unwrap())),
            ("script".into(), from_str(&script.to_string()).unwrap()),
        ]);
        let done = car_harness::watcher::run_loop(&req);
        let done: Json =
            serde_json::from_str(&to_string(&done, &Default::default()).unwrap()).unwrap();
        let note =
            serde_json::from_slice(&std::fs::read(self.0.join("config/selfcheck.json")).unwrap())
                .unwrap();
        (done["calls"].as_array().unwrap().clone(), note)
    }
}
fn warnings(calls: &[Json]) -> Vec<Json> {
    calls
        .iter()
        .filter(|c| c[0] == "notice" && c[1] == "all_wait")
        .map(|c| c[2].clone())
        .collect()
}

#[test]
fn refused_wait_retries_after_a_minute_only() {
    for (name, answer) in [
        ("full", json!(false)),
        ("error", json!({"raise":"OSError"})),
    ] {
        let script = json!({"detection_failed":true,"app_runs":true,"notices":[answer]});
        let (calls, note) = Home::new(name).run(&[5; 13], script.clone());
        assert_eq!(warnings(&calls).len(), 1);
        assert!(note["all_wait"]["told"].is_null());
        let (calls, note) = Home::new(name).run(&[5; 17], script);
        let times: Vec<_> = warnings(&calls)
            .iter()
            .map(|w| w["now"].as_i64().unwrap() - NOW)
            .collect();
        assert_eq!(times, [10, 70]);
        assert_eq!(note["all_wait"]["told"].as_array().unwrap().len(), 1);
    }
}

#[test]
fn failed_note_write_keeps_admission_and_retries_only_the_write_after_a_minute() {
    let (calls, note) = Home::new("write").run(
        &[5; 17],
        json!({"detection_failed":true,"app_runs":true,"writes":[null,null,{"raise":"OSError"}]}),
    );
    assert_eq!(warnings(&calls).len(), 1);
    let writes: Vec<_> = calls
        .iter()
        .filter(|c| c[0] == "write")
        .map(|c| c[1].as_f64().unwrap() as i64 - NOW)
        .collect();
    assert_eq!(writes, [0, 5, 10, 70]);
    assert_eq!(note["all_wait"]["told"].as_array().unwrap().len(), 1);
}

#[test]
fn a_postponed_home_cannot_explain_the_other_homes_due_wait() {
    let home = Home::new("homes");
    let other = home.0.join("second");
    std::fs::create_dir(&other).unwrap();
    let key = car_policy::settings::homes::key(
        &car_control::host::PlatformOs,
        &other.to_str().unwrap().into(),
    )
    .unwrap();
    for n in 1..=2 {
        let row = json!({"thread_id":format!("0a1b2c3d-0001-7000-8000-{n:012}"),
            "turn_id":format!("0a1b2c3d-0002-7000-8000-{n:012}"),
            "completed_at":NOW-110,"started_at":NOW-115,"ordinal":n,"interruption_id":format!("{n:064x}"),
            "reset_at":null,"limit_type":"x","uncertain":false,"category":"server_5xx"});
        let how = car_store::records::Register {
            home_key: Value::from(if n == 1 { String::new() } else { key.clone() }),
            ..Default::default()
        };
        assert!(
            home.store()
                .register(
                    &from_str(&row.to_string()).unwrap().into_object().unwrap(),
                    (NOW - 90) as f64,
                    &how
                )
                .unwrap()
        );
    }
    let db = rusqlite::Connection::open(home.0.join("config/state.sqlite")).unwrap();
    db.execute("UPDATE interruptions SET state='waiting_for_loaded_thread',last_error='loaded_state_unknown',
        next_retry_at=0,hold=NULL,reset_at=NULL,not_before=CASE WHEN home_key='' THEN ? END",[NOW+3600]).unwrap();
    let mut seen = Vec::new();
    home.store()
        .visit_due_waits(NOW as f64, 0., |why| seen.push(why.to_owned()))
        .unwrap();
    assert_eq!(seen, ["loaded_state_unknown"]);
    let mut default_due = 0;
    assert!(
        home.store()
            .visit_default_waits(NOW as f64, 0., |_, _| default_due += 1)
            .unwrap()
    );
    assert_eq!(default_due, 0);
    let script = json!({
        "values": {
            (car_policy::settings::homes::FIELD): [{"path":other,"alias":"Second"}],
            "notifications": true
        },
        "facts_runs": true,
        "facts": {"locks_unread":true}
    });
    let (calls, note) = home.run(&[60; 31], script);
    let sent = warnings(&calls);
    assert_eq!(sent.len(), 1, "{note}");
    assert_eq!(sent[0]["cause"], "loaded_state_unknown");
    assert_eq!(sent[0]["now"], NOW + 1800);
    assert_eq!(sent[0]["count"], 1);
}

#[test]
fn empty_history_needs_three_real_stall_proofs_and_forgets_a_catchup() {
    let stall = json!({"stale_database":true});
    let (calls, note) = Home::new("caught").run(
        &[60; 5],
        json!({"facts_runs":true,"samples":[{},stall,stall,{},stall,stall]}),
    );
    assert!(warnings(&calls).is_empty());
    assert!(note["blocked"].is_null());
    let (calls, note) = Home::new("stalled").run(
        &[5; 50],
        json!({"facts_runs":true,"samples":[{}, {}, stall,stall,stall]}),
    );
    let sent = warnings(&calls);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["cause"], "stale_database");
    assert_eq!(sent[0]["now"], NOW + 240);
    assert_eq!(sent[0]["count"], 0);
    assert!(note["blocked"].is_null());
}

#[test]
fn personal_and_managed_quiet_hours_both_withhold_the_notice() {
    let clock = car_watcher::notices::local_clock();
    let now = clock.mktime(2026, 12, 28, 23, 0, 0).unwrap();
    let night = json!({"quiet_hours_start":"22:00","quiet_hours_end":"07:00","notifications":true});
    let noon = json!({"quiet_hours_start":"12:00","quiet_hours_end":"13:00","notifications":true});
    for (own, admin, sent) in [(&noon, &noon, 1), (&noon, &night, 0), (&night, &noon, 0)] {
        let (calls, note) = Home::new("quiet").run(
            &[5; 4],
            json!({"clock":now,"values":own,"admin":admin,"app_runs":true,"detection_failed":true}),
        );
        assert_eq!(warnings(&calls).len(), sent);
        if sent == 0 {
            assert!(note["all_wait"]["told"].is_null());
        }
    }
}

#[path = "wait_warnings/labels.rs"]
mod labels;

#[path = "wait_warnings/lasting.rs"]
mod lasting;
