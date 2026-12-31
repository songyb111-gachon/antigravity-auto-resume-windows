//! The word for one version of the desktop app (`compat/desktopdata.py`).
mod data;
pub(super) mod decode;
pub(super) mod refresh;
mod verdict;
pub use data::*;
pub use refresh::*;
use serde_json::Value;
pub use verdict::*;

/// What the compatibility data in force says of a version (`CompatState`, and `GATE_WORDS` for the gate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Verified,
    Checked,
    /// Its parts are as expected, and nothing more is known. It is sent to like a checked one.
    Compatible,
    /// A look on this PC failed.
    FailedHere,
    Incompatible,
    Unknown,
}
impl Verdict {
    /// The word of the data.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "VERIFIED",
            Self::Checked => "CHECKED",
            Self::Compatible => "COMPATIBLE",
            Self::FailedHere => "FAILED_HERE",
            Self::Incompatible => "INCOMPATIBLE",
            Self::Unknown => "UNKNOWN",
        }
    }
    /// Whether this product's own look at the version passed (`ownreport/evidence.py` PASSING_WORDS).
    pub fn passes(self) -> bool {
        matches!(self, Self::Verified | Self::Checked | Self::Compatible)
    }
    /// The word of the engine's gate and of the heartbeat.
    pub fn gate_word(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Checked => "checked",
            Self::Compatible => "structurally_compatible",
            Self::FailedHere => "failed_here",
            Self::Incompatible => "incompatible",
            Self::Unknown => "unknown",
        }
    }
    fn read(word: &Value) -> Option<Self> {
        Self::named(word.as_str()?)
    }
    /// The verdict a word of the data stands for.
    pub fn named(word: &str) -> Option<Self> {
        [
            Self::Verified,
            Self::Checked,
            Self::Compatible,
            Self::FailedHere,
            Self::Incompatible,
            Self::Unknown,
        ]
        .into_iter()
        .find(|v| word == v.as_str())
    }
}
/// Whether a version is spelled as the app's own file version is: three numbers, or four with the last not zero, of
/// at most five digits and without leading zeros (`VERSION_KEY`).
pub fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').take(5).collect();
    let number = |part: &str| {
        (1..=5).contains(&part.len())
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
    };
    matches!(parts.len(), 3 | 4)
        && parts.iter().all(|part| number(part))
        && parts.get(3).is_none_or(|last| *last != "0")
}
/// The verdict for one version (`verdict_for`). `data` is the checked document in force, `None` where no copy can be
/// read: then a version that can be read is taken as compatible, as published.
pub fn verdict_for(version: Option<&str>, data: Option<&Value>) -> Verdict {
    let Some(version) = version.filter(|v| is_version(v)) else {
        return Verdict::Unknown;
    };
    match data {
        None => Verdict::Compatible,
        Some(data) => data
            .get("versions")
            .and_then(|v| v.get(version))
            .or_else(|| data.get("default"))
            .and_then(Verdict::read)
            .unwrap_or(Verdict::Unknown),
    }
}
