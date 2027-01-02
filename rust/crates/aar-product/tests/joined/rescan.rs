//! Rescan reads synthetic Desktop histories without a sending engine.
use crate::app::*;
use aar_product::{Antigravity, rescan::DesktopJudge};
use antigravity_io::{
    data::Home,
    reader::{Desktop, Notes},
};
use app_antigravity::relay::name::HomeKind;
use app_contract::{
    error::Answer,
    evidence::{Check, Later},
    ids::Time,
    traits::Reader,
};
use car_control::host::{Host, Judge, SystemHost};
use car_machine::{
    domain::ids::interruption_id,
    json::{Map, Value},
};
use car_watcher::rescan::SECONDS;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};

struct Case {
    app: App,
    talk: Talk,
    row: Map,
}

impl Case {
    fn new(name: &str) -> Self {
        let app = App::new(name);
        let mut talk = Talk::stopped(1);
        // No workspace outside the synthetic folder is needed for the read-only check.
        talk.over["workspace_uris"] = json!("[]");
        app.write(&talk);
        let thread = Value::from(talk.id.as_str());
        let turn = Value::from(event(&talk.id, talk.stop()).as_str());
        let ordinal = Value::from(talk.stop());
        let key = Value::from(antigravity_io::home::key(HomeKind::Record, &app.home()).unwrap());
        let id = interruption_id(&thread, &turn, &Value::Float(EVENING), &ordinal, &key).unwrap();
        let row = Map::from_iter([
            ("interruption_id".into(), Value::from(id)),
            ("thread_id".into(), thread),
            ("turn_id".into(), turn),
            ("ordinal".into(), ordinal),
            ("home_key".into(), key),
            ("category".into(), Value::from("usage_limit")),
            ("completed_at".into(), Value::Float(EVENING + 2.)),
            ("marker".into(), Value::from(MARK)),
        ]);
        Self { app, talk, row }
    }

    fn judge(&self, seconds: f64) -> DesktopJudge {
        let home = self.app.home();
        let path = home.to_str().unwrap();
        let host: Arc<dyn Host> = Arc::new(SystemHost::for_app(
            path,
            Arc::new(Antigravity::keeping_data_in(&home)),
        ));
        if seconds == SECONDS {
            DesktopJudge::new(host, path, NOW)
        } else {
            DesktopJudge::with_seconds(host, path, NOW, seconds)
        }
    }

    fn expect(&self, outcome: &str, reason: Option<&str>) {
        let actual = self.judge(SECONDS).judge(&self.row, &[]).unwrap();
        assert_eq!(
            actual,
            (
                Value::from(outcome),
                reason.map_or(Value::Null, Value::from)
            )
        );
    }

    fn check(&self) -> (Check, Answer<Time>) {
        let home = Home::inspection(&self.app.home()).unwrap();
        let notes = Notes::default();
        let desktop = Desktop::new(scope(), home, &self.app.clock).with_notes(&notes);
        let seen = desktop
            .check(&[self.talk.request(NOW)])
            .pop()
            .unwrap()
            .unwrap();
        let began = notes.began(&seen);
        (seen, began)
    }

    fn message(&mut self, words: &str, projected: bool) {
        let start = self.talk.steps.len();
        self.talk.turn(NOW, words, None);
        self.app
            .put_steps(&self.app.steps(&self.talk.id), &self.talk.steps[start..]);
        if projected {
            self.app.put_lines(&self.talk, &self.talk.steps[start..]);
        }
        self.app.put_summary(&self.app.summaries(), &self.talk);
    }
}

#[test]
fn rescan_a_stop_that_still_stands_is_checked_again() {
    let case = Case::new("rescan-current");
    let (seen, began) = case.check();
    assert!(seen.current.holds(|event| *event == seen.stop.event));
    assert!(seen.later.holds(|later| *later == Later::Nothing));
    assert!(began.holds(|at| at.seconds() == EVENING));
    // Who has it is not known here, and a look that sends nothing does not need to.
    assert!(seen.owner.why_unknown().is_some());
    case.expect("rechecked", None);
}

#[test]
fn rescan_person_wrote() {
    let mut case = Case::new("rescan-person");
    case.message("A new task", true);
    case.expect("retired", Some("later_turn_exists"));
}

#[test]
fn rescan_marker_arrived() {
    let mut case = Case::new("rescan-marker");
    case.message(MARK, true);
    case.expect("retired", Some("marker_in_transcript"));
}

