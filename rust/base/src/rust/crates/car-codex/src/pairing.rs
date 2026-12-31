//! Bind the configured Codex to one Windows Store package. Inventory rows
//! retain the reference's field types and exceptions. All external reads
//! (including process identities, paths and signatures) go through System.

use std::os::windows::fs::MetadataExt;
use std::sync::Mutex;

use car_config::winpath;
use car_machine::domain::ids::codex_app_family;
use car_machine::json::{Map, Str, Value};
use car_machine::pyval;
use car_machine::vocab_gen::domain_ids::CODEX_APP_PUBLISHER;

use crate::errors::{Error, Result};
use crate::refold::{self, points};
use crate::system::{PolicyOs, System, object};

mod desktop;
pub(crate) mod held;
mod manifest;
pub(crate) mod outside;
mod reported;
pub use desktop::{bind_desktop, bind_inventory, conversation_writer, desktop_pair};
pub(crate) use desktop::{live_main, paths_for_home, same_process};
pub use held::{start_engine, start_engine_here};
pub use manifest::main_place;
pub use reported::{agent_host_version, reported_apps};

pub const INVENTORY_NAMES: [&str; 2] = [car_config::names::DESKTOP_EXE, car_config::names::APP_EXE];
/// How long, in seconds, one process list answers every caller in this process.
pub const INVENTORY_SECONDS: f64 = 3.0;
/// The one signer whose signature makes a codex.exe outside the official folder official.
pub const OPENAI_SIGNER: &str = car_config::names::APP_SIGNATURE;
/// v0.6.27 beta (seat nu-c, NO-UPKEEP-PLAN NU8; DECISIONS.md "The no-upkeep plan's questions" Q8): the reason a codex.exe
/// whose signer is not [`OPENAI_SIGNER`] is official all the same - its signer is the signer of the installed Codex app
/// package's main (the declared application of a package of the app's family), which Windows checked when it installed the
/// package. The exact name stays the first answer; this one is asked only where it did not match. The reference (v0.6.26)
/// has no such answer: there such a file is `wrong_signer`.
pub const PACKAGE_SIGNER: &str = "package_signer";
/// The app's main in a package folder of the Codex app (`_package_app`'s `\app\ChatGPT.exe`).
const PACKAGE_MAIN: &str = car_config::names::DESKTOP_PATH;
/// How many package mains' signers are kept at once (one per package folder; an update leaves two for a while).
const MAINS_KEPT: usize = 8;
/// A signature answer that can change while the file does not, kept a minute only.
pub const PASSING: [&str; 2] = ["signature_unreadable", "signature_untrusted"];
pub const PASSING_SECONDS: f64 = 60.0;

/// `INVENTORY_FAMILIES`.
pub fn inventory_families() -> Vec<String> {
    vec![codex_app_family()]
}

type Answer = (bool, String);
/// A file by its case-folded path, size and modification time.
type FileKey = (String, u64, u64);

/// A package main's signer as it is kept (seat nu-c): the signer (None: no trusted one), and until when.
type MainKept = (Option<String>, Option<f64>);

/// One engine's answer as it is kept: the answer, until when (None: as long as the file), and - where the file is
/// signed by someone other than [`OPENAI_SIGNER`] (seat nu-c) - that signer, so the answer is judged again against the
/// app package installed now on every look, without the file being read again.
#[derive(Clone)]
struct Kept {
    answer: Answer,
    until: Option<f64>,
    signer: Option<String>,
}

/// The module's state: the list one read made, how often it was forgotten, the signers by file, the package mains'
/// signers by file (seat nu-c) and the servers of our own.
#[derive(Default)]
struct State {
    listed: Option<(f64, Vec<Value>)>,
    forgotten: u64,
    official: Vec<(FileKey, Kept)>,
    mains: Vec<(FileKey, MainKept)>,
    own: Vec<(Value, Value)>,
}

static STATE: Mutex<State> = Mutex::new(State {
    listed: None,
    forgotten: 0,
    official: Vec::new(),
    mains: Vec::new(),
    own: Vec::new(),
});

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A fresh process's module state (for the harness and tests).
pub fn reset() {
    *state() = State::default();
    manifest::forget();
    reported::forget();
}

