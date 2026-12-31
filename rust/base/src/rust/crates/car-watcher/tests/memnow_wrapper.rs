//! v0.6.27's *Current memory* row never showed (found 2026-12-20 on the maintainer's own Dashboard). The bridge the
//! Dashboard asks is made over [`WatcherHost`] (car-bin `system_machine_for`), which hands every question on to the
//! real host; it did not hand on `watcher_memory`, a question added to car-control's `Host` with a default of None, so
//! the read was never made and the `dashboard` reply carried no `memory_now`. car-control's own test of the row asked a
//! scratch host directly and never went through this wrapper.
//!
//! Here the row is asked as the product asks it - `dashboard` through the bridge, over `WatcherHost::system` - and the
//! sources are held to the rule that would have caught it: every question the real host (`SystemHost`) answers in place
//! of a default, this wrapper hands on. Nothing of this machine's installation, Codex home or registry is asked.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_control::Control;
use car_control::host::{Boot, Host, Probe, SystemHost};
use car_machine::json::{Map, Value};
use car_policy::plug::Guarded;
use car_policy::settings::managed::Managed;
use car_policy::settings::os::Os;
use car_store::open::{AdapterError, Windows};
use car_store::session::Links;
use car_store::watcher::Beat;
use car_store::{Options, Store};
use car_watcher::checkhost::WatcherHost;

const MEMORY: u64 = 48_234_496;
const PID: i64 = 4242;
const STARTED: f64 = 1_789_999_990.5;

struct NoLinks;

impl Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

/// A scratch host whose watcher runs and whose process read answers [`MEMORY`], recording what it was asked.
struct Scratch {
    inner: SystemHost,
    codex: String,
    asked: Mutex<Vec<(u32, f64)>>,
}

