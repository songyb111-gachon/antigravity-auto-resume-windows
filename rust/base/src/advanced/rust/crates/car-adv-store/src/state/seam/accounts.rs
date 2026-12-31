//! What the saved accounts (`profiles.py`) read of `codex/authfile.py`, `codex/account.py` and `codex/swap.py` and of
//! Windows (S7.1a's seam, filled by seat S7.2b).
//!
//! The pure halves are written here as the tag has them - `authfile.check`, `authfile.confined`, the plain part of
//! `authfile.own_folder` and `authfile.write_atomic`, `account.mask` - and `codex::authfile` builds on them. What
//! needs Windows or the switch is the [`Host`] a caller hands in: the seal and its opening (DPAPI for the current
//! user), the saved accounts' lock, the folder's private access list, `authfile.sweep` and `swap.unwind`. `Windows`
//! is the product's own (S7.2b): `win::dpapi`, car-platform's named mutex `account-switch:<folder>`, the private
//! access list, `codex::authfile::sweep` and `codex::swap::unwind` over the live world; `live_profiles` the saved
//! accounts of one product home with it. The diffs hand a stand-in seal instead (S7.1a's, never a real blob).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use car_machine::json::{Str, Value};

/// `authfile.LIMIT`.
pub const LIMIT: usize = 64 * 1024;
/// `account.HIDDEN`.
pub const HIDDEN: &str = "\u{2022}\u{2022}\u{2022}";

/// What a [`Host`] refuses or fails with, as the reference's exception class and sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure(pub String);

/// What the saved accounts need of other seats and of Windows.
pub trait Host: Send + Sync {
    /// DPAPI `protect` for the current user.
    fn seal(&self, data: &[u8]) -> Result<Vec<u8>, Failure>;
    /// DPAPI `unprotect`.
    fn open(&self, blob: &[u8]) -> Result<Vec<u8>, Failure>;
    /// The named mutex `account-switch:<folder>` taken within `seconds`, or a failure.
    fn lock(&self, directory: &Path, seconds: f64) -> Result<Box<dyn std::any::Any>, Failure>;
    /// `authfile.private(directory)`: the folder's access list made the current user's alone.
    fn private(&self, directory: &Path);
    /// `authfile.sweep(directory, codex_home, stale=0)`.
    fn sweep(&self, directory: &Path, codex_home: Option<&Path>);
    /// `swap.unwind(store, codex_home)`: whether nothing a switch left waits on the saved accounts any more. Given
    /// the intent as the store read it.
    fn unwind(&self, intent: &Value, codex_home: Option<&Path>) -> bool;
    /// `secrets.token_hex(count)`.
    fn token(&self, count: usize) -> String;
}

/// `authfile.check(data)`: `data` if it is a sign-in file's shape - a JSON object, not empty, of 1 to LIMIT bytes.
pub fn check(data: &[u8]) -> Result<Vec<u8>, Failure> {
    if data.is_empty() || data.len() > LIMIT {
        return Err(Failure("not a sign-in file's size".into()));
    }
    let Ok(text) = std::str::from_utf8(data) else {
        return Err(Failure("not a sign-in file".into()));
    };
    match &car_machine::compat::loads(text) {
        Ok(Value::Object(map)) if !map.is_empty() => Ok(data.to_vec()),
        Err(car_machine::compat::LoadsError::Recursion) => Err(Failure(RECURSION.into())),
        _ => Err(Failure("not a sign-in file".into())),
    }
}

/// The sentence of a [`Failure`] that is Python's RecursionError (a document nested past the interpreter's limit),
/// which no `except` of the reference's catches.
pub const RECURSION: &str = "maximum recursion depth exceeded";