// ------------------------------------------------------------------------------------------------ the inventory
/// `inventory()`: every ChatGPT.exe and codex.exe running and every process of the Codex app's package family. One
/// list serves every caller for `INVENTORY_SECONDS`; `AdapterError("process_inventory_unavailable")` where the list
/// cannot be made.
pub fn inventory(system: &dyn System) -> Result<Vec<Value>> {
    let (listed, forgotten) = {
        let held = state();
        (held.listed.clone(), held.forgotten)
    };
    if let Some((at, rows)) = listed {
        let age = system.monotonic() - at;
        if (0.0..=INVENTORY_SECONDS).contains(&age) {
            return Ok(rows);
        }
    }
    let families = inventory_families();
    let families: Vec<&str> = families.iter().map(String::as_str).collect();
    let rows = match system.processes_named(&INVENTORY_NAMES, &families) {
        Ok(rows) => rows,
        Err(Error::Adapter(_) | Error::Os | Error::Python("ValueError")) => {
            return Err(Error::Adapter("process_inventory_unavailable"));
        }
        Err(other) => return Err(other),
    };
    let mut held = state();
    if forgotten == held.forgotten {
        held.listed = Some((system.monotonic(), rows.clone()));
    }
    Ok(rows)
}

/// `forget_inventory()`: the next `inventory` reads the processes afresh.
pub fn forget_inventory() {
    let mut held = state();
    held.listed = None;
    held.forgotten += 1;
    reported::forget();
}

/// `at_official_location(path)`: `%LOCALAPPDATA%\OpenAI\Codex\bin\<hex>\codex.exe`, both resolved first.
pub fn at_official_location(system: &dyn System, path: &str) -> bool {
    let Some(profile) = system.env("LOCALAPPDATA").filter(|each| !each.is_empty()) else {
        return false;
    };
    let bin = winpath::path_str(&winpath::join(&profile, car_config::names::APP_VENDOR_PATH));
    let (Some(local), Some(found)) = (system.resolve(&bin), system.resolve(path)) else {
        return false;
    };
    let text = points(&found);
    let Some(mut at) = refold::literal(&text, 0, &local) else {
        return false;
    };
    if text.get(at) != Some(&u32::from(b'\\')) {
        return false;
    }
    at += 1;
    let start = at;
    while text.get(at).is_some_and(|c| {
        char::from_u32(*c).is_some_and(|c| c.is_ascii_digit())
            || (u32::from(b'a')..=u32::from(b'f')).contains(&refold::simple_lower(*c))
    }) {
        at += 1;
    }
    at > start && refold::exactly(&text, at, car_config::names::APP_BIN_SUFFIX)
}

/// The modification time of a file as `st_mtime_ns` keys it (its FILETIME is as good a key).
fn stat(text: &str) -> Option<(bool, u64, u64)> {
    let found = std::fs::metadata(text).ok()?;
    Some((!found.is_dir(), found.len(), found.last_write_time()))
}

/// Whether a kept answer with this end still answers now (None: kept with the file).
fn fresh(system: &dyn System, until: Option<f64>) -> bool {
    match until {
        None => true,
        Some(until) => (0.0..=PASSING_SECONDS).contains(&(until - system.monotonic())),
    }
}

/// `official_engine(path)`: whether the codex.exe at `path` is an official Codex engine, and why.
///
/// The reference's rule - in the official folder (`official_location`), or a valid Authenticode signature chained to a
/// root this PC trusts whose signer is exactly [`OPENAI_SIGNER`] (`openai_signature`) - and, v0.6.27 beta (seat nu-c,
/// NU8), one more answer where the signer is someone else: official all the same when that signer is the signer of the
/// installed Codex app package's main ([`PACKAGE_SIGNER`], [`app_signed_by`]); `wrong_signer` otherwise, as the
/// reference says. The file is read once per (path, size, time); the package on every ask. Never raises.
pub fn official_engine(system: &dyn System, path: &str) -> Answer {
    if at_official_location(system, path) {
        return (true, "official_location".into());
    }
    let Some((regular, size, written)) = stat(path) else {
        return (false, "engine_unreadable".into());
    };
    if !regular {
        return (false, "engine_unreadable".into());
    }
    let key = (car_platform::paths::normcase(path), size, written);
    let known = state()
        .official
        .iter()
        .find(|(each, _)| *each == key)
        .map(|(_, kept)| kept.clone());
    if let Some(kept) = known.filter(|kept| fresh(system, kept.until)) {
        return match kept.signer {
            Some(identity) => judged(system, &identity),
            None => kept.answer,
        };
    }
    let (answer, signer): (Answer, Option<String>) = match system.signer(path) {
        Ok(name) if name == OPENAI_SIGNER => ((true, "openai_signature".into()), None),
        // An empty signer is no signer, whatever its chain reads.
        Ok(name) if name.is_empty() => ((false, "wrong_signer".into()), None),
        // Seat nufix (REVIEW-nu NUR-N2): compared on the signer's whole identity, never its common name alone.
        Ok(_) => match system.signer_identity(path) {
            Ok(identity) => (judged(system, &identity), Some(identity)),
            Err(_) => ((false, "wrong_signer".into()), None),
        },
        Err(Some(code)) => ((false, code.into()), None),
        Err(None) => ((false, "signature_unreadable".into()), None),
    };
    let until = PASSING
        .contains(&answer.1.as_str())
        .then(|| system.monotonic() + PASSING_SECONDS);
    let kept = Kept {
        answer: answer.clone(),
        until,
        signer,
    };
    let mut held = state();
    if held.official.len() >= 32 {
        held.official.clear();
    }
    if let Some(slot) = held.official.iter_mut().find(|(each, _)| *each == key) {
        slot.1 = kept;
    } else {
        held.official.push((key, kept));
    }
    answer
}

