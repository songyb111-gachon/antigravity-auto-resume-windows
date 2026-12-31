//! Start with real engine ticks across a change of default home.
use super::twin_machine::{self, Knobs, Recording};
use super::world::{BASE, World};
use car_store::{Options, Store};
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Plain;
impl car_store::session::Links for Plain {
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}

// Begin with a real additional-home record. Promote its folder to the
// default and back, so even a watcher that keeps single-home state at 5
// must preserve the original folder when its role changes.
fn additional(w: &mut World) {
    w.engine.home_key = "a".repeat(64);
    w.engine.default_home_key = "b".repeat(64);
}

fn change_role(w: &mut World) {
    w.engine.home_key.clear();
    w.engine.default_home_key = "a".repeat(64);
    w.tick(1.);
    w.engine.default_home_key = "b".repeat(64);
    w.tick(1.);
    assert_eq!(w.store.schema_version().unwrap(), 6);
}

fn switched(name: &str) -> World {
    let mut w = World::new(name, &|_, _, _| Arc::new(car_policy::plug::Guarded::null()));
    additional(&mut w);
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, BASE, BASE + 7200.));
    w.tick(1.);
    assert_eq!(w.state(&thread).0, "waiting_reset");
    change_role(&mut w);
    w
}

fn installation(w: &World, name: &str) -> PathBuf {
    let root = w.store.state_dir.parent().unwrap().join(name);
    let app = root.join("app/.codex-plugin");
    fs::create_dir_all(&app).unwrap();
    fs::write(app.join("plugin.json"), r#"{"version":"9.0.0"}"#).unwrap();
    let dir = root.join("config");
    fs::create_dir(&dir).unwrap();
    let db = dir.join("state.sqlite");
    fs::copy(&w.store.path, &db).unwrap();
    record_pick(&dir);
    dir
}

fn record_pick(dir: &Path) {
    let root = dir.parent().unwrap();
    let bytes = fs::read(dir.join("state.sqlite")).unwrap();
    let change = u32::from_be_bytes(bytes[24..28].try_into().unwrap()) + 1;
    let record =
        format!(r#"{{"installed":"9.0.0","stopped":true,"before":[],"form":6,"change":{change}}}"#);
    fs::write(root.join(".codex-auto-resume-pick.json"), record).unwrap();
}

fn sign_in(dir: &Path) -> car_store::Result<Store> {
    let mut options = Options::new(Arc::new(Plain));
    options.migrate = true;
    Store::open_with(dir, options)
}

#[test]
fn form_six_at_sign_in() {
    let _guard = private();
    let w = switched("six-sign-in");
    let dir = installation(&w, "recover");
    car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
    assert_eq!(sign_in(&dir).unwrap().schema_version().unwrap(), 6);
    assert_eq!(sign_in(&dir).unwrap().schema_version().unwrap(), 6);
}

fn script(dir: &Path, mode: &str) {
    let output = std::process::Command::new("powershell.exe")
        .creation_flags(0x08000000)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
            "tests/handover/forms.ps1",
        ])
        .arg(dir)
        .arg(mode)
        .env("STOP_CLI", env!("CARGO_BIN_EXE_car-core-world"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{mode}: {} {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn form_six_after_failure_restart_and_keep_data() {
    let _guard = private();
    let w = switched("six-setup");
    for mode in ["failure", "restart", "installer"] {
        let dir = installation(&w, mode);
        car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
        script(&dir, mode);
        assert_eq!(
            Store::open(&dir, Arc::new(Plain))
                .unwrap()
                .schema_version()
                .unwrap(),
            6
        );
    }
}

fn private() -> std::sync::MutexGuard<'static, ()> {
    let guard = twin_machine::ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    twin_machine::guards("setup-forms");
    guard
}

fn command(dir: &Path, words: &[&str]) -> (i32, String) {
    let home = dir.parent().unwrap();
    let machine = twin_machine::machine(
        Knobs::new(),
        Recording::new(),
        car_watcher::api::null,
        &[
            (car_bin::setup::ENV_RUNTIME_HOME, &home.to_string_lossy()),
            (car_platform::addremove::KEEP_ENTRY_ENV, "1"),
            (car_bin::setup::ENV_ENGLISH, "1"),
        ],
    );
    let args: Vec<_> = words.iter().map(|word| word.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut io = car_bin::cli::Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    let code = car_bin::roles::dispatch(&machine, &[], &args, &mut io, &mut std::io::empty());
    out.extend(err);
    (code, String::from_utf8_lossy(&out).into_owned())
}

const MARKER: &str = ".owned-by-codex-auto-resume";

fn purge(w: &World, name: &str, personal: Option<&str>) {
    let dir = installation(w, name);
    let root = dir.parent().unwrap();
    fs::write(root.join(MARKER), "").unwrap();
    fs::write(dir.join(MARKER), "").unwrap();
    if let Some(folder) = personal {
        let keep = root.join(folder);
        fs::create_dir_all(&keep).unwrap();
        fs::write(keep.join(MARKER), "").unwrap();
        fs::write(keep.join("personal.txt"), "mine").unwrap();
    } else {
        car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
    }
    // The proof beside personal files need never be deleted, even temporarily.
    let held = personal.map(|folder| {
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(root.join(folder).join(MARKER))
            .unwrap()
    });
    let result = command(&dir, &["uninstall", "--purge"]);
    drop(held);
    assert_eq!(result.0, 0, "{result:?}");
    // The archive removes the program and the root proof last.
    fs::remove_dir_all(root.join("app")).unwrap();
    fs::remove_file(root.join(MARKER)).unwrap();
    if let Some(folder) = personal {
        assert_eq!(
            fs::read_to_string(root.join(folder).join("personal.txt")).unwrap(),
            "mine"
        );
    } else {
        assert!(!dir.exists(), "{result:?}");
    }
    let result = command(&dir, &["claim-home"]);
    assert_eq!(result.0, 0, "{result:?}");
    assert_eq!(command(&dir, &["disable"]).0, 0);
}

#[test]
fn purge_of_form_six_allows_reinstall() {
    let _guard = private();
    purge(&switched("purge-six"), "backup", None);
}

#[test]
fn purge_leaves_personal_files_without_refusing_reinstall() {
    let _guard = private();
    let w = switched("purge-own");
    for folder in ["config", "logs"] {
        purge(&w, folder, Some(folder));
    }
}

fn to_five(dir: &Path) {
    fs::write(dir.parent().unwrap().join(MARKER), "").unwrap();
    let result = command(dir, &["prepare-change", "schema5"]);
    assert_eq!(result.0, 0, "{result:?}");
    assert!(
        result.1.contains("downgrade: converted 1 0 0 0 0"),
        "{result:?}"
    );
    // Only the old reader can use the reduced database without recovery.
    // Check it in isolation from the outgoing program's installation record.
    assert!(Store::open(dir, Arc::new(Plain)).is_err());
    let isolated = dir.join("reader");
    fs::create_dir(&isolated).unwrap();
    fs::copy(dir.join("state.sqlite"), isolated.join("state.sqlite")).unwrap();
    let store = Store::open(&isolated, Arc::new(Plain)).unwrap();
    assert_eq!(store.schema_version().unwrap(), 5);
    assert_eq!(store.all_records().unwrap().len(), 1);
}

#[test]
fn form_six_to_five_preserves_rows_and_recovers_on_sign_in() {
    let _guard = private();
    let w = switched("older-five");
    let dir = installation(&w, "older");
    to_five(&dir);
    assert_eq!(sign_in(&dir).unwrap().schema_version().unwrap(), 6);
}

#[test]
fn offers_before_the_mark_require_conversion_of_six() {
    let _guard = private();
    let w = switched("six-offer");
    script(&installation(&w, "offers"), "offers");
}

fn direct(dir: &Path) -> (i32, String) {
    command(dir, &["downgrade-state", "--to", "3", "--stop-watcher"])
}

#[test]
fn direct_six_checks_receipts() {
    let _guard = private();
    let w = switched("six-receipts");
    let dir = installation(&w, "receipts");
    fs::create_dir(dir.join(car_store::schedule::USAGE_CHECKS)).unwrap();
    let unreadable = dir.join("usage-answers.sqlite");
    fs::write(&unreadable, "broken").unwrap();
    let answer = direct(&dir);
    assert_eq!(answer.0, 1, "{answer:?}");
    assert!(answer.1.contains("downgrade: failed"));
    fs::remove_file(unreadable).unwrap();
    let answer = direct(&dir);
    assert_eq!(answer.0, 0, "{answer:?}");
}

#[test]
fn direct_six_checks_the_default_queue_even_without_codex() {
    let _guard = private();
    let mut w = switched("six-live");
    let now = w.clock.now();
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, now, now + 60.));
    w.tick(1.);
    w.sim
        .outcome
        .store(super::world::QUEUED, std::sync::atomic::Ordering::SeqCst);
    w.tick(130.);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert!(car_scheduler::watch::fingerprinted(&row), "{row:?}");
    let dir = installation(&w, "outgoing");
    let answer = direct(&dir);
    assert_eq!(answer.0, 1, "{answer:?}");
    assert_eq!(sign_in(&dir).unwrap().schema_version().unwrap(), 6);
}

#[test]
fn handover_retains_a_route_from_both_readers_to_three() {
    let _guard = private();
    let w = switched("six-two-steps");
    for version in ["0.6.28", "0.6.29-beta.4"] {
        let dir = installation(&w, version);
        let record = dir.parent().unwrap().join(".codex-auto-resume-pick.json");
        fs::remove_file(&record).unwrap();
        script(&dir, version);
        assert!(record.is_file());
        to_five(&dir);
        fs::remove_file(&record).unwrap();
        // Both released converters require 3..=5. Exercise the second
        // conversion with their input, without starting another release.
        car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
        let db = car_store::session::connect(&dir.join("state.sqlite")).unwrap();
        assert_eq!(
            db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            3
        );
    }
}

#[test]
fn only_live_additional_home_claims_block_conversion() {
    let _guard = private();
    let mut w = World::new("six-expired", &|_, _, _| {
        Arc::new(car_policy::plug::Guarded::null())
    });
    additional(&mut w);
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, BASE, BASE + 60.));
    w.tick(1.);
    w.sim
        .outcome
        .store(super::world::UNKNOWN, std::sync::atomic::Ordering::SeqCst);
    w.tick(130.);
    assert_eq!(w.state(&thread).0, "submission_unknown");
    change_role(&mut w);
    let row = w.store.get(&w.record(&thread)).unwrap().unwrap();
    assert_eq!(
        row["home_key"],
        car_machine::json::Value::from("a".repeat(64))
    );
    assert_eq!(row["queue_id"], car_machine::json::Value::Null);
    let window = car_engine::Options::default().unknown_reconcile_window_seconds;
    for target in [3, 4] {
        let dir = installation(&w, &format!("expire-{target}"));
        let convert = |now| car_store::downgrade::downgrade_state_at(&dir, target, now, &Plain);
        assert!(convert(BASE + 131. + window).is_err());
        let expired = installation(&w, &format!("aged-{target}"));
        let report = car_store::downgrade::downgrade_state_at(
            &expired,
            target,
            BASE + 132. + window,
            &Plain,
        )
        .unwrap();
        assert_eq!(report["made_final"], car_machine::json::Value::from(1_i64));
        let db = car_store::session::connect(&expired.join("state.sqlite")).unwrap();
        let state: String = db
            .query_row("SELECT state FROM interruptions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(state, "outcome_unverified");
    }
}

fn held_file(backup: bool) {
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = private();
    let w = switched(if backup { "six-held" } else { "log-held" });
    let dir = installation(&w, "held");
    let root = dir.parent().unwrap();
    fs::write(root.join(MARKER), "").unwrap();
    fs::write(dir.join(MARKER), "").unwrap();
    let file = if backup {
        car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
        fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("state.v6-backup-")
            })
            .unwrap()
            .path()
    } else {
        let logs = root.join("logs");
        fs::create_dir(&logs).unwrap();
        fs::write(logs.join(MARKER), "").unwrap();
        fs::write(logs.join("launcher.log"), "busy").unwrap();
        logs.join("launcher.log")
    };
    let hold = fs::File::options()
        .read(true)
        .share_mode(3)
        .open(&file)
        .unwrap();
    let purge = ["uninstall", "--purge"];
    let result = command(&dir, &purge);
    assert_eq!(result.0, 1, "{result:?}");
    assert!(
        result
            .1
            .contains("The installed runtime was kept so this uninstall can be retried.")
    );
    assert!(file.exists() && file.parent().unwrap().join(MARKER).exists());
    std::thread::sleep(std::time::Duration::from_secs(1));
    drop(hold);
    assert_eq!(command(&dir, &purge).0, 0);
    assert!(!file.exists());
}

