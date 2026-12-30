mod support;
use antigravity_io::{
    clock::{Clock, SystemClock},
    home, nonce,
    relay::Folders,
};
#[path = "support/consent.rs"]
mod consent;
use app_antigravity::relay::{
    Outcome, Refusal,
    document::Identity,
    name::HomeKind,
    watcher::{Draft, DraftFacts},
    worker::{Place, Ready},
};
use consent::Consent;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Child,
    sync::OnceLock,
    time::{Duration, Instant},
};
use support::*;

fn helper() -> &'static [u8] {
    static BUILT: OnceLock<Vec<u8>> = OnceLock::new();
    BUILT.get_or_init(|| {
        let dir = Scratch::new();
        let exe = dir.0.join("stand.exe");
        let ok = hidden("rustc")
            .args(["--edition=2024", "tests/support/tree.rs", "-o"])
            .arg(&exe)
            .env("TEMP", &dir.0)
            .env("TMP", &dir.0)
            .status()
            .unwrap();
        assert!(ok.success());
        fs::read(exe).unwrap()
    })
}

const CONFIG: &str = "config/config.json";
const BIN: &str = "Programs/Antigravity";
const TEXT: &str = "Continue \"이어서\" %PATH% &\n[antigravity-auto-resume:abababababababab]";

