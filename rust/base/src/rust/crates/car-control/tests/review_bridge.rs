//! Review of the quiet bridge commands (seat review6b, outputs/plans/v0627-rust/REVIEW-bridge.md): what the
//! differential harness cannot reach, held to the reference's rule as its source states it. Both tests FAIL today.
//!
//! * R-B1 (D15): `controlcli.serve` answers any exception of a command with the generic refusal and reads the next
//!   line (controlcli.py:607-611, and `dispatch`'s own `except Exception`, :550-553). car-control's `serve` has no
//!   unwind boundary, so a panic anywhere under a command - a Windows call, a dependency's `expect` - ends the
//!   long-lived bridge and the window is left with a dead pipe.
//! * R-N (seen cache): `_seen_file` re-reads the failure-seen file whenever its (st_ino, st_mtime_ns, st_size)
//!   changes (control/seen.py:90); car-control's stamp leaves the file's identity out (seen.rs:178), so a file
//!   replaced by another of the same size and modification time is not read again by a long-lived bridge.

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use car_control::Control;
use car_control::host::{Boot, Host, Probe, SystemHost};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

/// A host over a scratch folder: nothing of this machine's installation, Codex home or registry is asked; the
/// policy keys' read panics the first time when `panic_once` is set.
struct Scratch {
    inner: SystemHost,
    codex: String,
    panic_once: AtomicBool,
    /// F10: the race in which the record a cancel cancelled is gone before the read after it.
    gone_after_cancel: bool,
}

impl Windows for Scratch {
    fn install_in_progress(&self) -> Option<bool> {
        Some(false)
    }

    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }

    fn links(&self) -> Arc<dyn car_store::session::Links> {
        self.inner.links()
    }
}

impl Host for Scratch {
    fn now(&self) -> f64 {
        1_790_000_000.0
    }
    fn after_cancel(&self, state_dir: &Path, key: &str) {
        if self.gone_after_cancel {
            let connection = rusqlite::Connection::open(state_dir.join("state.sqlite")).unwrap();
            connection
                .execute(
                    "DELETE FROM interruptions WHERE interruption_id = ?1",
                    [key],
                )
                .unwrap();
        }
    }
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        self.inner.os()
    }
    fn version(&self) -> String {
        "0.6.26".into()
    }
    fn codex_home(&self) -> String {
        self.codex.clone()
    }
    fn local_clock(&self) -> Box<dyn car_policy::classify::clock::LocalClock> {
        Box::new(car_control::localclock::UtcClock)
    }
    fn managed(&self) -> Managed {
        if self.panic_once.swap(false, Ordering::SeqCst) {
            panic!("a Windows call failed in a way nobody wrote down");
        }
        Managed::default()
    }
    fn environ(&self, _name: &str) -> Option<String> {
        None
    }
    fn windows_languages(&self) -> Vec<String> {
        Vec::new()
    }
    fn watcher_running(&self, _state_dir: &Path) -> Option<bool> {
        Some(false)
    }
    fn startup_value(&self) -> Option<String> {
        None
    }
    fn boot(&self) -> Boot {
        Boot::default()
    }
    fn compat_view(&self, _state_dir: &Path, _settings: &Map) -> Value {
        Value::Null
    }
    fn state_access(&self, _path: &Path) -> String {
        "owner_only".into()
    }
    fn host_app(&self, _pid: Option<u32>, _started_by: Option<f64>) -> Value {
        Value::Null
    }
    fn edition_name(&self) -> String {
        "standard".into()
    }
    fn superseded(&self) -> bool {
        false
    }
    fn installed(&self) -> bool {
        false
    }
    fn account_codex_home(&self) -> Option<String> {
        None
    }
    fn app_homes(&self) -> Vec<car_machine::json::Str> {
        Vec::new()
    }
    fn is_symlink(&self, path: &Path) -> bool {
        self.inner.is_symlink(path)
    }
    fn file_id(&self, path: &Path) -> Option<u128> {
        self.inner.file_id(path)
    }
    fn read_file(&self, path: &Path) -> std::io::Result<Vec<u8>> {
        self.inner.read_file(path)
    }
    fn open_file(&self, path: &Path) -> std::io::Result<std::fs::File> {
        self.inner.open_file(path)
    }
    fn create_file(&self, path: &Path) -> std::io::Result<std::fs::File> {
        self.inner.create_file(path)
    }
    fn replace(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.replace(from, to)
    }
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        self.inner.rename(from, to)
    }
    fn lock(&self, name: &str, timeout: f64) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.lock(name, timeout)
    }
}