/// `authfile.confined(directory)`: no link or junction, and it resolves where it stands under its own parent.
///
/// `directory.resolve()` and `directory.parent.resolve()` are `os.path.realpath`, non-strict (car-platform's, the one
/// car-config resolves with): what exists comes back as Windows spells it - an 8.3 name long, as a GitHub runner's
/// TEMP (RUNNER~1) is - and a tail that does not exist is kept as written; an OSError of either is the reference's
/// False. Seat ci83: std's canonicalize, with `absolute` where it failed, left a missing folder under an 8.3 parent in
/// its short spelling against a parent resolved long, and said False where the tag says True.
pub fn confined(directory: &Path) -> bool {
    let text = directory.to_string_lossy();
    if car_config::paths::is_link(&text) {
        return false;
    }
    let Ok(resolved) = car_platform::paths::try_realpath(&text) else {
        return false;
    };
    // `Path.parent`: "." for a bare name, the root itself for a root.
    let parent = match directory.parent() {
        Some(parent) if parent.as_os_str().is_empty() => PathBuf::from("."),
        Some(parent) => parent.to_path_buf(),
        None => directory.to_path_buf(),
    };
    let Ok(parent) = car_platform::paths::try_realpath(&parent.to_string_lossy()) else {
        return false;
    };
    let resolved = PathBuf::from(resolved);
    let same_parent = resolved
        .parent()
        .unwrap_or(&resolved)
        .to_string_lossy()
        .to_lowercase()
        == parent.to_lowercase();
    let name = |path: &Path| {
        path.file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    same_parent && name(&resolved) == name(directory)
}

/// `authfile.own_folder(directory)`: made where it is not, refused where it is a link, the provenance marker
/// written once and the folder then made private.
pub fn own_folder(host: &dyn Host, directory: &Path) -> Result<(), Failure> {
    std::fs::create_dir_all(directory).map_err(|error| Failure(error.to_string()))?;
    if !confined(directory) {
        return Err(Failure("the saved accounts folder is a link".into()));
    }
    let marker = directory.join(car_config::paths::OWNER_MARKER);
    if !marker.exists() {
        let _ = std::fs::write(&marker, crate::state::session::owner_text().as_bytes());
        host.private(directory);
    }
    Ok(())
}

/// `authfile.write_atomic(path, data)`: written beside it, then moved over it.
pub fn write_atomic(host: &dyn Host, path: &Path, data: &[u8]) -> Result<(), Failure> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!("{name}.car-{}", host.token(4)));
    let outcome = (|| -> std::io::Result<()> {
        use std::io::Write;
        // `open(temporary, "xb")`: shared as Python shares (car-machine's pyfile).
        let mut handle = car_machine::pyfile::options()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        handle.write_all(data)?;
        handle.flush()?;
        handle.sync_all()?;
        drop(handle);
        // `os.replace(temporary, path)`: MoveFileExW alone (car-platform), never std's POSIX retry.
        crate::win::replace::replace_file(&temporary, path)
    })();
    let _ = std::fs::remove_file(&temporary);
    outcome.map_err(|error| Failure(error.to_string()))
}

/// `account.mask(email)`: the address as the card shows it, or None for anything that is not one - by code points,
/// so half a surrogate pair is kept as Python keeps it.
pub fn mask(email: &Value) -> Option<Str> {
    let (local, domain) = parts(email)?;
    Str::from_code_points(render(&local, &domain, Reveal::MASK))
}

/// Seat acctmask (#74): the whole address, white space around it gone, where [`mask`] would show one - what Show full
/// email addresses puts in the Dashboard; None where `mask` gives None.
pub fn address(email: &Value) -> Option<Str> {
    let (mut local, domain) = parts(email)?;
    local.push(u32::from(b'@'));
    local.extend(domain);
    Str::from_code_points(local)
}

