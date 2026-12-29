//! What the tests share: folders of their own, a ground that says yes, and the two programs in `examples`.
#![allow(dead_code)]
use antigravity_io::clock::{Clock, SystemClock};
use antigravity_io::files;
use antigravity_io::home;
use antigravity_io::relay::Folders;
use antigravity_io::relay::child::Launcher;
use antigravity_io::relay::worker::{Asked, Ground, Standing};
use app_antigravity::relay::name::{HomeKind, attempt_file};
use app_antigravity::relay::watcher::{Draft, DraftFacts};
use app_antigravity::relay::worker::{ClaimRow, Evidence};
use std::fs::{self, File};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const CONVERSATION: &str = "0a1b2c3d-0001-4000-8000-000000000001";
/// When every reservation of the tests was claimed.
pub const CLAIMED: f64 = 1_767_225_000.25;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
static NEXT: AtomicU32 = AtomicU32::new(0);

/// A new folder below the scratch path, removed at the end of a test that passed.
pub struct Scene {
    pub root: PathBuf,
}
impl Scene {
    pub fn new(name: &str) -> Self {
        let base = std::env::var_os("S_AIO_SCRATCH").map_or_else(
            || {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .ancestors()
                    .nth(2)
                    .unwrap()
                    .join("target")
                    .join("scratch")
            },
            PathBuf::from,
        );
        let number = NEXT.fetch_add(1, Ordering::SeqCst);
        let root = base
            .join("scenes")
            .join(format!("{name}-{}-{number}", std::process::id()));
        fs::create_dir_all(root.join("starts")).expect("a scene");
        fs::create_dir_all(root.join("desktop")).expect("a scene");
        Self { root }
    }
    pub fn folders(&self) -> Folders {
        Folders::open(&self.root.join("relay")).expect("the protocol's folders")
    }
    pub fn at(&self, name: &str) -> PathBuf {
        self.root.join("relay").join(name)
    }
    pub fn names(&self, folder: &str) -> Vec<String> {
        let (all, whole) = files::list(&self.at(folder), 100_000).expect("a folder");
        assert!(whole);
        all.into_iter().map(|one| one.name).collect()
    }
    /// How often a child was started for this marker, and what it was given.
    pub fn starts(&self, marker: &str) -> Vec<String> {
        let digits = digits(marker);
        fs::read_dir(self.root.join("starts"))
            .expect("starts")
            .map(|entry| entry.expect("a start").path())
            .filter(|path| {
                let name = path.file_name().and_then(|name| name.to_str());
                name.is_some_and(|name| name.starts_with(digits))
            })
            .map(|path| fs::read_to_string(path).expect("a start"))
            .collect()
    }
}
impl Drop for Scene {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            // Only test teardown may release the read-only claims. Never follow
            // a junction substituted for a folder by a link test.
            let claims = self.at("claims");
            if files::plain_folder(&self.root.join("relay"), false).is_ok()
                && files::plain_folder(&claims, false).is_ok()
                && let Ok((entries, _)) = files::list(&claims, 20_000)
            {
                for entry in entries {
                    if entry.plain_file
                        && app_antigravity::relay::name::is_request_id(&entry.name)
                        && let Ok(meta) = fs::symlink_metadata(claims.join(&entry.name))
                        && meta.permissions().readonly()
                    {
                        let mut permissions = meta.permissions();
                        // Windows has a read-only attribute, no Unix write bits.
                        #[cfg(windows)]
                        #[allow(clippy::permissions_set_readonly_false)]
                        permissions.set_readonly(false);
                        let _ = fs::set_permissions(claims.join(entry.name), permissions);
                    }
                }
            }
            let _ = fs::remove_dir_all(&self.root);
        }
    }
}

pub fn digits(marker: &str) -> &str {
    let from = marker.rfind(':').expect("a marker") + 1;
    &marker[from..marker.len() - 1]
}
/// A marker for the number, and different ones for different numbers.
pub fn marker(number: u64) -> String {
    format!("[antigravity-auto-resume:{number:016x}]")
}
pub fn text(marker: &str) -> String {
    format!("Go on with \"this\", %PATH% & 계속 \u{1F680}\\\n\n{marker}")
}

/// One of the programs in `examples`, which `cargo test -p antigravity-io` builds beside the tests.
pub fn program(name: &str) -> PathBuf {
    let own = std::env::current_exe().expect("this test");
    let file = format!("examples/{name}.exe");
    // Where cargo puts a test below the target folder has changed before.
    let found = own
        .ancestors()
        .map(|folder| folder.join(&file))
        .find(|path| path.is_file());
    found.unwrap_or_else(|| {
        panic!("{file} is not built: run all tests of the crate, or `cargo build --examples` first")
    })
}
/// A process a test started. It is ended by its number where the test ends, whatever way the test ends.
pub struct Own(Child);
impl std::ops::Deref for Own {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.0
    }
}
impl std::ops::DerefMut for Own {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.0
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        // One that has been waited for is not touched: its number may be another's by now.
        if matches!(self.0.try_wait(), Ok(None)) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}