/// An engine whose signer is not [`OPENAI_SIGNER`], signed as `identity` says (`System::signer_identity`):
/// [`PACKAGE_SIGNER`] where the installed Codex app package's main is signed by the same, `wrong_signer` (the
/// reference's answer) otherwise.
fn judged(system: &dyn System, identity: &str) -> Answer {
    if app_signed_by(system, identity) {
        (true, PACKAGE_SIGNER.into())
    } else {
        (false, "wrong_signer".into())
    }
}

/// Seat nu-c (NU8), narrowed by seat nufix (REVIEW-nu NUR-N1, NUR-N2; DECISIONS.md "REVIEW-nu's findings"): whether
/// the Codex app's own package - a package of the app's family whose identity name is the app's ([`CODEX_APP_NAME`])
/// and that the Store installed (not a developer-mode registration, not sideloaded: `System::package_records`, the
/// installer's own filter) - has its main, the Store application (the folder as the package manager names
/// it, never an environment variable; the main as resolved still inside it, a file), carrying a valid, trusted
/// Authenticode signature whose signer is exactly `identity` - the whole subject and chain (`System::signer_identity`),
/// never an empty one. Read the package manifest and signatures offline, without a dialog or a write.
pub fn app_signed_by(system: &dyn System, identity: &str) -> bool {
    if identity.is_empty() {
        return false;
    }
    let Ok(records) = system.package_records(&codex_app_family()) else {
        return false;
    };
    records
        .iter()
        .filter(|each| each.from_store && each.name == CODEX_APP_NAME && !each.root.is_empty())
        .any(|each| {
            let Some(root) = system.resolve(&each.root) else {
                return false;
            };
            let main = manifest::entry(system, &root).or_else(|| {
                system.resolve(&winpath::path_str(&winpath::join(&each.root, PACKAGE_MAIN)))
            });
            main.is_some_and(|path| {
                inside(&path, &root)
                    && main_signer(system, &path).is_some_and(|signer| signer == identity)
            })
        })
}

/// The package identity name of the Codex app (its family is `<name>_<publisher id>`).
pub const CODEX_APP_NAME: &str = car_config::names::APP_ID;

/// Whether the resolved path `path` lies inside the resolved folder `folder` (case as Windows ignores it).
fn inside(path: &str, folder: &str) -> bool {
    let path = car_platform::paths::normcase(path);
    let folder = car_platform::paths::normcase(folder);
    let folder = folder.trim_end_matches('\\');
    !folder.is_empty()
        && path
            .strip_prefix(folder)
            .is_some_and(|rest| rest.starts_with('\\') && rest.len() > 1)
}

/// The signer of a package main, kept by its (path, size, time) as an engine's is: an answer that can change while
/// the file does not (`signature_unreadable`, `signature_untrusted`) a minute only. None where it is no file or carries
/// no signature this PC trusts.
fn main_signer(system: &dyn System, path: &str) -> Option<String> {
    let (regular, size, written) = stat(path)?;
    if !regular {
        return None;
    }
    let key = (car_platform::paths::normcase(path), size, written);
    let known = state()
        .mains
        .iter()
        .find(|(each, _)| *each == key)
        .map(|(_, kept)| kept.clone());
    if let Some((signer, _)) = known.filter(|(_, until)| fresh(system, *until)) {
        return signer;
    }
    let (signer, passing) = match system.signer_identity(path) {
        Ok(name) => (Some(name), false),
        Err(Some(code)) => (None, PASSING.contains(&code)),
        Err(None) => (None, true),
    };
    let until = passing.then(|| system.monotonic() + PASSING_SECONDS);
    let mut held = state();
    if held.mains.len() >= MAINS_KEPT {
        held.mains.clear();
    }
    if let Some(slot) = held.mains.iter_mut().find(|(each, _)| *each == key) {
        slot.1 = (signer.clone(), until);
    } else {
        held.mains.push((key, (signer.clone(), until)));
    }
    signer
}

// ------------------------------------------------------------------------------------------------ who holds what
fn field<'a>(row: &'a Value, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    match row {
        Value::Object(map) => map.get(key).unwrap_or(&NULL),
        _ => &NULL,
    }
}

