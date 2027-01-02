//! `bench host`: the core's share of a host start, and the bridge round trip (see `bench`).
//!
//! `host-once` is one process that hosts one watcher, as `car_core.dll` is in the C# host: it makes a scratch installation
//! (every home variable inside it, a Codex home of its own, no codex.exe where the engine looks, the real-engine and
//! power-action guards on), calls the six exports as the host does (the same calls `car-host`'s `tests/common` makes),
//! answers the two waits the surfaces would (`tray_started`, `closed`), and prints one JSON line: nanoseconds from the
//! `car_start` call to the `surfaces` event and to the first `snapshot` event, and the nanoseconds of each of N
//! `get_status` calls through `car_bridge`. `host` starts that process R times, one after the other, and gathers the lines.
//!
//! Nothing of this PC is touched: the scratch folder is the process's own and is removed at its end.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use car_machine::json::{self, Map, Options, Value};
use car_platform::spawn::{Spawn, Stream, SystemStarter};

use super::{Row, flag, number_flag};

/// One reply as text, freed once (`HostCore.Take`); None for NULL.
fn take(reply: *mut u8, length: usize) -> Option<String> {
    if reply.is_null() {
        return None;
    }
    // SAFETY: `length` bytes the core handed out at `reply`.
    let text =
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(reply, length) }).into_owned();
    // SAFETY: handed back once with its own length.
    unsafe { car_core::car_free(reply, length) };
    Some(text)
}

fn start(request: &str) -> Option<String> {
    let mut length = 0usize;
    // SAFETY: `request` lives for the call; `length` is ours.
    let reply = unsafe { car_core::car_start(request.as_ptr(), request.len(), &mut length) };
    take(reply, length)
}

fn bridge(line: &str) -> Option<String> {
    let mut length = 0usize;
    // SAFETY: as above.
    let reply = unsafe { car_core::car_bridge(line.as_ptr(), line.len(), &mut length) };
    take(reply, length)
}

fn post(action: &str) -> Option<String> {
    let mut length = 0usize;
    // SAFETY: as above.
    let reply = unsafe { car_core::car_post_action(action.as_ptr(), action.len(), &mut length) };
    take(reply, length)
}

fn next_event(timeout_ms: u32) -> Option<Value> {
    let mut length = 0usize;
    // SAFETY: `length` is ours.
    let reply = unsafe { car_core::car_next_event(timeout_ms, &mut length) };
    take(reply, length).and_then(|text| json::from_str(&text).ok())
}

