//! Where a line names a place on this PC: a drive, a share, a folder of WSL, a variable that stands for one, or
//! relative paths. `diagnostics.py`'s `PATH_RE` and `_paths`, read by hand: every search is bounded or
//! never reads a character twice.

use super::literals::{Literal, holding};
use super::redact::Span;

/// The folders at the top of a Linux or a macOS system.
const ROOTS: [&str; 13] = [
    "home", "mnt", "users", "root", "tmp", "var", "etc", "opt", "usr", "srv", "media", "private",
    "run",
];
/// The words Codex's App Server spells its methods with (`thread/queue/add`). A report without them says of a refusal
/// only that there was one, and nobody's folder can be told from them.
const METHOD: [&str; 41] = [
    "account",
    "add",
    "call",
    "compact",
    "completed",
    "config",
    "consume",
    "delete",
    "get",
    "goal",
    "hook",
    "hooks",
    "interrupt",
    "item",
    "list",
    "loaded",
    "login",
    "logout",
    "mcpServerStatus",
    "model",
    "plugin",
    "queue",
    "rateLimitResetCredit",
    "rateLimits",
    "read",
    "refresh",
    "requestApproval",
    "resources",
    "resume",
    "set",
    "settings",
    "start",
    "started",
    "steer",
    "templates",
    "thread",
    "tools",
    "turn",
    "unsubscribe",
    "update",
    "write",
];
/// The longest name of one folder.
const LONGEST: usize = 255;