/// `row[key]` of a dict: a KeyError where it is not there, a TypeError of anything else.
fn index<'a>(row: &'a Value, key: &str) -> Result<&'a Value> {
    match row {
        Value::Object(map) => map.get(key).ok_or(Error::Python("KeyError")),
        _ => Err(Error::Python("TypeError")),
    }
}

fn is_dict(value: &Value) -> bool {
    matches!(value, Value::Object(_))
}

fn path_text(row: &Value) -> Option<String> {
    match field(row, "path") {
        Value::Str(text) => Some(lossy(text)),
        _ => None,
    }
}

fn lossy(text: &Str) -> String {
    text.as_str().map_or_else(
        || String::from_utf8_lossy(text.as_bytes()).into_owned(),
        str::to_owned,
    )
}

/// `text.lower()` of a path, compared as Python compares two texts.
fn lower(text: &str) -> Vec<u32> {
    refold::lower_points(&points(text))
}

/// The newest generation of a database kind; `Err(true)` where the home is no folder, `Err(false)` for another OSError.
fn databases(codex_home: &str) -> std::result::Result<Vec<String>, bool> {
    let files = crate::paths::desktop_databases(&PolicyOs, codex_home)
        .map_err(|error| matches!(error.raw_os_error(), Some(2 | 3 | 267)))?;
    Ok(files.into_iter().filter_map(|file| file.newest).collect())
}

/// `_database_holders(codex_home)`: who holds the home's newest queue or state database open, this process left out.
pub fn database_holders(system: &dyn System, codex_home: Option<&str>) -> Result<Vec<Value>> {
    let ambiguous = Error::Adapter("desktop_server_missing_or_ambiguous");
    let Some(home) = codex_home else {
        return Err(ambiguous);
    };
    let listed = match databases(home) {
        Ok(found) => found,
        Err(true) => Vec::new(),
        Err(false) => return Err(ambiguous),
    };
    let holders = if listed.is_empty() {
        Vec::new()
    } else {
        match system.resource_users(&listed) {
            Ok(found) => found,
            Err(Error::Adapter(_) | Error::Os) => return Err(ambiguous),
            Err(other) => return Err(other),
        }
    };
    let own = Value::from(system.own_pid());
    Ok(holders
        .into_iter()
        .filter(|holder| is_dict(holder) && !pyval::eq(field(holder, "pid"), &own))
        .collect())
}

/// `_held(rows, holders)`: (row, holder) for each row a holder names by pid.
fn held<'a>(rows: &[&'a Value], holders: &'a [Value]) -> Vec<(&'a Value, &'a Value)> {
    let mut found = Vec::new();
    for row in rows {
        for holder in holders {
            if pyval::eq(field(holder, "pid"), field(row, "pid")) {
                found.push((*row, holder));
            }
        }
    }
    found
}

// ------------------------------------------------------------------------------------------------ the package
/// `_windows_apps()`: the folder Store apps are installed in.
pub fn windows_apps(system: &dyn System) -> String {
    let program_files = system
        .env("ProgramW6432")
        .filter(|each| !each.is_empty())
        .or_else(|| system.env("ProgramFiles"))
        .unwrap_or_else(|| "C:\\Program Files".into());
    winpath::path_str(&winpath::join(&program_files, "WindowsApps"))
}

/// The package folder's name after `<WindowsApps>\OpenAI.Codex_`, and what follows it: in the folder Store apps are
/// installed in, or (#75) in one Windows reports the Codex app's package in ([`reported_apps`]).
fn package_parts<'a>(system: &dyn System, text: &'a [u32]) -> Option<(&'a [u32], &'a [u32])> {
    let default = windows_apps(system);
    let at = refold::literal(
        text,
        0,
        &format!(
            car_config::product_text!(default_package),
            default = default
        ),
    )
    .or_else(|| reported::at(system, text, &default))?;
    let rest = &text[at..];
    let end = rest
        .iter()
        .position(|c| *c == u32::from(b'\\'))
        .unwrap_or(rest.len());
    Some((&rest[..end], &rest[end..]))
}

/// `[^\\]+__<publisher>`: a name that ends in the publisher, with something before it.
fn ends_with_publisher(segment: &[u32]) -> bool {
    let tail = format!("__{CODEX_APP_PUBLISHER}");
    let size = tail.chars().count();
    segment.len() > size && refold::exactly(segment, segment.len() - size, &tail)
}

/// `(\\[^\\]+)+`: the components after the package folder, each named, at least one.
fn components(rest: &[u32]) -> Option<Vec<&[u32]>> {
    let rest = rest.strip_prefix(&[u32::from(b'\\')])?;
    let parts: Vec<&[u32]> = refold::split(rest);
    parts.iter().all(|part| !part.is_empty()).then_some(parts)
}