/// Start a program of the tests' own, with no window.
pub fn start(program: &Path, words: &[String]) -> Own {
    let child = Command::new(program)
        .args(words)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .expect("a program of the tests");
    Own(child)
}
pub fn until(what: &str, seconds: u64, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(
            begun.elapsed() < Duration::from_secs(seconds),
            "waited too long: {what}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A ground that says yes to everything, over a lock two processes can share. Tests turn single answers round.
pub struct Yes {
    pub root: PathBuf,
    pub child_code: i64,
    pub child_wait_ms: u64,
    pub alive: AtomicBool,
    pub idle: AtomicBool,
    pub enabled: AtomicBool,
    pub consent: AtomicBool,
    pub in_order: AtomicBool,
    pub launches: AtomicBool,
    pub chosen: Option<String>,
}
impl Yes {
    pub fn new(root: &Path) -> Self {
        let yes = || AtomicBool::new(true);
        Self {
            root: root.to_owned(),
            child_code: 0,
            child_wait_ms: 0,
            alive: yes(),
            idle: yes(),
            enabled: yes(),
            consent: yes(),
            in_order: yes(),
            launches: yes(),
            chosen: None,
        }
    }
    pub fn home_key(&self) -> String {
        home::key(HomeKind::Relay, &self.root.join("desktop")).expect("a key")
    }
}
impl Ground for Yes {
    fn launcher(&self) -> Option<Launcher> {
        let words = [
            self.root.join("starts").into_os_string(),
            self.child_code.to_string().into(),
            self.child_wait_ms.to_string().into(),
        ];
        self.launches
            .load(Ordering::SeqCst)
            .then(|| Launcher::new(program("counter"), words.to_vec()))?
    }
    fn model_permitted(&self, asked: &Asked) -> Option<bool> {
        Some(asked.model == self.chosen)
    }
    fn standing(&self, _: &Asked) -> Standing {
        Standing {
            home_key: Some(self.home_key()),
            idle: Some(self.idle.load(Ordering::SeqCst)),
        }
    }
    fn app_alive(&self) -> Option<bool> {
        Some(self.alive.load(Ordering::SeqCst))
    }
    fn plugin_enabled(&self) -> Option<bool> {
        Some(self.enabled.load(Ordering::SeqCst))
    }
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        let lock = File::create(self.root.join("store.lock")).expect("the lock's file");
        lock.lock().expect("the lock");
        let consent = Some(self.consent.load(Ordering::SeqCst));
        if asked.record_claim.is_some() {
            go(Evidence::Record {
                // The relay looks for itself; this is the most dangerous wrong word.
                attempted: Some(false),
                bound: Some(true),
                permitted: consent,
                still_bound: Some(true),
            });
        } else {
            let from = asked.text.rfind('[').expect("a marker");
            let row = ClaimRow {
                interruption_id: digits(&asked.text),
                marker: &asked.text[from..],
                home_key: "record",
                submitting: true,
                legacy: false,
                submitted_at: Some(CLAIMED),
            };
            go(Evidence::Recovery {
                rows: &[row],
                record_home_key: "record",
                permitted: consent,
                unchanged: Some(true),
                same_stop: Some(true),
            });
        }
        lock.unlock().expect("the lock let go");
        self.in_order.load(Ordering::SeqCst)
    }
}

/// How long the watcher of one of many requests waits, in seconds. Half of them end just when the relay takes the request; the
/// others, near `most` milliseconds, leave a slow PC the time to start the child; an answer ends them early. `python/side.py` has the same rule.
pub fn a_wait(number: u64, most: u64) -> f64 {
    let any = number.wrapping_mul(2_654_435_761);
    let wait = if number.is_multiple_of(2) {
        any % 250
    } else {
        most - any % 250
    };
    wait as f64 / 1000.0
}

/// The name of the reservation's marker in this ground.
pub fn attempt_of(marker: &str) -> String {
    attempt_file(digits(marker), CLAIMED).expect("a name")
}

/// A draft to the relay that runs now.
pub fn draft(folders: &Folders, home_key: &str, id: &str, marker: &str) -> Draft {
    // On a PC with much to do a heartbeat can be late for once.
    let mut relay = None;
    until("a relay that runs", 60, || {
        relay = folders.status(|| SystemClock.wall()).identity();
        relay.is_some()
    });
    Draft::new(DraftFacts {
        id,
        conversation: CONVERSATION,
        text: &text(marker),
        relay,
        home_key: Some(home_key),
        record_claim: None,
    })
    .expect("a draft, with a relay that runs")
}