#[test]
fn rescan_duplicate_marker() {
    let mut case = Case::new("rescan-duplicate");
    case.message(MARK, true);
    case.message(MARK, true);
    case.expect("unresolved", Some("duplicate_marker"));
}

#[test]
fn rescan_unprojected_message() {
    let mut case = Case::new("rescan-behind");
    case.message(MARK, false);
    case.expect("unresolved", Some("message_not_projected"));
}

#[test]
fn rescan_missing_transcript() {
    let case = Case::new("rescan-missing");
    let path = case.app.transcript(&case.talk.id);
    fs::rename(&path, path.with_extension("missing")).unwrap();
    case.expect("unresolved", Some("transcript_missing"));
}

#[test]
fn rescan_cut_transcript() {
    let case = Case::new("rescan-cut");
    case.app.append(&case.talk.id, b"{\"type\":");
    case.expect("unresolved", Some("projection_stale"));
}

#[test]
fn rescan_large_transcript() {
    let case = Case::new("rescan-large");
    let path = case.app.transcript(&case.talk.id);
    fs::OpenOptions::new()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(antigravity_io::data::transcript::MAX_TRANSCRIPT as u64 + 1)
        .unwrap();
    case.expect("unresolved", Some("too_large"));
}

#[test]
fn rescan_stop_rewound() {
    let case = Case::new("rescan-rewind");
    case.app
        .steps(&case.talk.id)
        .execute("DELETE FROM steps WHERE step_type=17", [])
        .unwrap();
    case.expect("unresolved", Some("stop_step_missing"));
}

#[test]
fn rescan_edited_attempt() {
    let mut case = Case::new("rescan-edit");
    case.talk.steps.truncate(2);
    case.talk.turn(
        EVENING + 120.,
        "An edited task",
        Some(Error::Limit(GEMINI, EVENING + 3600.)),
    );
    let db = case.app.steps(&case.talk.id);
    db.execute("DELETE FROM steps WHERE idx >= 2", []).unwrap();
    case.app.put_steps(&db, &case.talk.steps[2..]);
    drop(db);
    let path = case.app.transcript(&case.talk.id);
    fs::rename(&path, path.with_extension("old")).unwrap();
    case.app.put_lines(&case.talk, &case.talk.steps);
    case.app.put_summary(&case.app.summaries(), &case.talk);
    let (seen, began) = case.check();
    assert!(seen.current.holds(|event| *event == seen.stop.event));
    assert!(began.holds(|at| at.seconds() == EVENING + 120.));
    case.expect("unresolved", Some("latest_turn_changed"));
}

#[test]
fn rescan_another_home_and_keyless() {
    let mut case = Case::new("rescan-home");
    let other = App::new("rescan-other-home");
    case.row.insert(
        "home_key".into(),
        Value::from(antigravity_io::home::key(HomeKind::Record, &other.home()).unwrap()),
    );
    case.expect("unresolved", Some("home_unknown"));
    case.row.insert("home_key".into(), Value::from(""));
    case.expect("unresolved", Some("home_unknown"));
}

#[test]
fn rescan_marker_with_unreadable_list() {
    let mut case = Case::new("rescan-unlisted");
    case.message(MARK, true);
    case.app
        .summaries()
        .execute(
            "ALTER TABLE conversation_summaries RENAME TO unreadable",
            [],
        )
        .unwrap();
    case.expect("retired", Some("marker_in_transcript"));
}

#[test]
fn rescan_when_time_is_over() {
    let case = Case::new("rescan-time");
    let mut judge = case.judge(0.1);
    std::thread::sleep(Duration::from_millis(200));
    for _ in 0..2 {
        assert_eq!(
            judge.judge(&case.row, &[]).unwrap(),
            (Value::from("unresolved"), Value::from("out_of_time"))
        );
    }
}

type Snapshot = BTreeMap<PathBuf, (u64, SystemTime, SystemTime)>;
fn snapshot(root: &Path, out: &mut Snapshot) {
    let meta = fs::metadata(root).unwrap();
    out.insert(
        root.to_owned(),
        (
            meta.len(),
            meta.modified().unwrap(),
            meta.created().unwrap(),
        ),
    );
    if meta.is_dir() {
        for entry in fs::read_dir(root).unwrap() {
            snapshot(&entry.unwrap().path(), out);
        }
    }
}

