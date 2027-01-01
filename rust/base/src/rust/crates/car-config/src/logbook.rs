//! `logbook.py`: the rotating local log. Only static reason codes, UUIDs and timestamps are written.
//!
//! Prompt text, Codex error text, usage-account fields and secrets never reach this module: the engine passes
//! `(thread_id, code, detail)` where detail is an interruption hash or an integer timestamp string. The lines are
//! pinned (Diagnostics and `ownreport` read them back), so the sentences are the tag's (`logbook_gen.rs`), the
//! file's format is `[%Y-%m-%d %H:%M:%S] <mark><message>` and its rotation is `RotatingFileHandler`'s.
//!
//! The local time zone is the platform's (car-platform), so every call that needs one takes a [`Clock`].

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Mutex;

use car_machine::pyfile;

use car_machine::domain::ids;
use car_machine::json::Value;
use car_machine::pytext::{is_space, py_str};
use car_machine::pyval::{Py, hashable, text};

use crate::logbook_gen::{MESSAGES, SKIP_WORDS};

pub use crate::vocab_gen::logbook::{LOGGER_NAME, SKIPPED};
pub const MAX_BYTES: u64 = 1_000_000;
pub const BACKUP_COUNT: u32 = 5;
/// How much of the log is read back, once, for the skip lines a watcher before this one wrote.
pub const SAID_BYTES: u64 = 2 * 1024 * 1024;
/// The largest second `time.localtime` takes on Windows.
const LOCALTIME_MAX: i64 = 32_536_799_999;

/// The platform's clock: the time now, and the offset of the local zone from UTC at a moment (`None` where the
/// system cannot say, as `time.localtime` raises OSError).
pub trait Clock {
    fn now(&self) -> f64;
    fn utc_offset(&self, seconds: i64) -> Option<i32>;
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// The seconds `datetime.fromtimestamp(x, utc)` keeps of a float: truncated, the microseconds rounded half to even.
fn whole_seconds(x: f64) -> Option<i64> {
    if !x.is_finite() || x.abs() > 1e18 {
        return None;
    }
    let mut whole = x.trunc();
    let mut micro = ((x - whole) * 1e6).round_ties_even();
    if micro >= 1e6 {
        whole += 1.0;
        micro -= 1e6;
    } else if micro < 0.0 {
        whole -= 1.0;
        micro += 1e6;
    }
    let _ = micro;
    Some(whole as i64)
}

/// `broken_down(seconds, offset)`: the local year, month, day, hour, minute, second.
fn broken_down(seconds: i64, offset: i32) -> (i64, i64, i64, i64, i64, i64) {
    let local = seconds + i64::from(offset);
    let (days, rest) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    (year, month, day, rest / 3600, rest % 3600 / 60, rest % 60)
}

/// `format_local(timestamp)`: unix seconds as Windows local time with an explicit UTC offset, `unknown-time` for
/// anything the system cannot say.
pub fn format_local(timestamp: &Value, clock: &dyn Clock) -> String {
    let unknown = || "unknown-time".to_owned();
    let Ok(x) = car_machine::pytext::to_float(timestamp) else {
        return unknown();
    };
    let Some(seconds) = whole_seconds(x) else {
        return unknown();
    };
    if !(0..=LOCALTIME_MAX).contains(&seconds) {
        return unknown();
    }
    let Some(offset) = clock.utc_offset(seconds) else {
        return unknown();
    };
    let (year, month, day, hour, minute, second) = broken_down(seconds, offset);
    let sign = if offset < 0 { '-' } else { '+' };
    let total = offset.abs();
    format!(
        "{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} {sign}{:02}:{:02}",
        total / 3600,
        total % 3600 / 60
    )
}

/// `[0-9a-f]{1,64}\Z`
fn hex_detail(word: &str) -> bool {
    (1..=ids::INTERRUPTION_ID_LENGTH).contains(&word.len())
        && word
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `[0-9]{1,12}\Z`
fn digit_detail(word: &str) -> bool {
    (1..=12).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_digit())
}

fn safe_detail(detail: &Value) -> String {
    if matches!(detail, Value::Null) {
        return String::new();
    }
    let shown = match detail {
        Value::Array(_) | Value::Object(_) => return "?".to_owned(),
        other => py_str(other),
    };
    if hex_detail(&shown) || digit_detail(&shown) {
        shown
    } else {
        "?".to_owned()
    }
}

use crate::recorded::{RECORDED_ONLY, RECORDED_TEXT};

fn replacement(code: &str, reason: Option<&str>) -> Option<&'static str> {
    include!(concat!(env!("OUT_DIR"), "/log_words.rs"))
}

