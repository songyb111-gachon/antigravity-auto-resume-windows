//! The two compatibility files share Python's JSON hooks. In particular a duplicate is
//! reported at the closing brace, after any error reading its values.
use super::Refusal::{self, *};
use serde_json::{Map, Value};

type Read<T> = Result<T, Refusal>;

// CPython 3.13 on Windows has 3000 C calls, including the decoder and its callbacks.
// Keep the stack on the heap. Only three levels can belong to either closed shape.
// Check deeper containers too, but discard them as they close so even drop is bounded.
const MAX_DEPTH: usize = 2998;
// The object and float hooks call back into Python. Constructing DataRefused
// inside a hook needs more stack again. These boundaries are recorded with
// both reference parsers, including malformed input at the last few levels.
const HOOK_LIMIT: usize = 2996;
fn hook_error(depth: usize, reason: Refusal) -> Refusal {
    if depth >= 2993 { TooDeep } else { reason }
}
fn syntax(depth: usize) -> Refusal {
    if depth >= 2995 { TooDeep } else { NotJson }
}

enum Frame {
    Array(Vec<Value>),
    Object {
        fields: Map<String, Value>,
        key: String,
        duplicate: bool,
    },
}

pub(in crate::readiness) fn decode(raw: &[u8], limit: usize) -> Read<Value> {
    if raw.len() > limit {
        return Err(TooLarge);
    }
    let mut input = Input(std::str::from_utf8(raw).map_err(|_| NotJson)?);
    let mut stack = Vec::new();
    loop {
        input.space();
        let depth = stack.len();
        let mut value = if input.take("[") {
            if depth >= MAX_DEPTH {
                return Err(TooDeep);
            }
            input.space();
            if !input.take("]") {
                stack.push(Frame::Array(Vec::new()));
                continue;
            }
            Value::Array(Vec::new())
        } else if input.take("{") {
            if depth >= MAX_DEPTH {
                return Err(TooDeep);
            }
            input.space();
            if !input.take("}") {
                stack.push(Frame::Object {
                    fields: Map::new(),
                    key: input.key().map_err(|_| syntax(depth.saturating_add(1)))?,
                    duplicate: false,
                });
                continue;
            }
            if depth >= HOOK_LIMIT {
                return Err(TooDeep);
            }
            Value::Object(Map::new())
        } else {
            input.scalar(depth)?
        };
        loop {
            input.space();
            let level = stack.len();
            let Some(frame) = stack.last_mut() else {
                return if input.0.is_empty() {
                    Ok(value)
                } else {
                    Err(NotJson)
                };
            };
            match frame {
                Frame::Array(items) => {
                    if level <= 3 {
                        items.push(value);
                    }
                    if input.take(",") {
                        break;
                    }
                    if !input.take("]") {
                        return Err(syntax(level));
                    }
                    value = Value::Array(std::mem::take(items));
                }
                Frame::Object {
                    fields,
                    key,
                    duplicate,
                } => {
                    *duplicate |= fields.insert(std::mem::take(key), value).is_some();
                    if input.take(",") {
                        input.space();
                        *key = input.key().map_err(|_| syntax(level))?;
                        break;
                    }
                    if !input.take("}") {
                        return Err(syntax(level));
                    }
                    if level > HOOK_LIMIT {
                        return Err(TooDeep);
                    }
                    if *duplicate {
                        return Err(hook_error(level, DuplicateKey));
                    }
                    value = Value::Object(std::mem::take(fields));
                }
            }
            if level > 3 {
                value = Value::Null;
            }
            stack.pop();
        }
    }
}

struct Input<'a>(&'a str);
impl Input<'_> {
    fn space(&mut self) {
        self.0 = self.0.trim_start_matches([' ', '\n', '\t', '\r']);
    }
    fn take(&mut self, prefix: &str) -> bool {
        if let Some(tail) = self.0.strip_prefix(prefix) {
            self.0 = tail;
            true
        } else {
            false
        }
    }
    fn next(&mut self) -> Read<char> {
        let mut chars = self.0.chars();
        let c = chars.next().ok_or(NotJson)?;
        self.0 = chars.as_str();
        Ok(c)
    }
    fn key(&mut self) -> Read<String> {
        let units = self.string()?;
        self.space();
        if !self.take(":") {
            return Err(NotJson);
        }
        // Lone surrogates are distinct keys in Python. Reserve a spelling outside
        // the field and version grammars, escaping genuine NUL prefixes as well.
        Ok(match String::from_utf16(&units) {
            Ok(s) if !s.starts_with('\0') => s,
            _ => format!("\0{units:?}"),
        })
    }
    fn string(&mut self) -> Read<Vec<u16>> {
        if !self.take("\"") {
            return Err(NotJson);
        }
        let mut units = Vec::new();
        loop {
            match self.next()? {
                '"' => return Ok(units),
                '\\' => units.push(match self.next()? {
                    'u' => {
                        let text = self.0.get(..4).ok_or(NotJson)?;
                        if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(NotJson);
                        }
                        self.0 = self.0.get(4..).ok_or(NotJson)?;
                        u16::from_str_radix(text, 16).map_err(|_| NotJson)?
                    }
                    c @ ('"' | '/' | '\\') => c as u16,
                    'n' => 10,
                    'r' => 13,
                    't' => 9,
                    'f' => 12,
                    'b' => 8,
                    _ => return Err(NotJson),
                }),
                c if c < ' ' => return Err(NotJson),
                c => units.extend_from_slice(c.encode_utf16(&mut [0; 2])),
            }
        }
    }

    // Booleans, floats and out-of-range integers cannot occupy any field. Keep
    // them distinct from zero, without ever converting an unbounded integer.
    fn scalar(&mut self, depth: usize) -> Read<Value> {
        if self.0.starts_with('"') {
            // Only comments admit non-ASCII. One replacement per unpaired
            // surrogate preserves Python's character count there.
            return Ok(Value::String(String::from_utf16_lossy(
                &self.string().map_err(|_| syntax(depth))?,
            )));
        }
        if self.take("null") || self.take("true") || self.take("false") {
            return Ok(Value::Null);
        }
        if self.take("NaN") || self.take("Infinity") || self.take("-Infinity") {
            return Err(hook_error(depth, NotFinite));
        }
        let original = self.0;
        self.take("-");
        if !self.take("0") {
            self.digits()
                .map_err(|_| if depth == MAX_DEPTH { TooDeep } else { NotJson })?;
        }
        let mut float = self.take(".");
        if float {
            self.digits().map_err(|_| syntax(depth))?;
        }
        if self.take("e") || self.take("E") {
            float = true;
            if !self.take("-") {
                self.take("+");
            }
            self.digits().map_err(|_| syntax(depth))?;
        }
        let number = original
            .get(..original.len().saturating_sub(self.0.len()))
            .ok_or(NotJson)?;
        if float {
            if depth >= HOOK_LIMIT {
                return Err(TooDeep);
            }
            if !number.parse::<f64>().map_err(|_| NotJson)?.is_finite() {
                return Err(hook_error(depth, NotFinite));
            }
            return Ok(Value::Null);
        }
        if number.trim_start_matches('-').len() > 4300 {
            return Err(if depth == MAX_DEPTH { TooDeep } else { NotJson });
        }
        Ok(number
            .parse::<i32>()
            .map(Value::from)
            .unwrap_or(Value::Null))
    }
    fn digits(&mut self) -> Read<()> {
        let tail = self.0.trim_start_matches(|c: char| c.is_ascii_digit());
        if self.0.len() == tail.len() {
            return Err(NotJson);
        }
        self.0 = tail;
        Ok(())
    }
}
