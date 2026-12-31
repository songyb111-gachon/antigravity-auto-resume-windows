//! The helper's input: one line after another, written by a thread of its own.
//!
//! A pipe nobody reads holds up whoever writes to it. The reader refuses a server's requests and the caller makes its own
//! on the same pipe, so a helper that asked and never read once kept the reader, the caller and the close waiting on one
//! another for good. Here only the writing thread meets the pipe: a line's writer waits for it no longer than its own time,
//! nobody past the close, and the thread ends as the helper does.

use super::*;
use std::collections::VecDeque;
use std::sync::Condvar;
use std::sync::atomic::AtomicI64;

#[derive(Default)]
struct Lines {
    waiting: VecDeque<Vec<u8>>,
    /// How many lines were handed in, and how many of them were written.
    handed: u64,
    written: u64,
    /// Whether a line can still be written: not before the helper started, after its close or after a write failed.
    open: bool,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The writing thread is done with the pipe, and has closed it.
    ended: bool,
}

#[derive(Default)]
pub(super) struct Input {
    lines: Mutex<Lines>,
    moved: Condvar,
    /// The id of the last request made. No answer to a later one can be an answer to it.
    asked: AtomicI64,
}

impl Input {
    fn held(&self) -> std::sync::MutexGuard<'_, Lines> {
        self.lines
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// `held` once it changed, or at `until`.
    fn wait<'a>(
        &self,
        held: std::sync::MutexGuard<'a, Lines>,
        until: Option<Instant>,
    ) -> std::sync::MutexGuard<'a, Lines> {
        match until {
            None => self.moved.wait(held).unwrap_or_else(|p| p.into_inner()),
            Some(until) => {
                let left = until.saturating_duration_since(Instant::now());
                let waited = self.moved.wait_timeout(held, left);
                waited.unwrap_or_else(|p| p.into_inner()).0
            }
        }
    }

    /// Write what is handed in to `stream` from now on.
    pub(super) fn serve(self: &Arc<Self>, mut stream: impl Write + Send + 'static) {
        let input = Arc::clone(self);
        let mut held = self.held();
        held.open = true;
        held.thread = Some(std::thread::spawn(move || {
            let _ = car_machine::caught::catch(|| {
                while let Some(line) = input.next() {
                    let written = stream.write_all(&line).and_then(|()| stream.flush());
                    let mut held = input.held();
                    held.open &= written.is_ok();
                    held.written += u64::from(written.is_ok());
                    drop(held);
                    input.moved.notify_all();
                }
                drop(stream);
            });
            // Also reached after a caught panic.
            let mut held = input.held();
            (held.open, held.ended) = (false, true);
            drop(held);
            input.moved.notify_all();
        }));
    }

    fn next(&self) -> Option<Vec<u8>> {
        let mut held = self.held();
        while held.open && held.waiting.is_empty() {
            held = self.wait(held, None);
        }
        held.waiting.pop_front().filter(|_| held.open)
    }

    /// `_write(payload)`: `json.dumps(payload, ensure_ascii=False, allow_nan=False)` and a new line, as the helper's
    /// text-mode input would write it (UTF-8, `errors="replace"`: a lone surrogate - an echoed request id can hold one -
    /// is written as `?`, never refused). Err where it was not written by `until`: it may still have been, in part or
    /// whole.
    pub(super) fn write_line(&self, payload: &Value, until: Option<Instant>) -> Result<()> {
        let text = match to_string(payload, &Options::wire()) {
            Ok(text) => text,
            Err(car_machine::json::Error::Surrogate) => {
                to_string(&replaced(payload), &Options::wire())
                    .map_err(|_| Error::Python("ValueError"))?
            }
            Err(_) => return Err(Error::Python("ValueError")),
        };
        // A text-mode pipe on Windows writes "\n" as "\r\n".
        let mut bytes = text.replace('\n', "\r\n").into_bytes();
        bytes.extend_from_slice(b"\r\n");
        let mut held = self.held();
        if !held.open {
            return Err(Error::Os);
        }
        held.waiting.push_back(bytes);
        held.handed += 1;
        let mine = held.handed;
        self.moved.notify_all();
        while held.written < mine {
            if !held.open || until.is_some_and(|until| Instant::now() >= until) {
                return Err(Error::Os);
            }
            held = self.wait(held, until);
        }
        Ok(())
    }

    /// The request `id` is about to be made.
    pub(super) fn asks(&self, id: i64) {
        self.asked.store(id, Ordering::SeqCst);
    }

    /// Whether `answer` is one to the request that was made last.
    pub(super) fn asked_for(&self, answer: &Map) -> bool {
        let id = Value::from(self.asked.load(Ordering::SeqCst));
        answer.get("id").is_some_and(|held| pyval::eq(held, &id))
    }

    /// No line more: the pipe is closed once the write in progress is over, and nobody waits for one any longer.
    pub(super) fn close(&self) {
        let mut held = self.held();
        held.open = false;
        held.waiting.clear();
        drop(held);
        self.moved.notify_all();
    }

    /// The writing thread joined, once the helper is gone and its pipe broken. A process the helper started can hold the
    /// pipe's other end; a write it never reads is then left behind after `seconds`.
    pub(super) fn finish(&self, seconds: f64) {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        let mut held = self.held();
        while held.thread.is_some() && !held.ended && Instant::now() < until {
            held = self.wait(held, Some(until));
        }
        let ended = held.ended;
        let thread = held.thread.take();
        drop(held);
        if ended && let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}