#[test]
fn rescan_leaves_every_file_and_directory_as_it_was() {
    let mut case = Case::new("rescan-read-only");
    let current = case.row.clone();
    let mut other = Talk::stopped(2);
    other.over["workspace_uris"] = json!("[]");
    case.app.write(&other);
    case.message(MARK, true);
    let mut other_row = current.clone();
    other_row.insert("thread_id".into(), Value::from(other.id.as_str()));
    other_row.insert(
        "turn_id".into(),
        Value::from(event(&other.id, other.stop()).as_str()),
    );
    let root = &case.app.scene.root;
    // Windows can still be publishing directory times from the fixture's closed WAL files.
    // Read a stable baseline before attributing a change to Rescan.
    let mut before = Snapshot::new();
    snapshot(root, &mut before);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(100));
        let mut next = Snapshot::new();
        snapshot(root, &mut next);
        if next == before {
            break;
        }
        before = next;
    }
    let mut judge = case.judge(SECONDS);
    assert_eq!(
        judge.judge(&case.row, &[]).unwrap().0,
        Value::from("retired")
    );
    assert_eq!(
        judge.judge(&other_row, &[]).unwrap().0,
        Value::from("unresolved")
    );
    let mut after = Snapshot::new();
    snapshot(root, &mut after);
    assert_eq!(
        before.keys().collect::<Vec<_>>(),
        after.keys().collect::<Vec<_>>()
    );
    for (path, was) in &before {
        assert_eq!(
            Some(was),
            after.get(path),
            "{}",
            path.strip_prefix(root).unwrap().display()
        );
    }
}

#[test]
fn rescan_list_behind_without_new_work() {
    let case = Case::new("rescan-list-behind");
    case.app
        .summaries()
        .execute(
            "UPDATE conversation_summaries SET last_user_input_step_index=0",
            [],
        )
        .unwrap();
    case.expect("unresolved", Some("projection_stale"));
}

#[test]
fn rescan_unreadable_transcript() {
    let case = Case::new("rescan-unreadable");
    let path = case.app.transcript(&case.talk.id);
    fs::rename(&path, path.with_extension("old")).unwrap();
    fs::create_dir(path).unwrap();
    case.expect("unresolved", Some("unreadable"));
}

#[test]
fn rescan_fault_does_not_hide_another_conversation() {
    let mut case = Case::new("rescan-independent");
    case.message(MARK, true);
    let mut unreadable = case.row.clone();
    let other = id(2);
    unreadable.insert("thread_id".into(), Value::from(other.as_str()));
    unreadable.insert("turn_id".into(), Value::from(event(&other, 3).as_str()));
    fs::write(case.app.database(&other), b"not a database").unwrap();
    let mut judge = case.judge(SECONDS);
    assert_eq!(
        judge.judge(&unreadable, &[]).unwrap(),
        (Value::from("unresolved"), Value::from("unreadable"))
    );
    assert_eq!(
        judge.judge(&case.row, &[]).unwrap(),
        (Value::from("retired"), Value::from("marker_in_transcript"))
    );
}

#[test]
fn rescan_missing_steps_database() {
    let case = Case::new("rescan-no-db");
    let path = case.app.database(&case.talk.id);
    fs::rename(&path, path.with_extension("old")).unwrap();
    case.expect("unresolved", Some("stop_step_missing"));
}

#[test]
fn rescan_another_records_marker_is_not_this_records_delivery() {
    let mut case = Case::new("rescan-kin");
    case.message(MARK, true);
    let kin = case.row.clone();
    case.row.insert(
        "marker".into(),
        Value::from("[antigravity-auto-resume:1111111111111111]"),
    );
    let actual = case.judge(SECONDS).judge(&case.row, &[kin]).unwrap();
    assert_eq!(
        actual,
        (
            Value::from("unresolved"),
            Value::from("later_user_unproven")
        )
    );
}

#[test]
fn rescan_steps_metadata_without_payload() {
    let mut case = Case::new("rescan-metadata");
    case.message(MARK, true);
    case.app
        .steps(&case.talk.id)
        .execute("ALTER TABLE steps DROP COLUMN step_payload", [])
        .unwrap();
    case.expect("retired", Some("marker_in_transcript"));
}

#[test]
fn rescan_unknown_steps_metadata() {
    let mut case = Case::new("rescan-metadata-shape");
    case.message(MARK, true);
    case.app
        .steps(&case.talk.id)
        .execute("ALTER TABLE steps DROP COLUMN has_subtrajectory", [])
        .unwrap();
    case.expect("unresolved", Some("unreadable"));
}

#[test]
fn rescan_steps_table_missing_is_unreadable() {
    let case = Case::new("rescan-missing-table");
    case.app
        .steps(&case.talk.id)
        .execute("ALTER TABLE steps RENAME TO old_steps", [])
        .unwrap();
    case.expect("unresolved", Some("unreadable"));
}
