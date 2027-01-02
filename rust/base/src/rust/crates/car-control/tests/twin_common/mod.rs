//! The scratch installation seat amend's Rust twins run car-control on (tests/tag_amendments.json, class W-d): a home and
//! a Codex home under %TEMP%, a host that reads and writes files through SystemHost but answers every question about
//! this PC itself (the registry, the watcher's mutex probe, the clock, the environment) and starts nothing: a start
//! asked of it is recorded and answered as a program that ended at once.

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_control::Control;
use car_control::host::{Boot, Host, Launched, Probe, Raised, SystemHost};
use car_machine::json::{Map, Value};
use car_platform::registry::FakeRegistry;
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};

pub struct Scratch {
    pub allow_power: std::sync::atomic::AtomicBool,
    power_checked: std::sync::atomic::AtomicBool,
    inner: SystemHost,
    codex: String,
    registry: Mutex<FakeRegistry>,
    /// Every start asked of this host (argv, folder, flags): recorded, never made.
    pub launched: Mutex<Vec<(Vec<String>, PathBuf, u32)>>,
    /// The compatibility view this host answers (NU13's tests give it one; Null, as before, for every other twin).
    pub view: Mutex<Value>,
    /// What `process_context` answers (Windows' job of this process); Null: the refusal of a host that has none.
    pub context: Mutex<Value>,
    /// What the next looks at the install lock answer, in order; once spent, no install is in progress.
    pub installing: Mutex<Vec<bool>>,
    pub on_install_check: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// The runtime `python_launcher` names; None: none in a twin's scratch home.
    pub launcher: Mutex<Option<PathBuf>>,
    /// The account's CODEX_HOME (`userenv.codex_home`); None: not set.
    pub account: Mutex<Option<String>>,
}

/// What a recorded start answers: a program that ended at once.
struct Ended;

impl Launched for Ended {
    fn pid(&self) -> u32 {
        4242
    }
    fn poll(&mut self) -> Option<i64> {
        Some(0)
    }
}

impl Windows for Scratch {
    fn install_in_progress(&self) -> Option<bool> {
        if let Some(check) = self.on_install_check.lock().unwrap().take() {
            check();
        }
        let mut answers = self.installing.lock().unwrap();
        Some(!answers.is_empty() && answers.remove(0))
    }
    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }
    fn links(&self) -> Arc<dyn car_store::session::Links> {
        self.inner.links()
    }
}

impl Host for Scratch {
    fn parts(&self) -> Arc<dyn car_control::parts::Parts> {
        self.inner.parts()
    }
    fn power_available(&self, _: &str) -> Result<(bool, Option<String>), Raised> {
        use std::sync::atomic::Ordering::Relaxed;
        let allowed = self.allow_power.load(Relaxed);
        self.power_checked.store(allowed, Relaxed);
        Ok((allowed, None))
    }
    fn now(&self) -> f64 {
        // An enabled availability probe spans two seconds in this scratch world.
        1_790_000_000.0
            + if self
                .power_checked
                .load(std::sync::atomic::Ordering::Relaxed)
            {
                2.
            } else {
                0.
            }
    }
    fn os(&self) -> Arc<dyn Os + Send + Sync> {
        self.inner.os()
    }
    fn version(&self) -> String {
        "0.6.27-alpha".into()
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
        Some(false)
    }
    fn startup_value(&self) -> Option<String> {
        self.startup_read().ok().flatten()
    }
    fn boot(&self) -> Boot {
        Boot::default()
    }
    fn compat_live_view(&self, _: &Path, _: &str, _: &Value) -> Result<Value, Raised> {
        Ok(Value::Object(Map::from_iter([(
            "folder".into(),
            Value::from("private-live-folder"),
        )])))
    }
    fn compat_view(&self, _state_dir: &Path, _settings: &Map) -> Value {
        self.view.lock().unwrap().clone()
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
        true
    }
    fn account_codex_home(&self) -> Option<String> {
        self.account.lock().unwrap().clone()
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
    fn startup_read(&self) -> Result<Option<String>, Raised> {
        car_platform::startup::current_value(&*self.registry.lock().unwrap())
            .map_err(|error| Raised::new("StartupError", error.0))
    }
    fn startup_install(&self, command: &str) -> Result<bool, Raised> {
        car_platform::startup::install(&*self.registry.lock().unwrap(), command)
            .map_err(|error| Raised::new("StartupError", error.0))
    }
    fn startup_uninstall(&self) -> Result<bool, Raised> {
        car_platform::startup::uninstall(&*self.registry.lock().unwrap())
            .map_err(|error| Raised::new("StartupError", error.0))
    }
    fn process_context(&self) -> Result<Value, Raised> {
        match &*self.context.lock().unwrap() {
            Value::Null => Err(Raised::refused("windows.process_context")),
            found => Ok(found.clone()),
        }
    }
    fn python_launcher(&self) -> Result<PathBuf, Raised> {
        if let Some(found) = self.launcher.lock().unwrap().clone() {
            return Ok(found);
        }
        Err(Raised::new(
            "FileNotFoundError",
            "no launcher in a twin's scratch home",
        ))
    }
    fn launch(&self, argv: &[String], cwd: &Path, flags: u32) -> Result<Box<dyn Launched>, Raised> {
        self.launched
            .lock()
            .unwrap()
            .push((argv.to_vec(), cwd.to_path_buf(), flags));
        Ok(Box::new(Ended))
    }
}

pub struct Made {
    pub folder: PathBuf,
    pub control: Control,
    pub host: Arc<Scratch>,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A scratch home and Codex home named after the twin, and a Control over them.
pub fn made(name: &str) -> Made {
    made_with(name, Guarded::null())
}

/// `made` with the edition's plug the Control is given.
pub fn made_with(name: &str, plug: Guarded) -> Made {
    made_for(name, plug, car_control::parts::codex::parts())
}

pub fn made_for(name: &str, plug: Guarded, parts: Arc<dyn car_control::parts::Parts>) -> Made {
    let folder =
        std::env::temp_dir().join(format!("car-v0627-amend-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let home = folder.join("home");
    std::fs::create_dir_all(home.join("config")).unwrap();
    std::fs::create_dir_all(folder.join("codex")).unwrap();
    let text = home.to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&text), &text, &no_env, os).expect("scratch paths");
    let host = Arc::new(Scratch {
        allow_power: Default::default(),
        power_checked: Default::default(),
        inner: SystemHost::for_app(&text, parts),
        codex: folder.join("codex").to_string_lossy().into_owned(),
        registry: Mutex::new(FakeRegistry::new()),
        launched: Mutex::new(Vec::new()),
        view: Mutex::new(Value::Null),
        context: Mutex::new(Value::Null),
        installing: Mutex::new(Vec::new()),
        on_install_check: Mutex::new(None),
        launcher: Mutex::new(None),
        account: Mutex::new(None),
    });
    let control = Control::new(paths, host.clone(), Arc::new(plug));
    Made {
        folder,
        control,
        host,
    }
}