#[test]
fn held_launcher_log_does_not_complete_a_purge() {
    held_file(false);
}

#[test]
fn held_backup_does_not_complete_a_purge() {
    held_file(true);
}

#[test]
fn archive_retry_catches_the_earlier_cores_held_files() {
    let _guard = private();
    let w = switched("old-held");
    let dir = installation(&w, "held");
    car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
    script(&dir, "purge");
}

#[test]
fn failed_upgrade_does_not_put_a_schema_five_reader_over_six() {
    let _guard = private();
    let w = switched("six-put-back");
    let dir = installation(&w, "putback");
    script(&dir, "putback");
}

#[test]
fn an_unmarked_copy_cannot_replace_the_reduced_database() {
    let _guard = private();
    let w = switched("six-marker");
    let dir = installation(&w, "marker");
    car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
    let copy = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .find(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("state.v6-backup-")
        })
        .unwrap()
        .path();
    let live = dir.join("state.sqlite");
    let before = fs::read(&live).unwrap();
    car_store::session::connect(&copy)
        .unwrap()
        .execute_batch("PRAGMA application_id=0")
        .unwrap();
    assert!(sign_in(&dir).is_err());
    script(&dir, "bad-restart");
    script(&dir, "bad-installer");
    assert_eq!(fs::read(&live).unwrap(), before);
}

