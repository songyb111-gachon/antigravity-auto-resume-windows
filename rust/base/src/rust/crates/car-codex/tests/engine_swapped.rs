//! An engine in a folder every account of the PC may change, trusted by its signature: every start of it reads the
//! signature again and holds the file from there to the process, and another program put in its place - of the same size
//! and time, so that nothing of it looks changed - is never started. In a folder nobody else may change nothing is read
//! again.
//!
//! Its own harness (`harness = false`): with no arguments it is the test; started as `codex.exe` (a copy in a scratch
//! folder) it is the engine, or the program put in its place, and says in `started.log` beside it which of the two.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use car_codex::errors::{Error, Result};
use car_codex::pairing;
use car_codex::system::System;
use car_codex::transport::{Backend, LaunchGuard, Raised};
use car_machine::json::Value;
use car_platform::spawn::{Spawn, Starter, SystemStarter};

const THREAD: &str = "11111111-2222-4333-8444-555555555555";
/// A byte of the text every program begins with ("This program cannot be run in DOS mode"), which nothing reads.
const MARK: u64 = 0x50;

fn mark(program: &Path) -> u8 {
    let mut file = std::fs::File::open(program).expect("a program");
    let mut byte = [0];
    file.seek(SeekFrom::Start(MARK)).expect("its start");
    file.read_exact(&mut byte).expect("its start");
    byte[0]
}

/// Whose signature each program carries is its mark's: the engine's is this test's own.
struct Signed {
    own: u8,
    read: Mutex<usize>,
}