/// Only registered event names can reach the watcher's log.
pub fn watcher_code(code: &str) -> &str {
    if code == SKIPPED
        || code == RECORDED_ONLY
        || crate::vocab_gen::logbook::STATE_CODES.contains(&code)
        || MESSAGES.iter().any(|(name, _, _)| *name == code)
        // Engine events without a dedicated sentence in the logbook.
        || matches!(
            code,
            "category_recovery_disabled"
                | "continuation_text_fallback"
                | "notification_failed"
                | "post_send_bookkeeping_failed"
                | "projection_check_unavailable"
                | "reconciliation_available"
                | "released_after_withdrawal"
                | "transient_failure_detected"
        )
    {
        code
    } else {
        "unknown_event"
    }
}

fn template(code: &str, reason: Option<&str>) -> Option<&'static str> {
    if let Some(sentence) = replacement(code, reason) {
        return Some(sentence);
    }
    if code == RECORDED_ONLY && reason.is_none() {
        return Some(RECORDED_TEXT);
    }
    MESSAGES
        .iter()
        .find(|(each, why, _)| *each == code && *why == reason)
        .map(|(_, _, sentence)| *sentence)
}

/// `[A-Za-z0-9_]{1,80}\Z`
fn reason_word(word: &str) -> bool {
    (1..=80).contains(&word.chars().count())
        && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `render(thread_id, code, reason, detail)`: one line for one transition or event, with the reason for it whenever
/// there is one. A (state, reason) pair that has been given words keeps them; anything else gets the reason added.
pub fn render(
    thread_id: &Value,
    code: &Value,
    reason: &Value,
    detail: &Value,
    clock: &dyn Clock,
) -> Py<String> {
    hashable(code)?;
    hashable(reason)?;
    let code_text = py_str(code);
    let reason_text = text(reason);
    let wanted = if matches!(reason, Value::Null) {
        None
    } else {
        reason_text
    };
    let mut sentence = match template(&code_text, wanted) {
        Some(found) if wanted.is_some() || matches!(reason, Value::Null) => found.to_owned(),
        _ => {
            let general =
                template(&code_text, None).map_or_else(|| code_text.clone(), str::to_owned);
            if car_machine::pyval::truthy(reason) && !general.contains("{reason}") {
                format!("{general} ({{reason}})")
            } else {
                general
            }
        }
    };
    let safe = safe_detail(detail);
    let detail_time = if digit_detail(&safe) {
        let seconds: i64 = safe.parse().unwrap_or(0);
        format_local(&Value::from(seconds), clock)
    } else {
        "unknown-time".to_owned()
    };
    let named = match reason_text {
        Some(each) if reason_word(each) => each.to_owned(),
        _ => "unspecified".to_owned(),
    };
    let short: String = safe.chars().take(12).collect();
    for (name, value) in [
        ("{detail12}", short.as_str()),
        ("{detail_time}", detail_time.as_str()),
        ("{detail}", safe.as_str()),
        ("{reason}", named.as_str()),
    ] {
        sentence = sentence.replace(name, value);
    }
    let prefix = if ids::is_uuid(thread_id) {
        format!("thread {}: ", py_str(thread_id))
    } else {
        String::new()
    };
    Ok(sentence
        .split('\n')
        .map(|line| format!("{prefix}{line}"))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn kind_word(word: &str) -> bool {
    (1..=48).contains(&word.chars().count())
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ' ' | '-'))
}

/// `skipped(thread_id, turn_id, reason, kind)`: the one line for a failed turn not taken up.
pub fn skipped(thread_id: &Value, turn_id: &Value, reason: &Value, kind: &Value) -> Py<String> {
    hashable(reason)?;
    let known = |word: &str| {
        SKIP_WORDS.iter().any(|(code, _)| *code == word)
            || car_machine::domain::skips::extra().any(|code| code == word)
    };
    let reason = match text(reason) {
        Some(word) if known(word) => word.to_owned(),
        _ if matches!(reason, Value::Null) => "unknown_conversation".to_owned(),
        _ => "other".to_owned(),
    };
    let turn = if ids::is_uuid(turn_id) {
        py_str(turn_id)
    } else {
        "?".to_owned()
    };
    let said = match text(kind) {
        Some(found) if kind_word(found) => format!("{reason}: {found}"),
        _ => reason.clone(),
    };
    let prefix = if ids::is_uuid(thread_id) {
        format!("thread {}: ", py_str(thread_id))
    } else {
        String::new()
    };
    let words = replacement(SKIPPED, Some(&reason)).unwrap_or_else(|| {
        SKIP_WORDS
            .iter()
            .find(|(code, _)| *code == reason)
            .map_or("unspecified", |(_, sentence)| sentence)
    });
    Ok(format!(
        "{prefix}failed turn {turn} not taken up ({said}): {words}"
    ))
}

/// `tail(path, count)`: the last `count` lines of a file, line ends dropped; none where it cannot be read. A line ends
/// at `\r\n`, at `\n` or at a `\r` alone, as Python's universal newlines read one (PLAT-6: a log cut off after a `\r`
/// and written on).
pub fn tail(path: &Path, count: i64) -> Vec<String> {
    let Ok(raw) = pyfile::read(path) else {
        return Vec::new();
    };
    let decoded = String::from_utf8_lossy(&raw)
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = decoded.split_inclusive('\n').collect();
    let count = count.max(0) as usize;
    if count == 0 {
        return Vec::new();
    }
    lines[lines.len().saturating_sub(count)..]
        .iter()
        .map(|line| line.trim_end_matches('\n').to_owned())
        .collect()
}

/// One skip line `SKIP_LINE` finds: the turn and the reason it names.
fn skip_lines(text: &str) -> Vec<(String, String)> {
    const MARK: &str = "failed turn ";
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(MARK) {
        let start = from + at + MARK.len();
        let rest = &text[start..];
        let turn: String = rest.chars().take_while(|c| !is_space(*c)).collect();
        let mut tail = &rest[turn.len()..];
        from = start;
        if turn.is_empty() || !tail.starts_with(" not taken up (") {
            continue;
        }
        tail = &tail[" not taken up (".len()..];
        let reason: String = tail
            .chars()
            .take_while(|c| c.is_ascii_lowercase() || *c == '_')
            .collect();
        if reason.is_empty() {
            continue;
        }
        tail = &tail[reason.len()..];
        let closed = if tail.starts_with(')') {
            true
        } else if let Some(after) = tail.strip_prefix(": ") {
            let run: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ' ' | '-'))
                .collect();
            (1..=48).contains(&run.chars().count()) && after[run.len()..].starts_with(')')
        } else {
            false
        };
        if closed {
            found.push((turn, reason));
            from = start + rest.len() - tail.len();
        }
    }
    found
}