/// `_package_app(path)`: a ChatGPT.exe of the Codex app's own Windows Store package.
pub fn package_app(system: &dyn System, path: &str) -> bool {
    let text = points(path);
    let Some((segment, rest)) = package_parts(system, &text) else {
        return false;
    };
    // `[0-9.]+_(x64|arm64)__<publisher>`
    let digits = segment
        .iter()
        .take_while(|c| **c == u32::from(b'.') || (0x30..=0x39).contains(*c))
        .count();
    if digits == 0 || segment.get(digits) != Some(&u32::from(b'_')) {
        return false;
    }
    let after = digits + 1;
    let tail = format!("__{CODEX_APP_PUBLISHER}");
    let arch = ["x64", "arm64"].iter().any(|word| {
        refold::literal(segment, after, word)
            .is_some_and(|end| refold::exactly(segment, end, &tail))
    });
    arch && refold::exactly(rest, 0, car_config::names::DESKTOP_SUFFIX)
}

/// `_package_file(path)`: a file anywhere in a folder of the Codex app's Windows Store package.
pub fn package_file(system: &dyn System, path: &str) -> bool {
    let text = points(path);
    if refold::split(&text)
        .iter()
        .any(|part| *part == points("..").as_slice())
    {
        return false;
    }
    let Some((segment, rest)) = package_parts(system, &text) else {
        return false;
    };
    ends_with_publisher(segment) && components(rest).is_some()
}

/// `_main_slot(path)`: a file directly in the package's `app` folder.
pub fn main_slot(system: &dyn System, path: &str) -> bool {
    if !package_file(system, path) {
        return false;
    }
    let text = points(path);
    let Some((segment, rest)) = package_parts(system, &text) else {
        return false;
    };
    ends_with_publisher(segment)
        && components(rest)
            .is_some_and(|parts| parts.len() == 2 && refold::exactly(parts[0], 0, "app"))
}

fn named_codex(path: &str) -> bool {
    lower(&crate::paths::name_of(path)) == points(car_config::names::APP_EXE)
}

/// `engine_row(row)`: a process of a file called codex.exe, whatever its case, but not where the app's main is.
pub fn engine_row(system: &dyn System, row: &Value) -> bool {
    match path_text(row) {
        Some(path) if is_dict(row) => named_codex(&path) && !manifest::named_main(system, &path),
        _ => false,
    }
}

/// `app_process(row)`: a process of the Codex app's own package - a main or a helper.
pub fn app_process(system: &dyn System, row: &Value) -> bool {
    let Some(path) = path_text(row).filter(|_| is_dict(row)) else {
        return false;
    };
    if named_codex(&path) && !manifest::named_main(system, &path) {
        return false;
    }
    let family = match field(row, "family") {
        Value::Str(text) => Some(lossy(text)),
        _ => None,
    };
    (family.is_some_and(|family| {
        refold::casefold_points(&points(&family))
            == refold::casefold_points(&points(&codex_app_family()))
    }) && package_file(system, &path))
        || (package_app(system, &path) && manifest::main(system, &path).is_none())
}

/// `_born(row)`: the creation time, `None` where it could not be read, `Untimed` where the row carries none.
enum Born<'a> {
    Untimed,
    Unread,
    At(&'a Value),
}

fn born(row: &Value) -> Born<'_> {
    let Value::Object(map) = row else {
        return Born::Untimed;
    };
    let Some(value) = map.get("created") else {
        return Born::Untimed;
    };
    match value {
        Value::Int(_) if pyval::greater(value, &Value::from(0)).unwrap_or(false) => Born::At(value),
        _ => Born::Unread,
    }
}

/// `_started(parent, child, to_main=)`: whether the process of `parent` can be the one that started `child`.
fn started(parent: &Value, child: &Value, to_main: bool) -> bool {
    match (born(parent), born(child)) {
        (Born::Untimed, _) | (_, Born::Untimed) => to_main,
        (Born::At(up), Born::At(down)) => pyval::less_or_equal(up, down).unwrap_or(false),
        _ => false,
    }
}

/// A dict keyed by Python's equality: the pids the rows list.
fn find<'a, T>(table: &'a [(Value, T)], key: &Value) -> Option<&'a T> {
    table
        .iter()
        .find(|(each, _)| pyval::eq(each, key))
        .map(|(_, item)| item)
}

