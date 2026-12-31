//! One rollout read: `session_meta`, the reset and failure scans, `read_scan`, `superseded_in`, `turn_trigger`.

use super::*;

/// `Path.open("rb").readline(limit)`: up to `limit` bytes, through the first newline.
pub(super) fn readline<R: BufRead>(stream: &mut R, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut line = Vec::new();
    while line.len() < limit {
        let buffer = stream.fill_buf()?;
        if buffer.is_empty() {
            break;
        }
        let room = limit - line.len();
        let window = &buffer[..buffer.len().min(room)];
        match window.iter().position(|byte| *byte == b'\n') {
            Some(at) => {
                line.extend_from_slice(&window[..=at]);
                stream.consume(at + 1);
                break;
            }
            None => {
                line.extend_from_slice(window);
                let used = window.len();
                stream.consume(used);
            }
        }
    }
    Ok(line)
}

/// `session_meta(path)`: the payload of the file's first line where it is a session_meta event, or None. An OSError is
/// the caller's: a file that cannot be opened now is not a file that says nothing.
pub fn session_meta(path: &str) -> Result<Option<Map>> {
    let mut stream = BufReader::new(car_machine::pyfile::open(path)?.take(MAX_META_BYTES as u64));
    let first = readline(&mut stream, MAX_META_BYTES)?;
    if !first.ends_with(b"\n") {
        return Ok(None);
    }
    let Ok(text) = String::from_utf8(first) else {
        return Ok(None);
    };
    Ok(json_text(&text)
        .and_then(lines::SessionMeta::decode)
        .map(|meta| meta.0))
}

fn bucket_name(text: &Str) -> bool {
    let Some(word) = text.as_str() else {
        return false;
    };
    (1..=64).contains(&word.chars().count())
        && word
            .chars()
            .all(|each| each.is_ascii_alphanumeric() || matches!(each, '_' | '-'))
}

/// `bytes.splitlines()`: the lines of a byte string, broken at `\n`, `\r` and `\r\n`.
fn split_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut at = 0;
    while at < data.len() {
        match data[at] {
            b'\n' => {
                lines.push(&data[start..at]);
                at += 1;
                start = at;
            }
            b'\r' => {
                lines.push(&data[start..at]);
                at += if data.get(at + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                start = at;
            }
            _ => at += 1,
        }
    }
    if start < data.len() {
        lines.push(&data[start..]);
    }
    lines
}

/// `reset_scan(path, end, turn_id, completed_at)`: the reset hint of the usage-limit failure of `turn_id`, whose
/// event ends at byte `end` of `path`: the rate-limit snapshots before it, chosen as `choose_reset` chooses - or
/// UNKNOWN_RESET.
pub fn reset_scan(path: &str, end: &Value, turn_id: &str, completed_at: &Value) -> pyval::Py<Map> {
    scan(path, end, turn_id, completed_at, Ended::UsageLimit)
}

/// v0.6.27 beta (seat nu-a, NU6): `reset_scan` for a failed turn whatever error Codex gave it - the rate-limit snapshot
/// Codex wrote before the turn's own task_complete, as long as that event carries an error object. What corroborates
/// an error tag this version does not know (`failures::snapshot_spent`); read only for such a failure.
pub fn failure_scan(
    path: &str,
    end: &Value,
    turn_id: &str,
    completed_at: &Value,
) -> pyval::Py<Map> {
    scan(path, end, turn_id, completed_at, Ended::AnyError)
}

/// The bucket of Codex's own windows (`payload::choose_reset`'s "codex"): the only one NU6 reads (seat nufix, NUR-N4).
const CODEX_BUCKET: &str = "codex";

/// How the turn's task_complete must have ended for its snapshot to count.
#[derive(Clone, Copy)]
enum Ended {
    /// `codex_error_info == "usage_limit_exceeded"` (v0.6.26's reset hint).
    UsageLimit,
    /// any error object (NU6).
    AnyError,
}

fn scan(
    path: &str,
    end: &Value,
    turn_id: &str,
    completed_at: &Value,
    ended: Ended,
) -> pyval::Py<Map> {
    let Value::Int(end) = end else {
        return Ok(unknown_reset());
    };
    let Some(end) = end.as_i64().filter(|each| *each > 0) else {
        // An int past i64 is a positive end no file reaches: the whole of the last MAX_SCAN_BYTES, as Python reads it.
        return if end.to_string().starts_with('-')
            || end.as_u64().is_none() && end.to_string() == "0"
        {
            Ok(unknown_reset())
        } else {
            read_scan(path, u64::MAX, turn_id, completed_at, ended)
        };
    };
    read_scan(path, end as u64, turn_id, completed_at, ended)
}

