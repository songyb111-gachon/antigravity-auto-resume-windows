//! A child's output read to its end: `Output`, `communicate`, `deadline` and the runs to an end.

// A colour run may split a token. Keep every byte of an incomplete or non-SGR escape.
fn plain(line: &str) -> std::borrow::Cow<'_, str> {
    let mut start = 0;
    let mut out = String::new();
    for (at, _) in line.match_indices("\x1b[") {
        let params = &line.as_bytes()[at + 2..];
        let n = params
            .iter()
            .take(64)
            .take_while(|b| b.is_ascii_digit() || matches!(b, b';' | b':'))
            .count();
        if params.get(n) == Some(&b'm') {
            out.push_str(&line[start..at]);
            start = at + 3 + n;
        }
    }
    if start == 0 {
        return line.into();
    }
    out.push_str(&line[start..]);
    out.into()
}

/// Look for an option declaration or the command synopsis. Prose may mention removed options.
pub fn offers(help: &str, flag: &str) -> bool {
    help.lines().any(|line| {
        let line = plain(line);
        let line = line.trim_start();
        if let Some(usage) = line.strip_prefix("Usage:") {
            return usage.split_whitespace().any(|word| {
                let word = word.trim_matches(['[', ']']);
                word == flag
                    || word
                        .strip_prefix(flag)
                        .is_some_and(|s| s.starts_with('=') && s.len() > 1)
            });
        }
        let option = match line.split_once(',') {
            Some((short, rest)) if short.starts_with('-') && short.len() == 2 => rest.trim_start(),
            _ => line,
        };
        // The description is a separate column. A single space introduces
        // one placeholder, never the first word of a sentence.
        let column = option.split_once('\t').map_or(option, |(left, _)| left);
        let declaration = column
            .split_once("  ")
            .map_or(column, |(left, _)| left)
            .trim_end();
        declaration.strip_prefix(flag).is_some_and(|rest| {
            if rest.is_empty() {
                return true;
            }
            let Some(value) = rest.strip_prefix(['=', ' ']) else {
                return false;
            };
            let value = value
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .unwrap_or(value);
            let name = value
                .strip_prefix('<')
                .and_then(|s| s.strip_suffix('>'))
                .unwrap_or(value);
            name.starts_with(|c: char| c.is_alphanumeric() || c == '_')
                && !name.contains("--")
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-'))
        })
    })
}

use super::*;

/// What a process run to its end left: its exit code (as Windows gives it, unsigned) and its output, decoded.
pub(super) struct Ran {
    pub(super) code: i64,
    pub(super) stdout: String,
}

/// Why a run gave nothing.
pub(crate) enum RunError {
    /// `OSError`: it could not be started or read.
    Os,
    /// `subprocess.TimeoutExpired`: it was killed when its time ran out.
    Timeout,
}

/// Bytes as a text-mode pipe decodes them: UTF-8 with replacement, universal newlines.
pub(crate) fn decode(bytes: &[u8]) -> String {
    let mut text = String::new();
    let mut whole = crate::appserver::TextReader::new(bytes);
    while let Ok(line) = whole.readline(1 << 20) {
        if line.is_empty() {
            break;
        }
        text.extend(line);
    }
    text
}

pub(crate) fn exit_code(status: std::process::ExitStatus) -> i64 {
    status.code().map_or(-1, |code| i64::from(code as u32))
}

/// A child's output, read to its end on a thread of its own: `Popen.communicate`'s reader thread on Windows.
///
/// Its end comes when every handle on the pipe is closed, so a process the child started that inherited the pipe
/// holds it open after the child exits. `finish` waits for that end however long it takes, as the reference's
/// `stdout.close()` waits for its reader thread, and dropping the reader finishes it: no reader thread is left
/// behind.
pub(crate) struct Output {
    ended: Receiver<Vec<u8>>,
    pub(super) thread: Option<JoinHandle<()>>,
    bytes: Option<Vec<u8>>,
}

impl Output {
    pub(crate) fn start(mut stdout: impl Read + Send + 'static) -> Output {
        let (send, ended) = channel();
        // D15: a panic in the read ends the thread quietly; the output is then read as empty, as a reader that ended
        // with nothing.
        let thread = std::thread::spawn(move || {
            let _ = car_machine::caught::catch(|| {
                let mut bytes = Vec::new();
                let _ = stdout.read_to_end(&mut bytes);
                let _ = send.send(bytes);
            });
        });
        Output {
            ended,
            thread: Some(thread),
            bytes: None,
        }
    }