/// `app_mains(rows)`: every row that may be the Windows Store app main.
pub fn app_mains<'a>(system: &dyn System, rows: &'a [Value]) -> Result<Vec<&'a Value>> {
    let apps: Vec<&Value> = rows.iter().filter(|row| app_process(system, row)).collect();
    let mut by_pid: Vec<(Value, Vec<&Value>)> = Vec::new();
    for row in &apps {
        let pid = index(row, "pid")?;
        pyval::hashable(pid).map_err(Error::Python)?;
        match by_pid.iter_mut().find(|(each, _)| pyval::eq(each, pid)) {
            Some((_, list)) => list.push(row),
            None => by_pid.push((pid.clone(), vec![row])),
        }
    }
    let mut mains = Vec::new();
    for row in apps {
        let path = path_text(row).unwrap_or_default();
        if manifest::resource(&path) {
            continue;
        }
        let parent = field(row, "parent");
        pyval::hashable(parent).map_err(Error::Python)?;
        let ups = find(&by_pid, parent).map(Vec::as_slice).unwrap_or(&[]);
        if !ups.iter().any(|up| started(up, row, true)) {
            mains.push(row);
        }
    }
    manifest::select(system, rows, &mut mains);
    desktop::roots(system, rows, mains)
}

/// `_app_main(rows)`: the one Windows Store app main. None, or several, fails closed.
pub fn app_main<'a>(system: &dyn System, rows: &'a [Value]) -> Result<&'a Value> {
    let mains = app_mains(system, rows)?;
    if mains.len() != 1 {
        return Err(Error::Adapter("desktop_main_missing_or_ambiguous"));
    }
    Ok(mains[0])
}

/// Only traverse app helpers and engines. Never jump a missing row, shell or recycled parent.
pub fn under_app(system: &dyn System, rows: &[Value], row: &Value, main: &Value) -> Result<bool> {
    if !is_dict(row) {
        return Ok(false);
    }
    let mut listed: Vec<(Value, Option<&Value>)> = Vec::new();
    for each in rows.iter().filter(|each| is_dict(each)) {
        let pid = field(each, "pid");
        pyval::hashable(pid).map_err(Error::Python)?;
        match listed.iter_mut().find(|(key, _)| pyval::eq(key, pid)) {
            Some(slot) => slot.1 = None,
            None => listed.push((pid.clone(), Some(each))),
        }
    }
    let (mut child, mut at) = (row, field(row, "parent").clone());
    let mut seen: Vec<Value> = Vec::new();
    loop {
        pyval::hashable(&at).map_err(Error::Python)?;
        if seen.iter().any(|each| pyval::eq(each, &at)) {
            return Ok(false);
        }
        seen.push(at.clone());
        let up = find(&listed, &at).copied().flatten();
        if pyval::eq(&at, main) {
            return Ok(match up {
                None => true,
                Some(up) => started(up, child, true),
            });
        }
        let Some(up) = up else {
            return Ok(false);
        };
        if matches!(main, Value::Null)
            || !(app_process(system, up) || (!matches!(at, Value::Null) && engine_row(system, up)))
            || !started(up, child, false)
        {
            return Ok(false);
        }
        child = up;
        at = field(up, "parent").clone();
    }
}

pub fn server_engines(system: &dyn System, rows: &[Value]) -> Result<Vec<String>> {
    paths_for_home(system, rows, None)
}

pub fn app_engines(system: &dyn System) -> Result<Vec<String>> {
    server_engines(system, &inventory(system)?)
}

/// How deep below a package's folder a codex.exe is looked for: `app\resources\codex.exe` is three names down (#58).
pub const PACKAGE_ENGINE_DEPTH: usize = 4;

/// Path, name, directory and file bits without following symbolic links.
fn listed(folder: &str) -> Option<Vec<(String, String, bool, bool)>> {
    use car_policy::settings::os::Os;
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).ok()? {
        // An error met while listing ends the listing; what was listed before it stays (the reference appends as it
        // iterates, then `continue`s past the OSError).
        let Ok(entry) = entry else {
            break;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        // `join_path_filenameW`: a separator is added unless the folder ends in one or in a drive's colon.
        let path = if folder.is_empty() || folder.ends_with(['\\', '/', ':']) {
            format!("{folder}{name}")
        } else {
            format!("{folder}\\{name}")
        };
        let attributes = entry.metadata().map_or(0, |facts| facts.file_attributes());
        let link = PolicyOs.is_symlink(std::path::Path::new(&path));
        let directory = attributes & 0x10 != 0;
        found.push((path, name, directory && !link, !directory && !link));
    }
    Some(found)
}