pub(super) fn blank(c: char) -> bool {
    matches!(c, '\0'..=' ' | '\u{85}' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}'
        | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

fn blank_at(chars: &[char], at: usize) -> bool {
    chars.get(at).is_some_and(|c| blank(*c))
}

/// A character of one folder's name.
fn part(c: char) -> bool {
    !blank(c) && !"/\\\"'<>|:".contains(c)
}

/// The same where no path is known to have begun.
fn name(c: char) -> bool {
    part(c) && !"*?=,;()[]{}`".contains(c)
}

fn run(chars: &[char], at: usize, most: usize, take: impl Fn(char) -> bool) -> usize {
    let rest = chars.get(at..).unwrap_or_default();
    at + rest.iter().take(most).take_while(|c| take(**c)).count()
}

fn is(chars: &[char], at: usize, c: char) -> bool {
    chars.get(at) == Some(&c)
}

fn separator(chars: &[char], at: usize) -> bool {
    matches!(chars.get(at), Some('/' | '\\'))
}

/// `text` (lower case) at `at`, in either case.
pub(super) fn word(chars: &[char], at: usize, text: &str) -> Option<usize> {
    let mut end = at;
    for c in text.chars() {
        if !chars
            .get(end)
            .is_some_and(|each| each.eq_ignore_ascii_case(&c))
        {
            return None;
        }
        end += 1;
    }
    Some(end)
}

pub(super) fn before(chars: &[char], at: usize) -> Option<char> {
    chars.get(at.checked_sub(1)?).copied()
}

fn after_ascii_letter_or_digit(chars: &[char], at: usize) -> bool {
    before(chars, at).is_some_and(|c| c.is_ascii_alphanumeric())
}

/// Whether a path can begin here: not in the middle of a word or of another path.
fn starts(chars: &[char], at: usize) -> bool {
    before(chars, at).is_none_or(|c| !c.is_ascii_alphanumeric() && !"_.-~$%/\\<".contains(c))
}

/// `/home/` and its kind.
fn root(chars: &[char], at: usize) -> Option<usize> {
    if !is(chars, at, '/') {
        return None;
    }
    let end = run(chars, at + 1, 8, |c| c.is_ascii_alphabetic());
    let found: String = chars[at + 1..end].iter().collect();
    let known = match found.as_str() {
        "Users" | "Volumes" => true,
        "users" => false,
        other => ROOTS.contains(&other),
    };
    (known && is(chars, end, '/')).then_some(end + 1)
}

/// `http://` and its kind, before a host.
fn web(chars: &[char], at: usize) -> Option<usize> {
    if !matches!(chars[at], 'h' | 'H' | 'w' | 'W' | 'f' | 'F') {
        return None;
    }
    let end = ["https://", "http://", "wss://", "ws://", "ftp://"]
        .iter()
        .find_map(|scheme| word(chars, at, scheme))?;
    chars
        .get(end)
        .is_some_and(|c| !blank(*c) && !"/\\\"'<>".contains(*c))
        .then_some(end)
}

/// A path written the way a web address carries one: `C%3A%5C`, `%5C%5C`, `%2Fhome%2F`.
fn coded(chars: &[char], at: usize) -> Option<usize> {
    if after_ascii_letter_or_digit(chars, at) {
        return None;
    }
    if chars[at].is_ascii_alphabetic() {
        let end = word(chars, at + 1, "%3a")?;
        return word(chars, end, "%5c")
            .or_else(|| word(chars, end, "%2f"))
            .or_else(|| separator(chars, end).then_some(end + 1));
    }
    if let Some(end) = word(chars, at, "%5c%5c") {
        return Some(end);
    }
    let begin = word(chars, at, "%2f")?;
    ROOTS
        .iter()
        .chain(&["volumes"])
        .filter_map(|root| word(chars, begin, root))
        .find_map(|end| word(chars, end, "%2f"))
}

fn drive(chars: &[char], at: usize) -> Option<usize> {
    if !chars[at].is_ascii_alphabetic() || !is(chars, at + 1, ':') {
        return None;
    }
    let found = match chars.get(at + 2)? {
        '/' => !is(chars, at + 3, '/'),
        // Not the line break of "Error:\n" written out.
        '\\' => {
            !matches!(chars.get(at + 3), Some('n' | 'r' | 't'))
                || before(chars, at).is_none_or(|c| !c.is_ascii_alphabetic())
        }
        _ => false,
    };
    found.then_some(at + 3)
}

/// `%USERPROFILE%\`, `$env:APPDATA\`, `$HOME/`, `${HOME}/`, `$(pwd)/`.
fn variable(chars: &[char], at: usize) -> Option<usize> {
    let word_start = |at: usize| {
        chars
            .get(at)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == '_')
    };
    let end = if chars[at] == '%' {
        if !word_start(at + 1) {
            return None;
        }
        let end = run(chars, at + 2, 63, |c| part(c) && c != '%');
        is(chars, end, '%').then_some(end + 1)?
    } else if is(chars, at + 1, '{') {
        let end = run(chars, at + 2, 64, |c| !blank(c) && !"}/\\\"'".contains(c));
        (end > at + 2 && is(chars, end, '}')).then_some(end + 1)?
    } else if is(chars, at + 1, '(') {
        let end = run(chars, at + 2, 64, |c| !"()\"'".contains(c));
        (end > at + 2 && is(chars, end, ')')).then_some(end + 1)?
    } else {
        let begin = word(chars, at + 1, "env:")
            .filter(|begin| word_start(*begin))
            .unwrap_or(at + 1);
        if !word_start(begin) {
            return None;
        }
        run(chars, begin + 1, 63, |c| {
            c.is_ascii_alphanumeric() || c == '_'
        })
    };
    separator(chars, end).then_some(end + 1)
}

/// `/work/acme`, `/secret.txt`: two folders or a name with a dot, so that `/compact` and `read/write` stay.
fn rooted(chars: &[char], at: usize) -> Option<usize> {
    if before(chars, at).is_some_and(|c| c >= '\u{80}') {
        return None;
    }
    let end = run(chars, at + 1, LONGEST, part);
    if end > at + 1 && is(chars, end, '/') && chars.get(end + 1).is_some_and(|c| !blank(*c)) {
        return Some(end + 1);
    }
    let dot = run(chars, at + 1, LONGEST, |c| part(c) && c != '.');
    (is(chars, dot, '.') && chars.get(dot + 1).is_some_and(char::is_ascii_alphanumeric))
        .then_some(dot + 2)
}

