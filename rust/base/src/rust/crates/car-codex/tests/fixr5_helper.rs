//! What a helper that misbehaves does to its caller (v0.6.29, the correctness review of step R5: findings 6, 7 and 10).
//!
//! Its own harness (`harness = false`), as nu11_route is: run with no arguments it is the test; started as `codex.exe` (a
//! copy in a scratch bin folder) it is the engine, which does what `mode` beside it says. It never starts the real
//! codex.exe and reads nothing of the person's.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use car_codex::appserver::{AddAnswer, Protocol};
use car_codex::errors::{Error, Result};
use car_codex::system::System;
use car_codex::transport::Backend;
use car_machine::json::Value;

const THREAD: &str = "019a0000-0000-7000-8000-000000000001";
const QUEUED: &str = "019a0000-0000-7000-8000-0000000000aa";

/// This process's folder, for the relative path a missing home would be resolved against.
struct Stand(String);

impl System for Stand {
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
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Ok("OpenAI OpCo, LLC".to_owned())
    }
    fn own_pid(&self) -> i64 {
        i64::from(std::process::id())
    }
    fn monotonic(&self) -> f64 {
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_secs_f64()
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(if matches!(text, "" | ".") {
            self.0.clone()
        } else {
            text.to_owned()
        })
    }
    fn restart_manager_available(&self) -> bool {
        false
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

// ------------------------------------------------------------------------------------------------ the engine's part
fn engine(args: &[String]) {
    let word = |name: &str| args.iter().any(|each| each == name);
    if word("--version") {
        println!("codex-cli 0.999.0-fixr5");
        return;
    }
    if !word("app-server") {
        println!("Usage: codex queue --thread <THREAD> --message <MESSAGE>");
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let mode = std::fs::read_to_string(exe.with_file_name("mode")).unwrap();
    if mode == "retained" {
        let home = PathBuf::from(std::env::var_os("CODEX_HOME").unwrap());
        nu12::server(&home);
        return retained::leave_child(&home);
    }
    if mode == "nu12" {
        return nu12::server(Path::new(&std::env::var_os("CODEX_HOME").unwrap()));
    }
    let home = std::env::var("CODEX_HOME").unwrap().replace('\\', "\\\\");
    let mut stdout = std::io::stdout().lock();
    let mut lines = std::io::stdin().lines();
    let mut say = |text: &str| {
        let _ = writeln!(stdout, "{text}");
        let _ = stdout.flush();
    };
    let _ = lines.next();
    if mode == "nohome" {
        say("{\"id\": 1, \"result\": {\"platformOs\": \"windows\"}}");
    } else {
        say(&format!(
            "{{\"id\": 1, \"result\": {{\"codexHome\": \"{home}\", \"platformOs\": \"windows\"}}}}"
        ));
    }
    match mode.as_str() {
        // An answer to a request that was not made yet, then none to the one that is.
        "early" => {
            say(&format!(
                "{{\"id\": 2, \"result\": {{\"queuedSubmissionId\": \"{QUEUED}\"}}}}"
            ));
            let _ = lines.next(); // initialized
            let _ = lines.next(); // the add
        }
        // Requests of the server's own, whose refusals nobody reads.
        "deaf" => {
            let _ = lines.next(); // initialized
            for n in 0..64 {
                let id = format!("{n}-{}", "x".repeat(20_000));
                say(&format!("{{\"id\": \"{id}\", \"method\": \"ask/me\"}}"));
            }
            std::thread::sleep(Duration::from_secs(300));
        }
        _ => for _ in lines {},
    }
}

// ------------------------------------------------------------------------------------------------ the test's part
struct World(PathBuf);

impl World {
    fn new(mode: &str) -> World {
        let scratch =
            std::env::temp_dir().join(format!("car-fixr5-helper-{}-{mode}", std::process::id()));
        let _ = std::fs::remove_dir_all(&scratch);
        std::fs::create_dir_all(scratch.join("home")).unwrap();
        std::fs::create_dir_all(scratch.join("bin")).unwrap();
        let exe = scratch.join("bin").join("codex.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        std::fs::write(exe.with_file_name("mode"), mode).unwrap();
        World(scratch)
    }

    fn backend(&self) -> Backend {
        let text = |path: &Path| path.to_string_lossy().into_owned();
        let home = text(&self.0.join("home"));
        let exe = text(&self.0.join("bin").join("codex.exe"));
        Backend::new(Arc::new(Stand(home.clone())), &home, &exe, false, "0.6.29")
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What `work` answered, or None where it had not ended after `most` seconds.
fn within<T: Send + 'static>(most: u64, work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (send, answer) = channel();
    std::thread::spawn(move || send.send(work()));
    answer.recv_timeout(Duration::from_secs(most)).ok()
}

/// Finding 6: a helper that asks and never reads the refusals fills its input's pipe. A call then ends at its 25 s, and
/// closing it ends it, where both once waited for good behind the write that could not end.
fn a_deaf_helper_is_ended(world: World) -> bool {
    let began = Instant::now();
    let ended = within(90, move || {
        let mut backend = world.backend();
        let opened = Protocol::open(&mut backend).map(|mut session| {
            // Time for the server's requests to fill the pipe.
            std::thread::sleep(Duration::from_secs(3));
            let answer = session.call("account/rateLimits/read", None);
            let asked = began.elapsed();
            drop(session);
            (answer, asked, began.elapsed())
        });
        opened.map_err(|error| error.message())
    });
    println!("     deaf: {ended:?}");
    matches!(ended, Some(Ok((Err(_), _, _))))
}

/// Finding 7: an answer that came before its request was made is no answer to it.
fn an_early_answer_delivers_nothing(world: World) -> bool {
    let mut backend = world.backend();
    let helper = match Protocol::open_helper(&mut backend) {
        Ok(helper) => helper,
        Err(error) => {
            println!("     early: {}", error.message());
            return false;
        }
    };
    std::thread::sleep(Duration::from_secs(1)); // The early answer has been read by now.
    let answer = helper
        .queue_add(THREAD, "words", QUEUED)
        .map(car_codex::appserver::PendingAdd::answer);
    println!("     early: {answer:?}");
    answer == Ok(AddAnswer::Ended)
}

/// Finding 10: a server that does not say its home is not taken for ours, wherever this process was started.
fn a_server_without_a_home_is_refused(world: World) -> bool {
    let mut backend = world.backend();
    let met = Protocol::open(&mut backend).err();
    println!("     nohome: {met:?}");
    met == Some(Error::Adapter("protocol_home_mismatch"))
}

mod nu12;
#[path = "fixr5_helper/retained.rs"]
mod retained;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|s| s == "hold-output") {
        return retained::hold(Path::new(&args[1]));
    }
    if args == ["retained"] {
        return retained::run();
    }
    if args
        .iter()
        .any(|each| ["--version", "--help", "queue", "app-server"].contains(&each.as_str()))
    {
        return engine(&args);
    }
    retained::run();
    nu12::run();
    type Check = fn(World) -> bool;
    let checks: [(&str, Check); 3] = [
        ("nohome", a_server_without_a_home_is_refused),
        ("early", an_early_answer_delivers_nothing),
        ("deaf", a_deaf_helper_is_ended),
    ];
    let mut failed = Vec::new();
    for (mode, check) in checks {
        let holds = check(World::new(mode));
        println!("{} {mode}", if holds { "ok  " } else { "FAIL" });
        if !holds {
            failed.push(mode);
        }
    }
    assert!(failed.is_empty(), "failed: {failed:?}");
}