fn kind(event: &Value) -> String {
    match event {
        Value::Object(map) => match map.get("kind") {
            Some(Value::Str(found)) => found.as_str().unwrap_or_default().to_owned(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// The process's own scratch installation, removed when it is dropped.
struct Scratch {
    base: PathBuf,
    home: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

/// `<home>\app\bin\CodexAutoResume.exe` (empty), `runtime.json`, a Codex home of its own, and the profile, local and
/// roaming folders all inside the base: the shape `car-host`'s tests make. The environment is set for this process.
fn scratch() -> Result<Scratch, String> {
    // The power-action guard first, before any watcher is made: the loop's App hands the real port.
    // SAFETY: set before this process's watcher starts, and before any thread of it exists besides the harness's own
    // deep-stack thread, which is this one's parent and reads none of these.
    unsafe { std::env::set_var(car_platform::powerdown::NO_POWER_ACTION, "1") };
    car_platform::powerdown::refuse_power_actions();
    let base = std::env::temp_dir().join(format!("car-bench-host-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let home = base.join("home");
    let codex = base.join("codex");
    let made = std::fs::create_dir_all(home.join("app").join("bin"))
        .and_then(|()| std::fs::create_dir_all(&codex))
        .and_then(|()| {
            std::fs::write(
                home.join("app").join("bin").join("CodexAutoResume.exe"),
                b"",
            )
        });
    let scratch = Scratch { base, home };
    made.map_err(|why| format!("scratch installation: {why}"))?;
    let quoted = json::to_string(
        &Value::from(scratch.home.to_string_lossy().as_ref()),
        &Options::new(),
    )
    .map_err(|_| "scratch installation: runtime.json".to_owned())?;
    std::fs::write(
        scratch.home.join("runtime.json"),
        format!("{{\"home\": {quoted}}}"),
    )
    .map_err(|why| format!("scratch installation: {why}"))?;
    // SAFETY: as above.
    unsafe {
        for name in ["USERPROFILE", "HOME", "LOCALAPPDATA", "APPDATA"] {
            std::env::set_var(name, &scratch.base);
        }
        std::env::set_var("CODEX_HOME", &codex);
        // A named engine that is not there ends discovery before any candidate is asked.
        std::env::set_var(
            "CODEX_AUTO_RESUME_CODEX_EXE",
            scratch.base.join("no-codex").join("codex.exe"),
        );
        std::env::set_var("LANG", "en_US.UTF-8");
        std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_ENGINE, "1");
        // Seat corefix's guards (car-platform): the registry is a private hive in this folder, no toast is shown, no
        // Desktop pipe is opened, and the Desktop folder is ours - nothing of this PC's per-user state is reachable.
        std::env::set_var(
            car_brand::names::ENV_CAR_NO_REAL_REGISTRY,
            scratch.base.join("registry"),
        );
        std::env::set_var(
            car_brand::names::ENV_CAR_NO_REAL_TOAST,
            scratch.base.join("toasts.txt"),
        );
        std::env::set_var(car_brand::names::ENV_CAR_NO_REAL_IPC, "1");
        std::env::set_var("CODEX_AUTO_RESUME_DESKTOP", scratch.base.join("Desktop"));
        for name in [
            "CODEX_AUTO_RESUME_HOME",
            "CODEX_AUTO_RESUME_RELAUNCHED",
            "CODEX_AUTO_RESUME_AFTER_STOP",
            "LC_ALL",
            "LC_MESSAGES",
            "LANGUAGE",
        ] {
            std::env::remove_var(name);
        }
    }
    Ok(scratch)
}

fn start_request(home: &Path) -> Result<String, String> {
    let mut request = Map::new();
    request.insert(
        "argv".into(),
        Value::Array(vec![
            Value::from("--home"),
            Value::from(home.to_string_lossy().as_ref()),
            Value::from("run"),
        ]),
    );
    let image = home.join("app").join("bin").join("CodexAutoResume.exe");
    request.insert(
        "image".into(),
        Value::from(image.to_string_lossy().as_ref()),
    );
    json::to_string(&Value::Object(request), &Options::wire())
        .map_err(|_| "the start request".to_owned())
}

/// Pull events as the pump does, answering the two waits, until `snapshot` (its time) or a minute passed.
fn until_snapshot(began: Instant) -> Result<(u64, u64), String> {
    let (mut surfaces, deadline) = (None, Instant::now() + Duration::from_secs(60));
    while Instant::now() < deadline {
        let Some(event) = next_event(250) else {
            continue;
        };
        match kind(&event).as_str() {
            "surfaces" => {
                surfaces.get_or_insert(began.elapsed().as_nanos() as u64);
                post(r#"{"action": "tray_started"}"#);
            }
            "close" => {
                post(r#"{"action": "closed"}"#);
            }
            "snapshot" => {
                let now = began.elapsed().as_nanos() as u64;
                return Ok((surfaces.unwrap_or(now), now));
            }
            _ => {}
        }
    }
    Err("no snapshot within a minute".to_owned())
}

/// After `car_stop`: answer `close`, wait for `ended` (a minute at most).
fn until_ended() {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        let Some(event) = next_event(250) else {
            continue;
        };
        match kind(&event).as_str() {
            "close" => {
                post(r#"{"action": "closed"}"#);
            }
            "ended" => return,
            _ => {}
        }
    }
}

/// `bench host-once [--bridge-calls N]`: one start, N bridge calls, one JSON line on stdout.
pub fn once(arguments: &[String]) -> Result<i32, String> {
    let calls: usize = number_flag(arguments, "--bridge-calls", 200)?;
    let scratch = scratch()?;
    let request = start_request(&scratch.home)?;
    let began = Instant::now();
    let reply = start(&request).ok_or("car_start answered nothing")?;
    if !reply.contains("\"ok\": true") {
        return Err(format!("car_start: {reply}"));
    }
    let (surfaces, snapshot) = until_snapshot(began)?;
    let mut bridged = Vec::with_capacity(calls);
    for number in 0..calls + 20 {
        let line = format!("{{\"id\": {number}, \"command\": \"get_status\"}}");
        let asked = Instant::now();
        let answer = bridge(&line).ok_or("car_bridge answered nothing")?;
        let elapsed = asked.elapsed().as_nanos() as u64;
        if !answer.starts_with(&format!("{{\"id\": {number}, \"reply\": ")) {
            return Err(format!("car_bridge: {answer}"));
        }
        // The first twenty are a warm-up and are not counted.
        if number >= 20 {
            bridged.push(elapsed);
        }
    }
    car_core::abi::stop();
    until_ended();
    let mut line = Map::new();
    line.insert("surfaces_ns".into(), Value::from(surfaces as i64));
    line.insert("snapshot_ns".into(), Value::from(snapshot as i64));
    line.insert(
        "bridge_ns".into(),
        Value::Array(
            bridged
                .iter()
                .map(|each| Value::from(*each as i64))
                .collect(),
        ),
    );
    println!(
        "{}",
        json::to_string(&Value::Object(line), &Options::new()).map_err(|_| "the result line")?
    );
    Ok(0)
}

/// Remove a finished child's scratch installation: its watcher thread held files until the process ended, so the child
/// could not remove it itself. Its own folder only (named by the pid of the process this one started).
fn remove_left(pid: u32) {
    let folder = std::env::temp_dir().join(format!("car-bench-host-{pid}"));
    for _ in 0..20 {
        if std::fs::remove_dir_all(&folder).is_ok() || !folder.exists() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// One child's numbers: (surfaces ns, snapshot ns, bridge ns).
fn child(me: &Path, calls: usize) -> Result<(u64, u64, Vec<u64>), String> {
    // The one starter of the core (car-platform's spawn.rs: no console window, and the real-engine guard on where
    // CAR_NO_REAL_ENGINE is set, as `main` sets it): a program is started nowhere else.
    let spawn = Spawn::new([
        me.to_string_lossy().into_owned(),
        "bench".to_owned(),
        "host-once".to_owned(),
        "--bridge-calls".to_owned(),
        calls.to_string(),
    ])
    .with_streams(Stream::Null, Stream::Piped, Stream::Piped);
    let process = SystemStarter
        .start_listed(&spawn)
        .map_err(|why| format!("starting {}: {why}", me.display()))?;
    let pid = process.id();
    let done = process
        .wait_with_output()
        .map_err(|why| format!("waiting for {}: {why}", me.display()))?;
    remove_left(pid);
    if !done.status.success() {
        return Err(format!(
            "host-once failed ({}): {}",
            done.status,
            String::from_utf8_lossy(&done.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&done.stdout);
    let last = text.lines().last().ok_or("host-once printed nothing")?;
    let found: serde_json::Value =
        serde_json::from_str(last).map_err(|why| format!("host-once line: {why}"))?;
    let number = |name: &str| found[name].as_u64().ok_or(format!("host-once: {name}"));
    let bridged = found["bridge_ns"]
        .as_array()
        .ok_or("host-once: bridge_ns")?
        .iter()
        .filter_map(serde_json::Value::as_u64)
        .collect();
    Ok((number("surfaces_ns")?, number("snapshot_ns")?, bridged))
}

/// `bench host --runs N [--bridge-calls 200]`: the rows `surfaces`, `start` (car_start to the first snapshot) and `bridge`.
pub fn run(arguments: &[String]) -> Result<Vec<Row>, String> {
    let runs: usize = number_flag(arguments, "--runs", 10)?;
    let calls: usize = number_flag(arguments, "--bridge-calls", 200)?;
    if flag(arguments, "--runs").is_some() && runs == 0 {
        return Err("--runs wants at least 1".to_owned());
    }
    let me = std::env::current_exe().map_err(|why| format!("current_exe: {why}"))?;
    let (mut surfaces, mut snapshots, mut bridged) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..runs {
        let (first, second, calls) = child(&me, calls)?;
        surfaces.push(first);
        snapshots.push(second);
        bridged.extend(calls);
    }
    Ok(vec![
        Row::of("surfaces", None, &surfaces),
        Row::of("start", None, &snapshots),
        Row::of("bridge", None, &bridged),
    ])
}