/// An address as [`mask`] reads it: the part before @ and the domain, as code points, the white space around them
/// gone; None for anything that is not an address.
fn parts(email: &Value) -> Option<(Vec<u32>, Vec<u32>)> {
    let Value::Str(text) = email else {
        return None;
    };
    let points: Vec<u32> = text.code_points().collect();
    let at = u32::from(b'@');
    if points.iter().filter(|point| **point == at).count() != 1 {
        return None;
    }
    let space = |point: &u32| char::from_u32(*point).is_some_and(car_machine::pytext::is_space);
    let start = points
        .iter()
        .position(|point| !space(point))
        .unwrap_or(points.len());
    let end = points
        .iter()
        .rposition(|point| !space(point))
        .map_or(start, |index| index + 1);
    let stripped = &points[start..end.max(start)];
    let split = stripped.iter().position(|point| *point == at)?;
    let (local, domain) = (&stripped[..split], &stripped[split + 1..]);
    let dot = u32::from(b'.');
    if local.is_empty() || domain.is_empty() || domain[0] == dot || domain[domain.len() - 1] == dot
    {
        return None;
    }
    Some((local.to_vec(), domain.to_vec()))
}

/// How much of an address a mask shows: the first `front` and the last `back` letters before @, and of the domain
/// the first `domain` letters of its first label (with its last label) - or, at `WHOLE`, the whole domain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Reveal {
    front: usize,
    back: usize,
    domain: usize,
}

impl Reveal {
    /// v0.6.26's mask: one letter of each.
    const MASK: Reveal = Reveal {
        front: 1,
        back: 0,
        domain: 1,
    };
    const WHOLE: usize = usize::MAX;
}

/// The part before @ as a mask shows it: its first and last letters with the hidden mark between - the mark stays
/// even where nothing is left to hide, so the mask never tells how long the part is.
fn shown_local(local: &[u32], front: usize, back: usize) -> Vec<u32> {
    let front = front.min(local.len());
    let back = back.min(local.len() - front);
    let mut shown = local[..front].to_vec();
    shown.extend(HIDDEN.chars().map(u32::from));
    shown.extend(&local[local.len() - back..]);
    shown
}

fn render(local: &[u32], domain: &[u32], reveal: Reveal) -> Vec<u32> {
    let dot = u32::from(b'.');
    let mut shown = shown_local(local, reveal.front, reveal.back);
    shown.push(u32::from(b'@'));
    if reveal.domain == Reveal::WHOLE {
        shown.extend(domain);
        return shown;
    }
    let labels: Vec<&[u32]> = domain.split(|point| *point == dot).collect();
    shown.extend(labels[0].iter().take(reveal.domain));
    shown.extend(HIDDEN.chars().map(u32::from));
    if labels.len() > 1 {
        shown.push(dot);
        shown.extend(labels[labels.len() - 1]);
    }
    shown
}

/// Whether `show` gives every one of `items` a string of its own.
fn apart<T>(items: &BTreeSet<T>, show: impl Fn(&T) -> Vec<u32>) -> bool {
    let shown: BTreeSet<Vec<u32>> = items.iter().map(show).collect();
    shown.len() == items.len()
}

/// The first label's length of a domain.
fn first_label(domain: &[u32]) -> usize {
    let dot = u32::from(b'.');
    domain
        .split(|point| *point == dot)
        .next()
        .map_or(0, <[u32]>::len)
}