/// `package_engines()` (v0.6.26 final, live acceptance R2b): every file called codex.exe in the folders of the Codex
/// app's package installed for this account (`package_roots`), up to [`PACKAGE_ENGINE_DEPTH`] names below a folder,
/// that may be an engine (`engine_row`, `_main_place`) and is a file of the package's own folder in WindowsApps, as
/// written and as resolved (`_package_file`): whether or not the app runs. Only folder names are read; nothing is
/// opened, hashed or started. Nothing where the package manager cannot answer (AdapterError, OSError); any other
/// exception of it leaves, as the reference's would.
pub fn package_engines(system: &dyn System) -> Result<Vec<String>> {
    let roots = match system.package_roots(&codex_app_family()) {
        Ok(roots) => roots,
        Err(Error::Adapter(_) | Error::Os) => return Ok(Vec::new()),
        Err(other) => return Err(other),
    };
    let mut found = Vec::new();
    for root in roots {
        let mut level = vec![root];
        for _depth in 0..PACKAGE_ENGINE_DEPTH {
            let mut below = Vec::new();
            for folder in &level {
                let Some(entries) = listed(folder) else {
                    continue;
                };
                for (path, name, directory, file) in entries {
                    if directory {
                        below.push(path);
                    } else if name.to_lowercase() == car_config::names::APP_EXE && file {
                        found.push(path);
                    }
                }
            }
            level = below;
        }
    }
    let mut engines = Vec::new();
    for path in found {
        let Some(resolved) = system.resolve(&path) else {
            continue;
        };
        if [&path, &resolved].iter().all(|each| {
            package_file(system, each)
                && engine_row(system, &object(vec![("path", Value::from(each.as_str()))]))
                && !manifest::may_be_main(system, each)
        }) {
            engines.push(resolved);
        }
    }
    Ok(engines)
}

/// `engines_instead(rows, codex_exe)`: the codex.exe paths the app main runs where none of them is `codex_exe`.
pub fn engines_instead(
    system: &dyn System,
    rows: &[Value],
    codex_exe: &str,
) -> Result<Vec<String>> {
    engines_instead_for_home(system, rows, codex_exe, None)
}

pub(crate) fn engines_instead_for_home(
    system: &dyn System,
    rows: &[Value],
    codex_exe: &str,
    home: Option<&str>,
) -> Result<Vec<String>> {
    let served = match paths_for_home(system, rows, home) {
        Ok(served) => served,
        Err(Error::Adapter(_) | Error::Python("KeyError" | "TypeError")) => return Ok(Vec::new()),
        Err(other) => return Err(other),
    };
    let held = lower(codex_exe);
    Ok(if served.iter().any(|path| lower(path) == held) {
        Vec::new()
    } else {
        served
    })
}

/// `_extension_engine(path)`: a codex.exe of the VS Code extension's own - under `%USERPROFILE%\.vscode\extensions`
/// as written, or (v0.6.27, beside #75) as resolved: Windows names a process's image with junctions followed, so an
/// extensions folder that is a junction to another drive is named by its target. Nothing wider.
pub fn extension_engine(system: &dyn System, path: &str) -> bool {
    let Some(profile) = system.env("USERPROFILE").filter(|each| !each.is_empty()) else {
        return false;
    };
    let prefix = winpath::path_str(&winpath::join(
        &winpath::join(&profile, ".vscode"),
        "extensions",
    ));
    let text = points(path);
    reported::extension_under(&text, &prefix)
        || system
            .resolve(&prefix)
            .is_some_and(|resolved| reported::extension_under(&text, &resolved))
}

/// `app_running(rows)`: whether any process of the Codex app's package is among the rows.
pub fn app_running(system: &dyn System, rows: &[Value]) -> Result<bool> {
    match app_mains(system, rows) {
        Ok(mains) if !mains.is_empty() => return Ok(true),
        Ok(_) => {}
        Err(Error::Adapter(_)) => return Ok(true),
        Err(other) => return Err(other),
    }
    let default = windows_apps(system);
    let mut root = lower(&default);
    root.extend(points(car_config::names::APP_NT_PREFIX));
    let names = [
        points(car_config::names::DESKTOP_LOWER),
        points(car_config::names::APP_EXE),
    ];
    Ok(rows.iter().any(|row| {
        let Some(path) = path_text(row).filter(|_| is_dict(row)) else {
            return false;
        };
        // v0.6.27 (#75): or in a WindowsApps folder Windows reports the Codex app's package in.
        (lower(&path).starts_with(&root) || reported::under(system, &path, &default))
            && (names.contains(&lower(&crate::paths::name_of(&path)))
                || (app_process(system, row) && main_place(system, &path)))
    }))
}

/// `app_running_now()`: True, False, or None where the process list could not be read.
pub fn app_running_now(system: &dyn System) -> Option<bool> {
    inventory(system)
        .and_then(|rows| app_running(system, &rows))
        .ok()
}