impl System for Signed {
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn resource_users(&self, _paths: &[String]) -> Result<Vec<Value>> {
        Ok(Vec::new())
    }
    fn process_identity(&self, _pid: &Value) -> Result<Value> {
        Err(Error::Os)
    }
    fn signer(&self, path: &str) -> std::result::Result<String, Option<&'static str>> {
        *self.read.lock().unwrap() += 1;
        let ours = mark(Path::new(path)) == self.own;
        Ok(if ours {
            pairing::OPENAI_SIGNER
        } else {
            "Somebody Else"
        }
        .to_owned())
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

/// The engine's part, and that of the program put in its place.
fn engine(args: &[String]) {
    let me = std::env::current_exe().expect("this program");
    let mut log = std::fs::File::options()
        .create(true)
        .append(true)
        .open(me.with_file_name("started.log"))
        .expect("the log");
    writeln!(log, "{}", mark(&me)).expect("the log");
    let since = Instant::now();
    while me.with_file_name("slow").exists() && since.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let asked = |word: &str| args.iter().any(|each| each == word);
    if asked("--version") {
        println!("codex-cli 0.0.0-swapped");
    } else if asked("--help") {
        println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
    } else if asked("--thread") {
        println!("Queued message 66666666-7777-4888-8999-aaaaaaaaaaaa for thread {THREAD}.");
    } else {
        std::process::exit(1);
    }
}

struct Place {
    folder: PathBuf,
    system: Arc<Signed>,
    backend: Backend,
}

impl Place {
    fn new(name: &str, open: bool) -> Place {
        let folder = std::env::temp_dir().join(format!("car-engine-{name}-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("home")).unwrap();
        // The temporary folder may be open to more than this account.
        let own = car_platform::kernel::user_sid().unwrap();
        assert!(car_platform::restart::private_folder(&folder, &own));
        if open {
            let icacls =
                Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\icacls.exe");
            let words = [
                &icacls.to_string_lossy(),
                &folder.to_string_lossy(),
                "/grant",
                "*S-1-1-0:(OI)(CI)(M)",
            ];
            let done = SystemStarter.run(&Spawn::new(words), Duration::from_secs(60));
            assert_eq!(done.unwrap(), 0);
        }
        let own = std::env::current_exe().unwrap();
        let exe = folder.join("codex.exe");
        std::fs::copy(&own, &exe).unwrap();
        let system = Arc::new(Signed {
            own: mark(&own),
            read: Mutex::new(0),
        });
        let home = folder.join("home");
        let (home, exe) = (home.to_string_lossy(), exe.to_string_lossy());
        let backend = Backend::new(system.clone(), &home, &exe, false, "0.6.29");
        Place {
            folder,
            system,
            backend,
        }
    }
    /// How often the signature was read since the last look, and which programs were started: true the engine.
    fn seen(&self) -> (usize, Vec<bool>) {
        let log = self.folder.join("started.log");
        let started = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(log);
        let ours = |line: &str| line == self.system.own.to_string();
        let read = std::mem::take(&mut *self.system.read.lock().unwrap());
        (read, started.lines().map(ours).collect())
    }
    /// The engine replaced by another program (or put back), of its size and its time.
    fn swap(&self) {
        let (exe, other) = (self.folder.join("codex.exe"), self.folder.join("other.exe"));
        std::fs::copy(&exe, &other).unwrap();
        let time = std::fs::metadata(&exe).unwrap().modified().unwrap();
        let byte = mark(&other) ^ 1;
        let mut file = std::fs::File::options().write(true).open(&other).unwrap();
        file.seek(SeekFrom::Start(MARK)).unwrap();
        file.write_all(&[byte]).unwrap();
        file.set_modified(time).unwrap();
        drop(file);
        std::fs::rename(other, exe).unwrap();
    }
    /// Whether the engine's file can be moved out of the way and back, as Codex's own update moves it.
    fn moves(folder: &Path) -> bool {
        let (exe, old) = (folder.join("codex.exe"), folder.join("old.exe"));
        let moved = std::fs::rename(&exe, &old).is_ok();
        if moved {
            std::fs::rename(old, exe).unwrap();
        }
        moved
    }
    fn send(&mut self) -> (Value, Value) {
        let said = self.backend.send(THREAD, &Value::from("keep going"), None);
        let get = |key: &str| said.get(key).cloned().unwrap_or(Value::Null);
        (get("outcome"), get("error_code"))
    }
}
/// A launch guard - the store's write lock - that says how often the signature was read before it was entered and by the
/// time it was left, and whether the engine could be moved while it was held.
struct Watched {
    folder: PathBuf,
    system: Arc<Signed>,
    said: Vec<(usize, bool)>,
}
impl Watched {
    fn new(place: &Place) -> Watched {
        Watched {
            folder: place.folder.clone(),
            system: place.system.clone(),
            said: Vec::new(),
        }
    }
    fn look(&mut self) {
        let read = *self.system.read.lock().unwrap();
        self.said.push((read, Place::moves(&self.folder)));
    }
}
impl LaunchGuard for Watched {
    fn enter(&mut self) -> std::result::Result<Value, Raised> {
        self.look();
        Ok(Value::Bool(true))
    }
    fn exit(&mut self) -> std::result::Result<(), Raised> {
        self.look();
        Ok(())
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let engines = ["--version", "--help", "--thread", "app-server"];
    if args.iter().any(|each| engines.contains(&each.as_str())) {
        return engine(&args);
    }

    // Nobody else may change it: read once, however often it is started - `--version`, `queue --help`, the send, the app
    // server and the schema's two forms.
    let mut place = Place::new("private", false);
    assert_eq!(place.send().0, Value::from("accepted"));
    let _ = place.backend.usage();
    let _ = car_codex::schema::ask_schema(&place.backend);
    assert_eq!(place.seen(), (1, vec![true; 6]));
    drop(place);

    // Anybody may: once to trust it, and once more for each start.
    let mut place = Place::new("open", true);
    assert_eq!(place.send().0, Value::from("accepted"));
    let _ = place.backend.usage();
    let _ = car_codex::schema::ask_schema(&place.backend);
    assert_eq!(place.seen(), (7, vec![true; 6]));

    // While it answers it is nobody's: Codex updates itself by moving that file.
    let mut place = Place::new("slow", true);
    let slow = place.folder.join("slow");
    std::fs::write(&slow, "").unwrap();
    let folder = place.folder.clone();
    std::thread::scope(|scope| {
        let asked = scope.spawn(|| place.backend.compatible());
        while !folder.join("started.log").exists() {
            assert!(!asked.is_finished(), "nothing was started");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(200));
        let moves = Place::moves(&folder);
        std::fs::remove_file(&slow).unwrap();
        assert_eq!(asked.join().unwrap(), Ok(()));
        assert!(moves, "held for as long as it answered");
    });
    place.seen();

    // A send reads it before it takes the store's write lock and holds it from there: what was read is what is started.
    let prompt = Value::from("keep going");
    let mut guard = Watched::new(&place);
    place.backend.send(THREAD, &prompt, Some(&mut guard));
    assert_eq!(guard.said, [(1, false), (1, true)], "send");
    assert_eq!(place.seen(), (1, vec![true]));
    let mut guard = Watched::new(&place);
    place.backend.send_within(THREAD, &prompt, &mut |body| {
        guard.look();
        body(true);
        guard.look();
        Ok(())
    });
    assert_eq!(guard.said, [(1, false), (1, true)], "send_within");
    assert_eq!(place.seen(), (1, vec![true]));
    // One the guard refuses is let go.
    place.backend.send_within(THREAD, &prompt, &mut |_| Ok(()));
    assert!(Place::moves(&place.folder));
    assert_eq!(place.seen(), (1, vec![]));

    // Swapped after it was looked at: no route starts the other program, and the next look says what it says of every
    // engine that is not trusted.
    type Start = fn(&mut Place);
    let routes: [(&str, Start); 3] = [
        ("send", |place| {
            let said = ("not_started", "queue_spawn_failed");
            assert_eq!(place.send(), (said.0.into(), said.1.into()));
        }),
        ("usage", |place| {
            let _ = place.backend.usage();
        }),
        ("schema", |place| {
            let _ = car_codex::schema::ask_schema(&place.backend);
        }),
    ];
    for (name, start) in routes {
        place.swap();
        start(&mut place);
        assert_eq!(
            place.seen().1,
            Vec::<bool>::new(),
            "{name}: the other program was started"
        );
        let untrusted = Err(Error::Adapter("unsupported_codex_location"));
        assert_eq!(place.backend.compatible(), untrusted, "{name}");
        // The engine back in its place is the engine again.
        place.swap();
        pairing::reset();
        assert_eq!(place.backend.compatible(), Ok(()), "{name}");
        place.seen();
    }
    println!("ok");
}