fn read_scan(
    path: &str,
    end: u64,
    turn_id: &str,
    completed_at: &Value,
    ended: Ended,
) -> pyval::Py<Map> {
    let data = (|| -> std::io::Result<Option<Vec<u8>>> {
        // The verified end offset is immediately after the failure event. Never include a subsequent turn's
        // unrelated rate-limit snapshot.
        let start = end.saturating_sub(MAX_SCAN_BYTES as u64);
        let mut file = car_machine::pyfile::open(path)?;
        file.seek(SeekFrom::Start(start))?;
        let mut stream = BufReader::new(file.take(end - start));
        if start != 0 {
            readline(&mut stream, MAX_ITEM_BYTES + 1)?;
        }
        let mut data = Vec::new();
        stream.read_to_end(&mut data)?;
        Ok(Some(data))
    })();
    let Ok(Some(data)) = data else {
        return Ok(unknown_reset());
    };
    let mut buckets = Map::new();
    let mut found = false;
    for line in split_lines(&data) {
        if line.len() > MAX_ITEM_BYTES {
            continue;
        }
        let Ok(text) = std::str::from_utf8(line) else {
            continue;
        };
        let Some(Value::Object(event)) = &json_text(text) else {
            continue;
        };
        let Some(scan) = lines::ScanLine::decode(event) else {
            continue;
        };
        let kind = scan.kind;
        if kind.is_some_and(|word| pyval::is(word, "task_complete"))
            && scan.turn.is_some_and(|held| pyval::is(held, turn_id))
        {
            found = match ended {
                Ended::UsageLimit => matches!(scan.error, Some(error)
                    if error.get("codex_error_info").is_some_and(|held| pyval::is(held, "usage_limit_exceeded"))),
                Ended::AnyError => scan.error.is_some(),
            };
            break;
        }
        // C9: a previous turn's window cannot corroborate this error, even if both turns failed.
        if matches!(ended, Ended::AnyError)
            && kind.is_some_and(|word| {
                pyval::is(word, "task_complete")
                    || pyval::is(word, "task_started")
                    || pyval::is(word, "turn_aborted")
            })
        {
            buckets.clear();
            continue;
        }
        if kind.is_some_and(|word| pyval::is(word, "token_count"))
            && let Some(limits) = scan.limits
            && let Some(Value::Str(bucket)) = limits.get("limit_id")
            && bucket_name(bucket)
            // Seat nufix (REVIEW-nu NUR-N4): for NU6 only the codex window speaks for the failure - another model's
            // bucket (v0.6.26's own reading: "blocking bucket not attributed") never corroborates it.
            && (matches!(ended, Ended::UsageLimit) || bucket.as_str() == Some(CODEX_BUCKET))
        {
            buckets.insert(bucket.clone(), Value::Object(limits.clone()));
        }
    }
    if found {
        choose_reset(&Value::Object(buckets), completed_at)
    } else {
        Ok(unknown_reset())
    }
}

/// Seat nufix2 (REVIEW-nu11 NU11R-2): `turn_end(path, turn_id)`: the byte just after the line holding `turn_id`'s own
/// task_complete event - what the history's byte-bound column records - found in the file's last RESCAN_BYTES
/// (where the latest turns are, as `turn_trigger` reads), the first such line there. None when it is not there, the
/// file cannot be read, or the line cannot be parsed. Asked only where the history has no such column at all (NU12a),
/// so that NU6's snapshot is read from the same bytes it would be read from with the column; never past that line, so
/// never a later turn's snapshot.
pub fn turn_end(path: &str, turn_id: &str) -> Option<u64> {
    let find = || -> std::io::Result<Option<u64>> {
        let size = std::fs::metadata(path)?.len();
        let mut at = size.saturating_sub(RESCAN_BYTES);
        let mut file = car_machine::pyfile::open(path)?;
        file.seek(SeekFrom::Start(at))?;
        let mut stream = BufReader::new(file.take(size - at));
        if at > 0 {
            // The line cut at the start is not read: its rest is passed over.
            let mut line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
            at += line.len() as u64;
            while !line.is_empty() && !line.ends_with(b"\n") {
                line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
                at += line.len() as u64;
            }
        }
        loop {
            let mut line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
            if line.is_empty() {
                return Ok(None);
            }
            at += line.len() as u64;
            if line.len() > MAX_ITEM_BYTES {
                while !line.is_empty() && !line.ends_with(b"\n") {
                    line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
                    at += line.len() as u64;
                }
                continue;
            }
            if !contains(&line, b"\"task_complete\"") || !contains(&line, turn_id.as_bytes()) {
                continue;
            }
            let Some(Value::Object(event)) = &std::str::from_utf8(&line).ok().and_then(json_text)
            else {
                continue;
            };
            if !event
                .get("type")
                .is_some_and(|word| pyval::is(word, "event_msg"))
            {
                continue;
            }
            let Some(Value::Object(payload)) = event.get("payload") else {
                continue;
            };
            if payload
                .get("type")
                .is_some_and(|word| pyval::is(word, "task_complete"))
                && payload
                    .get("turn_id")
                    .is_some_and(|held| pyval::is(held, turn_id))
            {
                return Ok(Some(at));
            }
        }
    };
    find().ok().flatten()
}

