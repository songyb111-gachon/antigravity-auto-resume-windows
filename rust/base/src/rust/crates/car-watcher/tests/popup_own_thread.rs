//! Seat popfix (2026-12-04): the installed v0.6.27-alpha's popup said "needs your attention" with a grey light while its
//! watcher ran. The watcher draws the popup's view in its own watch loop (`App::update_tray`: the popup's read through
//! car-control's status), on the thread that holds the watcher's mutex; a Windows mutex is recursive there, so the
//! status's mutex probe took it again and said the watcher was not running. The reference read on the popup's worker
//! thread, where the probe is busy: running.
//!
//! Here the popup's read and view are made on a thread that holds a scratch home's watcher mutex, as the watch loop does,
//! over a host whose every answer is a scratch one except the mutex probe, which is car-control's own (SystemHost). Nothing
//! of this machine's installation, Codex home or registry is asked.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_control::Control;
use car_control::host::{Boot, Host, Probe, SystemHost};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

struct Scratch {
    inner: SystemHost,
    codex: String,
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
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        self.inner.os()
    }
    fn version(&self) -> String {
        "0.6.27".into()
    }
    fn codex_home(&self) -> String {
        self.codex.clone()
    }
    fn local_clock(&self) -> Box<dyn car_policy::classify::clock::LocalClock> {
        Box::new(car_control::localclock::UtcClock)
    }
    fn managed(&self) -> Managed {
        Managed::default()
    }
    fn environ(&self, _name: &str) -> Option<String> {
        None
    }
    fn windows_languages(&self) -> Vec<String> {
        Vec::new()
    }
    /// The one real answer: car-control's own probe of the scratch home's watcher mutex.
    fn watcher_running(&self, state_dir: &Path) -> Option<bool> {
        self.inner.watcher_running(state_dir)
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

fn at<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    match value {
        Value::Object(map) => map.get(key),
        _ => None,
    }
}

fn scratch() -> PathBuf {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-popfix-popup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home").join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    folder
}

#[test]
fn the_popup_drawn_on_the_thread_holding_the_watcher_mutex_says_it_runs() {
    let folder = scratch();
    let home = folder.join("home").to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&home), &home, &no_env, os).expect("scratch paths");
    let state_dir = PathBuf::from(&paths.state_dir);
    let host = Arc::new(Scratch {
        inner: SystemHost::new(&home),
        codex: folder.join("codex").to_string_lossy().into_owned(),
    });
    let control = Control::new(paths, host.clone(), Arc::new(Guarded::null()));
    // The watch loop's hold: taken on this thread, as `watchloop::run` takes it before the loop that draws the popup.
    let guard = host
        .watcher_mutex(&state_dir)
        .expect("the scratch home's watcher mutex");
    let status = control.get_status().expect("the scratch home's status");
    let mut popup = car_watcher::surface::Shared::default();
    popup.read(
        &car_watcher::surface::ControlPopup {
            control: &control,
            source: None,
        },
        1_790_000_000.0,
    );
    let field = Value::Object(popup.field(1_790_000_000.0).map);
    drop(guard);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(
        at(&status, "watcher_running"),
        Some(&Value::Bool(true)),
        "the watcher's own status, asked on the thread holding its mutex"
    );
    let view = at(&field, "view").expect("the popup's view");
    assert_ne!(
        at(view, "light"),
        Some(&Value::from("idle")),
        "a running watcher's light is lit"
    );
    assert_ne!(
        at(view, "state"),
        Some(&Value::from("attention")),
        "nothing needs a person"
    );
    assert_eq!(
        at(&field, "attention"),
        Some(&Value::Bool(false)),
        "the icon is not raised for a running watcher"
    );
}

/// The watcher's own probe (`App.watcher_running`, the launcher's question) answers the same on the holding thread.
#[test]
fn the_watchers_own_probe_on_the_holding_thread_says_it_runs() {
    let state_dir = std::env::temp_dir()
        .join(format!("car-v0627-popfix-app-{}", std::process::id()))
        .join("config")
        .to_string_lossy()
        .into_owned();
    let mut mutex = car_platform::sync::Mutex::new(&state_dir, 0.0).expect("a scratch mutex");
    mutex.enter().expect("had on this thread");
    let running = car_watcher::app::App::watcher_running(&state_dir);
    mutex.exit();
    assert_eq!(running, Some(true), "held by this very thread");
    assert_eq!(
        car_watcher::app::App::watcher_running(&state_dir),
        Some(false)
    );
}
