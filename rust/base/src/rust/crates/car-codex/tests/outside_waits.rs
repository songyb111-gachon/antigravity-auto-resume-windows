//! Recovery pairing against a synthetic process inventory and exact lock holders.
#[path = "support/desktop.rs"]
mod desktop;
#[expect(dead_code, reason = "the terminal matrix runs in desktop_locks")]
#[path = "support/terminal.rs"]
mod terminal;

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use car_codex::transport::Backend;
use car_machine::json::Value;
use desktop::{Stand, home, main_path, row};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const RECEIPT: &str = "0a1b2c3d-0001-7000-8000-000000000002";
const MAIN: i64 = 10;
const DAEMON: i64 = 20;
const BORN: i64 = 120;

struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        let root = Self(home());
        fs::create_dir(root.0.join("thread-writer-locks")).unwrap();
        fs::write(root.lock(), []).unwrap();
        root
    }

    fn lock(&self) -> PathBuf {
        self.0
            .join("thread-writer-locks")
            .join(format!("{THREAD}.lock"))
    }

    fn engine(&self, relative: &str) -> String {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
        path.to_str().unwrap().to_owned()
    }

    fn backend(&self, stand: Stand, engine: &str) -> Backend {
        Backend::new(Arc::new(stand), self.0.to_str().unwrap(), engine, true, "1")
    }

    fn sends(&self) -> Vec<String> {
        match fs::read_to_string(self.0.join("sends")) {
            Ok(log) => log.lines().map(str::to_owned).collect(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => panic!("read send log: {error}"),
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn engine(args: &[String]) {
    if args == ["--version"] {
        println!("codex-cli 0.0.0-outside-test");
    } else if args == ["queue", "--help"] {
        println!("Usage: codex queue --thread <THREAD> --message <MESSAGE> --remote <ADDR>");
    } else {
        assert!(args.iter().any(|arg| arg == "queue"), "{args:?}");
        assert!(args.windows(2).any(|pair| pair == ["--thread", THREAD]));
        let root = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
        assert_eq!(root, std::env::current_dir().unwrap());
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(root.join("sends"))
            .unwrap();
        writeln!(
            log,
            "{}",
            if args.iter().any(|arg| arg == "--remote") {
                "remote"
            } else {
                "local"
            }
        )
        .unwrap();
        println!("Queued message {RECEIPT} for thread {THREAD}.");
    }
}

fn managed(root: &Home) -> String {
    root.engine(r"packages\app-server-daemon\releases\1\bin\codex.exe")
}

fn outside(main_pid: i64, main_born: i64, daemon: &str, lock: &Path) -> Stand {
    let app = main_path("26.1218.6710.0");
    let mut stand = Stand::new(
        vec![
            row(main_pid, 1, &app, main_born, true),
            row(DAEMON, 50, daemon, BORN, false),
        ],
        &[DAEMON],
    );
    terminal::shell_parent(&mut stand, 50);
    stand.signed_engines.push(daemon.into());
    stand.set_lock(lock.to_str().unwrap(), vec![(DAEMON, BORN)]);
    stand
}

fn recovery(backend: &mut Backend) -> Result<(), &'static str> {
    // These are the transport calls that the watcher's recovery adapter uses.
    let app = backend.recovery_identity(Some(THREAD)).unwrap();
    if app == Value::Null {
        assert_eq!(backend.app_look, Some("unmatched"));
        return Err(backend.app_unmatched_reason());
    }
    assert_eq!(backend.loaded(THREAD, &app).unwrap(), "loaded");
    let sent = backend.send(THREAD, &"go on".into(), None);
    assert_eq!(sent.get("outcome"), Some(&"accepted".into()), "{sent:?}");
    assert_eq!(sent.get("queue_id"), Some(&RECEIPT.into()));
    Ok(())
}

fn terminal_only() {
    let root = Home::new();
    let daemon = managed(&root);
    let stand = outside(MAIN, 100, &daemon, &root.lock());
    assert_wait(&root, stand, &daemon);
}

fn surviving_backend(restart: bool) {
    use std::sync::atomic::Ordering::Relaxed;

    let root = Home::new();
    let daemon = managed(&root);
    let mut stand = outside(MAIN, 100, &daemon, &root.lock());
    stand.client_listener = Some((MAIN as u32, DAEMON as u32));
    *stand.resource_log.lock().unwrap() = Some(Vec::new());
    let stand = Arc::new(stand);
    let mut backend = Backend::new(stand.clone(), root.0.to_str().unwrap(), &daemon, true, "1");
    let app = backend.recovery_identity(Some(THREAD)).unwrap();
    assert_ne!(app, Value::Null);
    assert_eq!(backend.loaded(THREAD, &app).unwrap(), "loaded");
    let count = stand.inventories.load(Relaxed);
    stand.resource_log.lock().unwrap().as_mut().unwrap().clear();

    stand.disconnected.store(true, Relaxed);
    if restart {
        let mut rows = stand.rows.clone();
        rows[0] = row(11, 1, &main_path("26.1218.6710.0"), 140, true);
        *stand.live_rows.lock().unwrap() = Some(rows);
        stand.advance.store(4, Relaxed);
    }
    assert_eq!(recovery(&mut backend), Err("app_server_unmatched"));
    assert!(root.sends().is_empty());
    let lock = root.lock();
    let log = stand.resource_log.lock().unwrap();
    assert!(
        log.as_ref()
            .unwrap()
            .iter()
            .any(|paths| paths == &[lock.to_str().unwrap()])
    );
    assert_eq!(
        stand.inventories.load(Relaxed) - count,
        usize::from(restart)
    );
}

fn detached() {
    surviving_backend(false);
}

fn another_home() {
    let root = Home::new();
    let app_home = Home::new();
    let daemon = managed(&root);
    let child = app_home.engine("codex.exe");
    let mut stand = outside(MAIN, 100, &daemon, &root.lock());
    stand.rows.push(row(21, MAIN, &child, 130, false));
    stand.signed_engines.push(child);
    stand.scoped_holders.insert(app_home.0.clone(), vec![21]);
    stand.set_lock(app_home.lock().to_str().unwrap(), vec![(21, 130)]);
    assert_wait(&root, stand, &daemon);
    assert!(app_home.sends().is_empty());
}

fn restarted() {
    surviving_backend(true);
}

fn assert_wait(root: &Home, stand: Stand, daemon: &str) {
    let answer = recovery(&mut root.backend(stand, daemon));
    assert_eq!(
        (answer, root.sends()),
        (Err("app_server_unmatched"), vec![])
    );
}

fn ordinary() {
    let root = Home::new();
    let idle_home = Home::new();
    let daemon = managed(&idle_home);
    let child = root.engine("codex.exe");
    let app = main_path("26.1218.6710.0");
    let rows = vec![
        row(MAIN, 1, &app, 100, true),
        row(21, MAIN, &child, 130, false),
        row(DAEMON, 50, &daemon, BORN, false),
    ];
    let mut stand = Stand::new(rows, &[21]);
    terminal::shell_parent(&mut stand, 50);
    stand.signed_engines.extend([child.clone(), daemon]);
    stand.set_lock(root.lock().to_str().unwrap(), vec![(21, 130)]);
    assert_eq!(recovery(&mut root.backend(stand, &child)), Ok(()));
    assert_eq!(root.sends(), ["local"]);
}

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg.starts_with("--case=")) {
        let name = args[0].strip_prefix("--case=").unwrap();
        run(Some(name));
    } else if args.is_empty() {
        run(None);
    } else {
        engine(&args);
    }
}

fn run(only: Option<&str>) {
    let cases: [(&str, fn()); 5] = [
        ("ordinary", ordinary),
        ("terminal-only", terminal_only),
        ("detached", detached),
        ("two-homes", another_home),
        ("restarted", restarted),
    ];
    let mut failed = Vec::new();
    for (name, case) in cases {
        if only.is_none_or(|only| only == name) {
            if std::panic::catch_unwind(case).is_err() {
                failed.push(name);
            } else {
                println!("ok {name}");
            }
        }
    }
    assert!(failed.is_empty(), "failed scenarios: {failed:?}");
}
