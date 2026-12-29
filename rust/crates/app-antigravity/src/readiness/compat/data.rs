//! The bundled baseline and the one copy a refresh may replace.
use super::{Verdict, decode, is_version, verdict_for};
use Refusal::*;
use serde_json::Value;

pub const MAX_BYTES: usize = 262_144;
const FORMAT: &str = "antigravity-auto-resume-desktop-compat/1";
const MAX_LEAD: u32 = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    TooLarge,
    NotJson,
    DuplicateKey,
    NotFinite,
    TooDeep,
    NotAnObject,
    UnknownFormat,
    InvalidField,
    TooMany,
    Rollback,
    Unreadable,
    NotAJsonFile,
    WriteFailed,
}

impl Refusal {
    pub fn as_str(self) -> &'static str {
        match self {
            TooLarge => "too_large",
            NotJson => "not_json",
            DuplicateKey => "duplicate_key",
            NotFinite => "not_finite",
            TooDeep => "too_deep",
            NotAnObject => "not_an_object",
            UnknownFormat => "unknown_format",
            InvalidField => "invalid_field",
            TooMany => "too_many",
            Rollback => "rollback",
            Unreadable => "unreadable",
            NotAJsonFile => "not_a_json_file",
            WriteFailed => "write_failed",
        }
    }
    pub(super) fn parse(word: &str) -> Option<Self> {
        [
            TooLarge,
            NotJson,
            DuplicateKey,
            NotFinite,
            TooDeep,
            NotAnObject,
            UnknownFormat,
            InvalidField,
            TooMany,
            Rollback,
            Unreadable,
            NotAJsonFile,
            WriteFailed,
        ]
        .into_iter()
        .find(|r| r.as_str() == word)
    }
}

/// Only the validator can construct a document for import.
#[derive(Debug)]
pub struct DesktopData {
    sequence: u32,
    fields: Value,
}
impl DesktopData {
    pub fn sequence(&self) -> u32 {
        self.sequence
    }
    pub fn fields(&self) -> &Value {
        &self.fields
    }
    /// Python writes compact sorted JSON without a final newline.
    pub fn document(&self) -> Result<Vec<u8>, Refusal> {
        let mut out = self.fields.clone();
        out.as_object_mut()
            .ok_or(WriteFailed)?
            .insert("format".into(), FORMAT.into());
        out.sort_all_objects();
        serde_json::to_vec(&out).map_err(|_| WriteFailed)
    }
}

pub fn parse_desktop_data(raw: &[u8]) -> Result<DesktopData, Refusal> {
    let mut fields = decode::decode(raw, MAX_BYTES)?;
    let map = fields.as_object_mut().ok_or(NotAnObject)?;
    if map.remove("format").as_ref().and_then(Value::as_str) != Some(FORMAT) {
        return Err(UnknownFormat);
    }
    if map.len() != 4 {
        return Err(InvalidField);
    }
    let sequence = map
        .get("sequence")
        .and_then(Value::as_u64)
        .filter(|n| (1..=2_147_483_647).contains(n))
        .ok_or(InvalidField)? as u32;
    let day = map
        .get("published")
        .and_then(Value::as_str)
        .ok_or(InvalidField)?;
    if day.len() != 10
        || !day.starts_with("20")
        || crate::time::utc(&format!("{day}T00:00:00Z")).is_none()
        || map.get("default").and_then(Verdict::read).is_none()
    {
        return Err(InvalidField);
    }
    let versions = map
        .get("versions")
        .and_then(Value::as_object)
        .ok_or(InvalidField)?;
    if versions.len() > 500 {
        return Err(TooMany);
    }
    if versions
        .iter()
        .any(|(key, word)| !is_version(key) || Verdict::read(word).is_none())
    {
        return Err(InvalidField);
    }
    Ok(DesktopData { sequence, fields })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refreshed {
    Absent,
    Ok,
    Superseded,
    Refused(Refusal),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Bundled,
    Cache,
    None,
}
impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bundled => "bundled",
            Self::Cache => "cache",
            Self::None => "none",
        }
    }
}

pub struct Selected {
    pub data: Option<DesktopData>,
    pub source: Source,
    pub refreshed: Refreshed,
    baseline: Option<u32>,
}
impl Selected {
    pub fn sequence(&self) -> Option<u32> {
        self.data.as_ref().map(DesktopData::sequence)
    }
    pub fn verdict(&self, version: Option<&str>) -> Verdict {
        verdict_for(version, self.data.as_ref().map(DesktopData::fields))
    }
}

/// A cache too far ahead could otherwise lock out genuine releases indefinitely.
pub fn desktop_data(
    bundled: Option<DesktopData>,
    refreshed: Result<Option<DesktopData>, Refusal>,
) -> Selected {
    let baseline = bundled.as_ref().map(DesktopData::sequence);
    let refreshed = match refreshed {
        Err(reason) => Refreshed::Refused(reason),
        Ok(None) => Refreshed::Absent,
        Ok(Some(data)) => {
            if baseline
                .is_some_and(|n| data.sequence <= n || data.sequence.saturating_sub(n) > MAX_LEAD)
            {
                Refreshed::Superseded
            } else {
                return Selected {
                    data: Some(data),
                    source: Source::Cache,
                    refreshed: Refreshed::Ok,
                    baseline,
                };
            }
        }
    };
    Selected {
        source: if bundled.is_some() {
            Source::Bundled
        } else {
            Source::None
        },
        data: bundled,
        refreshed,
        baseline,
    }
}

/// Equal sequences may be imported again, even though a tie is read from the bundle.
pub fn import_desktop_data(current: &Selected, new: &DesktopData) -> Result<(), Refusal> {
    if current
        .baseline
        .is_some_and(|n| new.sequence.saturating_sub(n) > MAX_LEAD)
    {
        return Err(InvalidField);
    }
    if current.sequence().is_some_and(|n| new.sequence < n) {
        return Err(Rollback);
    }
    Ok(())
}