impl Windows for Scratch {
    fn install_in_progress(&self) -> Option<bool> {
        Some(false)
    }
    fn watcher_mutex(&self, state_dir: &Path) -> Result<Box<dyn std::any::Any>, AdapterError> {
        self.inner.watcher_mutex(state_dir)
    }
    fn links(&self) -> Arc<dyn Links> {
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
    fn watcher_running(&self, _state_dir: &Path) -> Option<bool> {
        Some(true)
    }
    fn startup_value(&self) -> Option<String> {
        None
    }
    fn boot(&self) -> Boot {
        Boot::default()
    }
    fn watcher_memory(&self, pid: u32, started_at: f64) -> Option<u64> {
        self.asked.lock().unwrap().push((pid, started_at));
        Some(MEMORY)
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

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_dashboard_asked_through_the_bridges_host_carries_the_watchers_memory_now() {
    let folder = Folder(
        std::env::temp_dir().join(format!("car-v0628-memnow-wrapper-{}", std::process::id())),
    );
    let _ = std::fs::remove_dir_all(&folder.0);
    std::fs::create_dir_all(folder.0.join("home").join("config")).unwrap();
    std::fs::create_dir_all(folder.0.join("codex")).unwrap();
    let home = folder.0.join("home").to_string_lossy().into_owned();
    let no_env = |_: &str| None;
    let os = car_config::Os::here(false, Arc::new(Probe));
    let paths = car_config::Paths::new(Some(&home), &home, &no_env, os).expect("scratch paths");
    let scratch = Arc::new(Scratch {
        inner: SystemHost::new(&home),
        codex: folder.0.join("codex").to_string_lossy().into_owned(),
        asked: Mutex::new(Vec::new()),
    });
    // The bridge's host as car-bin makes it: the real host inside WatcherHost.
    let wrapper = WatcherHost::system(scratch.clone(), Arc::new(Guarded::null()), &home);
    let control = Control::new(paths, Arc::new(wrapper), Arc::new(Guarded::null()));

    let store = Store::open_with(
        &control.state_dir(),
        Options {
            migrate: true,
            check: true,
            clock: Box::new(|| 1_790_000_000.0),
            links: Arc::new(NoLinks),
        },
    )
    .unwrap();
    store
        .heartbeat(
            1_790_000_000.0,
            &Beat {
                pid: PID,
                session_id: "s".into(),
                started_at: Value::Float(STARTED),
                ok: true,
                engine_state: "running".into(),
                code_version: "0.6.27".into(),
                usage: None,
                awake_since: Value::Null,
                memory_peak: Value::from(90_000_000i64),
                sign_in: Value::Null,
                booted_at: Value::Null,
                homes: Value::Null,
            },
        )
        .unwrap();
    drop(store);

    let mut output: Vec<u8> = Vec::new();
    car_control::bridge::serve(
        &control,
        &mut std::io::Cursor::new(b"{\"id\": 1, \"command\": \"dashboard\"}\n".to_vec()),
        &mut output,
    );
    let text = String::from_utf8(output).unwrap();
    let reply = car_machine::compat::loads(text.lines().next().unwrap()).expect("one reply line");
    let at = |value: &Value, key: &str| match value {
        Value::Object(map) => map.get(key).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    };
    let watcher = at(&at(&at(&reply, "reply"), "status"), "watcher");
    assert_eq!(
        at(&watcher, "memory_now"),
        Value::from(MEMORY as i64),
        "the dashboard's watcher: {watcher:?}"
    );
    assert_eq!(
        *scratch.asked.lock().unwrap(),
        vec![(PID as u32, STARTED)],
        "asked by the id and the start the heartbeat recorded, once"
    );
}

/// The names of the `fn`s of one `impl`/`trait` block, given the text from its opening line: (with a body, without).
fn methods(block: &str) -> (Vec<String>, Vec<String>) {
    let mut bodied = Vec::new();
    let mut bare = Vec::new();
    let mut depth = 0usize;
    let mut started = false;
    let mut signature: Option<(String, String)> = None;
    for line in block.lines() {
        if depth == 1
            && let Some(rest) = line.trim_start().strip_prefix("fn ")
        {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            signature = Some((name, String::new()));
        }
        if let Some((_, text)) = signature.as_mut() {
            text.push_str(line);
            text.push('\n');
            let open = text.find('{');
            let semi = text.find(';');
            if open.is_some() || semi.is_some() {
                let (name, _) = signature.take().unwrap();
                match (open, semi) {
                    (Some(o), Some(s)) if s < o => bare.push(name),
                    (Some(_), _) => bodied.push(name),
                    _ => bare.push(name),
                }
            }
        }
        // Braces count outside comments and string literals only.
        let mut quoted = false;
        let mut escaped = false;
        let mut previous = ' ';
        for c in line.chars() {
            if quoted {
                match c {
                    _ if escaped => escaped = false,
                    '\\' => escaped = true,
                    '"' => quoted = false,
                    _ => {}
                }
                continue;
            }
            match c {
                '/' if previous == '/' => break,
                '"' => quoted = true,
                '{' => {
                    depth += 1;
                    started = true;
                }
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
            previous = c;
        }
        if started && depth == 0 {
            break;
        }
    }
    (bodied, bare)
}

fn block<'a>(source: &'a str, opening: &str) -> &'a str {
    let at = source
        .find(opening)
        .unwrap_or_else(|| panic!("{opening:?} is not in the source"));
    &source[at..]
}

#[test]
fn every_answer_the_real_host_gives_in_place_of_a_default_the_bridges_host_hands_on() {
    let host = include_str!("../../car-control/src/host.rs");
    let wrapper = include_str!("../src/checkhost.rs");
    let (defaults, required) = methods(block(host, "pub trait Host: "));
    let (system, _) = methods(block(host, "impl Host for SystemHost {"));
    let (handed_on, _) = methods(block(wrapper, "impl Host for WatcherHost {"));
    assert!(
        defaults.len() > 20 && required.len() > 20,
        "the trait was not read: {} with a default, {} without",
        defaults.len(),
        required.len()
    );
    assert!(defaults.iter().any(|name| name == "watcher_memory"));
    // Both impls must name every required method (the compiler holds that): a scan cut short fails here, not silently.
    for name in &required {
        assert!(
            system.contains(name),
            "SystemHost's impl was not read whole: no {name}"
        );
        assert!(
            handed_on.contains(name),
            "WatcherHost's impl was not read whole: no {name}"
        );
    }
    let dropped: Vec<&String> = defaults
        .iter()
        .filter(|name| system.contains(name) && !handed_on.contains(name))
        .collect();
    assert!(
        dropped.is_empty(),
        "SystemHost answers these in place of the trait's default, and WatcherHost (the bridge's and the watcher's host) \
         does not hand them on, so the product gets the default: {dropped:?}"
    );
}