/// `.\`, `..\..\`.
fn dotted(chars: &[char], at: usize) -> Option<usize> {
    let mut ends = vec![at];
    while ends.len() <= 64 {
        let from = ends[ends.len() - 1];
        let dots = run(chars, from, 2, |c| c == '.');
        if dots == from || !separator(chars, dots) {
            break;
        }
        ends.push(dots + 1);
    }
    let found = |end: usize| {
        chars
            .get(end)
            .is_some_and(|c| !blank(*c) && !"\"'".contains(*c))
    };
    ends[1..].iter().rev().copied().find(|end| found(*end))
}

/// `~/`, `~someone/`.
fn home(chars: &[char], at: usize) -> Option<usize> {
    let end = if chars.get(at + 1).is_some_and(char::is_ascii_digit) {
        at + 1
    } else {
        run(chars, at + 1, 64, |c| part(c) && c != '~')
    };
    (separator(chars, end) && chars.get(end + 1).is_some_and(|c| !blank(*c))).then_some(end + 1)
}

/// Where a path certainly begins, and the end of what says so.
fn lead(chars: &[char], at: usize) -> Option<usize> {
    match *chars.get(at)? {
        '\\' if is(chars, at + 1, '\\') => {
            // Not the @ of an address in JSON inside JSON.
            let end = run(chars, at + 2, 16, |c| c == '\\');
            let sign = (at + 2..=end).any(|from| word_exact(chars, from, "u0040"));
            (!sign).then_some(at + 2)
        }
        '\\' => [
            r"\??\",
            r"\GLOBAL??\",
            r"\Device\",
            r"\DosDevices\",
            r"\SystemRoot\",
        ]
        .iter()
        .find_map(|prefix| word(chars, at, prefix)),
        '/' if chars.get(at + 1) == Some(&'/') && chars.get(at + 2).is_some_and(|c| !blank(*c)) => {
            Some(at + 2)
        }
        '/' if starts(chars, at) => root(chars, at).or_else(|| rooted(chars, at)),
        '.' if starts(chars, at) => dotted(chars, at),
        '~' if starts(chars, at) => home(chars, at),
        '%' | '$' => variable(chars, at),
        _ => drive(chars, at),
    }
}

pub(super) fn word_exact(chars: &[char], at: usize, text: &str) -> bool {
    text.chars().enumerate().all(|(i, c)| is(chars, at + i, c))
}

fn leads(chars: &[char], at: usize) -> bool {
    at < chars.len() && (lead(chars, at).is_some() || web(chars, at).is_some())
}

/// `thread/queue/add`, or `3/5`: words of [`METHOD`] alone, or numbers alone; or `codex queue`'s two options, as the
/// watcher's own log names them together.
fn said_by_codex(chars: &[char]) -> bool {
    if chars.iter().copied().eq("--thread/--message".chars()) {
        return true;
    }
    let mut each = chars.split(|c| *c == '/');
    each.clone().all(|word| {
        METHOD
            .iter()
            .any(|known| word.iter().copied().eq(known.chars()))
    }) || each.all(|word| !word.is_empty() && word.iter().all(char::is_ascii_digit))
}

/// Unlike a backslash, a slash also joins words, fractions, media types and
/// host names. A file operation or a known file suffix disambiguates it.
fn relative(chars: &[char], at: usize, export: bool) -> Option<usize> {
    if !name(*chars.get(at)?)
        || before(chars, at).is_some_and(|c| name(c) || matches!(c, '/' | '\\'))
    {
        return None;
    }
    let first = run(chars, at, LONGEST, name);
    if !is(chars, first, '/') {
        return None;
    }
    let mut end = first;
    while separator(chars, end) {
        let next = run(chars, end + 1, LONGEST, name);
        if next == end + 1 {
            break;
        }
        end = next;
    }
    if end == first {
        return None;
    }
    // A report may leave this PC. Hide even a pair of ambiguous words there, but not Codex's own methods or a count.
    if export {
        return (!said_by_codex(&chars[at..end])).then_some(end);
    }
    let follows = |prefix: &str| {
        at.checked_sub(prefix.len())
            .is_some_and(|start| word(chars, start, prefix).is_some())
    };
    let suffix = |ext: &str| {
        end.checked_sub(ext.len())
            .is_some_and(|start| start > first && word(chars, start, ext).is_some())
    };
    (["open ", "file ", "path=", "folder "]
        .into_iter()
        .any(follows)
        || [
            ".txt", ".log", ".json", ".jsonl", ".toml", ".sqlite", ".db", ".csv", ".md", ".rs",
            ".py", ".ps1", ".exe", ".zip",
        ]
        .into_iter()
        .any(suffix))
    .then_some(end)
}