    /// `stdout_thread.join(remaining)` and `is_alive()`: whether the output's end was read by `until`.
    fn ended_by(&mut self, until: Instant) -> bool {
        if self.bytes.is_some() {
            return true;
        }
        match self
            .ended
            .recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            Ok(bytes) => self.bytes = Some(bytes),
            Err(RecvTimeoutError::Timeout) => return false,
            Err(RecvTimeoutError::Disconnected) => self.bytes = Some(Vec::new()),
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        true
    }

    /// The output whole, once the pipe's every handle is closed (however long that takes).
    pub(crate) fn finish(&mut self) -> Vec<u8> {
        if self.bytes.is_none() {
            self.bytes = Some(self.ended.recv().unwrap_or_default());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.bytes.take().unwrap_or_default()
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.finish();
        }
    }
}

/// How `communicate(timeout=)` ended.
pub(crate) enum Communicated {
    /// The output's end read and the exit seen, both within the time.
    Done(std::process::ExitStatus, Vec<u8>),
    /// `subprocess.TimeoutExpired`: the output's end or the exit did not come in time.
    Timeout,
    /// `OSError`: the process could not be waited for.
    Os,
}

/// `process.communicate(timeout=seconds)` on Windows: the reader thread joined with the time, then the process
/// waited for with what is left of it - one bound for the output's end AND the exit.
pub(crate) fn communicate(child: &mut Child, output: &mut Output, until: Instant) -> Communicated {
    if !output.ended_by(until) {
        return Communicated::Timeout;
    }
    match crate::wait::until(child, until) {
        Ok(Some(status)) => Communicated::Done(status, output.finish()),
        Ok(None) => Communicated::Timeout,
        Err(_) => Communicated::Os,
    }
}

pub(crate) fn deadline(seconds: f64) -> Instant {
    Instant::now() + Duration::from_secs_f64(seconds)
}

/// `subprocess.run(argv, stdout=PIPE, ..., timeout=...)` of a spawn whose streams are set: its exit code and its
/// output bytes. On the time's end it is killed and then read to its end (Windows' `run` calls `communicate()`
/// after `kill()`, with no time), and the answer is `TimeoutExpired`; on any other error killed, read and waited
/// for (`run`'s bare `except: kill(); raise`, then `Popen.__exit__`).
pub(crate) fn run_to_end(
    spawn: &Spawn,
    seconds: f64,
) -> std::result::Result<(i64, Vec<u8>), RunError> {
    ended(
        SystemStarter.start_listed_guarded(spawn, cfg!(test)),
        seconds,
    )
}

/// [`run_to_end`] from its start on: what was started, or was not, waited for.
fn ended(
    started: std::result::Result<Child, car_platform::spawn::SpawnError>,
    seconds: f64,
) -> std::result::Result<(i64, Vec<u8>), RunError> {
    let mut child = started.map_err(|_| RunError::Os)?;
    let Some(stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return Err(RunError::Os);
    };
    let mut output = Output::start(stdout);
    let ended = communicate(&mut child, &mut output, deadline(seconds));
    let error = match ended {
        Communicated::Done(status, bytes) => return Ok((exit_code(status), bytes)),
        Communicated::Timeout => RunError::Timeout,
        Communicated::Os => RunError::Os,
    };
    let _ = child.kill();
    output.finish();
    let _ = child.wait();
    Err(error)
}

impl Backend {
    /// `subprocess.run([codex_exe, *tail], stdout=PIPE, stderr=DEVNULL, text=True, timeout=...)`: the engine asked, held
    /// only until it is started where another account could change it: Codex updates itself by moving that file.
    pub(super) fn run(&self, tail: &[&str], seconds: f64) -> std::result::Result<Ran, RunError> {
        let spawn = self.command(tail);
        let spawn = spawn.with_streams(Stream::Inherit, Stream::Piped, Stream::Null);
        let started = pairing::start_engine(self.system.as_ref(), &spawn, cfg!(test));
        let (code, bytes) = ended(started, seconds)?;
        Ok(Ran {
            code,
            stdout: decode(&bytes),
        })
    }
}
