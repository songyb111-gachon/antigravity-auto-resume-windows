use super::{HOME, folder, product};
use antigravity_io::{
    clock::{Clock, SystemClock},
    files::{self, Sharing},
};
use app_antigravity::relay::{MAX_RECORD, document::read_object};
use std::{
    env,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

const LIMIT: u64 = 1024 * 1024;

fn discard(input: impl Read) {
    let _ = io::copy(&mut input.take(LIMIT), &mut io::sink());
}

fn record() -> Option<()> {
    let path = folder(HOME).or_else(|| env::args_os().nth(2).map(PathBuf::from))?;
    let root = product(&path)?.join("relay");
    files::plain_folder(&root, true).ok()?;
    let at = SystemClock.wall();
    if at <= 0.0 {
        return None;
    }
    let hint = format!(r#"{{"event": "stop", "at": {at:?}}}"#);
    files::write_whole(&root, "stop.json", hint.as_bytes(), |_| {}, || ()).ok()
}

/// A wake hint is never evidence of a conversation or of consent.
pub fn read_stop(home: &Path) -> Option<f64> {
    let root = product(home)?.join("relay");
    files::plain_folder(&root, false).ok()?;
    let raw = files::read(&root.join("stop.json"), MAX_RECORD, Sharing::Everyone).ok()?;
    let row = read_object(&raw)?;
    let at = row.get("at")?.as_f64()?;
    (row.get("event")? == "stop" && at.is_finite() && at > 0.0).then_some(at)
}

/// Called only from the short-lived hook. Neither a writer that leaves
/// stdin open nor a stalled disk can hold the decision hostage.
pub fn stop_hook() {
    let _ = std::panic::catch_unwind(|| {
        let _ = thread::Builder::new().spawn(|| {
            use std::os::windows::io::AsHandle;
            // A buffered reader could read ahead past the limit.
            if let Ok(input) = io::stdin().as_handle().try_clone_to_owned() {
                discard(std::fs::File::from(input));
            }
        });
        let (done, wait) = mpsc::channel();
        let _ = thread::Builder::new().spawn(move || {
            let _ = record();
            let _ = done.send(());
        });
        let _ = wait.recv_timeout(Duration::from_millis(250));
    });
    let mut output = io::stdout().lock();
    let _ = output.write_all(br#"{"decision":"stop"}"#);
    let _ = output.flush();
}

#[test]
fn discard_stops_at_one_mib() {
    let mut input = io::repeat(0).take(2 * LIMIT);
    discard(&mut input);
    assert_eq!(input.limit(), LIMIT);
}
