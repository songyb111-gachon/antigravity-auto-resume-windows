//! The soak's word that the light moved: how many frames the shell was given, beside the core's own lines in the file
//! CAR_SOAK_PROBE names (tests/rustdiff/soak.py `short_memory`). Built only with the feature `soak-tray`.
use std::{
    io::Write,
    sync::Mutex,
    time::{Duration, Instant},
};

struct Drawn {
    since: Instant,
    written: Instant,
    frames: u64,
}
static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);

/// One more frame; at most every 30 s, a line.
pub(super) fn drawn() {
    let now = Instant::now();
    let mut held = DRAWN.lock().unwrap_or_else(|e| e.into_inner());
    let all = held.get_or_insert(Drawn {
        since: now,
        written: now,
        frames: 0,
    });
    all.frames += 1;
    if now - all.written < Duration::from_secs(30) {
        return;
    }
    all.written = now;
    let Some(path) = std::env::var_os("CAR_SOAK_PROBE") else {
        return;
    };
    let line = format!(
        "{{\"host\": {{\"t\": {:.1}, \"frames\": {}}}}}\n",
        (now - all.since).as_secs_f64(),
        all.frames
    );
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
    {
        let _ = file.write_all(line.as_bytes());
    }
}
