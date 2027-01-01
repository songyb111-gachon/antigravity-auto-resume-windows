//! One Python process restores the homes, records 0.1.4's answers and waits for
//! the Rust handles to close before opening the very same files again.
use crate::evening::{NoLinks, Paths, text};
use crate::world::Scene;
use car_machine::json::{self, Map, Value};
use car_policy::settings::{self, managed, notice_kinds};
use car_store::claims::{Claim, Correlate};
use car_store::records::{Register, Update};
use car_store::{Options, Row, Store};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

const NOW: f64 = 1_767_000_400.;
const TAGS: [&str; 5] = ["v0.1.0", "v0.1.1", "v0.1.2", "v0.1.3", "v0.1.4"];

struct Reference(std::process::Child);

impl Drop for Reference {
    fn drop(&mut self) {
        if let Ok(None) = self.0.try_wait() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn reference(root: &Path) -> Reference {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = here.ancestors().nth(3).unwrap();
    let mut cmd = Command::new(include!("../../../python.in"));
    for name in [
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "TMP",
        "TEMP",
    ] {
        cmd.env(name, root);
    }
    let sources = std::env::join_paths([repo.join("src"), repo.join("advanced/src")]).unwrap();
    cmd.arg("-B")
        .arg(here.join("golden/export_state.py"))
        .arg(root)
        .env("PYTHONUTF8", "1")
        .env_remove("PYTHONOPTIMIZE")
        .env("PYTHONPATH", sources)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = Reference(cmd.spawn().unwrap());
    let mut line = String::new();
    BufReader::new(child.0.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert_eq!(line.trim(), "ready");
    child
}

fn read(path: &Path) -> Map {
    json::from_slice(&fs::read(path).unwrap())
        .unwrap()
        .into_object()
        .unwrap()
}

fn open(dir: &Path) -> Store {
    let options = Options {
        migrate: true,
        check: true,
        clock: Box::new(|| NOW),
        links: Arc::new(NoLinks),
    };
    let store = Store::open_with(dir, options).unwrap();
    assert_eq!(store.migrated_from, None);
    assert_eq!(store.schema_version().unwrap(), 6);
    store
}

fn compare(store: &Store, golden: &Map) {
    let records = store.all_records().unwrap();
    let connection = rusqlite::Connection::open(&store.path).unwrap();
    let notices = car_store::value::rows(&connection, "SELECT * FROM notices", &[])
        .unwrap()
        .into_iter()
        .map(|r| car_store::validate::validated_notice(r).unwrap())
        .collect();
    for (name, actual) in [
        ("records", records),
        ("visible", store.history(false, 500).unwrap()),
        ("history", store.history(true, 500).unwrap()),
        ("events", store.events(None, None, 500).unwrap()),
        ("notices", notices),
    ] {
        let Value::Array(expected) = &golden[name] else {
            panic!("{name}")
        };
        assert_eq!(actual.len(), expected.len(), "{name}");
        for (row, want) in actual.into_iter().zip(expected) {
            if name == "records" {
                let id = text(&row, "interruption_id");
                let thread = text(&row, "thread_id");
                assert_eq!(store.get(&id).unwrap().as_ref(), Some(&row));
                let Value::Object(claims) = &golden["claims"] else {
                    panic!()
                };
                assert_eq!(
                    claims[thread.as_str()],
                    Value::Array(vec![
                        Value::Array(store.recent_claims(&thread, 0.).unwrap()),
                        car_store::value::int(store.recent_claim_count(&thread, 0.).unwrap()),
                        Value::Bool(store.thread_enabled(&thread).unwrap()),
                    ]),
                    "{id}"
                );
            }
            assert_eq!(&Value::Object(row), want, "{name}");
        }
    }
    assert_eq!(
        Value::Object(store.usage_checks_asked(NOW).unwrap()),
        golden["usage"]
    );
    assert_eq!(Value::Object(store.settings().unwrap()), golden["settings"]);
    assert_eq!(
        Value::Object(store.thread_tiers().unwrap()),
        golden["tiers"]
    );
    assert_eq!(
        Value::Array(store.disabled_threads().unwrap()),
        golden["disabled"]
    );
    let status = store
        .watcher_status()
        .unwrap()
        .map_or(Value::Null, Value::Object);
    assert_eq!(status, golden["watcher"]);
}

// Compare the actual maps before considering the hidden start switch, which the
// core keeps under the app's name, and the five historical keys. The Python
// reread after saving is an unfiltered comparison.
fn compare_settings(values: &Map, expected: &Value) {
    let mut got = values.clone();
    let mut want = expected.clone().into_object().unwrap();
    let start = got.shift_remove("start_with_app").unwrap();
    assert_eq!(got.insert("start_with_codex".into(), start), None);
    for name in [
        "codex_exe",
        "custom_message_network_transient",
        "custom_message_stream_interrupted",
        "recover_network_transient",
        "recover_stream_interrupted",
    ] {
        if !got.contains_key(name) {
            let default = if name.starts_with("recover_") {
                Value::Bool(true)
            } else {
                Value::Null
            };
            assert_eq!(want.shift_remove(name), Some(default), "{name}");
        }
    }
    assert_eq!(got, want);
}

fn preferences(path: &Path, golden: &Map) -> Map {
    let before = fs::read(path).unwrap();
    let values = settings::read(&Paths, path).unwrap();
    compare_settings(&values, &golden["values"]);
    let policy = managed::parse(&json::from_str(
        r#"[{"DisableStatusFile":[1,4],"MaxRecoveryAttempts":[2,4]},{"ForceObserveOnly":[1,4]}]"#,
    ).unwrap());
    compare_settings(&managed::clamp(&values, &policy), &golden["managed"]);
    assert_eq!(
        Value::Array(policy.codes().into_iter().map(Value::from).collect()),
        golden["codes"]
    );
    let Value::Object(stays) = &golden["stays"] else {
        panic!()
    };
    let all = Value::Object(values.clone());
    for (event, expected) in stays {
        assert_eq!(
            Value::Bool(notice_kinds::stays(event.as_str().unwrap(), &all)),
            *expected
        );
    }
    assert_eq!(fs::read(path).unwrap(), before);
    values
}

fn rollback(store: &Store, root: &Path) {
    let stops: Vec<Row> = json::from_slice(&fs::read(root.join("stops.json")).unwrap())
        .unwrap()
        .into_array()
        .unwrap()
        .into_iter()
        .map(|v| v.into_object().unwrap())
        .collect();
    for (i, stop) in stops.iter().enumerate() {
        let mut options = Register::default();
        if i == 0 {
            options.pools = ["gemini".into(), "gemini".into()];
        }
        assert!(store.register(stop, NOW + 3., &options).unwrap());
    }
    let id = text(&stops[0], "interruption_id");
    assert!(store.reserve(&id, NOW + 100., &Claim::default()).unwrap());
    let delivery = Correlate {
        status: Value::from("inProgress"),
        ..Default::default()
    };
    assert!(
        store
            .correlate(
                &id,
                "33333333-3333-4333-8333-000000000091",
                NOW + 110.,
                &delivery
            )
            .unwrap()
    );
    for (time, changes) in [
        (
            120.,
            r#"{"state":"turn_completed","recovery_turn_status":"completed"}"#,
        ),
        (130., r#"{"state":"recovered","outcome_at":1767000530.0}"#),
    ] {
        let changes = json::from_str(changes).unwrap().into_object().unwrap();
        store
            .update(
                &id,
                &changes,
                &Update {
                    at: Some(NOW + time),
                    ..Default::default()
                },
            )
            .unwrap();
    }
    store.set_enabled(false, NOW + 140.).unwrap();
    assert_eq!(store.settings().unwrap()["enabled"], Value::Bool(false));
    store.set_enabled(true, NOW + 150.).unwrap();
    store.hide_history(NOW + 160., "gui").unwrap();
    let cancel = text(&stops[1], "interruption_id");
    store
        .cancel_interruption(&cancel, NOW + 170., "gui")
        .unwrap()
        .unwrap();
    let recovered = store.get(&id).unwrap().unwrap();
    assert_eq!(recovered["history_hidden_at"], Value::Float(NOW + 160.));
    assert_eq!(text(&recovered, "state"), "recovered");
    let thread = text(&stops[0], "thread_id");
    assert!(
        store
            .raise_notice(&id, &thread, "terminal_auth", NOW + 180.)
            .unwrap()
    );
    assert!(
        !store
            .raise_notice(&id, &thread, "terminal_auth", NOW + 181.)
            .unwrap()
    );
}

fn folders(root: &Path) -> Vec<PathBuf> {
    let mut names = vec![];
    for file in fs::read_dir(root).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            names.extend(folders(&path));
            names.push(path);
        }
    }
    names.sort();
    names
}

#[test]
fn state_across_releases() {
    let scene = Scene::new("state");
    let root = &scene.root;
    let mut python = reference(root);
    let mut saved = Vec::new();
    for tag in TAGS {
        let home = root.join(tag);
        let dir = home.join("config");
        let before = folders(&home);
        let advanced = dir.join("advanced/advanced.sqlite");
        let bytes = (tag >= "v0.1.2").then(|| fs::read(&advanced).unwrap());
        compare(&open(&dir), &read(&root.join(format!("{tag}.json"))));
        let path = dir.join("settings.json");
        let mut values = preferences(&path, &read(&root.join(format!("{tag}-settings.json"))));
        let edited = preferences(
            &root.join(format!("{tag}-edited.json")),
            &read(&root.join(format!("{tag}-notices.json"))),
        );
        let mut expected = values.clone();
        expected.insert(
            "notices_stay".into(),
            json::from_str(r#"["failed","needs_you"]"#).unwrap(),
        );
        assert_eq!(edited, expected);
        let new = Value::Bool(values["reduce_motion"] == Value::Bool(false));
        values.insert("reduce_motion".into(), new.clone());
        let mut change = Map::new();
        change.insert("reduce_motion".into(), new);
        assert_eq!(
            settings::update(&Paths, &path, &Value::Object(change)).unwrap(),
            values
        );
        saved.push((tag, values));
        assert_eq!(folders(&home), before);
        if let Some(before) = bytes {
            assert!(
                fs::read(advanced).unwrap() == before,
                "{tag} advanced store changed"
            );
        } else {
            assert!(!advanced.try_exists().unwrap());
        }
    }
    let dir = root.join("rust/config");
    let advanced = dir.join("advanced/advanced.sqlite");
    let before = fs::read(&advanced).unwrap();
    rollback(&open(&dir), root);
    assert!(fs::read(&advanced).unwrap() == before);
    writeln!(python.0.stdin.take().unwrap(), "closed").unwrap();
    assert!(python.0.wait().unwrap().success());
    compare(&open(&dir), &read(&root.join("rollback.json")));
    for (tag, values) in saved {
        let golden = read(&root.join(format!("{tag}-saved.json")));
        compare_settings(&values, &golden["values"]);
    }
}

#[test]
fn damaged_display_settings_use_defaults() {
    let scene = Scene::new("damaged");
    let path = scene.root.join("settings.json");
    fs::write(&path, b"{").unwrap();
    assert_eq!(settings::load(&Paths, &path).unwrap(), settings::defaults());
    assert_eq!(fs::read(path).unwrap(), b"{");
}

/// As in Python (`settings.coerce`): what no version wrote is not carried on. A newer version's file is refused before.
#[test]
fn edit_drops_what_no_version_wrote() {
    let scene = Scene::new("unknown");
    let path = scene.root.join("settings.json");
    fs::write(&path, br#"{"config_version":2,"future":{"enabled":false}}"#).unwrap();
    settings::update(
        &Paths,
        &path,
        &json::from_str(r#"{"reduce_motion":true}"#).unwrap(),
    )
    .unwrap();
    let saved = read(&path);
    assert_eq!(saved.get("future"), None);
    assert_eq!(saved.get("reduce_motion"), Some(&Value::Bool(true)));
}

/// The core adds its table of open reservations and nothing else. `state_across_releases` has 0.1.4 open such a file again.
#[test]
fn opening_adds_one_table() {
    let scene = Scene::new("schema");
    let dump = include_str!("../../../../fixtures/published/v0.1.4/home-config/state.sql");
    let file = scene.root.join("state.sqlite");
    let db = rusqlite::Connection::open(&file).unwrap();
    db.execute_batch(&dump.replace("-- PRAGMA ", "PRAGMA "))
        .unwrap();
    let schema = |db: &rusqlite::Connection| {
        car_store::value::rows(db, "SELECT name FROM sqlite_master ORDER BY name", &[]).unwrap()
    };
    let before = schema(&db);
    drop(db);
    drop(open(&scene.root));
    let mut after = schema(&rusqlite::Connection::open(file).unwrap());
    let added = after
        .extract_if(.., |row| !before.contains(row))
        .collect::<Vec<_>>();
    assert_eq!(after, before);
    assert_eq!(added.len(), 1);
    assert_eq!(text(&added[0], "name"), "sqlite5_one_open_reservation");
}

#[test]
fn edit_keeps_014_recovery_choices() {
    let scene = Scene::new("historical");
    let path = scene.root.join("settings.json");
    let raw = br#"{"config_version":2,"recover_network_transient":false,"recover_stream_interrupted":false,
        "custom_message_network_transient":"Check first","custom_message_stream_interrupted":"Check again"}"#;
    fs::write(&path, raw).unwrap();
    let old = read(&path);
    settings::update(
        &Paths,
        &path,
        &json::from_str(r#"{"reduce_motion":true}"#).unwrap(),
    )
    .unwrap();
    let saved = read(&path);
    for (key, value) in old {
        assert_eq!(saved.get(&key), Some(&value), "{key:?}");
    }
}

/// The switches of the two kinds Antigravity never names stay in the file as they are, and nothing asks for them
/// (`reasons.UNTOLD`): every kind a stop can have is one the settings offer.
#[test]
fn no_stop_is_of_a_kind_without_a_switch() {
    use app_antigravity::errors::Category::{RateLimitTransient, Server5xx, Timeout, UsageLimit};
    let offered = settings::products::THIS.recovery;
    let named = [UsageLimit, Server5xx, Timeout, RateLimitTransient].map(|kind| {
        assert!(kind.recoverable());
        kind.as_str()
    });
    assert_eq!(offered, named);
}