#[test]
fn a_held_record_cannot_turn_the_conversion_into_a_live_state() {
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = private();
    let w = switched("six-held");
    let dir = installation(&w, "record");
    to_five(&dir);
    let record = dir.parent().unwrap().join(".codex-auto-resume-pick.json");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(record)
        .unwrap();
    assert!(sign_in(&dir).is_err());
    drop(held);
    assert_eq!(sign_in(&dir).unwrap().schema_version().unwrap(), 6);
}

#[test]
fn a_lost_conversion_reply_still_puts_back_the_original() {
    let _guard = private();
    let w = switched("six-reply");
    let dir = installation(&w, "reply");
    car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
    script(&dir, "lost-reply");
}

#[test]
fn the_earlier_reader_check_accepts_synced_data_folders() {
    let _guard = private();
    let w = switched("six-cloud");
    script(&installation(&w, "cloud"), "placeholder");
}

#[test]
fn an_archive_purge_keeps_proof_when_the_installed_core_removes_it() {
    let _guard = private();
    let w = switched("six-previous");
    let dir = installation(&w, "previous");
    car_store::downgrade::downgrade_state(&dir, 3, &Plain).unwrap();
    script(&dir, "previous-core");
}

fn queued_five(name: &str) -> World {
    let mut w = World::new(name, &|_, _, _| Arc::new(car_policy::plug::Guarded::null()));
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, BASE, BASE + 60.));
    w.tick(1.);
    w.sim
        .outcome
        .store(super::world::QUEUED, std::sync::atomic::Ordering::SeqCst);
    w.tick(130.);
    assert_eq!(w.state(&thread).0, "queued");
    assert_eq!(w.store.schema_version().unwrap(), 5);
    w
}

