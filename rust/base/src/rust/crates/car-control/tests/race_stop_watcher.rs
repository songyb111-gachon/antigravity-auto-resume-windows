//! Seat auditbugs (REVRACE-FINDINGS, inherited 3; v0.6.26 `control/watcher.py` `stop_watcher`): Stop watcher signals
//! the watcher's stop event once and waits for its mutex to be let go. A watcher in its first moments holds the mutex
//! before it has made its stop event (car-watcher `watchloop::run`: `enter_mutex`, then `with_stop`'s `enter_stop`), so
//! a stop asked then found no event to signal, and the wait ran its whole ten seconds to answer "still-finishing" while
//! the watcher ran on - the Dashboard's Stop watcher, the CLI's `stop` and an upgrade's stop all said it could not stop.
//!
//! The host here is the watcher at that moment, scripted, and its clock is the one the wait reads: the first signal finds
//! no event; any signal after it is received, and the next look finds the mutex let go. No real time passes.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use car_control::Control;
use car_control::host::{Boot, Event, Host, Probe, Raised, SystemHost};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

/// A watcher that holds its mutex and makes its stop event only after the first signal was tried.
struct Starting {
    inner: SystemHost,
    codex: String,
    /// The time the wait reads: moved only by its own sleeps.
    clock: Mutex<f64>,
    signals: AtomicU32,
    /// Whether a signal reached the stop event.
    received: Mutex<bool>,
    /// None: the watcher in its first moments. Some("never"): its event never opens (every signal false); Some("raise"):
    /// every signal raises.
    refusing: Option<&'static str>,
}

impl Windows for Starting {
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

impl Host for Starting {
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
    fn watcher_running(&self, _state_dir: &Path) -> Option<bool> {
        // The mutex is let go once the stop reached the watcher (it ends at once here: its tick is not the point).
        Some(!*self.received.lock().unwrap())
    }
    fn monotonic(&self) -> f64 {
        *self.clock.lock().unwrap()
    }
    fn sleep(&self, seconds: f64) {
        *self.clock.lock().unwrap() += seconds;
    }
    fn signal(&self, event: Event, _state_dir: &Path) -> Result<bool, Raised> {
        assert!(matches!(event, Event::Stop));
        match self.refusing {
            Some("never") => {
                self.signals.fetch_add(1, Ordering::SeqCst);
                return Ok(false);
            }
            Some(_) => {
                self.signals.fetch_add(1, Ordering::SeqCst);
                return Err(Raised::new("OSError", "the event could not be opened"));
            }
            None => {}
        }
        // The first signal comes before the watcher made its event: nothing to open. Once made, a signal is received.
        if self.signals.fetch_add(1, Ordering::SeqCst) == 0 {
            return Ok(false);
        }
        *self.received.lock().unwrap() = true;
        Ok(true)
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
        std::env::temp_dir().join(format!("car-v0627-auditbugs-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home").join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    folder
}

struct Asked {
    answer: Map,
    signals: u32,
    waited: f64,
}

fn stop(name: &str, refusing: Option<&'static str>) -> Asked {
    let folder = scratch(name);
    let home = folder.join("home").to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&home), &home, &no_env, os).expect("scratch paths");
    let host = Arc::new(Starting {
        inner: SystemHost::new(&home),
        codex: folder.join("codex").to_string_lossy().into_owned(),
        clock: Mutex::new(0.0),
        signals: AtomicU32::new(0),
        received: Mutex::new(false),
        refusing,
    });
    let control = Control::new(paths, host.clone(), Arc::new(Guarded::null()));
    let answer = control.stop_watcher();
    let _ = std::fs::remove_dir_all(&folder);
    let answer = answer.expect("an answer").into_object().expect("an object");
    Asked {
        answer,
        signals: host.signals.load(Ordering::SeqCst),
        waited: host.monotonic(),
    }
}

#[test]
fn a_stop_asked_before_the_watcher_made_its_stop_event_still_stops_it() {
    let Asked {
        answer,
        signals,
        waited,
    } = stop("stop-starting", None);
    assert_eq!(
        answer.get("state"),
        Some(&Value::from("stopped")),
        "the one signal found no event and the watcher ran on: {answer:?}"
    );
    assert_eq!(answer.get("stopped"), Some(&Value::Bool(true)));
    assert_eq!(
        answer.get("signalled"),
        Some(&Value::Bool(true)),
        "the stop reached the watcher's event"
    );
    // It is signalled again only until a signal lands, and the wait is a few of its own looks, not its whole time.
    assert_eq!(signals, 2);
    assert!(waited < 1.0, "{waited}");
}

#[test]
fn a_watcher_whose_event_never_opens_is_still_finishing_after_the_whole_wait() {
    // v0.6.26's answer stands where no signal ever lands: the wait runs its time, signalled false.
    let Asked {
        answer,
        signals,
        waited,
    } = stop("stop-never", Some("never"));
    assert_eq!(answer.get("state"), Some(&Value::from("still-finishing")));
    assert_eq!(answer.get("signalled"), Some(&Value::Bool(false)));
    assert!(waited >= 10.0, "{waited}");
    assert!(
        signals > 1,
        "asked again while the mutex was held: {signals}"
    );
}

#[test]
fn a_signal_that_raised_is_not_asked_again() {
    let Asked {
        answer, signals, ..
    } = stop("stop-raise", Some("raise"));
    assert_eq!(answer.get("state"), Some(&Value::from("still-finishing")));
    assert_eq!(answer.get("signalled"), Some(&Value::Bool(false)));
    assert_eq!(signals, 1, "v0.6.26's one signal, as it was");
}