// A word of the log following an unquoted name. Keep counts and method
// names even when an extensionless path immediately precedes them.
fn prose(chars: &[char], at: usize) -> bool {
    let end = run(chars, at, LONGEST, |c| name(c) || c == '/');
    let token = &chars[at..end];
    if token.contains(&'/') && said_by_codex(token) {
        return true;
    }
    [
        "failed",
        "denied",
        "refused",
        "missing",
        "returned",
        "is",
        "was",
        "cannot",
        "could",
        "not found",
        "timed out",
        "retry",
        "error",
        "HTTP",
    ]
    .iter()
    .any(|text| {
        word(chars, at, text).is_some_and(|end| {
            chars
                .get(end)
                .is_none_or(|c| blank(*c) || ":,;!".contains(*c))
        })
    })
}

// Extend only exported relative names. Each new word either ends the span
// or is consumed. Never search the rest of the line for every space.
fn report_end(chars: &[char], start: usize, mut end: usize) -> usize {
    if matches!(before(chars, start), Some('\'' | '"')) {
        // A slash in a following count or method does not extend the name.
        return path_end(chars, start, end, None);
    }
    let mut from = start;
    let space = |c: char| blank(c) && !c.is_control() && !matches!(c, '\u{2028}' | '\u{2029}');
    loop {
        while let Some(&c) = chars.get(end) {
            if blank(c) || "\"<>|:*?".contains(c) {
                break;
            }
            end += 1;
        }
        // Leave sentence punctuation outside a file extension.
        let mut file = end;
        while file > from && ".,;)]}!".contains(chars[file - 1]) {
            file -= 1;
        }
        let token = &chars[from..file];
        if let Some(dot) = token.iter().rposition(|c| *c == '.') {
            let ext = &token[dot + 1..];
            if ext.first().is_some_and(|c| c.is_alphabetic())
                && ext.iter().all(|c| c.is_alphanumeric())
            {
                return file;
            }
        }
        from = run(chars, end, usize::MAX, space);
        if from == end
            || from == chars.len()
            || "\"<>|:*?".contains(chars[from])
            || prose(chars, from)
            || leads(chars, from)
        {
            return end;
        }
        end = from;
    }
}

/// Folders joined by a backslash with nothing before them: `Clients\Acme`, `\Users\someone`, `PC\Ana`.
fn bare(chars: &[char], at: usize) -> Option<usize> {
    if before(chars, at).is_some_and(|c| c == '\\' || name(c)) {
        return None;
    }
    let mut end = run(chars, at, LONGEST, name);
    let mut found = None;
    while is(chars, end, '\\') {
        let next = run(chars, end + 1, LONGEST, name);
        if next == end + 1 {
            break;
        }
        end = next;
        found = Some(end);
    }
    found
}

/// Whether every backslash writes out a line break, a tab or a character: `failed\nretry`.
fn written_out(text: &[char]) -> bool {
    text.iter().enumerate().all(|(at, c)| {
        let hex = |count: usize| {
            text.len() >= at + 2 + count
                && text[at + 2..at + 2 + count]
                    .iter()
                    .all(char::is_ascii_hexdigit)
        };
        *c != '\\'
            || match text.get(at + 1) {
                Some('n' | 'r' | 't' | 'b' | 'f' | '0') => true,
                Some('u') => hex(4),
                Some('x') => hex(2),
                _ => false,
            }
    })
}

