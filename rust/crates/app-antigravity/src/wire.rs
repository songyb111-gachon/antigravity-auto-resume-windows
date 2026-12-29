//! Bounded protobuf reads for the recorded error payloads (`wire.py`).
use std::collections::BTreeMap;

/// Largest readable payload (`wire.MAX_BYTES`).
pub const MAX_BYTES: usize = 1024 * 1024;
/// Largest readable nesting level (`wire.MAX_DEPTH`).
pub const MAX_DEPTH: usize = 8;

/// A protobuf field as represented by `wire.decode`; fixed widths are unsigned integers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field<'a> {
    Integer(u64),
    Bytes(&'a [u8]),
}

/// Access failures from `wire.Message.one`, `text` and `child`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    InvalidField,
    InvalidUtf8,
    UnreadableMessage,
}

/// Fields retain repeated values so duplicates cannot be silently selected (`wire.Message`).
#[derive(Debug, PartialEq, Eq)]
pub struct Message<'a> {
    pub fields: BTreeMap<u32, Vec<Field<'a>>>,
    depth: usize,
}

impl<'a> Message<'a> {
    /// Read exactly one integer, or an absent field (`Message.one`).
    pub fn integer(&self, number: u32) -> Result<Option<u64>, ReadError> {
        match self.fields.get(&number).map(Vec::as_slice) {
            None => Ok(None),
            Some([Field::Integer(value)]) => Ok(Some(*value)),
            _ => Err(ReadError::InvalidField),
        }
    }

    /// Read exactly one byte field, or an absent field (`Message.one`).
    pub fn bytes(&self, number: u32) -> Result<Option<&'a [u8]>, ReadError> {
        match self.fields.get(&number).map(Vec::as_slice) {
            None => Ok(None),
            Some([Field::Bytes(value)]) => Ok(Some(*value)),
            _ => Err(ReadError::InvalidField),
        }
    }

    /// Require valid UTF-8 for text fields (`Message.text`).
    pub fn text(&self, number: u32) -> Result<Option<&'a str>, ReadError> {
        self.bytes(number)?
            .map(|bytes| std::str::from_utf8(bytes).map_err(|_| ReadError::InvalidUtf8))
            .transpose()
    }

    /// Decode an embedded message at the next bounded nesting level (`Message.child`).
    pub fn child(&self, data: &'a [u8]) -> Result<Message<'a>, ReadError> {
        decode(data, self.depth + 1).ok_or(ReadError::UnreadableMessage)
    }
}

fn varint(data: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..70).step_by(7) {
        let (&byte, rest) = data.split_first()?;
        *data = rest;
        if shift == 63 && byte > 1 {
            return None;
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

fn take<'a>(data: &mut &'a [u8], width: usize) -> Option<&'a [u8]> {
    let value = data.get(..width)?;
    *data = data.get(width..)?;
    Some(value)
}

/// Decode varint, fixed-width and length-delimited fields (`wire.decode`).
/// An absent result means the payload is unreadable.
pub fn decode(mut data: &[u8], depth: usize) -> Option<Message<'_>> {
    if data.len() > MAX_BYTES || depth > MAX_DEPTH {
        return None;
    }
    let mut fields: BTreeMap<u32, Vec<Field<'_>>> = BTreeMap::new();
    while !data.is_empty() {
        let tag = varint(&mut data)?;
        let number = tag >> 3;
        if number == 0 || number >= (1 << 29) {
            return None;
        }
        let field = match tag & 7 {
            0 => Field::Integer(varint(&mut data)?),
            1 => Field::Integer(u64::from_le_bytes(take(&mut data, 8)?.try_into().ok()?)),
            2 => {
                let width = usize::try_from(varint(&mut data)?).ok()?;
                Field::Bytes(take(&mut data, width)?)
            }
            5 => Field::Integer(u64::from(u32::from_le_bytes(
                take(&mut data, 4)?.try_into().ok()?,
            ))),
            _ => return None,
        };
        fields.entry(number as u32).or_default().push(field);
    }
    Some(Message { fields, depth })
}