fn scratch(name: &str) -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-review6b-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home").join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    folder
}

fn control(folder: &Path, panic_once: bool) -> Control {
    control_with(folder, panic_once, false)
}

fn control_with(folder: &Path, panic_once: bool, gone_after_cancel: bool) -> Control {
    let home = folder.join("home").to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&home), &home, &no_env, os).expect("scratch paths");
    let host = Scratch {
        inner: SystemHost::new(&home),
        codex: folder.join("codex").to_string_lossy().into_owned(),
        panic_once: AtomicBool::new(panic_once),
        gone_after_cancel,
    };
    Control::new(paths, Arc::new(host), Arc::new(Guarded::null()))
}

#[test]
fn a_panic_under_one_command_is_answered_and_the_next_line_is_read() {
    let folder = scratch("panic");
    let control = control(&folder, true);
    let mut input = Cursor::new(
        b"{\"id\": 1, \"command\": \"settings\"}\n{\"id\": 2, \"command\": \"settings\"}\n"
            .to_vec(),
    );
    let mut output: Vec<u8> = Vec::new();
    let served = catch_unwind(AssertUnwindSafe(|| {
        car_control::bridge::serve(&control, &mut input, &mut output)
    }));
    let _ = std::fs::remove_dir_all(&folder);
    let code =
        served.expect("serve let a command's panic out: the long-lived bridge would end here");
    let text = String::from_utf8(output).unwrap();
    let mut replies = text.lines();
    assert_eq!(
        replies.next(),
        Some(
            "{\"id\": 1, \"reply\": {\"ok\": false, \"error\": \"the request could not be completed\", \
             \"error_code\": \"request_failed\"}}"
        )
    );
    assert!(
        replies.next().is_some_and(
            |line| line.starts_with("{\"id\": 2, \"reply\": {\"ok\": true, \"settings\": {")
        ),
        "the second request is answered as the reference answers it"
    );
    assert_eq!(code, 0);
}

#[test]
fn a_failure_seen_file_replaced_by_another_of_the_same_size_and_time_is_read_again() {
    let folder = scratch("seen");
    let control = control(&folder, false);
    let path = folder.join("home").join("config").join("failure-seen.json");
    std::fs::write(&path, b"{\"seen_at\": 1000.0}").unwrap();
    let first = control.failure_seen_at().unwrap();
    let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
    // Another writer's whole replace (a new file, so a new file id), the same size, the same modification time.
    let other = folder.join("home").join("config").join("failure-seen.new");
    std::fs::write(&other, b"{\"seen_at\": 2000.0}").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::rename(&other, &path).unwrap();
    let second = control.failure_seen_at().unwrap();
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(first, Some(1000.0));
    assert_eq!(
        second,
        Some(2000.0),
        "the reference's stamp holds st_ino, so a new file is a new read"
    );
}

#[test]
fn a_panic_under_the_one_shot_form_is_the_generic_refusal_and_exit_one() {
    let folder = scratch("panic-one-shot");
    let control = control(&folder, true);
    let mut input = Cursor::new(Vec::new());
    let mut output: Vec<u8> = Vec::new();
    let argv = vec!["settings".to_owned()];
    let code = catch_unwind(AssertUnwindSafe(|| {
        car_control::bridge::one_shot(&control, &argv, &mut input, &mut output)
    }))
    .expect(
        "one_shot let a command's panic out: the process would exit 101 with nothing on stdout",
    );
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(
        String::from_utf8(output).unwrap(),
        "{\"ok\": false, \"error\": \"the request could not be completed\", \"error_code\": \"request_failed\"}\n"
    );
    assert_eq!(code, 1);
}

