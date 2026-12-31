//! Children are copies of this test binary only. No app, shell or PID search.
use super::*;
use std::fs;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn child(home: &Path, mode: &str) -> Child {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "session::proof::one_open_reservation::children::worker",
        "--nocapture",
    ])
    .env("RESERVATION_FIXTURE", home)
    .env("RESERVATION_MODE", mode)
    .stdin(Stdio::null())
    .stdout(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd.spawn().unwrap()
}

fn wait(path: &Path, mut child: Option<&mut Child>) -> String {
    let started = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && text.ends_with('\n')
        {
            return text.trim_end().to_owned();
        }
        if let Some(c) = child.as_deref_mut()
            && let Some(exit) = c.try_wait().unwrap()
        {
            if path.is_file() {
                return fs::read_to_string(path).unwrap().trim_end().to_owned();
            }
            panic!("worker ended early {exit} waiting for {path:?}");
        }
        if started.elapsed() > Duration::from_secs(60) {
            if let Some(c) = child {
                let _ = c.kill();
                let _ = c.wait();
            }
            panic!("timeout {path:?}");
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn signal(home: &Path, name: &str, data: &str) {
    fs::write(home.join(name), format!("{data}\n")).unwrap();
}

#[test]
fn worker() {
    let Some(root) = std::env::var_os("RESERVATION_FIXTURE") else {
        return;
    };
    let root = PathBuf::from(root);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert!(
        root.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("car-store-proof-")
    );
    let mode = std::env::var("RESERVATION_MODE").unwrap();
    if mode == "race" {
        for a in 0..CAUSES.len() {
            for b in 0..CAUSES.len() {
                let home = root.join(format!("{a}-{b}"));
                wait(&home.join("prepared"), None);
                let store = Store::open(&home, Arc::new(StdLinks)).unwrap();
                signal(&home, "ready", "ready");
                wait(&home.join("start"), None);
                let saved = claim(&store, 1, b, THREAD);
                drop(store);
                signal(&home, "answer", if saved { "yes" } else { "no" });
            }
        }
        return;
    }
    let (cause, cut) = mode.split_once('-').unwrap();
    let cut = cut.parse::<usize>().unwrap();
    let mut store = Store::open(&root, Arc::new(StdLinks)).unwrap();
    let mut n = 0usize;
    store
        .connection
        .as_mut()
        .unwrap()
        .trace_v2(
            TraceEventCodes::SQLITE_TRACE_PROFILE,
            Some(move |event: TraceEvent<'_>| {
                if let TraceEvent::Profile(stmt, _) = event {
                    n += 1;
                    if n == cut {
                        signal(
                            &root,
                            "cut",
                            &format!("{} {}", std::process::id(), stmt.sql()),
                        );
                        std::thread::sleep(Duration::from_secs(90));
                    }
                }
            }),
        )
        .unwrap();
    assert!(claim(&store, 0, cause.parse().unwrap(), THREAD));
}

#[test]
fn two_processes() {
    let root = scratch("race");
    let mut c = child(&root, "race");
    for a in 0..CAUSES.len() {
        for b in 0..CAUSES.len() {
            let home = root.join(format!("{a}-{b}"));
            let s = fixture(&home);
            prepare(&s, 0, a, THREAD);
            prepare(&s, 1, b, THREAD);
            signal(&home, "prepared", "ready");
            wait(&home.join("ready"), Some(&mut c));
            signal(&home, "start", "go");
            let first = claim(&s, 0, a, THREAD);
            let second = wait(&home.join("answer"), Some(&mut c)) == "yes";
            assert_ne!(first, second, "{a} against {b}");
            verify(&s, THREAD, &key(usize::from(second)));
        }
    }
    assert!(c.wait().unwrap().success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn killed_after_each_statement() {
    for cause in [0, 6] {
        let mut committed = false;
        for cut in 1..=80 {
            let home = scratch("crash");
            let store = fixture(&home);
            prepare(&store, 0, cause, THREAD);
            drop(store);
            let mut c = child(&home, &format!("{cause}-{cut}"));
            let seen = wait(&home.join("cut"), Some(&mut c));
            let (pid, sql) = seen.split_once(' ').unwrap();
            assert_eq!(pid.parse::<u32>().unwrap(), c.id());
            c.kill().unwrap();
            c.wait().unwrap();
            committed = sql == "COMMIT";
            let db = Connection::open(home.join("state.sqlite")).unwrap();
            let adv = Connection::open(path(&home)).unwrap();
            let count =
                |db: &Connection, sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
            // Inspect before a Store open could rebuild the derived table.
            let expected = i64::from(committed);
            assert_eq!(
                count(&db, "SELECT count(*) FROM sqlite5_one_open_reservation"),
                expected,
                "{seen}"
            );
            assert_eq!(
                count(
                    &db,
                    "SELECT count(*) FROM interruptions WHERE state='submitting'"
                ),
                if plug(cause) { 0 } else { expected }
            );
            assert_eq!(
                count(&adv, "SELECT count(*) FROM records WHERE state='in_flight'"),
                if plug(cause) { expected } else { 0 }
            );
            assert_eq!(
                count(&adv, "SELECT count(*) FROM spend"),
                if plug(cause) { expected } else { 0 }
            );
            drop((db, adv));
            let store = Store::open(&home, Arc::new(StdLinks)).unwrap();
            assert_eq!(claim(&store, 0, cause, THREAD), !committed);
            drop(store);
            fs::remove_dir_all(home).unwrap();
            if committed {
                eprintln!("cause {cause}: killed after each of {cut} statements");
                break;
            }
        }
        assert!(committed);
    }
}