struct Tree {
    children: Vec<Child>,
    watcher: Option<Child>,
    test: Scratch,
    folders: Folders,
}
impl Tree {
    fn new() -> Self {
        let test = Scratch::new();
        let root = &test.0;
        for folder in [
            "desktop",
            "config",
            "tools",
            "Programs/Antigravity/resources/bin",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in ["Antigravity.exe", "resources/bin/language_server.exe"] {
            fs::write(root.join(BIN).join(file), helper()).unwrap();
        }
        fs::write(root.join("tools/agentapi.bat"), "exit /b 99").unwrap();
        fs::write(root.join(CONFIG), br#"{"plugins":{}}"#).unwrap();
        let db =
            rusqlite::Connection::open(root.join("desktop/conversation_summaries.db")).unwrap();
        db.execute_batch("CREATE TABLE conversation_summaries (conversation_id TEXT PRIMARY KEY,
            parent_conversation_id TEXT,nesting_depth INTEGER,status TEXT,step_count INTEGER,
            last_user_input_step_index INTEGER,not_fully_idle INTEGER,killed INTEGER,raw_summary BLOB)").unwrap();
        db.execute("INSERT INTO conversation_summaries VALUES (?,'',0,'CASCADE_RUN_STATUS_IDLE',4,2,0,0,?)",
            rusqlite::params![ID,vec![40u8,1,224,1,1]]).unwrap();
        let folders = Folders::open(&root.join("relay")).unwrap();
        Self {
            test,
            folders,
            children: vec![],
            watcher: None,
        }
    }
    fn root(&self) -> &Path {
        &self.test.0
    }
    fn status(&self) -> Option<Identity> {
        self.folders.status(|| SystemClock.wall()).identity()
    }

    fn spawn(&mut self, tag: &str, mode: &str, address: bool) -> PathBuf {
        let root = self.root();
        let mut cmd = self.test.command(root.join(BIN).join("Antigravity.exe"));
        let relay = if mode == "test" {
            std::env::current_exe().unwrap()
        } else {
            PathBuf::from(RELAY)
        };
        cmd.arg("desktop")
            .arg(tag)
            .arg(relay)
            .arg(mode)
            .env("PATH", root.join("tools"))
            // As on every PC. The app hands its own on to what it starts.
            .env(
                "PATHEXT",
                ".COM;.EXE;.BAT;.CMD;.VBS;.VBE;.JS;.JSE;.WSF;.WSH;.MSC",
            );
        if tag == "extensions" {
            cmd.env("PATHEXT", ".EXE;.CMD");
        }
        if mode == "test" {
            cmd.env(HOME, root).env(FALLBACK, root.join("wrong"));
        } else {
            cmd.env(HOME, "").env(FALLBACK, root);
        }
        if address {
            cmd.env(ADDRESS, "");
        }
        if mode == "custom" {
            cmd.env("LOCALAPPDATA", root.join("elsewhere"));
        }
        let pid = root.join(format!("{tag}-relay"));
        self.children.push(cmd.spawn().unwrap());
        pid
    }
    fn start(&mut self, tag: &str, mode: &str, address: bool) -> Identity {
        let pid = self.spawn(tag, mode, address);
        until(|| {
            let id = fs::read_to_string(&pid)
                .ok()
                .and_then(|v| v.parse::<u64>().ok());
            id.is_some() && self.status().map(|run| run.pid) == id
        });
        self.status().unwrap()
    }
    fn send(&mut self, text: &str, model: &str) -> String {
        use std::{
            io::{BufRead, BufReader, Write},
            process::Stdio,
        };
        let watcher = self.watcher.get_or_insert_with(|| {
            self.test
                .reference("send")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap()
        });
        let message = serde_json::json!([ID, text, model]);
        writeln!(watcher.stdin.as_mut().unwrap(), "{message}").unwrap();
        let mut reply = String::new();
        BufReader::new(watcher.stdout.as_mut().unwrap())
            .read_line(&mut reply)
            .unwrap();
        reply.trim().to_owned()
    }
    fn starts(&self) -> Vec<u8> {
        fs::read(self.root().join("starts")).unwrap_or_default()
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::write(self.root().join("end"), "");
        if let Some(watcher) = &mut self.watcher {
            let _ = watcher.wait();
        }
        for child in &mut self.children {
            let _ = child.wait();
        }
    }
}

#[test]
#[ignore = "started only beneath the stand-in language server"]
fn store_side() {
    if std::env::var_os("PLUGIN_TEST_SIDE").is_some() {
        assert!(
            std::env::current_dir()
                .unwrap()
                .starts_with(repo().join("rust/target/scratch"))
        );
        std::thread::spawn(|| {
            let start = Instant::now();
            while !Path::new("end").exists() && start.elapsed() < Duration::from_secs(240) {
                std::thread::sleep(Duration::from_millis(30));
            }
            std::process::exit(0);
        });
        std::process::exit(antigravity_plugin::sidecar(&Consent::new()).into());
    }
}

#[test]
fn watcher_sends_once_through_only_the_newest_relay() {
    let mut tree = Tree::new();
    let old = tree.start("first", "production", true);
    assert_eq!(tree.send(TEXT, ""), "refused:consent");
    assert!(tree.starts().is_empty());
    let new = tree.start("second", "test", true);
    assert!(new.started_at > old.started_at);
    let beat: serde_json::Value =
        serde_json::from_slice(&fs::read(tree.root().join("relay/heartbeat.json")).unwrap())
            .unwrap();
    let plugin: serde_json::Value = serde_json::from_slice(
        &fs::read(support::repo().join("antigravity-plugin/plugin.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(beat["version"], plugin["version"]);
    assert_eq!(tree.send(TEXT, ""), "sent");
    assert_eq!(tree.send(TEXT, ""), "unanswered");
    let expected = format!("agentapi\0send-message\0--as-user\0{ID}\0{TEXT}\0");
    assert_eq!(tree.starts(), expected.as_bytes());
    let change = |n| TEXT.replace("abababababababab", &format!("{n:016x}"));
    assert_eq!(tree.send(&change(1), "claude-sample"), "refused:model");
    for (n, bytes) in [
        (
            2,
            br#"{"plugins":{"antigravity-auto-resume":{"enabled":false}}}"#.to_vec(),
        ),
        (3, b"{".to_vec()),
        (
            4,
            [br#"{"plugins":{}}"#.as_slice(), &vec![32; 65537]].concat(),
        ),
    ] {
        fs::write(tree.root().join(CONFIG), bytes).unwrap();
        assert_eq!(tree.send(&change(n), ""), "refused:disabled");
    }
    fs::remove_file(tree.root().join(CONFIG)).unwrap();
    assert_eq!(tree.send(&change(5), ""), "refused:disabled");
    fs::write(tree.root().join(CONFIG), br#"{"plugins":{}}"#).unwrap();
    fs::write(tree.root().join("tools/agentapi.exe"), "").unwrap();
    assert_eq!(tree.send(&change(6), ""), "refused:agentapi_unavailable");
    fs::remove_file(tree.root().join("tools/agentapi.exe")).unwrap();
    fs::remove_file(tree.root().join("tools/agentapi.bat")).unwrap();
    assert_eq!(tree.send(&change(7), ""), "refused:agentapi_unavailable");
    until(|| tree.status() == Some(new));
    assert_eq!(tree.starts(), expected.as_bytes());
    let log = fs::read_to_string(tree.root().join("relay/relay.jsonl")).unwrap();
    assert!(
        !log.contains(MARK)
            && !log.contains(ID)
            && !log.contains("Continue")
            && !log.contains('\\')
    );
}

#[test]
fn busy_conversation_is_refused() {
    let mut tree = Tree::new();
    tree.start("busy", "test", true);
    rusqlite::Connection::open(tree.root().join("desktop/conversation_summaries.db"))
        .unwrap()
        .execute_batch("UPDATE conversation_summaries SET not_fully_idle=1")
        .unwrap();
    assert_eq!(tree.send(TEXT, ""), "refused:conversation_unavailable");
    assert!(tree.starts().is_empty());
}

#[test]
fn reserved_model_tracks_the_current_transcript() {
    let mut tree = Tree::new();
    tree.start("model", "test", true);
    let logs = tree
        .root()
        .join("desktop/brain")
        .join(ID)
        .join(".system_generated/logs");
    fs::create_dir_all(&logs).unwrap();
    let path = logs.join("transcript_full.jsonl");
    let message = |n| format!("switch\n[antigravity-auto-resume:{n:016x}]");
    let send = |n, model: &str| {
        let key = home::key(HomeKind::Relay, &tree.root().join("desktop")).unwrap();
        publish_retry(&tree.folders, |live| {
            let mut request = Draft::new(DraftFacts {
                id: &nonce().unwrap(),
                conversation: ID,
                text: &message(n),
                relay: Some(live),
                home_key: Some(&key),
                record_claim: None,
            })
            .unwrap();
            if !model.is_empty() {
                request = request
                    .with_model(model, &tree.folders.status(|| SystemClock.wall()))
                    .unwrap();
            }
            request
        })
    };
    let refused = Outcome::Refused(Refusal::Model);
    assert_eq!(send(1, "claude-b"), refused);
    fs::write(&path, br#"{"step_index":1,"model":"gemini-other"}"#).unwrap();
    assert_eq!(send(2, "claude-b"), refused);
    fs::write(&path, br#"{"step_index":1,"model":"gemini-x"}"#).unwrap();
    assert_eq!(send(3, ""), refused);
    assert_eq!(send(4, "claude-other"), refused);
    assert_eq!(send(5, "claude-b"), Outcome::Sent);
    assert_eq!(
        tree.starts(),
        format!(
            "agentapi\0send-message\0--as-user\0--model=claude-b\0{ID}\0{}\0",
            message(5)
        )
        .as_bytes()
    );
}

#[test]
fn custom_unsigned_desktop_and_misplaced_server_cannot_beat() {
    for mode in ["custom", "misplaced"] {
        let mut tree = Tree::new();
        fs::write(tree.root().join("language_server.exe"), helper()).unwrap();
        // The worker cleans up after its first heartbeat, including where
        // no heartbeat was allowed. Wait for that positive sign of startup.
        let part = tree
            .root()
            .join("relay")
            .join(format!("{}.part", nonce().unwrap()));
        fs::File::create(&part)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH)
            .unwrap();
        tree.spawn("bad", mode, true);
        until(|| !part.exists());
        assert!(!tree.root().join("relay/heartbeat.json").exists());
    }
}

#[test]
fn adding_a_wrapper_after_start_does_not_grant_a_launcher() {
    let mut tree = Tree::new();
    let path = tree.root().join("tools/agentapi.bat");
    fs::remove_file(&path).unwrap();
    tree.start("late", "test", true);
    fs::write(&path, "exit /b 99").unwrap();
    assert_eq!(tree.send(TEXT, ""), "refused:agentapi_unavailable");
    assert!(tree.starts().is_empty());
}

#[test]
fn a_pc_that_does_not_run_batch_files_has_no_wrapper() {
    let mut tree = Tree::new();
    tree.start("extensions", "test", true);
    assert_eq!(tree.send(TEXT, ""), "refused:agentapi_unavailable");
    assert!(tree.starts().is_empty());
}

/// The app updates itself under a running relay. The relay holds none of its files back, and sends through no other
/// language server than the one that started it.
#[test]
fn an_update_goes_through_and_ends_the_sends() {
    let mut tree = Tree::new();
    tree.start("update", "test", true);
    let app = tree.root().join(BIN);
    let server = app.join("resources/bin/language_server.exe");
    for file in [&app.join("Antigravity.exe"), &server] {
        fs::rename(file, file.with_extension("old")).unwrap();
        fs::write(file, helper()).unwrap();
    }
    assert_eq!(tree.send(TEXT, ""), "refused:agentapi_unavailable");
    assert!(tree.starts().is_empty());
    fs::remove_file(&server).unwrap();
    fs::rename(server.with_extension("old"), &server).unwrap();
    let next = TEXT.replace("abababababababab", "0000000000000001");
    assert_eq!(tree.send(&next, ""), "sent");
}

#[test]
fn address_is_required() {
    let mut tree = Tree::new();
    tree.start("absent", "test", false);
    assert_eq!(tree.send(TEXT, ""), "refused:agentapi_unavailable");
    assert!(tree.starts().is_empty());
}

#[test]
fn death_at_each_level_ends_the_heartbeat() {
    for level in ["server", "desktop", "relay"] {
        let mut tree = Tree::new();
        let run = tree.start(
            "a",
            if level == "server" {
                "test"
            } else {
                "production"
            },
            true,
        );
        let relay = host_proc::Pin::open(run.pid.try_into().unwrap()).unwrap();
        let server = relay.parent().unwrap();
        if level == "desktop" {
            tree.children[0].kill().unwrap();
            tree.children[0].wait().unwrap();
            // Let any heartbeat already in flight before the kill land before snapshotting.
            std::thread::sleep(Duration::from_millis(500));
        } else {
            fs::write(tree.root().join(format!("a-kill-{level}")), "").unwrap();
            until(|| tree.root().join(format!("a-{level}-ended")).exists());
            if level == "relay" {
                until(|| relay.alive() == Some(false));
            } else {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        let beat = tree.root().join("relay/heartbeat.json");
        let before = fs::read(&beat).unwrap();
        std::thread::sleep(Duration::from_millis(2700));
        let after = fs::read(beat).unwrap();
        // Once a parent was killed there is nobody left to reap that
        // child. Keep the end file until both held handles signal exit.
        fs::write(tree.root().join("end"), "").unwrap();
        until(|| server.alive() == Some(false) && relay.alive() == Some(false));
        assert_eq!(before, after, "{level}");
    }
}

#[test]
fn reused_number_cannot_inherit_a_request() {
    let test = Scratch::new();
    let exe = test.0.join("quick.exe");
    fs::write(&exe, helper()).unwrap();
    let mut previous = std::collections::HashMap::new();
    let time = Instant::now();
    for n in 1..=1200 {
        let mut child = test
            .command(&exe)
            .arg("quick")
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let pin = host_proc::Pin::open(child.id()).unwrap();
        assert_eq!(pin.alive(), Some(true));
        let own = Identity {
            pid: u64::from(child.id()),
            started_at: SystemClock.wall(),
        };
        assert!(child.wait().unwrap().success());
        assert_eq!(pin.alive(), Some(false));
        if let Some((old, earlier)) = previous.insert(own.pid, (own, pin.id())) {
            assert_ne!(pin.id(), earlier);
            assert_ne!(own, old);
            let key = "a".repeat(64);
            let now = SystemClock.wall();
            let stale = draft(old, &key).publish(Some(true), now, 20.0).unwrap();
            let place = Place {
                own,
                beat_before: Some(own),
                beat_after: Some(own),
                home_key: Some(&key),
                idle: Some(true),
            };
            assert_eq!(
                Ready::new(stale, now, &place, true),
                Err(Outcome::Refused(Refusal::RelayChanged))
            );
            eprintln!("Windows reused a PID after {n} starts");
            return;
        }
        if time.elapsed() > Duration::from_secs(40) {
            break;
        }
    }
    eprintln!("No PID reuse observed within the time budget");
}

fn draft(relay: Identity, key: &str) -> Draft {
    Draft::new(DraftFacts {
        id: &nonce().unwrap(),
        conversation: ID,
        text: TEXT,
        relay: Some(relay),
        home_key: Some(key),
        record_claim: None,
    })
    .unwrap()
}

#[test]
fn rust_watcher_and_published_relay() {
    let test = Scratch::new();
    let root = &test.0;
    let desktop = root.join("desktop");
    fs::create_dir(&desktop).unwrap();
    let key = home::key(HomeKind::Relay, &desktop).unwrap();
    let folders = Folders::open(&root.join("relay")).unwrap();
    let counter = root.join("counter.exe");
    fs::write(&counter, helper()).unwrap();
    let stop = root.join("done");
    let script = repo().join("rust/crates/antigravity-io/tests/python/side.py");
    let mut python = test
        .python(&script)
        .arg("relay")
        .arg(root)
        .arg(&counter)
        .arg(&stop)
        .spawn()
        .unwrap();
    let result = std::panic::catch_unwind(|| {
        until(|| folders.status(|| SystemClock.wall()).identity().is_some());
        for expected in [Outcome::Sent, Outcome::Unanswered] {
            assert_eq!(publish_retry(&folders, |live| draft(live, &key)), expected);
        }
        let starts = fs::read(root.join("starts")).unwrap();
        assert_eq!(starts.iter().filter(|b| **b == 0).count(), 7);
        assert!(starts.ends_with(format!("send-message\0--as-user\0{ID}\0{TEXT}\0").as_bytes()));
    });
    fs::write(&stop, "").unwrap();
    if result.is_err() {
        let _ = python.kill();
    }
    let status = python.wait().unwrap();
    result.unwrap();
    assert!(status.success());
}