fn text_of(points: &[u32]) -> car_machine::json::Str {
    car_machine::json::Str::from_code_points(points.iter().copied()).unwrap()
}

fn points(value: Option<&Value>) -> Vec<u32> {
    match value {
        Some(Value::Str(text)) => text.code_points().collect(),
        other => panic!("not a text: {other:?}"),
    }
}

/// The text of `{"<key>": "<value>"}` with the given code points, as the request's argument.
fn argument_of(key: &[u32], value: &[u32]) -> Value {
    let mut all: Vec<u32> = "{\"".chars().map(u32::from).collect();
    all.extend_from_slice(key);
    all.extend("\": \"".chars().map(u32::from));
    all.extend_from_slice(value);
    all.extend("\"}".chars().map(u32::from));
    Value::Str(text_of(&all))
}

#[test]
fn an_argument_text_with_a_lone_surrogate_in_a_string_is_parsed_as_the_text_it_is() {
    let argument = argument_of(&[0x78, 0xD800], &[0xDC00, 0x79]);
    let body = car_control::bridge::payload(&argument).expect("json.loads reads it");
    let (key, value) = body.iter().next().unwrap();
    assert_eq!(key.code_points().collect::<Vec<_>>(), vec![0x78, 0xD800]);
    assert_eq!(points(Some(value)), vec![0xDC00, 0x79]);
}

#[test]
fn a_raw_high_half_beside_a_raw_low_half_stays_two_characters() {
    let argument = argument_of(&[0x6B], &[0xD83D, 0xDE00]);
    let body = car_control::bridge::payload(&argument).unwrap();
    assert_eq!(points(body.get("k")), vec![0xD83D, 0xDE00]);
}

#[test]
fn a_stand_in_never_meets_a_character_the_text_holds_or_an_escape_makes() {
    // U+F0000 raw, and U+F0001 by an escape pair, beside a lone surrogate: each is read as itself.
    let mut value = vec![0xD800, 0xF0000];
    value.extend("\\udb80\\udc01".chars().map(u32::from));
    let body = car_control::bridge::payload(&argument_of(&[0x6B], &value)).unwrap();
    assert_eq!(points(body.get("k")), vec![0xD800, 0xF0000, 0xF0001]);
}

#[test]
fn a_lone_surrogate_outside_a_string_is_not_json() {
    let mut all: Vec<u32> = "{\"k\": ".chars().map(u32::from).collect();
    all.push(0xD800);
    all.push(u32::from('}'));
    let error = car_control::bridge::payload(&Value::Str(text_of(&all))).unwrap_err();
    assert_eq!(error.message.as_str(), Some("argument must be JSON"));
}

/// A std-only reading of a link: these folders hold none.
struct NoLinks;

impl car_store::session::Links for NoLinks {
    fn is_symlink(&self, path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|found| found.file_type().is_symlink())
    }
}

/// F10 (AUDIT-v0628): a record that is gone between the cancel and the read after it is answered as an interruption
/// that does not exist, where v0.6.26 (and the port until now) answered the generic refusal for a cancel that had
/// worked. The race is the test host's: it deletes the row the cancel cancelled before the read after it.
#[test]
fn a_record_gone_after_the_cancel_is_answered_as_no_such_interruption() {
    let folder = scratch("cancel-gone");
    let control = control_with(&folder, false, true);
    let state = folder.join("home").join("config");
    let key = "01".repeat(32);
    {
        let store = car_store::Store::open_with(
            &state,
            car_store::Options {
                migrate: false,
                check: true,
                clock: Box::new(|| 1_700_000_100.0),
                links: Arc::new(NoLinks),
            },
        )
        .expect("opens");
        store.set_enabled(true, 1_700_000_100.0).unwrap();
        let mut record = Map::new();
        for (name, value) in [
            (
                "thread_id",
                Value::from("0a1b2c3d-0001-7000-8000-000000000001"),
            ),
            (
                "turn_id",
                Value::from("0a1b2c3d-0002-7000-8000-000000000000"),
            ),
            ("completed_at", Value::Float(110.0)),
            ("started_at", Value::Float(105.0)),
            ("ordinal", Value::from(0i64)),
            ("interruption_id", Value::from(key.as_str())),
            ("reset_at", Value::Null),
            ("limit_type", Value::from("x")),
            ("uncertain", Value::Bool(false)),
        ] {
            record.insert(car_machine::json::Str::new(name), value);
        }
        assert!(
            store
                .register(
                    &record,
                    1_700_000_100.0,
                    &car_store::records::Register::default()
                )
                .unwrap()
        );
    }
    let answer = control.cancel_interruption(&Value::from(key.as_str()), "gui");
    let _ = std::fs::remove_dir_all(&folder);
    match answer {
        Err(car_control::error::Failure::Control(refused)) => {
            assert_eq!(refused.code, "no_such_interruption", "{refused:?}");
        }
        other => panic!("not the refusal for an interruption that is gone: {other:?}"),
    }
}

