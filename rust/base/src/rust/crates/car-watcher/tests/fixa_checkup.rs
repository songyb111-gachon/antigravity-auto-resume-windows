//! F19 (AUDIT-v0628, seat fixa): the check-up's Codex homes. A named home whose reader cannot be made (a path the
//! operating system will not resolve) is left out of the check - as Rescan leaves it out - and the check goes on with
//! the others; v0.6.26 ended the whole check on it. A scratch home, a scratch Codex home, nothing of this machine's.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_control::Control;
use car_control::host::{Boot, Host, Probe, SystemHost};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

/// The platform's answers, except that a path holding `refused` cannot be resolved (an OSError).
struct Refusing(Arc<dyn Os + Send + Sync>);

impl Os for Refusing {
    fn is_symlink(&self, path: &Path) -> bool {
        self.0.is_symlink(path)
    }
    fn is_junction(&self, path: &Path) -> bool {
        self.0.is_junction(path)
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        self.0.normcase(text)
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        self.0.abspath(text)
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        if String::from_utf16_lossy(text).contains("refused") {
            return Err("OSError");
        }
        self.0.resolve(text)
    }
}

/// A host over a scratch folder: nothing of this machine's installation, Codex home or registry is asked; a path
/// holding `refused` is one the operating system will not resolve.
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
        Arc::new(Refusing(self.inner.os()))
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
        Managed {
            disable_auto_resume: Path::new(&self.codex).join("disabled").is_file(),
            ..Managed::default()
        }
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

fn control(folder: &Path) -> Control {
    let home = folder.join("home").to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&home), &home, &no_env, os).expect("scratch paths");
    let host = Scratch {
        inner: SystemHost::new(&home),
        codex: folder.join("codex").to_string_lossy().into_owned(),
    };
    Control::new(paths, Arc::new(host), Arc::new(Guarded::null()))
}

fn a_codex_home(folder: &Path, name: &str) -> PathBuf {
    let home = folder.join(name);
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("state_5.sqlite"), b"").unwrap();
    home
}

#[test]
fn a_named_home_whose_reader_cannot_be_made_is_left_out_of_the_check() {
    if car_config::names::lacks("homes") {
        return;
    }
    let folder =
        std::env::temp_dir().join(format!("car-v0627-fixa-checkup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("home").join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    let good = a_codex_home(&folder, "codex-good");
    let bad = a_codex_home(&folder, "codex-refused");
    let settings = format!(
        "{{\"config_version\": 2, \"codex_homes\": [{{\"path\": {}, \"alias\": \"Bad\"}}, {{\"path\": {}, \"alias\": \"Good\"}}]}}",
        serde_text(&bad),
        serde_text(&good)
    );
    std::fs::write(
        folder.join("home").join("config").join("settings.json"),
        settings,
    )
    .unwrap();
    let control = control(&folder);
    let found = car_watcher::checkup::sources_for(&control)
        .expect("the check-up goes on without the home it cannot read");
    let labels: Vec<Value> = found.iter().map(|(label, _)| label.clone()).collect();
    let _ = std::fs::remove_dir_all(&folder);
    // The default home first (label None), then the home that could be read - which is the second one Settings holds,
    // numbered by its place in the list (3), the one left out keeping its number unused.
    assert_eq!(labels, vec![Value::Null, Value::from(3i64)], "{labels:?}");
}

fn serde_text(path: &Path) -> String {
    let text = path.to_string_lossy().replace('\\', "\\\\");
    format!("\"{text}\"")
}

#[path = "r7_tick/isolated.rs"]
mod isolated;

#[test]
fn rediscovery_obeys_a_new_managed_pause_even_if_the_build_fails() {
    use car_watcher::app::{App, NotJoined};
    use car_watcher::watchloop::World;
    let Some(mut start) = isolated::start(
        "rediscovery_obeys_a_new_managed_pause_even_if_the_build_fails",
        Box::new(NotJoined),
    ) else {
        return;
    };
    let flag = Path::new(&start.codex_home).join("disabled");
    start.host = Arc::new(Scratch {
        inner: SystemHost::new(&start.project_root),
        codex: start.codex_home.clone(),
    });
    let mut app = App::new(start);
    let (store, _) = app.open_store().unwrap();
    store.set_enabled(true, 100.0).unwrap();
    assert!(app.settings_good());
    assert!(app.engine(&store).is_err());
    assert!(store.settings_facts().unwrap().enabled);
    std::fs::write(flag, b"").unwrap();
    assert!(app.engine(&store).is_err());
    assert!(!store.settings_facts().unwrap().enabled);
    assert!(app.managed().disable_auto_resume);
}
