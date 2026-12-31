//! One ordered writer. Keep the pending lines until acknowledged so that
//! even a stalled log action cannot strand the tail at process exit.
use crate::{
    pump::Core,
    wire::{Action, get},
};
use car_machine::{caught::catch, json::Value, localclock::LocalClock};
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, SystemTime},
};

static WRITING: Mutex<()> = Mutex::new(());
fn stamp() -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let Ok(t) = car_platform::localclock::Crt.localtime(now.as_secs_f64()) else {
        return String::new();
    };
    format!(
        "[{:04}-{:02}-{:02} {:02}:{:02}:{:02}] ",
        t.year, t.mon, t.mday, t.hour, t.min, t.sec
    )
}
fn append(bytes: &[u8], line: &str) -> String {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n");
    let mut lines: Vec<_> = text
        .split_terminator([
            '\r', '\n', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}',
        ])
        .collect();
    lines.drain(..lines.len().saturating_sub(200));
    lines.push(line);
    (lines.join("\n") + "\n").replace('\n', "\r\n")
}
pub fn note(home: &Path, line: &str) {
    let _lock = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(file) = car_machine::pyfile::log_path(home, car_brand::names::LAUNCHER_LOG) else {
        return;
    };
    let bytes = match fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        _ => return,
    };
    let _ = fs::write(file, append(&bytes, &(stamp() + line)));
}
pub fn complain(home: &Path, line: &str) {
    let Some(file) = car_machine::pyfile::log_path(home, car_brand::names::ERRORS) else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(file) {
        let _ = file.write_all((stamp() + line + "\n").replace('\n', "\r\n").as_bytes());
    }
    note(home, line);
}

#[derive(Default)]
struct Queue {
    lines: VecDeque<String>,
    done: bool,
    writing: bool,
    tail: Option<std::sync::mpsc::Sender<String>>,
}
struct Inner {
    queue: Mutex<Queue>,
    change: Condvar,
    fallback: Arc<dyn Fn(String) + Send + Sync>,
}
impl Inner {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn drain(&self, core: &dyn Core) {
        loop {
            let q = self
                .change
                .wait_while(self.lock(), |q| q.lines.is_empty() && !q.done)
                .unwrap_or_else(|e| e.into_inner());
            let Some(line) = q.lines.front().cloned() else {
                return;
            };
            drop(q);
            let taken = catch(|| get(&core.post(Action::Log(line)), "ok") == &Value::Bool(true))
                .unwrap_or(false);
            let mut q = self.lock();
            if let Some(line) = q.lines.pop_front()
                && !taken
            {
                q.writing = true;
                drop(q);
                (self.fallback)(line);
                q = self.lock();
                q.writing = false;
            }
            self.change.notify_all();
        }
    }
}
#[derive(Clone)]
pub struct Log(Arc<Inner>);
impl Log {
    pub fn start(core: Arc<dyn Core>, fallback: impl Fn(String) + Send + Sync + 'static) -> Self {
        let inner = Arc::new(Inner {
            queue: Mutex::default(),
            change: Condvar::new(),
            fallback: Arc::new(fallback),
        });
        let worker = inner.clone();
        let _ = car_machine::stack::try_spawn_deep("car-log", move || {
            let _ = catch(|| worker.drain(&*core));
        });
        Self(inner)
    }
    pub fn write(&self, line: impl Into<String>) {
        let mut q = self.0.lock();
        if q.done {
            self.tail(&mut q, line.into());
            return;
        }
        q.lines.push_back(line.into());
        self.0.change.notify_all();
    }
    // Keep the timeout tail and late writes ordered, even if the core
    // never returns. Neither the queue lock nor the UI waits for disk.
    fn tail(&self, q: &mut Queue, line: String) {
        let tx = q.tail.get_or_insert_with(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            let write = self.0.fallback.clone();
            let _ = car_machine::stack::try_spawn_deep("car-log-tail", move || {
                let _ = catch(|| {
                    for line in rx {
                        write(line)
                    }
                });
            });
            tx
        });
        let _ = tx.send(line);
    }
    pub fn flush(&self, limit: Duration) {
        let mut q = self.0.lock();
        q.done = true;
        self.0.change.notify_all();
        let (mut q, _) = self
            .0
            .change
            .wait_timeout_while(q, limit, |q| q.writing || !q.lines.is_empty())
            .unwrap_or_else(|e| e.into_inner());
        while let Some(line) = q.lines.pop_front() {
            self.tail(&mut q, line);
        }
    }
}
#[test]
fn ownership_before_dll_failure_log() {
    let home = std::env::temp_dir().join(format!("car-tray-owner-{}", std::process::id()));
    let logs = home.join("logs");
    fs::create_dir_all(logs.join(".owned-by-codex-auto-resume")).unwrap();
    complain(&home, "failed");
    let untouched = !logs.join("launcher.log").exists() && !logs.join("errors.log").exists();
    fs::remove_dir_all(home).unwrap();
    assert!(untouched);
}

#[test]
fn launcher_keeps_the_last_two_hundred_lines_and_adds_one() {
    let old = format!("gone\r{}a\u{2028}b\r\n", "x\n".repeat(198));
    assert_eq!(
        append(old.as_bytes(), "끝"),
        format!("{}a\r\nb\r\n끝\r\n", "x\r\n".repeat(198))
    );
    assert_eq!(append(b"\xff", "ok"), "�\r\nok\r\n");
}
