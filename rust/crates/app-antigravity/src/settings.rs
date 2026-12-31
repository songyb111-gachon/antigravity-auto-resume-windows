//! Antigravity's own user settings read from `<home>/.gemini/config/config.json`.
//!
//! Measured 2026-12-31 on Desktop 2.43.1. Only the one enum needed for queued-message delivery is returned; nothing else
//! in the person's file is kept, logged or returned.
use std::collections::BTreeSet;

/// Largest `config.json` accepted.
pub const MAX_CONFIG_BYTES: usize = crate::relay::MAX_RECORD;
const MAX_DEPTH: usize = 128;
const WHEN_IDLE: &str = "MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE";
const NEXT_INVOCATION: &str = "MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION";

/// How Antigravity handles a message sent while a turn is already running
/// (`userSettings.queuedMessageDeliveryStrategy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueuedDelivery {
    /// Waits for the end of the running turn (`MESSAGE_DELIVERY_STRATEGY_WHEN_IDLE`, or absent in a valid file).
    WhenIdle,
    /// Taken into the running turn after the current tool call (`MESSAGE_DELIVERY_STRATEGY_NEXT_INVOCATION`).
    NextInvocation,
    /// Damaged, non-object, duplicate key, wrong type, unknown value or oversized.
    Unknown,
}