// ------------------------------------------------------------------------------------------------ our own servers
/// `own_server(pid)`: count a process this one has just started and holds as an app server of our own.
pub fn own_server(system: &dyn System, pid: &Value) -> Result<Option<(Value, Value)>> {
    if !pyval::is_int(pid) || !pyval::greater(pid, &Value::from(0)).unwrap_or(false) {
        return Ok(None);
    }
    let held = match system.process_identity(pid) {
        Ok(held) => held,
        Err(Error::Adapter(_) | Error::Os | Error::Python("ValueError")) => return Ok(None),
        Err(other) => return Err(other),
    };
    let mark = (
        index(&held, "pid")?.clone(),
        index(&held, "created")?.clone(),
    );
    state().own.push(mark.clone());
    forget_inventory();
    Ok(Some(mark))
}

/// `own_server_gone(mark)`.
pub fn own_server_gone(mark: &(Value, Value)) {
    state()
        .own
        .retain(|each| !(pyval::eq(&each.0, &mark.0) && pyval::eq(&each.1, &mark.1)));
    forget_inventory();
}

/// `{mark[0] for mark in pairing._OWN}` read under `_OWN_LOCK`: the pids of the app servers this process holds, each
/// once, in the order they were counted - what a caller that counts the engines running leaves out as its own.
pub fn own_pids() -> Vec<Value> {
    let held = state();
    let mut pids: Vec<Value> = Vec::new();
    for (pid, _) in &held.own {
        if !pids.iter().any(|each| pyval::eq(each, pid)) {
            pids.push(pid.clone());
        }
    }
    pids
}

/// `own_holder(user)`: the same pid AND creation time as at our spawn.
pub fn own_holder(user: &Value) -> Result<bool> {
    if !is_dict(user) {
        return Ok(false);
    }
    let (pid, created) = (field(user, "pid"), field(user, "created"));
    pyval::hashable(pid).map_err(Error::Python)?;
    pyval::hashable(created).map_err(Error::Python)?;
    Ok(state()
        .own
        .iter()
        .any(|each| pyval::eq(&each.0, pid) && pyval::eq(&each.1, created)))
}

/// `session_kind(rows, user, codex_exe)`: whether the one holder `user` of a writer lock is another Codex session.
pub fn session_kind(
    system: &dyn System,
    rows: Option<&[Value]>,
    user: &Value,
    codex_exe: &str,
) -> Result<bool> {
    let Some(rows) = rows.filter(|_| is_dict(user)) else {
        return Ok(false);
    };
    let found: Vec<&Value> = rows
        .iter()
        .filter(|row| engine_row(system, row) && pyval::eq(field(row, "pid"), field(user, "pid")))
        .collect();
    if found.len() != 1 || pyval::eq(field(found[0], "parent"), &Value::from(system.own_pid())) {
        return Ok(false);
    }
    let row = found[0];
    let main = match app_main(system, rows).and_then(|main| index(main, "pid").cloned()) {
        Ok(pid) => pid,
        Err(Error::Adapter(_) | Error::Python("KeyError" | "TypeError")) => Value::Null,
        Err(other) => return Err(other),
    };
    let path = path_text(row).unwrap_or_default();
    let configured = lower(&path) == lower(codex_exe) && !under_app(system, rows, row, &main)?;
    if !(configured
        || extension_engine(system, &path)
        || agent_host_version(system, &path).is_some())
    {
        return Ok(false);
    }
    let held = match system.process_identity(index(row, "pid")?) {
        Ok(held) => held,
        Err(Error::Adapter(_) | Error::Os) => return Ok(false),
        Err(other) => return Err(other),
    };
    let same_path = match index(&held, "path")? {
        Value::Str(text) => text.code_points().collect::<Vec<u32>>() == lower(&path),
        _ => false,
    };
    Ok(same_path && pyval::eq(index(&held, "created")?, field(user, "created")))
}

/// A row as the inventory lists it (for tests and the harness).
pub fn row(pid: i64, parent: i64, path: &str, created: Option<i64>, family: Option<&str>) -> Value {
    object(vec![
        ("pid", Value::from(pid)),
        ("parent", Value::from(parent)),
        ("path", Value::from(path)),
        ("created", created.map_or(Value::Null, Value::from)),
        ("family", family.map_or(Value::Null, Value::from)),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_pids_are_the_marks_pids_each_once_and_none_when_none_is_held() {
        // The marks are set and taken back directly: own_server and own_server_gone also forget the inventory, which
        // another test of this crate may be reading at the same time.
        let before = std::mem::take(&mut state().own);
        assert!(own_pids().is_empty());
        state().own = vec![
            (Value::from(41), Value::from(1.5)),
            (Value::from(7), Value::from(2.5)),
            (Value::from(41), Value::from(3.5)),
        ];
        let pids = own_pids();
        state().own = before;
        assert_eq!(pids, vec![Value::from(41), Value::from(7)]);
    }
}
