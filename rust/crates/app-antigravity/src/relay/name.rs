//! How the protocol's files are named, what a found name is, and how long each kind is kept (`run_relay.Relay`).
use super::MAX_REQUEST_AGE;
use crate::digest::{is_hex, sha256_hex};

/// Whether `text` is a request ID: 32 lowercase hex digits (`relay.REQUEST_ID`).
pub fn is_request_id(text: &str) -> bool {
    is_hex(text, 32)
}

/// The request's file in the drop folder, and its answer's file in the results folder.
pub fn document_file(id: &str) -> Option<String> {
    is_request_id(id).then(|| format!("{id}.json"))
}

/// Where the relay renames a request to when it takes it. `nonce` is fresh for every try, so two relays never
/// choose one name (`Relay.handle`).
pub fn taken_file(id: &str, nonce: &str) -> Option<String> {
    (is_request_id(id) && is_request_id(nonce)).then(|| format!("{id}-{nonce}.part"))
}

/// `repr` of a Python float: the shortest digits that read back as the same number, plain from 0.0001 up to below
/// 1e16 and with a signed exponent of at least two digits otherwise. `None` for what is no finite number.
fn python_float(value: f64) -> Option<String> {
    if !value.is_finite() {
        return None;
    }
    let short = format!("{value:e}");
    let (digits, exponent) = short.split_once('e')?;
    // Display rounds halfway shortest spellings up. Python uses the
    // even neighbour. Ask Rust to round to that many significant digits
    // explicitly, so a reservation keeps its name through an update.
    let precision = digits
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.len());
    let exponent: i32 = exponent.parse().ok()?;
    if value == 0.0 || (-4..16).contains(&exponent) {
        let places = if exponent.is_negative() {
            precision.saturating_add(exponent.unsigned_abs() as usize)
        } else {
            precision.saturating_sub(exponent as usize)
        };
        let plain = format!("{value:.places$}");
        return Some(if plain.contains('.') {
            plain
        } else {
            format!("{plain}.0")
        });
    }
    let rounded = format!("{value:.precision$e}");
    let (digits, _) = rounded.split_once('e')?;
    let sign = if exponent < 0 { '-' } else { '+' };
    Some(format!("{digits}e{sign}{:02}", exponent.unsigned_abs()))
}

/// The name of the marker that says "a child may have been started for this reservation" (`Relay._attempt_path`):
/// the first 32 digits of the SHA-256 of `"attempt\0%s\0%r" % (key, submitted)`.
///
/// Byte for byte the published name, and never to be changed: a marker the Python version left is what stops a
/// second send after an upgrade. `None` for a key the store never keeps (1 to 128 letters, digits, `_` and `-`), and
/// for a moment that is no finite number.
pub fn attempt_file(key: &str, submitted: f64) -> Option<String> {
    let kept = (1..=128).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    let moment = python_float(submitted).filter(|_| kept)?;
    let mut name = sha256_hex(format!("attempt\0{key}\0{moment}").as_bytes());
    name.truncate(32);
    Some(name)
}

/// One durable reservation of one recovery: its interruption (or record) and the moment it was claimed.
#[derive(Debug, Clone, PartialEq)]
pub struct Reservation {
    key: String,
    claimed_at: f64,
    marker: String,
}
impl Reservation {
    /// `None` where `attempt_file` has no name for it.
    pub fn new(key: &str, claimed_at: f64) -> Option<Self> {
        Some(Self {
            key: key.to_owned(),
            claimed_at,
            marker: attempt_file(key, claimed_at)?,
        })
    }
    /// The interruption's or record's ID.
    pub fn key(&self) -> &str {
        &self.key
    }
    /// When the recovery was claimed for sending.
    pub fn claimed_at(&self) -> f64 {
        self.claimed_at
    }
    /// The marker's file name (`attempt_file`).
    pub fn marker_file(&self) -> &str {
        &self.marker
    }
}

/// Which folder identity a home key is for. Each has a prefix of its own, so no two ever match by chance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeKind {
    /// The desktop folder in a relay request (`relay._home_key`).
    Relay,
    /// The desktop folder in a stored record (`paths.record_home_key`).
    Record,
    /// The `agy` folder in a stored record (`cli_sessions.home_key`).
    Cli,
}
/// The key of a folder. `folder` is already resolved and in Windows' lower case (`os.path.normcase`), which needs
/// Windows itself and stays with the caller.
pub fn home_key(kind: HomeKind, folder: &str) -> String {
    let mut data = match kind {
        HomeKind::Relay => Vec::new(),
        HomeKind::Record => b"antigravity-desktop\0".to_vec(),
        HomeKind::Cli => b"antigravity-cli\0".to_vec(),
    };
    data.extend_from_slice(folder.as_bytes());
    sha256_hex(&data)
}

/// The folder a file was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Folder {
    Requests,
    Claims,
    Results,
}
/// What a file in one of the protocol's folders is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// A request no relay has taken.
    Request,
    /// A request a relay took and has not removed: still being handled, or left by a crash.
    Taken,
    /// The empty marker of a request ID or of a reservation. Both have the same shape.
    Marker,
    /// An answer.
    Result,
}
/// Read a file's name (`Relay.handle`, `Relay.cleanup`, `source._pending_relay_requests`). Anything else in the
/// folder is not the protocol's, and no clean-up touches it.
pub fn file_kind(folder: Folder, name: &str) -> Option<FileKind> {
    match folder {
        Folder::Requests | Folder::Results => {
            if !is_request_id(name.strip_suffix(".json")?) {
                return None;
            }
            Some(if folder == Folder::Requests {
                FileKind::Request
            } else {
                FileKind::Result
            })
        }
        Folder::Claims => {
            if is_request_id(name) {
                return Some(FileKind::Marker);
            }
            let (id, nonce) = name.strip_suffix(".part")?.split_once('-')?;
            (is_request_id(id) && is_request_id(nonce)).then_some(FileKind::Taken)
        }
    }
}
impl FileKind {
    /// How many seconds after its last write the relay may remove it (`Relay.cleanup`). A request in the drop is
    /// never removed by age: the relay takes it and says it has expired.
    pub fn kept_for(self) -> Option<f64> {
        match self {
            Self::Request => None,
            Self::Taken => Some(MAX_REQUEST_AGE),
            Self::Marker => Some(60.0 * 60.0),
            Self::Result => Some(24.0 * 60.0 * 60.0),
        }
    }
    /// Whether the clean-up may remove a file of this kind and age. An age nobody can say keeps it.
    pub fn may_remove(self, age: f64) -> bool {
        self.kept_for().is_some_and(|kept| age > kept)
    }

    /// A wall clock jump cannot establish that a reservation is closed.
    /// The published times above still matter for reading legacy traces.
    pub fn may_sweep(self, wall_age: f64) -> bool {
        self != Self::Marker && self.may_remove(wall_age)
    }
}