/// `superseded_in(path, turn_id, limit)`: whether the file holds the exact end of the failed turn `turn_id` - its own
/// task_complete event - and, after it, a person's message: a user_message event that carries no marker of this
/// product's. Read only on a person's Rescan and reconcile, and only while Codex's history has not caught up with the
/// file: the file whole, up to `limit` bytes, one line at a time, each line parsed and dropped. Nothing of what a line
/// says is kept; the answer is one of six words.
///
/// Before the anchor a line over MAX_ITEM_BYTES, a line that is not JSON and any other event are passed over, which
/// can only lose an answer, never make one: no anchor, nothing later. Where a person's message comes before that end,
/// it is not after it, so a conversation's earlier work - or a file that replays it (a split's, issue #30) - proves
/// nothing.
///
/// A rollback undoes turns, and only Codex's history - which the engine reads, and which a rollback rewrites - says
/// which. So the whole file is read, and a rollback anywhere after the anchor (`ROLLBACK`, whatever its event), or a
/// line after it that cannot be read and so could be one, means nothing after the anchor proves anything:
/// ROLLED_BACK, never LATER_MESSAGE, though a person's message came before it. v0.6.29: every line after the anchor is
/// parsed to know that; one still being written, or cut by a crash, does not say yet - or any more - what it is.
pub fn superseded_in(path: &str, turn_id: &str, limit: Option<u64>) -> &'static str {
    let read = || -> std::io::Result<(bool, bool, bool, bool)> {
        let size = std::fs::metadata(path)?.len();
        if size > limit.unwrap_or(RESCAN_BYTES) {
            return Ok((true, false, false, false));
        }
        let (mut anchored, mut later, mut doubt, mut read) = (false, false, false, 0u64);
        let mut stream = BufReader::new(car_machine::pyfile::open(path)?.take(size));
        while read < size {
            let mut line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
            if line.is_empty() {
                break;
            }
            read += line.len() as u64;
            if line.len() > MAX_ITEM_BYTES {
                // The rest of a line too long to read.
                while !line.is_empty() && !line.ends_with(b"\n") {
                    line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
                    read += line.len() as u64;
                }
                doubt = doubt || anchored;
                continue;
            }
            if anchored && contains(&line, ROLLBACK) {
                doubt = true;
                continue;
            }
            let passed = if anchored {
                line.trim_ascii().is_empty()
            } else {
                !contains(&line, b"\"event_msg\"")
            };
            if passed {
                continue;
            }
            let event = std::str::from_utf8(&line).ok().and_then(json_text);
            let Some(Value::Object(event)) = &event else {
                doubt = doubt || anchored;
                continue;
            };
            let payload = if event
                .get("type")
                .is_some_and(|word| pyval::is(word, "event_msg"))
            {
                event.get("payload")
            } else {
                None
            };
            let Some(Value::Object(payload)) = payload else {
                continue;
            };
            if !anchored {
                anchored = payload
                    .get("type")
                    .is_some_and(|word| pyval::is(word, "task_complete"))
                    && payload
                        .get("turn_id")
                        .is_some_and(|held| pyval::is(held, turn_id));
            } else if payload
                .get("type")
                .is_some_and(|word| pyval::is(word, "user_message"))
                && !contains(&line, OURS)
            {
                later = true;
            }
        }
        Ok((false, anchored, later, doubt))
    };
    match read() {
        Err(_) => UNREADABLE,
        Ok((true, ..)) => TOO_LARGE,
        Ok((false, false, ..)) => NO_ANCHOR,
        Ok((false, true, later, doubt)) => {
            if doubt {
                ROLLED_BACK
            } else if later {
                LATER_MESSAGE
            } else {
                NOTHING_LATER
            }
        }
    }
}