/// `os.rename(from, to)`, as the rollover asks it.
pub type Rename = fn(&Path, &Path) -> std::io::Result<()>;

/// The log opened for appending (created where it is not), shared as Python's `open(..., "a")` shares.
fn append(path: &str) -> Option<File> {
    pyfile::options().create(true).append(true).open(path).ok()
}

/// The rotating log: `logging.RotatingFileHandler` with `maxBytes=1_000_000`, `backupCount=5`, UTF-8, on Windows
/// (a line ends `\r\n` on disk, and the size rule counts a line as the text and one character).
pub struct Logbook {
    file: String,
    /// The handler's stream: opened by `open` and held, as `FileHandler` holds it (shared for reading and writing,
    /// never for deleting, so nobody renames or deletes the log under it); closed and opened again by a rollover.
    stream: Mutex<Option<File>>,
    /// `os.rename` for the rollover: car-platform's `files::rename` where the binary hands it in
    /// ([`Logbook::with_rename`]), else car-machine's std-only `pyfile::rename`.
    rename: Rename,
    mark: String,
    said: Option<Vec<(String, String)>>,
    state_codes: Vec<String>,
    /// `setup_logging(console=True)`'s `StreamHandler(sys.stderr)`: each formatted line handed here as well.
    console: Option<Console>,
}

