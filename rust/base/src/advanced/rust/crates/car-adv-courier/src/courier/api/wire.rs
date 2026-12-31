//! The local API's HTTP/1.x wire: header blocks, status phrases, dates, answers written and requests read.

use super::*;

// ------------------------------------------------------------------------------------------ http.server's reading
/// `str.split()` of a latin-1 text: on runs of Python white space.
fn py_split(text: &str) -> Vec<&str> {
    text.split(car_machine::pytext::is_space)
        .filter(|part| !part.is_empty())
        .collect()
}

fn latin1(bytes: &[u8]) -> String {
    bytes.iter().map(|b| *b as char).collect()
}

/// The headers as `email.parser` (compat32) keeps them from `parse_headers`' text: (name, value) in order.
pub fn parse_header_block(text: &str) -> Vec<(String, String)> {
    // BufferedSubFile: lines split on CRLF, CR or LF, each keeping its end.
    let mut lines: Vec<&str> = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'\r' => {
                let end = if bytes.get(at + 1) == Some(&b'\n') {
                    at + 2
                } else {
                    at + 1
                };
                lines.push(&text[start..end]);
                start = end;
                at = end;
            }
            b'\n' => {
                lines.push(&text[start..at + 1]);
                start = at + 1;
                at += 1;
            }
            _ => at += 1,
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    // headerRE: `^(From |[\041-\071\073-\176]*:|[\t ])`; the first line that is not one ends the headers.
    let matches = |line: &str| {
        if line.starts_with("From ") || line.starts_with(['\t', ' ']) {
            return true;
        }
        let name_end = line
            .find(|c: char| !((('\x21'..='\x39').contains(&c)) || (('\x3b'..='\x7e').contains(&c))))
            .unwrap_or(line.len());
        line[name_end..].starts_with(':')
    };
    let mut kept: Vec<&str> = Vec::new();
    for line in &lines {
        if !matches(line) {
            break;
        }
        kept.push(line);
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut last: Vec<&str> = Vec::new();
    let flush = |last: &mut Vec<&str>, headers: &mut Vec<(String, String)>| {
        if let Some(first) = last.first() {
            let (name, value) = first.split_once(':').unwrap_or((first, ""));
            let mut value = value.trim_start_matches([' ', '\t']).to_owned();
            for more in &last[1..] {
                value.push_str(more);
            }
            headers.push((
                name.to_owned(),
                value.trim_end_matches(['\r', '\n']).to_owned(),
            ));
        }
        last.clear();
    };
    let count = kept.len();
    for (number, line) in kept.into_iter().enumerate() {
        if line.starts_with([' ', '\t']) {
            if !last.is_empty() {
                last.push(line);
            }
            continue;
        }
        flush(&mut last, &mut headers);
        if line.starts_with("From ") {
            if number + 1 == count && number != 0 {
                break;
            }
            continue;
        }
        if line.starts_with(':') {
            continue;
        }
        last.push(line);
    }
    flush(&mut last, &mut headers);
    headers
}

pub(super) fn header_get<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(each, _)| each.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

/// `HTTPStatus(code).phrase`.
pub fn phrase(code: u16) -> &'static str {
    match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        413 => "Content Too Large",
        414 => "URI Too Long",
        421 => "Misdirected Request",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

/// `email.utils.formatdate(seconds, usegmt=True)`.
pub fn http_date(seconds: f64) -> String {
    let whole = seconds.floor() as i64;
    let days = whole.div_euclid(86400);
    let rest = whole.rem_euclid(86400);
    let (year, month, day) = civil(days);
    let weekday = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days.rem_euclid(7) as usize];
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{weekday}, {day:02} {} {year:04} {:02}:{:02}:{:02} GMT",
        months[(month - 1) as usize],
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Days since 1970-01-01 as (year, month, day).
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// One answer, as `Handler._answer` writes it.
pub(super) struct Answer {
    pub(super) status: u16,
    pub(super) body: Vec<u8>,
    pub(super) kind: &'static str,
    pub(super) extra: Vec<(&'static str, String)>,
}

pub(super) fn refuse(status: u16, word: &str, extra: Vec<(&'static str, String)>) -> Answer {
    Answer {
        status,
        body: format!("{{\"error\":\"{word}\"}}").into_bytes(),
        kind: JSON,
        extra,
    }
}

pub(super) fn json_answer(value: &Value) -> Result<Answer, Failed> {
    let text = to_string(value, &Options::new().separators(",", ":"))
        .map_err(|_| Failed::Raised("ValueError".into()))?;
    Ok(Answer {
        status: 200,
        body: text.into_bytes(),
        kind: JSON,
        extra: Vec::new(),
    })
}

pub(super) fn written(answer: &Answer, version_0_9: bool, head: bool, now: f64) -> Vec<u8> {
    let mut out = Vec::new();
    if !version_0_9 {
        out.extend_from_slice(
            format!("HTTP/1.0 {} {}\r\n", answer.status, phrase(answer.status)).as_bytes(),
        );
        let mut header = |name: &str, value: &str| {
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(b": ");
            out.extend(value.chars().map(|c| c as u32 as u8));
            out.extend_from_slice(b"\r\n");
        };
        header("Server", SERVER_VERSION);
        header("Date", &http_date(now));
        header("Content-Type", answer.kind);
        header("Content-Length", &answer.body.len().to_string());
        header("Cache-Control", "no-store");
        header("X-Content-Type-Options", "nosniff");
        header("Referrer-Policy", "no-referrer");
        for (name, value) in &answer.extra {
            header(name, value);
        }
        out.extend_from_slice(b"\r\n");
    }
    if !head {
        out.extend_from_slice(&answer.body);
    }
    out
}

/// The request as `parse_request` leaves it, or the answer `send_error` gives.
pub(super) enum Request {
    /// Nothing to answer (an empty request line, a read that timed out).
    Nothing,
    /// `send_error(code)`: our one closed word; `version_0_9` where no status line is written.
    Error {
        status: u16,
        version_0_9: bool,
        head: bool,
    },
    Parsed {
        command: String,
        path: String,
        version_0_9: bool,
        headers: Vec<(String, String)>,
    },
}

fn read_line(reader: &mut BufReader<TcpStream>, most: usize) -> std::io::Result<Vec<u8>> {
    let mut line = Vec::new();
    reader
        .by_ref()
        .take(most as u64)
        .read_until(b'\n', &mut line)?;
    Ok(line)
}

pub(super) fn read_request(reader: &mut BufReader<TcpStream>) -> Request {
    let Ok(raw) = read_line(reader, 65537) else {
        return Request::Nothing;
    };
    if raw.len() > 65536 {
        return Request::Error {
            status: 414,
            version_0_9: false,
            head: false,
        };
    }
    if raw.is_empty() {
        return Request::Nothing;
    }
    let line = latin1(&raw);
    let line = line.trim_end_matches(['\r', '\n']);
    let words = py_split(line);
    if words.is_empty() {
        return Request::Nothing;
    }
    let mut version_0_9 = true;
    if words.len() >= 3 {
        let version = words[words.len() - 1];
        let parsed = version.strip_prefix("HTTP/").and_then(|base| {
            let parts: Vec<&str> = base.split('.').collect();
            if parts.len() != 2
                || parts.iter().any(|part| {
                    part.is_empty() || !part.chars().all(|c| c.is_ascii_digit()) || part.len() > 10
                })
            {
                return None;
            }
            Some((parts[0].parse::<u64>().ok()?, parts[1].parse::<u64>().ok()?))
        });
        let Some(number) = parsed else {
            return Request::Error {
                status: 400,
                version_0_9: false,
                head: false,
            };
        };
        if number >= (2, 0) {
            return Request::Error {
                status: 505,
                version_0_9: false,
                head: false,
            };
        }
        version_0_9 = false;
    }
    if !(2..=3).contains(&words.len()) {
        return Request::Error {
            status: 400,
            version_0_9: false,
            head: false,
        };
    }
    let (command, mut path) = (words[0].to_owned(), words[1].to_owned());
    if words.len() == 2 && command == "GET" {
        // HTTP/0.9: the tag's http.server (3.14) reads it and writes nothing back.
        return Request::Nothing;
    }
    if words.len() == 2 {
        return Request::Error {
            status: 400,
            version_0_9: false,
            head: false,
        };
    }
    if path.starts_with("//") {
        path = format!("/{}", path.trim_start_matches('/'));
    }
    let mut block = Vec::new();
    let mut count = 0;
    loop {
        let Ok(line) = read_line(reader, 65537) else {
            return Request::Nothing;
        };
        if line.len() > 65536 {
            return Request::Error {
                status: 431,
                version_0_9: false,
                head: command == "HEAD",
            };
        }
        count += 1;
        let end = line.is_empty() || line == b"\r\n" || line == b"\n";
        block.extend_from_slice(&line);
        if count > 100 {
            return Request::Error {
                status: 431,
                version_0_9: false,
                head: command == "HEAD",
            };
        }
        if end {
            break;
        }
    }
    Request::Parsed {
        command,
        path,
        version_0_9,
        headers: parse_header_block(&latin1(&block)),
    }
}

/// Constant-time equality (`hmac.compare_digest`).
pub(super) fn same(given: &[u8], token: &[u8]) -> bool {
    let mut differ = given.len() ^ token.len();
    for (index, byte) in given.iter().enumerate() {
        differ |= usize::from(byte ^ token.get(index % token.len().max(1)).copied().unwrap_or(0));
    }
    differ == 0
}