pub(super) fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// `turn_trigger(path, turn_id)`: the turn_attribution.turn_trigger Codex wrote for the turn `turn_id` in its
/// task_started event (issue #54, measured on codex-cli 0.164) - else for the last turn the file starts: the file read
/// once, a line at a time, each dropped after it is looked at - from its last RESCAN_BYTES on (v0.6.23, audit C4),
/// where the latest turns are. None is unknown - an older Codex wrote no attribution, the turn is not in what was
/// read, the file cannot be read - and is never a value; an OSError is the caller's, as session_meta's is.
pub fn turn_trigger(path: &str, turn_id: Option<&str>) -> Result<Option<String>> {
    if let Some(turn) = turn_id
        && !is_uuid(turn)
    {
        return Ok(None);
    }
    // The last turn's answer is the file's as it stands (size and time), nothing found included; a turn's is for good in
    // the file it was read from: Codex only adds to it, and another file put in its place is another one (v0.6.29).
    let (stamp, size) = match turn_id {
        Some(_) => (Stamp::File(file_identity(Path::new(path))), None),
        None => {
            let size = std::fs::metadata(path)?.len();
            let time = crate::chains::mtime_ns(Path::new(path)).unwrap_or(0);
            (Stamp::Written(size, time), Some(size))
        }
    };
    let key: TriggerKey = (path.to_owned(), turn_id.map(str::to_owned), stamp);
    if let Some(held) = caches().triggers.get(&key) {
        return Ok(held.clone());
    }
    let size = match size {
        Some(size) => size,
        None => std::fs::metadata(path)?.len(),
    };
    let found = trigger_within(path, turn_id, size)?;
    if key.2 != Stamp::File(None) && (found.is_some() || turn_id.is_none()) {
        let mut held = caches();
        if held.triggers.len() >= 4096 {
            held.triggers.shift_remove_index(0);
        }
        held.triggers.insert(key, found.clone());
    }
    Ok(found)
}

fn trigger_within(path: &str, turn_id: Option<&str>, size: u64) -> Result<Option<String>> {
    let wanted = turn_id.map(str::as_bytes);
    let mut found: Option<String> = None;
    let mut file = car_machine::pyfile::open(path)?;
    let start = size.saturating_sub(RESCAN_BYTES);
    file.seek(SeekFrom::Start(start))?;
    let mut stream = BufReader::new(file.take(size - start));
    if size > RESCAN_BYTES {
        // Without the preceding byte we cannot prove the first fragment is complete.
        loop {
            let line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
            if line.is_empty() || line.ends_with(b"\n") {
                break;
            }
        }
    }
    loop {
        let mut line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
        if line.is_empty() {
            break;
        }
        if line.len() > MAX_ITEM_BYTES {
            while !line.is_empty() && !line.ends_with(b"\n") {
                line = readline(&mut stream, MAX_ITEM_BYTES + 1)?;
            }
            continue;
        }
        if !contains(&line, b"\"task_started\"")
            || wanted.is_some_and(|turn| !contains(&line, turn))
        {
            continue;
        }
        let Some(text) = std::str::from_utf8(&line).ok() else {
            continue;
        };
        let Some(Value::Object(event)) = &json_text(text) else {
            continue;
        };
        let Some(trigger) = lines::ScanLine::decode(event).and_then(|line| line.trigger(turn_id))
        else {
            continue;
        };
        found = trigger.0.map(str::to_owned);
        if turn_id.is_some() {
            break;
        }
    }
    Ok(found)
}

#[test]
fn trigger_never_uses_the_byte_before_the_tail() {
    use std::io::Write;
    let path = std::env::temp_dir().join(format!("car-trigger-cut-{}", std::process::id()));
    let mut file = std::fs::File::create(&path).unwrap();
    file.write_all(b"\n").unwrap();
    let event = r#"{"type":"event_msg","payload":{"type":"task_started","turn_attribution":{"turn_trigger":"human"}}}"#;
    writeln!(file, "{event}").unwrap();
    file.set_len(RESCAN_BYTES + 1).unwrap();
    drop(file);
    let read = trigger_within(path.to_str().unwrap(), None, RESCAN_BYTES + 1);
    std::fs::remove_file(path).unwrap();
    assert_eq!(read.unwrap(), None);
}

#[test]
fn a_trigger_appended_after_the_stat_is_not_read() {
    let path = std::env::temp_dir().join(format!("car-trigger-growth-{}", std::process::id()));
    let start = |how: &str| {
        r#"{"type":"event_msg","payload":{"type":"task_started","turn_attribution":{"turn_trigger":"HOW"}}}"#.replace("HOW", how)
    };
    let first = start("human") + "\n";
    std::fs::write(&path, first.clone() + &start("later") + "\n").unwrap();
    let result = trigger_within(path.to_str().unwrap(), None, first.len() as u64);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(result.unwrap().as_deref(), Some("human"));
}