/// Where a console mirror writes each formatted line, its terminator included (`StreamHandler.emit`).
pub type Console = std::sync::Arc<dyn Fn(&str) + Send + Sync>;

impl Logbook {
    /// `setup_logging(log_file, mark=...)`: the folder made, the file opened for appending when the first line is written.
    pub fn open(log_file: &str, mark: &str, state_codes: &[&str]) -> Logbook {
        Self::checked(Some(log_file), mark, state_codes)
    }

    /// A failed directory check leaves only the console mirror.
    pub fn checked(log_file: Option<&str>, mark: &str, state_codes: &[&str]) -> Logbook {
        let log_file = log_file.filter(|path| pyfile::ordinary(Path::new(path), false));
        if let Some(parent) = log_file.and_then(|path| Path::new(path).parent()) {
            let _ = fs::create_dir_all(parent);
        }
        let stream = log_file.and_then(append);
        Logbook {
            file: log_file.unwrap_or_default().to_owned(),
            stream: Mutex::new(stream),
            rename: |from, to| pyfile::rename(from, to),
            mark: mark.to_owned(),
            said: None,
            state_codes: state_codes.iter().map(|each| (*each).to_owned()).collect(),
            console: None,
        }
    }

    /// `setup_logging(..., console=True)`: every line also handed to `console` (the binary's stderr), formatted as the
    /// file's and ended with a newline, as `logging.StreamHandler(sys.stderr)` writes it. None: the file alone.
    pub fn with_console(mut self, console: Option<Console>) -> Logbook {
        self.console = console;
        self
    }

    /// The `os.rename` the rollover moves files with: car-platform's `files::rename`, handed in by the binary.
    pub fn with_rename(mut self, rename: Rename) -> Logbook {
        self.rename = rename;
        self
    }