#[test]
fn both_older_readers_respect_a_stop_on_an_inherited_queue_item() {
    let _guard = private();
    let w = queued_five("held-legacy");
    for observe in [false, true] {
        let dir = installation(&w, if observe { "observe" } else { "pause" });
        let root = dir.parent().unwrap();
        fs::remove_file(root.join(".codex-auto-resume-pick.json")).unwrap();
        fs::write(root.join(MARKER), "").unwrap();
        car_store::session::connect(&dir.join("state.sqlite"))
            .unwrap()
            .execute_batch("UPDATE interruptions SET gate_eval=NULL")
            .unwrap();
        assert_eq!(command(&dir, &["prepare-change", "older"]).0, 0);
        let store = Store::open(&dir, Arc::new(Plain)).unwrap();
        if observe {
            store.set_observe_only(true).unwrap();
            store.set_observe_only(false).unwrap();
        } else {
            store.set_enabled(false, BASE + 150.).unwrap();
            store.set_enabled(true, BASE + 151.).unwrap();
        }
        drop(store);
        for reader in ["older", "stops", "edition-stops"] {
            let answer = command(&dir, &["prepare-change", reader]);
            assert_eq!(answer.0, 1, "{reader} {answer:?}");
        }
    }
}

#[test]
fn beta_four_also_checks_stops_on_five() {
    let _guard = private();
    let w = queued_five("held-beta");
    let dir = installation(&w, "beta");
    fs::remove_file(dir.parent().unwrap().join(".codex-auto-resume-pick.json")).unwrap();
    script(&dir, "0.6.29-beta.4");
    fs::write(dir.parent().unwrap().join(MARKER), "").unwrap();
    // Beta four already knows ordinary receipts. Only the remembered
    // pause requires reconciliation, impossible with no Codex here.
    for mode in ["stops", "edition-stops"] {
        assert_eq!(command(&dir, &["prepare-change", mode]).0, 0);
    }
    let store = Store::open(&dir, Arc::new(Plain)).unwrap();
    store.set_enabled(false, BASE + 150.).unwrap();
    store.set_enabled(true, BASE + 151.).unwrap();
    drop(store);
    for mode in ["stops", "edition-stops"] {
        assert_eq!(command(&dir, &["prepare-change", mode]).0, 1);
    }
}