#[test]
fn settings_on_an_unmarked_home_do_not_need_a_log_marker() {
    let folder = scratch("settings").join("\u{d55c}\u{ae00}.\u{540d}");
    let control = control(&folder, false);
    let home = folder.join("home");
    std::fs::create_dir_all(home.join("logs").join(car_config::paths::OWNER_MARKER)).unwrap();
    let changes = car_machine::json::from_str(r#"{"notifications":true}"#).unwrap();
    let saved = control.update_settings(&changes);
    let marked = home
        .join("config")
        .join(car_config::paths::OWNER_MARKER)
        .is_file();
    std::fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    saved.unwrap();
    assert!(marked);
}

#[test]
fn ownership_is_checked_again_before_settings_edits() {
    let folder = scratch("edit");
    let control = control(&folder, false);
    let config = folder.join("home/config");
    let changes = car_machine::json::from_str(r#"{"notifications":true}"#).unwrap();
    control.update_settings(&changes).unwrap();
    std::fs::rename(&config, folder.join("saved")).unwrap();
    std::fs::create_dir_all(config.join(car_config::paths::OWNER_MARKER)).unwrap();
    let refused = control.update_settings(&changes).is_err() && control.restore_defaults().is_err();
    let untouched = !config.join("settings.json").exists();
    std::fs::remove_dir_all(folder).unwrap();
    assert!(refused && untouched);
}

#[test]
fn a_bridge_rechecks_a_junction_before_the_first_and_every_settings_save() {
    #[derive(Debug)]
    struct Redirected(Arc<AtomicBool>);
    impl car_config::paths::Links for Redirected {
        fn is_symlink(&self, _: &Path) -> bool {
            false
        }
        fn is_name_surrogate(&self, path: &Path) -> bool {
            path.ends_with("config") && self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }
    let folder = scratch("edit-junction");
    let mut control = control(&folder, false);
    let link = Arc::new(AtomicBool::new(true));
    let os = car_config::Os::here(false, Arc::new(Redirected(link.clone())));
    let home = folder.join("home");
    control.paths = car_config::Paths::new(home.to_str(), "", &|_| None, os).unwrap();
    let edit = |enabled| {
        control.update_settings(
            &car_machine::json::from_str(&format!(r#"{{"notifications":{enabled}}}"#)).unwrap(),
        )
    };
    assert!(edit(false).is_err());
    assert!(
        std::fs::read_dir(home.join("config"))
            .unwrap()
            .next()
            .is_none()
    );
    link.store(false, std::sync::atomic::Ordering::SeqCst);
    edit(true).unwrap();
    let path = control.settings_path();
    let saved = std::fs::read(&path).unwrap();
    link.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(edit(false).is_err());
    assert!(control.restore_defaults().is_err());
    assert_eq!(std::fs::read(path).unwrap(), saved);
    std::fs::remove_dir_all(folder).unwrap();
}

fn junction(link: &Path, target: &Path) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("cmd")
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .is_ok_and(|made| made.status.success())
}

/// F1 (AUDIT-v0628), with the real probe: a `config` that is a junction to a folder inside the home is refused by
/// `ensure()` and by the store, and nothing is made or marked in the folder it names.
#[test]
fn a_junction_at_config_is_refused_by_ensure_and_by_the_store() {
    let folder = scratch("junction");
    let home = folder.join("home");
    std::fs::remove_dir_all(home.join("config")).unwrap();
    std::fs::create_dir_all(home.join("sub")).unwrap();
    assert!(
        junction(&home.join("config"), &home.join("sub")),
        "mklink /J failed"
    );
    let control = control(&folder, false);
    assert!(
        control.paths.ensure().is_err(),
        "ensure() let a junction through"
    );
    let opened = car_store::Store::open_with(
        &home.join("config"),
        car_store::Options {
            migrate: false,
            check: true,
            clock: Box::new(|| 1_700_000_100.0),
            links: Arc::new(car_control::host::Probe),
        },
    );
    assert!(
        opened.is_err(),
        "the store opened a state folder that is a junction"
    );
    let made: Vec<_> = std::fs::read_dir(home.join("sub")).unwrap().collect();
    std::fs::remove_dir(home.join("config")).unwrap();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(
        made.is_empty(),
        "something was made through the junction: {made:?}"
    );
}

#[test]
fn a_deletion_cannot_be_confirmed_while_spent_words_could_be_restored() {
    let folder = scratch("car-hunt-words");
    let control = control(&folder, false);
    let state = folder.join("home").join("config");
    let key = "01".repeat(32);
    {
        let store = car_store::Store::open_with(
            &state,
            car_store::Options {
                migrate: false,
                check: true,
                clock: Box::new(|| 1_700_000_100.0),
                links: Arc::new(NoLinks),
            },
        )
        .expect("opens");
        store.set_enabled(true, 1_700_000_100.0).unwrap();
        let mut record = Map::new();
        for (name, value) in [
            (
                "thread_id",
                Value::from("0a1b2c3d-0001-7000-8000-000000000001"),
            ),
            (
                "turn_id",
                Value::from("0a1b2c3d-0002-7000-8000-000000000000"),
            ),
            ("completed_at", Value::Float(110.0)),
            ("started_at", Value::Float(105.0)),
            ("ordinal", Value::from(0i64)),
            ("interruption_id", Value::from(key.as_str())),
            ("reset_at", Value::Null),
            ("limit_type", Value::from("x")),
            ("uncertain", Value::Bool(false)),
        ] {
            record.insert(car_machine::json::Str::new(name), value);
        }
        assert!(
            store
                .register(
                    &record,
                    1_700_000_100.0,
                    &car_store::records::Register::default()
                )
                .unwrap()
        );
    }

    let thread = Value::from("0a1b2c3d-0001-7000-8000-000000000001");
    let id = Value::from(key.as_str());
    let text = Value::from("Once only");
    control.set_once_words(&id, &thread, &text).unwrap();
    let file =
        car_control::oncewords::OnceWords::of(&control.paths.once_words_file, &*control.host);
    let connection = rusqlite::Connection::open(state.join("state.sqlite")).unwrap();
    connection.execute("UPDATE interruptions SET state='submitting',submitted_at=1700000101 WHERE interruption_id=?1",[&key]).unwrap();
    drop(connection);
    // While the original is present a deletion still wins, even after reservation.
    assert!(
        !file
            .spend(&key, &car_machine::json::Str::new("Different"))
            .unwrap()
    );
    control.set_once_words(&id, &thread, &Value::Null).unwrap();
    assert!(
        !file
            .spend(&key, &car_machine::json::Str::new("Once only"))
            .unwrap()
    );
    assert!(file.words(&key).unwrap().is_none());
    // The watcher already consumed the words: the deletion is refused, and a launch that fails
    // puts nothing back.
    assert!(file.restore(&key, &text, None).unwrap());
    assert!(
        file.spend(&key, &car_machine::json::Str::new("Once only"))
            .unwrap()
    );
    let result = control.set_once_words(&id, &thread, &Value::Null);
    // Settled, with nothing put back.
    assert!(file.restore_spent(&key, &text).unwrap());
    let restored = file.words(&key).unwrap().is_some();
    let _ = std::fs::remove_dir_all(&folder);
    assert!(
        matches!(result,Err(car_control::error::Failure::Control(ref error)) if error.code=="being_sent"),
        "{result:?}"
    );
    assert!(!restored);
}