/// Seat acctmask (issue #74, the maintainer's rule of 2026-12-08): every address's mask among the others shown beside it -
/// the saved accounts, and the account in use - so that two different addresses never read the same. Entry by entry
/// the answer is [`mask`]'s wherever no other address reads like it: a list with no collision shows exactly v0.6.26's.
///
/// The rule, over the DIFFERENT addresses (the white space around one ignored, as `mask` ignores it; letters are code
/// points, compared exactly, so `ı` and `i`, `U` and `u` differ):
///
/// 1. Group the addresses by v0.6.26's mask. A group of one address (however often it is listed) keeps its mask.
/// 2. In a group whose parts before @ differ, every member shows the same number of extra letters before @: the
///    fewest letters in all (k = 2, 3, ...) that give each different part before @ a string of its own, and for one k
///    the start first - k letters from the start, then k-1 from the start and the last 1, and so on down to 1 and
///    k-1. A part shorter than the count shows what it has; the hidden mark stays, so its length never shows. So a
///    common start gives way to the last letters (`j•••1`, `j•••2`), and the whole part before @ is shown only where
///    no fewer letters tell it from another (`a•••` beside `ab•••`).
/// 3. Members whose part before @ is the same (they differ in the domain alone) widen the domain, and only they: the
///    fewest letters of the domain's first label that tell them apart (`gma•••.com`, `gmx•••.com`), else the whole
///    domain (`mail.a.com`, `mail.b.com`).
///
/// Every step reads only the set of addresses, never the order they are listed in, so one address reads the same
/// wherever it is shown with the same others. What is not an address is None, as `mask` says, and takes no part.
pub fn masks(emails: &[Value]) -> Vec<Option<Str>> {
    let found: Vec<Option<(Vec<u32>, Vec<u32>)>> = emails.iter().map(parts).collect();
    let mut reveal = vec![Reveal::MASK; emails.len()];
    let mut groups: BTreeMap<Vec<u32>, Vec<usize>> = BTreeMap::new();
    for (index, each) in found.iter().enumerate() {
        if let Some((local, domain)) = each {
            groups
                .entry(render(local, domain, Reveal::MASK))
                .or_default()
                .push(index);
        }
    }
    let address = |index: usize| found[index].as_ref().expect("a grouped address parses");
    for members in groups.values() {
        let locals: BTreeSet<&Vec<u32>> = members.iter().map(|index| &address(*index).0).collect();
        let (front, back) = if locals.len() < 2 {
            (1, 0)
        } else {
            let longest = locals.iter().map(|local| local.len()).max().unwrap_or(1);
            (2..=longest)
                .flat_map(|count| (0..count).map(move |back| (count - back, back)))
                .find(|(front, back)| apart(&locals, |local| shown_local(local, *front, *back)))
                .unwrap_or((longest, 0))
        };
        let mut same_local: BTreeMap<&Vec<u32>, Vec<usize>> = BTreeMap::new();
        for index in members {
            reveal[*index].front = front;
            reveal[*index].back = back;
            same_local
                .entry(&address(*index).0)
                .or_default()
                .push(*index);
        }
        for sharing in same_local.values() {
            let domains: BTreeSet<&Vec<u32>> =
                sharing.iter().map(|index| &address(*index).1).collect();
            if domains.len() < 2 {
                continue;
            }
            let local = &address(sharing[0]).0;
            let longest = domains
                .iter()
                .map(|domain| first_label(domain))
                .max()
                .unwrap_or(1);
            let widened = (2..=longest)
                .find(|letters| {
                    apart(&domains, |domain| {
                        let letters = *letters;
                        render(
                            local,
                            domain,
                            Reveal {
                                front,
                                back,
                                domain: letters,
                            },
                        )
                    })
                })
                .unwrap_or(Reveal::WHOLE);
            for index in sharing {
                reveal[*index].domain = widened;
            }
        }
    }
    found
        .iter()
        .zip(reveal)
        .map(|(each, reveal)| {
            each.as_ref()
                .and_then(|(local, domain)| Str::from_code_points(render(local, domain, reveal)))
        })
        .collect()
}

// ------------------------------------------------------------------------------------------------ the product's host
/// `os.path.normcase(str(Path(directory).absolute()))`: joined to the working folder where relative, pathlib's
/// separators, then lower case.
pub fn mutex_folder(directory: &Path) -> String {
    let joined = if directory.is_absolute() {
        directory.to_path_buf()
    } else {
        std::env::current_dir().unwrap_or_default().join(directory)
    };
    let text = joined.to_string_lossy().replace('/', "\\");
    let mut parts: Vec<&str> = Vec::new();
    for (index, part) in text.split('\\').enumerate() {
        if index > 0 && (part.is_empty() || part == ".") {
            continue;
        }
        parts.push(part);
    }
    let mut kept = parts.join("\\");
    if kept.ends_with(':') {
        kept.push('\\');
    }
    kept.to_lowercase()
}