    /// `doRollover`: the stream closed, the files moved down, the stream opened again. A file that cannot be moved now
    /// (a reader holds it) stops the rollover there, as an `os.rename` that raises stops Python's; the line is then
    /// written to the log as it is, past the cap, and the next one tries again.
    fn rollover(&self, stream: &mut Option<File>, adding: u64) {
        use std::os::windows::fs::OpenOptionsExt;
        *stream = None;
        // A second roller needs read access too. Allow appends and the final rename,
        // but no competing read handle until the whole backup chain has moved.
        const SHARE_WRITE_DELETE: u32 = 2 | 4;
        if let Ok(held) = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_WRITE_DELETE)
            .open(&self.file)
            && held.metadata().is_ok_and(|m| m.len() + adding >= MAX_BYTES)
        {
            let _ = self.move_down();
        }
        *stream = append(&self.file);
    }

    /// The log and its backups each moved one place down, up to the first place that is free: only a full set drops its
    /// oldest, and a rollover stopped half way has left a free place, so trying it again drops nothing more (PLAT-3).
    fn move_down(&self) -> std::io::Result<()> {
        let place = |i: u32| match i {
            0 => self.file.clone(),
            i => format!("{}.{i}", self.file),
        };
        let free = (1..=BACKUP_COUNT).find(|i| !Path::new(&place(*i)).exists());
        if free.is_none() {
            fs::remove_file(place(BACKUP_COUNT))?;
        }
        for i in (0..free.unwrap_or(BACKUP_COUNT)).rev() {
            (self.rename)(Path::new(&place(i)), Path::new(&place(i + 1)))?;
        }
        Ok(())
    }

    /// `logger.info(line)`: one formatted line, rolled over first where it would reach the cap.
    pub fn info(&self, line: &str, clock: &dyn Clock) {
        self.emit(line, clock);
    }

    fn emit(&self, line: &str, clock: &dyn Clock) -> bool {
        let now = clock.now();
        let stamp = whole_seconds(now)
            .and_then(|seconds| clock.utc_offset(seconds).map(|offset| (seconds, offset)))
            .map(|(seconds, offset)| {
                let (year, month, day, hour, minute, second) = broken_down(seconds, offset);
                format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
            })
            .unwrap_or_else(|| "0000-00-00 00:00:00".to_owned());
        let message = format!("[{stamp}] {}{line}", self.mark);
        if self.file.is_empty() {
            if let Some(console) = &self.console {
                console(&format!("{message}\n"));
            }
            return true;
        }
        let mut stream = self
            .stream
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // `emit` opens a stream the handler does not hold (one a failed rollover closed).
        if stream.is_none() {
            *stream = append(&self.file);
        }
        let size = fs::metadata(&self.file).map_or(0, |found| found.len());
        let adding = message.chars().count() as u64 + 1;
        if Path::new(&self.file).is_file() && size + adding >= MAX_BYTES {
            self.rollover(&mut stream, adding);
        }
        let written = stream.as_mut().is_some_and(|open| {
            // The handler's text stream: every "\n" of the record and its terminator written as "\r\n".
            open.write_all(format!("{message}\n").replace('\n', "\r\n").as_bytes())
                .and_then(|_| open.flush())
                .is_ok()
        });
        drop(stream);
        if let Some(console) = &self.console {
            console(&format!("{message}\n"));
        }
        written
    }

    fn already_said(&mut self) -> &mut Vec<(String, String)> {
        if self.file.is_empty() {
            return self.said.get_or_insert_with(Vec::new);
        }
        if self.said.is_none() {
            let mut said = Vec::new();
            for path in [format!("{}.1", self.file), self.file.clone()] {
                let Ok(mut stream) = pyfile::open(&path) else {
                    continue;
                };
                let end = stream.seek(SeekFrom::End(0)).unwrap_or(0);
                let _ = stream.seek(SeekFrom::Start(end.saturating_sub(SAID_BYTES)));
                let mut raw = Vec::new();
                let _ = stream.read_to_end(&mut raw);
                said.extend(skip_lines(&String::from_utf8_lossy(&raw)));
            }
            self.said = Some(said);
        }
        self.said.as_mut().expect("read just above")
    }

    /// `EngineLog.__call__(thread_id, code, detail)`: the engine's `(thread_id, code, detail)` as lines of the log.
    /// A skip is said once per (turn, reason), including by a watcher before this one.
    pub fn log(
        &mut self,
        thread_id: &Value,
        code: &Value,
        detail: &Value,
        clock: &dyn Clock,
    ) -> Py<()> {
        if text(code) == Some(SKIPPED)
            && let Value::Array(parts) = detail
            && parts.len() == 3
        {
            let key = (py_str(&parts[0]), py_str(&parts[1]));
            if !self.already_said().contains(&key) {
                self.already_said().push(key);
                let line = skipped(thread_id, &parts[0], &parts[1], &parts[2])?;
                self.info(&line, clock);
            }
            return Ok(());
        }
        let is_state =
            text(code).is_some_and(|word| self.state_codes.iter().any(|each| each == word));
        let (reason, detail) = if is_state {
            (
                if text(detail).is_some() {
                    detail.clone()
                } else {
                    Value::Null
                },
                Value::Null,
            )
        } else {
            (Value::Null, detail.clone())
        };
        for line in render(thread_id, code, &reason, &detail, clock)?.split('\n') {
            if !self.emit(line, clock) && text(code) == Some("reconciliation_unavailable") {
                return Err("OSError");
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_machine::json::from_str;

    struct Tokyo;
    impl Clock for Tokyo {
        fn now(&self) -> f64 {
            1_700_000_000.5
        }
        fn utc_offset(&self, _: i64) -> Option<i32> {
            Some(9 * 3600)
        }
    }

    #[test]
    fn local_time() {
        assert_eq!(
            format_local(&Value::from(0), &Tokyo),
            "1970-01-01 09:00:00 +09:00"
        );
        assert_eq!(format_local(&Value::from(-1), &Tokyo), "unknown-time");
        assert_eq!(format_local(&Value::from("x"), &Tokyo), "unknown-time");
        assert_eq!(
            format_local(&Value::from(32_536_800_000_i64), &Tokyo),
            "unknown-time"
        );
    }

    #[test]
    fn detection_events_distinguish_recorded_recoveries() {
        for (code, sentence) in [
            (
                "detection_unavailable_no_submission",
                "Codex local state unavailable; detection skipped, no submission",
            ),
            (
                "detection_unavailable_recorded_only",
                "New interruptions could not be detected. Recorded recoveries are still checked.",
            ),
        ] {
            assert_eq!(watcher_code(code), code);
            assert_eq!(
                render(
                    &Value::Null,
                    &Value::from(code),
                    &Value::Null,
                    &Value::Null,
                    &Tokyo
                )
                .unwrap(),
                replacement(code, None).unwrap_or(sentence)
            );
        }
    }

    #[test]
    fn lines() {
        let thread = Value::from("0a1b2c3d-0001-7000-8000-000000000001");
        let line = render(
            &thread,
            &Value::from("queued"),
            &car_machine::json::NULL,
            &car_machine::json::NULL,
            &Tokyo,
        )
        .unwrap();
        assert_eq!(
            line,
            "thread 0a1b2c3d-0001-7000-8000-000000000001: queued; awaiting delivery receipt"
        );
        let said = skipped(
            &thread,
            &Value::from("x"),
            &Value::from("newer_turn"),
            &car_machine::json::NULL,
        )
        .unwrap();
        assert!(said.contains("failed turn ? not taken up (newer_turn): a newer turn"));
        assert_eq!(
            skip_lines(&said),
            vec![("?".to_owned(), "newer_turn".to_owned())]
        );
        let none = from_str("null").unwrap();
        assert_eq!(safe_detail(&none), "");
    }

    #[test]
    fn a_console_mirror_gets_each_line_as_the_file_has_it() {
        let folder =
            std::env::temp_dir().join(format!("car-coreport2-logbook-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("auto-resume.log");
        let seen: std::sync::Arc<Mutex<Vec<String>>> = std::sync::Arc::default();
        let sink = std::sync::Arc::clone(&seen);
        let book =
            Logbook::open(&file.to_string_lossy(), "(doctor, pid 7) ", &[]).with_console(Some(
                std::sync::Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_owned())),
            ));
        book.info("one", &Tokyo);
        book.info("two\nlines", &Tokyo);
        let written = fs::read_to_string(&file).unwrap();
        assert_eq!(seen.lock().unwrap().concat().replace('\n', "\r\n"), written);
        assert_eq!(
            seen.lock().unwrap()[0],
            "[2023-11-15 07:13:20] (doctor, pid 7) one\n"
        );
        // Without one, the file alone (the default, and `--quiet`).
        let quiet = Logbook::open(&file.to_string_lossy(), "", &[]).with_console(None);
        quiet.info("three", &Tokyo);
        assert_eq!(seen.lock().unwrap().len(), 2);
        drop((book, quiet));
        let _ = fs::remove_dir_all(&folder);
    }
}