fn registry(chars: &[char], at: usize) -> bool {
    [
        "hkcu\\",
        "hklm\\",
        "hkcr\\",
        "hkey_current_user\\",
        "hkey_local_machine\\",
        "hkey_classes_root\\",
    ]
    .iter()
    .any(|key| word(chars, at, key).is_some())
}

/// Whether what follows the apostrophe at `at` can follow a closing quote.
fn ends_quote(chars: &[char], at: usize) -> bool {
    chars
        .get(at + 1)
        .is_none_or(|next| blank(*next) || ":,;.)]}|".contains(*next))
}

/// Whether the apostrophe at `at` closes a path. One within a component is legal: O'Neil, but also Users' Files, which
/// only what comes after it tells from a closing quote. No name holds a colon.
fn closes(chars: &[char], at: usize, separator: Option<char>) -> bool {
    if !ends_quote(chars, at) {
        return false;
    }
    if is(chars, at + 1, ':') {
        return true;
    }
    for later in at + 1..chars.len() {
        let c = chars[later];
        let previous = chars[later - 1];
        let opens = blank(previous) || "'\"([{=,:;".contains(previous);
        if matches!(c, '\r' | '\n' | '"') || (opens && (c == '\'' || leads(chars, later))) {
            return true;
        }
        if separator.is_some_and(|s| c == '\\' || c == s) || (c == '\'' && ends_quote(chars, later))
        {
            return false;
        }
    }
    true
}

/// How many backslashes stand right before `end`, no further back than `floor`.
pub(super) fn slashes(chars: &[char], end: usize, floor: usize) -> usize {
    chars[floor.min(end)..end]
        .iter()
        .rev()
        .take_while(|c| **c == '\\')
        .count()
}

/// Keep spaces through the closing quote or the next unambiguous boundary. In an unquoted path prefer losing extra
/// prose to exposing a suffix; a colon and a space introduce an error message.
fn path_end(chars: &[char], start: usize, mut end: usize, separator: Option<char>) -> usize {
    let quote = before(chars, start).filter(|c| matches!(c, '"' | '\''));
    while let Some(&c) = chars.get(end) {
        if matches!(c, '\r' | '\n') {
            break;
        }
        if quote == Some('\'') {
            if c == '\'' && closes(chars, end, separator) {
                break;
            }
        } else if c == '"' {
            // The backslash of a quote written inside another string is the quote's.
            let escape = slashes(chars, end, start);
            return if escape % 2 == 1 { end - escape } else { end };
        } else if quote.is_none()
            && (matches!(c, '<' | '>' | '|' | '\t')
                || (c == ':' && blank_at(chars, end + 1))
                || (c == ' ' && leads(chars, end + 1)))
        {
            break;
        }
        end += 1;
    }
    end
}

fn stop(chars: &[char], from: usize, ends: impl Fn(usize) -> bool) -> usize {
    (from..chars.len())
        .find(|at| ends(*at))
        .unwrap_or(chars.len())
}

/// Where the web address ends that was found up to `from`: at a blank or a quote, where it carries a path, or where another
/// address starts in the same run (a proxy list, a redirect), which signs in as somebody of its own.
fn web_end(chars: &[char], from: usize) -> usize {
    stop(chars, from, |at| {
        let c = chars[at];
        let carried = |at| before(chars, at).is_some_and(|c| "=,;".contains(c));
        blank(c)
            || "\"'<>|\\`".contains(c)
            || (c.is_ascii_alphabetic()
                && !after_ascii_letter_or_digit(chars, at)
                && is(chars, at + 1, ':')
                && separator(chars, at + 2))
            || web(chars, at).is_some()
            || coded(chars, at).is_some()
            || (carried(at) && root(chars, at).is_some())
    })
}