#[test]
fn one_home_can_go_back_with_its_wait_unchanged_and_no_codex() {
    let _guard = private();
    let mut w = World::new("one-wait", &|_, _, _| {
        Arc::new(car_policy::plug::Guarded::null())
    });
    let thread = w.new_conversation();
    w.codex(|home| home.fail_usage(&thread, BASE, BASE + 7200.));
    w.tick(1.);
    assert_eq!(w.state(&thread).0, "waiting_reset");
    assert_eq!(w.store.schema_version().unwrap(), 5);
    let dir = installation(&w, "one");
    let root = dir.parent().unwrap();
    fs::remove_file(root.join(".codex-auto-resume-pick.json")).unwrap();
    fs::write(root.join(MARKER), "").unwrap();
    let db = dir.join("state.sqlite");
    let original = fs::read(&db).unwrap();
    for mode in ["stops", "older"] {
        assert_eq!(command(&dir, &["prepare-change", mode]).0, 0);
        assert_eq!(fs::read(&db).unwrap(), original);
    }
}

#[test]
fn pause_after_conversion_survives_sign_in_and_repair() {
    let _guard = private();
    let w = switched("pause-pick");
    let dir = installation(&w, "interrupted");
    to_five(&dir);
    let paused = command(
        &dir,
        &["--home", dir.parent().unwrap().to_str().unwrap(), "disable"],
    );
    assert_eq!(paused.0, 0, "{paused:?}");
    for repair in [false, true] {
        if repair {
            script(&dir, "installer");
        }
        let store = sign_in(&dir).unwrap();
        assert_eq!(store.schema_version().unwrap(), 6);
        assert!(!car_machine::pyval::truthy(
            &store.settings().unwrap()["enabled"]
        ));
        assert_eq!(store.all_records().unwrap().len(), 1);
    }
}

#[path = "roles.rs"]
mod roles;

#[test]
fn bootstrap_stop_republishes_the_start_before_replacement() {
    let _guard = private();
    let w = queued_five("owed-stop");
    for mode in ["stop-cut", "stop-timeout", "stop-person", "stop-success"] {
        let dir = installation(&w, mode);
        let root = dir.parent().unwrap();
        fs::remove_file(root.join(".codex-auto-resume-pick.json")).unwrap();
        fs::write(root.join(MARKER), "").unwrap();
        script(&dir, mode);
    }
}
