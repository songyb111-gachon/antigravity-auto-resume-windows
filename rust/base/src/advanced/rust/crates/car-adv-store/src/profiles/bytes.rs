//! Bytes as the diffs carry them and as base64 writes them: bytes_value, value_bytes and the base64 pair.

use super::*;

/// Bytes as the diffs carry them: a list of numbers.
pub fn bytes_value(data: &[u8]) -> Value {
    Value::Array(data.iter().map(|byte| int(i64::from(*byte))).collect())
}

/// A list of numbers back to bytes.
pub fn value_bytes(value: &Value) -> Option<Vec<u8>> {
    match value {
        Value::Array(items) => items
            .iter()
            .map(|item| py::small(item).and_then(|byte| u8::try_from(byte).ok()))
            .collect(),
        _ => None,
    }
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `base64.b64encode(data).decode("ascii")`.
pub fn base64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let number = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        for index in 0..4 {
            if index <= chunk.len() {
                out.push(char::from(
                    ALPHABET[((number >> (18 - 6 * index)) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `base64.b64decode(text, validate=True)`: only the alphabet, then at most two `=`; None where Python raises.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let data = text.trim_end_matches('=');
    let padding = text.len() - data.len();
    if padding > 2 || !data.bytes().all(|byte| ALPHABET.contains(&byte)) {
        return None;
    }
    let values: Vec<u32> = data
        .bytes()
        .map(|byte| ALPHABET.iter().position(|each| *each == byte).unwrap_or(0) as u32)
        .collect();
    match values.len() % 4 {
        1 => return None,
        2 if padding < 2 => return None,
        3 if padding < 1 => return None,
        _ => {}
    }
    let mut out = Vec::new();
    for chunk in values.chunks(4) {
        let mut number = 0u32;
        for (index, value) in chunk.iter().enumerate() {
            number |= value << (18 - 6 * index);
        }
        out.push((number >> 16) as u8);
        if chunk.len() > 2 {
            out.push((number >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(number as u8);
        }
    }
    Some(out)
}
