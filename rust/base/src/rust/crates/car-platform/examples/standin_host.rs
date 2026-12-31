//! A stand-in for P6's host (`app\bin\CodexAutoResume.exe`) in the instfix proofs (tests/test_rust_instfix.py): a
//! dev-only example, never shipped (rust_release.py names every shipped program), a Windows program (no console, no
//! window). Started as the core starts the watcher - `--home <home> run` - it:
//!
//! * appends one JSON line to `CAR_STANDIN_LOG` (refused where the variable is not set): its words, its folder, and
//!   whether `CODEX_AUTO_RESUME_PROGRESS_LINES` reached it;
//! * takes the watcher mutex of `<home>\config` by car-platform's own rule (so the core's `watcher_running` sees a
//!   watcher), with the stop event beside it;
//! * stays `CAR_STANDIN_LIFETIME` seconds (default 20), or until its stop event is set, and ends with 0.
//!
//! It holds nothing it did not make: what it inherited is the question the proofs ask from outside.

#![windows_subsystem = "windows"]

use std::io::Write;
use std::path::Path;

use car_platform::sync::{Mutex, StopEvent};

fn main() {
    std::process::exit(run());
}

fn run() -> i32 {
    let Some(log) = std::env::var_os("CAR_STANDIN_LOG") else {
        return 2;
    };
    let words: Vec<String> = std::env::args().skip(1).collect();
    let home = words
        .iter()
        .position(|word| word == "--home")
        .and_then(|at| words.get(at + 1))
        .cloned();
    let seconds: f64 = std::env::var("CAR_STANDIN_LIFETIME")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(20.0);
    let progress = std::env::var("CODEX_AUTO_RESUME_PROGRESS_LINES").ok();
    let cwd = std::env::current_dir()
        .map(|cwd| cwd.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut held = None;
    let mut stop = None;
    if let Some(home) = &home {
        let state = Path::new(home).join("config");
        let state = state.to_string_lossy();
        if let Ok(mut mutex) = Mutex::new(&state, 0.0)
            && mutex.enter().is_ok()
        {
            held = Some(mutex);
        }
        if let Ok(mut event) = StopEvent::new(&state)
            && event.enter().is_ok()
        {
            stop = Some(event);
        }
    }
    let record = serde_json::json!({
        "words": words,
        "cwd": cwd,
        "progress_lines": progress,
        "pid": std::process::id(),
        "mutex": held.is_some(),
    });
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log)
    {
        let _ = writeln!(file, "{record}");
    }
    match &stop {
        Some(event) => {
            let _ = event.wait(seconds);
        }
        None => std::thread::sleep(std::time::Duration::from_secs_f64(seconds)),
    }
    drop(held);
    0
}
