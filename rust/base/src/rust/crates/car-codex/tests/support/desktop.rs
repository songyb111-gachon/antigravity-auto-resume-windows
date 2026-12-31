//! A synthetic Windows process list, resource owners and scratch databases for desktop pairing tests.

use std::path::PathBuf;
use std::sync::Mutex;

use car_codex::errors::{Error, Result};
use car_codex::pairing;
use car_codex::system::{System, object};
use car_machine::domain::ids::codex_app_family;
use car_machine::json::Value;

const NATIVE: &str = "C:\\Program Files";

pub fn main_path(version: &str) -> String {
    format!("{NATIVE}\\WindowsApps\\OpenAI.Codex_{version}_x64__2p2nqsd0c76g0\\app\\ChatGPT.exe")
}

type Holders = Vec<(i64, i64)>;

pub struct Stand {
    /// Ordered (connecting client, listener).
    pub client_listener: Option<(u32, u32)>,
    pub refused: Option<u32>,
    pub writable: bool,
    pub profile: Option<String>,
    pub unlisted: Option<i64>,
    pub rows: Vec<Value>,
    pub live_rows: Mutex<Option<Vec<Value>>>,
    pub disconnected: std::sync::atomic::AtomicBool,
    pub advance: std::sync::atomic::AtomicU64,
    pub resource_log: Mutex<Option<Vec<Vec<String>>>>,
    pub inventories: std::sync::atomic::AtomicUsize,
    pub reads: std::sync::atomic::AtomicUsize,
    pub holders: Mutex<Vec<i64>>,
    pub scoped_holders: std::collections::BTreeMap<PathBuf, Vec<i64>>,
    locks: Mutex<std::collections::BTreeMap<String, Holders>>,
    pub signed_engines: Vec<String>,
    pub packages: Option<Vec<car_codex::system::PackageRecord>>,
    pub native: Option<String>,
    pub elapsed: u64,
    /// Package records, manifest opens, root lists and path resolutions.
    pub questions: Mutex<[usize; 4]>,
    pub switch: Mutex<Option<(i64, Value)>>,
    changed: Mutex<Option<(i64, Value)>>,
}

impl Stand {
    pub fn new(rows: Vec<Value>, holders: &[i64]) -> Stand {
        pairing::reset();
        Stand {
            client_listener: None,
            refused: None,
            writable: false,
            profile: None,
            unlisted: None,
            rows,
            live_rows: Default::default(),
            disconnected: Default::default(),
            advance: Default::default(),
            resource_log: Default::default(),
            inventories: Default::default(),
            reads: Default::default(),
            holders: Mutex::new(holders.to_vec()),
            scoped_holders: Default::default(),
            locks: Mutex::default(),
            signed_engines: Vec::new(),
            packages: None,
            native: None,
            elapsed: 0,
            questions: Mutex::default(),
            switch: Mutex::default(),
            changed: Mutex::default(),
        }
    }

    pub fn set_lock(&self, path: &str, users: Holders) {
        self.locks.lock().unwrap().insert(path.into(), users);
    }

    fn created(&self, pid: i64) -> Option<(String, i64)> {
        let live = self.live_rows.lock().unwrap();
        live.as_ref()
            .unwrap_or(&self.rows)
            .iter()
            .find_map(|row| match row {
                Value::Object(map) if map.get("pid") == Some(&Value::from(pid)) => {
                    let path = match map.get("path") {
                        Some(Value::Str(text)) => text.as_str()?.to_owned(),
                        _ => return None,
                    };
                    let created = match map.get("created") {
                        Some(Value::Int(at)) => at.as_i64()?,
                        _ => return None,
                    };
                    Some((path, created))
                }
                _ => None,
            })
    }
}

