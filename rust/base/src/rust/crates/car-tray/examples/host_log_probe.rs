//! Test-only entry for tests/rustdiff/diffs_stdfix_host.py. No window or tray.
#![forbid(unsafe_code)]

use car_machine::json::Value;
use car_platform::ui::core_dll::Core;
use car_tray::{
    log,
    wire::{decode, encode, get, object, text},
};
use std::{
    env, fs,
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

fn job(path: &Path) -> Value {
    decode(&fs::read_to_string(path).unwrap())
}

fn array(value: &Value) -> &[Value] {
    let Value::Array(items) = value else {
        panic!("array expected")
    };
    items
}

// Decode each message through the native wire independently. A lone
// surrogate rejects just that message, leaving the rest of the job intact.
fn line(value: &Value) -> Option<String> {
    let Value::Str(encoded) = value else {
        panic!("expected a JSON string")
    };
    match &decode(encoded.as_str().unwrap()) {
        Value::Str(word) => Some(word.as_str().unwrap().to_owned()),
        Value::Null => None,
        _ => panic!("expected an encoded message"),
    }
}

fn notes(file: &Path) {
    for op in array(&job(file)) {
        let home = Path::new(text(op, "home"));
        assert!(home.starts_with(file.parent().unwrap()));
        let Some(message) = line(get(op, "text")) else {
            continue;
        };
        match text(op, "op") {
            "note" => log::note(home, &message),
            "complain" => log::complain(home, &format!("watcher launcher: {message}")),
            _ => panic!("unknown operation"),
        }
    }
}

fn appeared(home: &Path, message: &str, seconds: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(seconds);
    let file = home.join("logs/auto-resume.log");
    while Instant::now() < end {
        if fs::read_to_string(&file).is_ok_and(|s| s.contains(message)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn logs(home: &Path, task: &Value) {
    let image = env::current_exe().unwrap();
    assert_eq!(image.ancestors().nth(3), Some(home));
    let core = Arc::new(Core::load().unwrap());
    let surface = || car_tray::pump::host_log(core.clone(), home);
    let before = surface();
    for message in array(get(task, "before")).iter().filter_map(line) {
        before.write(message);
    }
    before.flush(Duration::from_secs(5));
    let args = vec!["--home".into(), home.to_str().unwrap().into(), "run".into()];
    let request = object([
        ("argv", Value::Array(args)),
        ("home", Value::Null),
        ("image", image.to_str().unwrap().into()),
    ]);
    let reply = core.start(&encode(&request).unwrap()).unwrap();
    assert_eq!(get(&decode(&reply), "ok"), &Value::Bool(true), "{reply}");
    let started = appeared(home, "watcher started (pid", 90);
    let sentinel = text(task, "sentinel");
    assert!(!sentinel.is_empty());
    let arrived = started && {
        let writer = surface();
        for message in array(get(task, "during")).iter().filter_map(line) {
            writer.write(message);
        }
        writer.write(sentinel);
        writer.flush(Duration::from_secs(5));
        appeared(home, sentinel, 60)
    };
    assert!(
        stop_and_wait(
            || {
                core.stop();
            },
            |ms| core.next(ms)
        ),
        "the core never said ended"
    );
    assert!(
        started && arrived,
        "the watcher did not log the expected lines"
    );
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [op, path] if op == "note" => notes(Path::new(path)),
        [op, home, path] if op == "log" => logs(Path::new(home), &job(Path::new(path))),
        _ => std::process::exit(2),
    }
}

fn stop_and_wait(stop: impl FnOnce(), mut next: impl FnMut(u32) -> Option<String>) -> bool {
    stop();
    for _ in 0..120 {
        if let Some(reply) = next(500)
            && text(&decode(&reply), "kind") == "ended"
        {
            return true;
        }
    }
    false
}

#[test]
fn a_stop_request_is_not_an_end_acknowledgement() {
    let stopped = std::cell::Cell::new(false);
    let mut events = [
        None,
        Some("bad".into()),
        Some(r#"{"kind":"snapshot"}"#.into()),
        Some(r#"{"kind":"ended","exit_code":0}"#.into()),
    ]
    .into_iter();
    assert!(stop_and_wait(
        || stopped.set(true),
        |ms| {
            assert!(stopped.get());
            assert_eq!(ms, 500);
            events.next().expect("read past ended")
        }
    ));
    assert_eq!(events.len(), 0);
    let mut pulls = 0;
    assert!(!stop_and_wait(
        || {},
        |_| {
            pulls += 1;
            Some(r#"{"kind":"snapshot","message":"ended"}"#.into())
        }
    ));
    assert_eq!(pulls, 120);
}
