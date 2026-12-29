//! The folder a conversation works in, as Antigravity writes it, and when two spellings are one folder
//! (`source._first_workspace_path`, `cli_backend.workspace`, and the folder check in `CliBackend.send`).
use crate::{json_input, text};
use serde_json::Value;

/// Drive, whether a root follows, and the rest, of a Windows path (`ntpath.splitroot`).
fn split_root(path: &str) -> (String, bool, String) {
    let path = path.replace('/', "\\");
    if let Some(rest) = path.strip_prefix("\\\\") {
        let mut parts = rest.splitn(3, '\\');
        let server = parts.next().unwrap_or_default();
        let share = parts.next().unwrap_or_default();
        let tail = parts.next().unwrap_or_default();
        return (format!("\\\\{server}\\{share}"), true, tail.to_owned());
    }
    let mut chars = path.char_indices();
    let drive = match (chars.next(), chars.next()) {
        (Some(_), Some((at, ':'))) => at + 1,
        _ => 0,
    };
    let (drive, rest) = path.split_at_checked(drive).unwrap_or(("", &path));
    match rest.strip_prefix('\\') {
        Some(tail) => (drive.to_owned(), true, tail.to_owned()),
        None => (drive.to_owned(), false, rest.to_owned()),
    }
}
/// `str(Path(path))` on Windows: one kind of separator, none doubled, no `.` step and none at the end.
pub(crate) fn tidy(path: &str) -> String {
    let (drive, rooted, rest) = split_root(path);
    let parts: Vec<&str> = rest
        .split('\\')
        .filter(|part| !matches!(*part, "" | "."))
        .collect();
    let root = if rooted { "\\" } else { "" };
    let whole = format!("{drive}{root}{}", parts.join("\\"));
    if whole.is_empty() {
        ".".to_owned()
    } else {
        whole
    }
}
/// `urllib.parse.unquote`: each run of ASCII is decoded on its own, and bytes that are no UTF-8 are marked.
fn unquote(text: &str) -> String {
    fn hex(byte: Option<&u8>) -> Option<u8> {
        char::from(*byte?)
            .to_digit(16)
            .and_then(|d| u8::try_from(d).ok())
    }
    let mut out = String::new();
    let mut run = Vec::new();
    let bytes = text.as_bytes();
    let mut skip = 0;
    for (at, c) in text.char_indices() {
        if skip > 0 {
            skip -= 1;
        } else if !c.is_ascii() {
            out.push_str(&String::from_utf8_lossy(&run));
            run.clear();
            out.push(c);
        } else if let ('%', Some(high), Some(low)) =
            (c, hex(bytes.get(at + 1)), hex(bytes.get(at + 2)))
        {
            run.push(high * 16 + low);
            skip = 2;
        } else {
            run.push(c as u8);
        }
    }
    out.push_str(&String::from_utf8_lossy(&run));
    out
}
/// Whether a text is a file URI, whatever its host.
fn is_file_uri(item: &str) -> bool {
    item.get(..7)
        .is_some_and(|head| head.eq_ignore_ascii_case("file://"))
}
/// The path of a file URI (`urlparse(item).path`, unquoted). `None` for an empty one, or a host that cannot be read.
fn uri_path(item: &str) -> Option<String> {
    let rest: String = item
        .get(7..)?
        .chars()
        .filter(|c| !matches!(c, '\t' | '\r' | '\n'))
        .collect();
    let rest = rest.split(['?', '#']).next()?;
    let (host, path) = rest.split_at_checked(rest.find('/')?)?;
    if !host.is_ascii() || host.contains(['[', ']']) {
        return None;
    }
    let path = unquote(path);
    let mut chars = path.chars();
    let drive = chars.next() == Some('/') && chars.nth(1) == Some(':');
    let path = if drive { path.get(1..)? } else { &path };
    (!path.is_empty()).then(|| tidy(path))
}
/// The first folder a summary row names (`source._first_workspace_path`): for a label, never to work in.
pub(crate) fn first(value: &Value) -> Option<String> {
    let read;
    let mut value = value;
    if let Some(raw) = value.as_str().filter(|s| text::strip(s).starts_with('[')) {
        read = json_input::parse(raw.as_bytes());
        value = read.as_ref().filter(|v| v.is_array()).unwrap_or(value);
    }
    let one = |item: &str| {
        if is_file_uri(item) {
            uri_path(item)
        } else {
            Some(item.to_owned())
        }
    };
    match value {
        Value::Array(all) => all.iter().filter_map(Value::as_str).find_map(one),
        Value::String(all) => {
            let all = all.replace(',', "\n");
            text::lines(&all)
                .map(text::strip)
                .filter(|item| !item.is_empty())
                .find_map(one)
        }
        _ => None,
    }
}

/// The one folder on this PC a conversation of `agy` works in, as it is written there (`cli_backend.workspace`).
///
/// `None` for none, several, a remote one, one that is not a full path with a drive letter, and a list that cannot
/// be read. The caller still has to find that it is there and that no part of it is a link, and to resolve it.
pub fn workspace(row: &Value) -> Option<String> {
    let raw = &row["workspace_uris"];
    let read;
    let raw = match raw.as_str().filter(|s| text::strip(s).starts_with('[')) {
        Some(list) => {
            read = json_input::parse(list.as_bytes())?;
            &read
        }
        None => raw,
    };
    let item = match raw {
        Value::Array(all) => match all.as_slice() {
            [Value::String(one)] => one,
            _ => return None,
        },
        // Without a list, a comma parts two folders.
        Value::String(one) if !one.contains(',') => one,
        _ => return None,
    };
    if item.contains('\n') || (is_file_uri(item) && item.as_bytes().get(7) != Some(&b'/')) {
        return None;
    }
    first(&Value::Array(vec![Value::String(item.clone())]))
        .filter(|path| is_local(path))
        .map(|path| tidy(&path))
}
/// A full path that begins with a drive letter: neither a share, a device nor a path from somewhere.
pub(crate) fn is_local(path: &str) -> bool {
    matches!(path.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic())
        && !path.contains('\0')
}

/// Windows' lower case for one character, where nothing can be mistaken: a pair of one small and one capital letter.
/// Any other character stands for itself, so a pair this does not know counts as two folders, never as one.
///
/// Windows' own table is older than Rust's: it does not pair the letters Unicode has added since (Cherokee, Georgian,
/// late Latin and Cyrillic ones). Only the blocks where the two agree on every letter are used, which the test over
/// each letter in them proves.
fn fold(c: char) -> char {
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(small), None) if small != c => {
            let mut upper = small.to_uppercase();
            let back = (upper.next(), upper.next()) == (Some(c), None);
            let known = matches!(u32::from(c), 0..=0x37e | 0x380..=0x4ff | 0x531..=0x556 | 0x1e00..=0x1fff | 0xff21..=0xff3a);
            if back && known { small } else { c }
        }
        _ => c,
    }
}
/// Whether the folder `agy` says it works in is the one it was started in: `normcase(normpath(said))` against
/// `normcase(wanted)` (`CliBackend.send`). `wanted` is already resolved.
pub(crate) fn is_same(said: &str, wanted: &str) -> bool {
    if !is_local(said) || !is_local(wanted) {
        return false;
    }
    let (drive, _, rest) = split_root(said);
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    let said = format!("{drive}\\{}", parts.join("\\"));
    let wanted = wanted.replace('/', "\\");
    said.chars().map(fold).eq(wanted.chars().map(fold))
}