impl System for Stand {
    fn env(&self, name: &str) -> Option<String> {
        if name == "USERPROFILE" {
            return self.profile.clone();
        }
        name.eq_ignore_ascii_case("ProgramW6432")
            .then(|| self.native.as_deref().unwrap_or(NATIVE).to_owned())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.inventories
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut rows = self
            .live_rows
            .lock()
            .unwrap()
            .as_ref()
            .unwrap_or(&self.rows)
            .clone();
        if let Some(pid) = self.unlisted {
            rows.retain(
                |row| !matches!(row,Value::Object(m) if m.get("pid")==Some(&Value::from(pid))),
            );
        }
        Ok(rows)
    }
    fn resource_users(&self, paths: &[String]) -> Result<Vec<Value>> {
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if let Some(log) = self.resource_log.lock().unwrap().as_mut() {
            assert!(log.len() < 96, "unexpected polling");
            log.push(paths.to_vec());
        }
        let mut users = Vec::new();
        if paths.iter().any(|path| path.ends_with(".lock")) {
            *self.changed.lock().unwrap() = self.switch.lock().unwrap().take();
            let locks = self.locks.lock().unwrap();
            for path in paths {
                if let Some(owners) = locks.get(path) {
                    for owner in owners {
                        if !users.contains(owner) {
                            users.push(*owner);
                        }
                    }
                }
            }
        }
        if paths.iter().any(|path| !path.ends_with(".lock")) {
            // Preserve deliberately repeated database rows in the pairing tests.
            let default = self.holders.lock().unwrap();
            let holders = paths
                .iter()
                .filter_map(|path| std::path::Path::new(path).parent())
                .find_map(|home| self.scoped_holders.get(home))
                .unwrap_or(&default);
            users.extend(
                holders
                    .iter()
                    .filter_map(|pid| self.created(*pid).map(|(_, created)| (*pid, created))),
            );
        }
        Ok(users
            .into_iter()
            .map(|(pid, created)| {
                object(vec![
                    ("pid", Value::from(pid)),
                    ("created", Value::from(created)),
                ])
            })
            .collect())
    }
    fn process_identity(&self, pid: &Value) -> Result<Value> {
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Value::Int(pid) = pid else {
            return Err(Error::Os);
        };
        let pid = pid.as_i64().ok_or(Error::Os)?;
        if let Some((_, live)) = self
            .changed
            .lock()
            .unwrap()
            .take_if(|(changed, _)| *changed == pid)
        {
            return Ok(live);
        }
        let (path, created) = self.created(pid).ok_or(Error::Os)?;
        Ok(object(vec![
            ("pid", Value::from(pid)),
            ("path", Value::from(path.to_lowercase().as_str())),
            ("created", Value::from(created)),
        ]))
    }
    fn trusted_process(&self, pid: u32) -> bool {
        self.refused != Some(pid)
    }
    fn private_image(&self, _: &str) -> bool {
        !self.writable
    }
    fn connected(&self, main: u32, writer: u32) -> bool {
        !self.disconnected.load(std::sync::atomic::Ordering::Relaxed)
            && self.client_listener == Some((main, writer))
    }
    fn signer(&self, path: &str) -> std::result::Result<String, Option<&'static str>> {
        if self
            .signed_engines
            .iter()
            .any(|known| known.eq_ignore_ascii_case(path))
        {
            return Ok(pairing::OPENAI_SIGNER.to_owned());
        }
        Err(None)
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0 + (self.elapsed + self.advance.load(std::sync::atomic::Ordering::Relaxed)) as f64
    }
    fn resolve(&self, text: &str) -> Option<String> {
        self.questions.lock().unwrap()[3] += 1;
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        true
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        self.questions.lock().unwrap()[2] += 1;
        Ok(self
            .packages
            .iter()
            .flatten()
            .map(|p| p.root.clone())
            .collect())
    }
    fn package_records(&self, family: &str) -> Result<Vec<car_codex::system::PackageRecord>> {
        self.questions.lock().unwrap()[0] += 1;
        assert_eq!(family, codex_app_family());
        self.packages.clone().ok_or(Error::Os)
    }
    fn open_manifest(&self, file: &str) -> std::io::Result<std::fs::File> {
        self.questions.lock().unwrap()[1] += 1;
        std::fs::File::open(file)
    }
}

pub fn row(pid: i64, parent: i64, path: &str, created: i64, family: bool) -> Value {
    object(vec![
        ("pid", Value::from(pid)),
        ("parent", Value::from(parent)),
        ("path", Value::from(path)),
        ("created", Value::from(created)),
        (
            "family",
            if family {
                Value::from(codex_app_family().as_str())
            } else {
                Value::Null
            },
        ),
    ])
}

/// A Codex home of its own, with the newest state and queue databases the holders are asked about.
pub fn home() -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // By its long name: a runner's %TEMP% is `RUNNER~1`, and the product names an engine as Windows does.
    let temp = std::env::temp_dir();
    let temp = car_platform::setup::long_path(&temp).unwrap_or(temp);
    let root = temp.join(format!("car-desktop-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    for name in ["state_5.sqlite", "queue_1.sqlite", "state_4.sqlite"] {
        std::fs::write(root.join(name), b"").unwrap();
    }
    root
}