// Spaces and punctuation can split the first folder before the ordinary relative scan
// sees a separator. Look ahead at most one component from the opening quote.
fn quoted_folder(chars: &[char], at: usize) -> Option<usize> {
    let quote = before(chars, at)?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    // A JSON error can quote the entire operation, including its outcome.
    if quote == '"'
        && before(chars, at - 1) == Some(':')
        && let Some(file) = word(chars, at, "open ")
        && let Some(first) = relative(chars, file, true)
        && let end = report_end(chars, file, first)
        && blank_at(chars, end)
        && let close = stop(chars, end + 1, |i| chars[i] == quote)
        && prose(&chars[..close], end + 1)
    {
        return None;
    }
    let from = at + usize::from(separator(chars, at));
    let folder = &chars[..chars.len().min(from + LONGEST)];
    let end = stop(folder, from, |i| {
        let c = chars[i];
        c.is_control() || (c == quote && closes(folder, i, Some('/'))) || "/\\\"<>|:".contains(c)
    });
    if !separator(chars, end) || chars[from..end].iter().all(|c| name(*c)) {
        return None;
    }
    // JSON inside a string: the backslash writes out a quote that opens (`"{\"mail\"`), and no folder ends there.
    let quoted = is(chars, run(chars, end, LONGEST, |c| c == '\\'), '"') && is(chars, end, '\\');
    let opens = before(chars, end).is_some_and(|c| blank(c) || "{[(,=".contains(c));
    (!(quoted && opens)).then_some(end + 1)
}

/// Every path, whole, and whom a web address signs in as. One inside a JSON string ends with it.
pub(super) fn find(chars: &[char], known: &[Literal], spans: &mut Vec<Span>, export: bool) {
    let (mut at, mut floor) = (0, 0);
    while at < chars.len() {
        if let Some(from) = web(chars, at) {
            at = web_end(chars, from);
            floor = at;
            let host = stop(&chars[..at], from, |at| "/?#".contains(chars[at]));
            if let Some(sign) = chars[from..host].iter().rposition(|c| *c == '@') {
                spans.push((from, from + sign, "<user>".into()));
            }
            continue;
        }
        let (start, end) = if let Some(end) = coded(chars, at) {
            let ends = |at: usize| blank(chars[at]) || "\"'<>|&\\`".contains(chars[at]);
            if export && matches!(before(chars, at), Some('\'' | '"')) {
                (at, path_end(chars, at, end, None))
            } else {
                (at, stop(chars, end, ends))
            }
        } else if export
            && (floor == 0 || at > floor + 1)
            && let Some(end) = quoted_folder(chars, at)
        {
            (at, path_end(chars, at, end, None))
        } else if let Some(end) = lead(chars, at) {
            let mut start = at;
            if chars[at] == '\\' {
                while start > floor && name(chars[start - 1]) {
                    start -= 1;
                }
            }
            let most = holding(known, at).map_or(chars.len(), |literal| literal.end);
            let end = path_end(&chars[..most], start, end, Some(chars[end - 1]));
            if end <= at {
                // Only the backslashes of an escaped quote.
                at = stop(chars, at, |at| chars[at] != '\\');
                continue;
            }
            (start, end)
        } else if let Some(end) = relative(chars, at, export) {
            (
                at,
                if export {
                    report_end(chars, at, end)
                } else {
                    end
                },
            )
        } else if let Some(end) = bare(chars, at) {
            if registry(chars, at) {
                at = end;
                continue;
            }
            if written_out(&chars[at..end]) {
                at += 1;
                continue;
            }
            let ends = |at: usize| {
                blank(chars[at])
                    || "\"'<>|,;)]}".contains(chars[at])
                    || (chars[at] == ':' && (at + 1 == chars.len() || blank(chars[at + 1])))
            };
            let end = stop(chars, end, ends);
            (
                at,
                if export {
                    report_end(chars, at, end)
                } else {
                    end
                },
            )
        } else {
            at += 1;
            continue;
        };
        spans.push((start, end, "<path>".into()));
        at = end;
        floor = end;
    }
}