/// Read `userSettings.queuedMessageDeliveryStrategy` from the bytes of `config.json`.
///
/// Absent means [`QueuedDelivery::WhenIdle`], but only when the whole document is valid JSON, its root is an object, no
/// object contains a duplicate key, and `userSettings` is absent or an object.
pub fn queued_delivery(raw: &[u8]) -> QueuedDelivery {
    parse(raw).unwrap_or(QueuedDelivery::Unknown)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ObjectRole {
    Root,
    UserSettings,
    Other,
}

enum Frame {
    Array,
    Object {
        seen: BTreeSet<String>,
        role: ObjectRole,
        key: Option<String>,
    },
}

fn parse(raw: &[u8]) -> Option<QueuedDelivery> {
    if raw.len() > MAX_CONFIG_BYTES {
        return None;
    }
    let mut parser = Parser {
        src: std::str::from_utf8(raw).ok()?,
    };
    parser.skip_ws();
    if !parser.src.starts_with('{') {
        return None;
    }
    let mut stack: Vec<Frame> = Vec::new();
    let mut strategy: Option<QueuedDelivery> = None;

    loop {
        parser.skip_ws();
        let (want_user_settings, want_strategy) = match stack.last() {
            Some(Frame::Object {
                role: ObjectRole::Root,
                key: Some(k),
                ..
            }) => (k == "userSettings", false),
            Some(Frame::Object {
                role: ObjectRole::UserSettings,
                key: Some(k),
                ..
            }) => (false, k == "queuedMessageDeliveryStrategy"),
            _ => (false, false),
        };

        if parser.take_byte(b'{') {
            if want_strategy || stack.len() >= MAX_DEPTH {
                return None;
            }
            let role = if stack.is_empty() {
                ObjectRole::Root
            } else if want_user_settings {
                ObjectRole::UserSettings
            } else {
                ObjectRole::Other
            };
            parser.skip_ws();
            if !parser.take_byte(b'}') {
                let first_key = parser.read_string()?;
                parser.skip_ws();
                if !parser.take_byte(b':') {
                    return None;
                }
                let mut seen = BTreeSet::new();
                seen.insert(first_key.clone());
                stack.push(Frame::Object {
                    seen,
                    role,
                    key: Some(first_key),
                });
                continue;
            }
        } else if parser.take_byte(b'[') {
            if want_user_settings || want_strategy || stack.len() >= MAX_DEPTH {
                return None;
            }
            parser.skip_ws();
            if !parser.take_byte(b']') {
                stack.push(Frame::Array);
                continue;
            }
        } else {
            if want_user_settings {
                return None;
            }
            if want_strategy {
                let word = parser.read_string()?;
                strategy = Some(match word.as_str() {
                    WHEN_IDLE => QueuedDelivery::WhenIdle,
                    NEXT_INVOCATION => QueuedDelivery::NextInvocation,
                    _ => return None,
                });
            } else if parser.src.starts_with('"') {
                parser.skip_string()?;
            } else if !parser.take_word("null")
                && !parser.take_word("true")
                && !parser.take_word("false")
            {
                parser.skip_number()?;
            }
        }

        loop {
            parser.skip_ws();
            let Some(top) = stack.last_mut() else {
                return parser
                    .src
                    .is_empty()
                    .then_some(strategy.unwrap_or(QueuedDelivery::WhenIdle));
            };
            match top {
                Frame::Array => {
                    if parser.take_byte(b',') {
                        break;
                    }
                    if !parser.take_byte(b']') {
                        return None;
                    }
                    stack.pop();
                }
                Frame::Object { seen, key, .. } => {
                    *key = None;
                    if parser.take_byte(b',') {
                        parser.skip_ws();
                        let next_key = parser.read_string()?;
                        parser.skip_ws();
                        if !parser.take_byte(b':') || !seen.insert(next_key.clone()) {
                            return None;
                        }
                        *key = Some(next_key);
                        break;
                    }
                    if !parser.take_byte(b'}') {
                        return None;
                    }
                    stack.pop();
                }
            }
        }
    }
}

struct Parser<'a> {
    src: &'a str,
}
impl Parser<'_> {
    fn skip_ws(&mut self) {
        self.src = self.src.trim_start_matches([' ', '\t', '\r', '\n']);
    }
    fn take_byte(&mut self, expected: u8) -> bool {
        if self.src.as_bytes().first() == Some(&expected) {
            self.src = self.src.get(1..).unwrap_or("");
            true
        } else {
            false
        }
    }
    fn take_word(&mut self, word: &str) -> bool {
        if let Some(rest) = self.src.strip_prefix(word) {
            self.src = rest;
            true
        } else {
            false
        }
    }
    fn next_char(&mut self) -> Option<char> {
        let mut chars = self.src.chars();
        let ch = chars.next()?;
        self.src = chars.as_str();
        Some(ch)
    }
    fn hex4(&mut self) -> Option<u16> {
        let text = self.src.get(..4)?;
        if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.src = self.src.get(4..)?;
        u16::from_str_radix(text, 16).ok()
    }
    fn escaped_char(&mut self) -> Option<char> {
        match self.next_char()? {
            '"' => Some('"'),
            '\\' => Some('\\'),
            '/' => Some('/'),
            'b' => Some('\u{08}'),
            'f' => Some('\u{0c}'),
            'n' => Some('\n'),
            'r' => Some('\r'),
            't' => Some('\t'),
            'u' => {
                let first = self.hex4()?;
                if (0xD800..=0xDBFF).contains(&first) {
                    if !self.take_word(r"\u") {
                        return None;
                    }
                    let second = self.hex4()?;
                    if !(0xDC00..=0xDFFF).contains(&second) {
                        return None;
                    }
                    let code =
                        0x10000 + ((u32::from(first - 0xD800) << 10) | u32::from(second - 0xDC00));
                    char::from_u32(code)
                } else if (0xDC00..=0xDFFF).contains(&first) {
                    None
                } else {
                    char::from_u32(u32::from(first))
                }
            }
            _ => None,
        }
    }
    fn read_string(&mut self) -> Option<String> {
        if !self.take_byte(b'"') {
            return None;
        }
        let mut out = String::new();
        loop {
            match self.next_char()? {
                '"' => return Some(out),
                '\\' => out.push(self.escaped_char()?),
                ch if ch < ' ' => return None,
                ch => out.push(ch),
            }
        }
    }
    fn skip_string(&mut self) -> Option<()> {
        if !self.take_byte(b'"') {
            return None;
        }
        loop {
            match self.next_char()? {
                '"' => return Some(()),
                '\\' => {
                    self.escaped_char()?;
                }
                ch if ch < ' ' => return None,
                _ => {}
            }
        }
    }
    fn skip_digits(&mut self) -> Option<()> {
        let rest = self.src.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == self.src.len() {
            return None;
        }
        self.src = rest;
        Some(())
    }
    fn skip_number(&mut self) -> Option<()> {
        self.take_byte(b'-');
        if !self.take_byte(b'0') {
            match self.src.as_bytes().first() {
                Some(b'1'..=b'9') => self.skip_digits()?,
                _ => return None,
            }
        }
        if self.take_byte(b'.') {
            self.skip_digits()?;
        }
        if self.take_byte(b'e') || self.take_byte(b'E') {
            if !self.take_byte(b'-') {
                self.take_byte(b'+');
            }
            self.skip_digits()?;
        }
        Some(())
    }
}
