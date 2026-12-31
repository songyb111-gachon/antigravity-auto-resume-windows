//! `vocabulary.py`: the advanced edition's closed words - every word its state holds, its journal writes and its
//! surfaces answer with.
//!
//! One typed enum per Python `StrEnum`, with `as_str`, `parse` and `ALL` in the order the tag defines them. The enums and
//! the four lists beside them (`TRIPWIRES`, `KEPT_NOTICES`, `NOTE_FOR_PASS`, `NOTE_FOR_FAIL`) are written by
//! `tests/rustdiff/gen_advpolicy.py` from the reference tag's own module (`vocabulary_gen.rs`); `gen_advpolicy.py --check`
//! says when they are stale and `diffs_advpolicy_words.py` holds them equal to the tag's, both ways.

pub use crate::vocabulary_gen::*;

/// What every closed word of this edition can do: say its word, and list all of its kind.
pub trait ClosedWord: Copy + 'static {
    fn word(self) -> &'static str;
    fn all() -> &'static [Self];
}

/// `Enum(text)` for a closed word: the member whose value is `text`, or `None` where the tag raises `ValueError`.
pub fn parse<W: ClosedWord>(text: &str) -> Option<W> {
    W::all().iter().copied().find(|each| each.word() == text)
}

/// `NOTE_FOR_PASS` and `NOTE_FOR_FAIL`'s tests, as the tag's frozensets answer `in`.
pub fn is_tripwire(reason: OffReason) -> bool {
    TRIPWIRES.contains(&reason)
}

impl Measurement {
    /// `str(measurement)`.
    pub fn as_text(self) -> String {
        self.as_str().to_owned()
    }
}

// ------------------------------------------------------------------------------------------------ the beta's measurements
// v0.6.27 beta (#70, seat GF5; DECISIONS.md "Goal continuation on unmeasured engines: try, verify, fall back"): the
// tag's `Measurement` with one member added at the end - `m2b-try`, the probe that sees the Goal channel's try on the
// Codex in force (`measure::m2b_try`). v0.6.27 beta.3 (NU11, seat nu11p; NU11-13-DESIGN 1.6) adds a second, after it:
// `mqr`, the probe of the queue route (`measure_route::mqr`), release evidence made once on core's own App Server send
// that nothing reads at run time. `vocabulary_gen.rs` stays what the v0.6.26 tag generates (`gen_advpolicy.py
// --check`); this enum, [`ENUMS`] and [`parse_member`] shadow its three (an item defined here wins over the glob
// import), so every reader of `crate::vocabulary` sees the beta's list: `ALL` is the tag's members in the tag's order,
// then [`Measurement::BETA`]. The listing's difference from the tag is an intended difference
// (tests/rustdiff/intended.json `GF5-m2b-try-listed`, and `NU11-mqr-probe` for `mqr`); a try is never M2b's record (O3).
macro_rules! measurements {
    ($($member:ident => $word:literal,)+) => {
        /// `vocabulary.Measurement`, `m2b-try` and `mqr` added (v0.6.27 beta).
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Measurement { $($member,)+ }

        impl Measurement {
            /// The tag's members in the tag's order, then the beta's.
            pub const ALL: &[Measurement] = &[$(Measurement::$member,)+];
            /// Every member's word, in `ALL`'s order.
            pub const WORDS: &[&str] = &[$($word,)+];

            pub const fn as_str(self) -> &'static str {
                match self { $(Measurement::$member => $word,)+ }
            }

            pub fn parse(text: &str) -> Option<Measurement> {
                match text { $($word => Some(Measurement::$member),)+ _ => None }
            }
        }
    };
}

measurements! {
    M1 => "m1",
    M2 => "m2",
    M2b => "m2b",
    M3 => "m3",
    M4 => "m4",
    M5 => "m5",
    M6 => "m6",
    M7 => "m7",
    Mh => "mh",
    Ma => "ma",
    Mw => "mw",
    Mp1 => "mp1",
    Mp2 => "mp2",
    Mp3 => "mp3",
    Mu => "mu",
    Mn => "mn",
    Mr => "mr",
    Mq => "mq",
    Me => "me",
    Ms => "ms",
    Mk => "mk",
    Mt => "mt",
    Mipc => "mipc",
    Maws => "maws",
    Mcloud => "mcloud",
    M6b => "m6b",
    Mo => "mo",
    Mx => "mx",
    Mxa => "mxa",
    Mf => "mf",
    M3b => "m3b",
    Mb => "mb",
    Mc1 => "mc1",
    Mc2 => "mc2",
    Mqo => "mqo",
    Mqp => "mqp",
    Mqg => "mqg",
    Mtok => "mtok",
    Mopen => "mopen",
    Mal => "mal",
    Malr => "malr",
    Mwake => "mwake",
    Mhk => "mhk",
    M4b => "m4b",
    Manchor => "manchor",
    Mimg => "mimg",
    Msteer => "msteer",
    Msteer2 => "msteer2",
    Mgave => "mgave",
    Mb2 => "mb2",
    Mprofile => "mprofile",
    Mswap => "mswap",
    Mauto => "mauto",
    M2bTry => "m2b-try",
    Mqr => "mqr",
}

impl Measurement {
    /// The members a beta added (they follow the tag's in `ALL`).
    pub const BETA: &[Measurement] = &[Measurement::M2bTry, Measurement::Mqr];
}

impl ClosedWord for Measurement {
    fn word(self) -> &'static str {
        self.as_str()
    }
    fn all() -> &'static [Self] {
        Self::ALL
    }
}

/// `ENUMS`: the tag's closed words (`vocabulary_gen::ENUMS`), the `Measurement` row the beta's.
pub static ENUMS: std::sync::LazyLock<Vec<(&'static str, &'static [&'static str])>> =
    std::sync::LazyLock::new(|| {
        crate::vocabulary_gen::ENUMS
            .iter()
            .map(|(name, words)| {
                if *name == "Measurement" {
                    (*name, Measurement::WORDS)
                } else {
                    (*name, *words)
                }
            })
            .collect()
    });

/// `Enum(text).value` by the enum's name (None: no such enum; Some(None): the tag's ValueError), the beta's
/// `Measurement` for that one.
pub fn parse_member(enum_name: &str, text: &str) -> Option<Option<&'static str>> {
    if enum_name == "Measurement" {
        return Some(Measurement::parse(text).map(Measurement::as_str));
    }
    crate::vocabulary_gen::parse_member(enum_name, text)
}
