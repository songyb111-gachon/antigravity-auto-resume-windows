//! What an uninstall reads and leaves in the installation's `config` folder, beside car-config's own list of files.

use std::io::Write;
use std::path::Path;

use crate::cli::{CliError, Io};
use car_config::{Paths, Which};
use car_control::host::Host;

/// The installed edition's word and Windows line ending. A retry with only
/// an archive or a partially removed tree must leave that word alone.
pub fn note_edition_left(paths: &Paths, io: &mut Io, pid: u32, edition: &str) {
    let target = &paths.edition_left_file;
    if !paths.owns(&paths.state_dir) || car_config::paths::is_link(target) {
        return;
    }
    if !paths.confined(&paths.state_dir) {
        return;
    }
    let temporary = paths
        .path(Which::StateDir)
        .join(format!("edition-left.{pid}.tmp"));
    let written = std::fs::write(&temporary, format!("{edition}\r\n"))
        .and_then(|_| std::fs::rename(&temporary, Path::new(target)));
    if written.is_err() {
        io.say("warning: could not note which edition was uninstalled; reinstalling it starts its features off");
        let _ = std::fs::remove_file(&temporary);
    }
}

/// `_forget_edition_left(paths)`.
pub fn forget_edition_left(paths: &Paths) {
    let target = &paths.edition_left_file;
    if Path::new(target).is_file() && !car_config::paths::is_link(target) && paths.confined(target)
    {
        let _ = std::fs::remove_file(target);
    }
}

/// The state on its way back after another version could not be installed (scripts/bootstrap.ps1
/// `Restore-AfterFailedPick`): the whole recovery history, and left there where a restart ended that. A purge takes it
/// with the state itself (REV-INST-7).
const RESTORING: &str = car_config::names::DB_RESTORING;
/// The start at sign-in as the uninstall found it: install.ps1 `Save-SignInLeft`, src/gui/InstallerFlow.cs `SignInLeftAt`.
const SIGN_IN_LEFT: &str = car_config::names::SIGN_IN_LEFT;

fn in_state_dir(paths: &Paths, name: &str) -> String {
    Path::new(&paths.state_dir)
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// A person's requests to read usage (car-store's `schedule.rs`): one file each, gone once it is answered.
const USAGE_CHECKS: &str = "usage-checks";

/// Only a writer's exact stem between this prefix and suffix.
fn named(name: &str, prefix: &str, suffix: &str, allowed: impl Fn(&str) -> bool) -> bool {
    name.strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(suffix))
        .is_some_and(|part| !part.is_empty() && allowed(part))
}

fn interruption_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn pid(s: &str) -> bool {
    !s.starts_with('0') && s.bytes().all(|b| b.is_ascii_digit()) && s.parse::<u32>().is_ok()
}

// The pid and timestamp, with an optional sequence number.
fn temporary(name: &str) -> bool {
    let Some(part) = name.strip_suffix(".tmp") else {
        return false;
    };
    let mut parts = part.split('-');
    let number = |s: &str| {
        (s == "0" || !s.starts_with('0'))
            && s.bytes().all(|b| b.is_ascii_digit())
            && s.parse::<u64>().is_ok()
    };
    parts.next().is_some_and(pid)
        && parts.next().is_some_and(number)
        && parts.next().is_none_or(number)
        && parts.next().is_none()
}

/// What v0.6.29 writes beside the state, and what a watcher that was ended leaves of it: the receipts of answered
/// requests, which folder the default home was, a state being made, SQLite's journal over the state and the receipts,
/// and the ticket of words that were being sent.
fn beside_the_state(name: &str) -> bool {
    matches!(
        name,
        car_config::names::USAGE_ANSWERS
            | "usage-answers.sqlite-journal"
            | "usage-answers.sqlite-wal"
            | "usage-answers.sqlite-shm"
            | car_config::names::DEFAULT_HOME
            | car_config::names::HOMES_LOST
            | ".state-new.lock"
    ) || named(name, "default-home.", ".tmp", pid)
        || named(name, "homes-lost.", ".tmp", pid)
        || named(name, ".state-", "", temporary)
        || named(name, ".state-", "-journal", temporary)
        || named(name, "state.sqlite-mj", "", |s| {
            s.bytes().all(|b| b.is_ascii_hexdigit())
        })
        || named(name, "once-words-", ".spent", interruption_id)
}

/// A request of a person's, its lock, and one that was being written.
fn a_request(name: &str) -> bool {
    let key = name.strip_suffix(".lock").unwrap_or(name);
    interruption_id(key) || key == "early" || temporary(name)
}

/// The launcher and start-with-Codex write these beside the rotating logs.
/// The caller checks each file again and takes the directory marker last.
pub fn startup_logs(paths: &Paths) -> Vec<String> {
    if !paths.owns(&paths.logs_dir) {
        return Vec::new();
    }
    [
        car_config::names::LAUNCHER_LOG,
        car_config::names::START_LOG,
        car_config::names::UNSUPERVISED,
    ]
    .map(|name| {
        Path::new(&paths.logs_dir)
            .join(name)
            .to_string_lossy()
            .into_owned()
    })
    .into()
}

/// The folders a purge lets go of once they are empty, before the state's own: the accounts' and the requests'.
pub fn purged_dirs(paths: &Paths) -> Vec<String> {
    let mut found = paths.owned_account_dirs();
    found.extend(usage_checks(paths));
    found
}

/// The folder of the usage requests, where a purge may take it.
fn usage_checks(paths: &Paths) -> Option<String> {
    let folder = in_state_dir(paths, USAGE_CHECKS);
    (paths.owns(&paths.state_dir)
        && !car_config::paths::is_link(&folder)
        && Path::new(&folder).is_dir())
    .then_some(folder)
}

/// The files a purge removes besides `owned_state_files()`, under the same proof: the caller removes plain files alone.
pub fn also_owned(paths: &Paths) -> Vec<String> {
    if !paths.owns(&paths.state_dir) {
        return Vec::new();
    }
    let mut found = vec![in_state_dir(paths, RESTORING)];
    let mut take = |folder: &str, ours: &dyn Fn(&str) -> bool| {
        let listed = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut names: Vec<String> = listed
            .filter(|entry| entry.file_name().to_str().is_some_and(ours))
            .map(|entry| entry.path().to_string_lossy().into_owned())
            .collect();
        names.sort();
        found.extend(names);
    };
    take(&paths.state_dir, &beside_the_state);
    if let Some(folder) = usage_checks(paths) {
        take(&folder, &a_request);
    }
    found
}

/// Save-SignInLeft cannot run if the machine restarts before control returns to setup.
/// An absent Run value on a retry must never overwrite an earlier `on` (REV-INST-10).
fn note_sign_in(paths: &Paths, on: bool) {
    let path = in_state_dir(paths, SIGN_IN_LEFT);
    if !paths.owns(&paths.state_dir)
        || car_config::paths::is_link(&path)
        || !paths.confined(&paths.state_dir)
    {
        return;
    }
    let opened = if on {
        std::fs::File::create(&path)
    } else {
        std::fs::File::create_new(&path)
    };
    let _ = opened.and_then(|mut file| {
        file.write_all(if on { b"on\r\n" } else { b"off\r\n" })?;
        file.sync_all()
    });
}

/// Record the removal before Run or the data goes. Only once this is durable
/// can it supersede the record of an earlier, interrupted installation.
fn note_removal(paths: &Paths, keep_state: bool) -> Result<(), CliError> {
    if paths.owns_home() != Ok(true) {
        return Ok(());
    }
    let root = Path::new(&paths.home);
    let note = root.join(car_config::names::REMOVING);
    let failed = |error: std::io::Error| CliError(error.to_string());
    let there = paths.plain(&note.to_string_lossy());
    // A purge says so over the note of an earlier removal that kept the data and did not finish: a later installation
    // reads there whether what is left was to go.
    if !there || !keep_state {
        let mut file = if there {
            std::fs::File::options().write(true).open(&note)
        } else {
            std::fs::File::create_new(&note)
        }
        .map_err(failed)?;
        let text = if keep_state {
            concat!(
                "An uninstall of ",
                car_config::product_text!(name),
                " is under way here.\r\n"
            )
        } else {
            "purge\r\n"
        };
        file.write_all(text.as_bytes()).map_err(failed)?;
        file.set_len(text.len() as u64).map_err(failed)?;
        file.sync_all().map_err(failed)?;
    }
    let pending = root.join(car_config::names::INSTALLING);
    if paths.plain(&pending.to_string_lossy()) {
        std::fs::remove_file(pending).map_err(failed)?;
    }
    Ok(())
}

/// The installer keeps the Add or remove programs entry until the last step. Only that
/// uninstall needs the root note. A plain CLI uninstall does not remove the app tree.
pub(crate) fn remove_startup(
    host: &dyn Host,
    paths: &Paths,
    keep_state: bool,
    keep_entry: bool,
    io: &mut Io,
    removed: &mut Vec<String>,
) -> Result<Option<String>, CliError> {
    if keep_entry {
        note_removal(paths, keep_state)?;
    }
    let value = match host.startup_read() {
        Ok(value) => value,
        Err(raised) => {
            io.say(&format!("warning: {}", raised.message));
            return Ok(None);
        }
    };
    if value
        .as_ref()
        .is_some_and(|value| !car_platform::startup::run_belongs_to(value, &paths.home))
    {
        return Ok(value);
    }
    if keep_state && (value.is_some() || keep_entry) {
        note_sign_in(paths, value.is_some());
    }
    if value.is_some()
        && host
            .startup_uninstall()
            .map_err(|raised| CliError(raised.message))?
    {
        removed.push("login autostart value".to_owned());
    }
    Ok(None)
}

/// The archive may be the opposite edition. Once app/src is gone there is
/// no installed edition to report: keep the last uninstall's note.
pub(crate) fn removed_edition(
    machine: &crate::cli::Machine,
    paths: &Paths,
    keep_entry: bool,
) -> Option<car_policy::plug::Edition> {
    if !keep_entry {
        return Some(crate::cli::edition_running(machine));
    }
    let src = Path::new(&paths.home).join("app/src");
    src.join(car_config::names::PACKAGE)
        .is_dir()
        .then(|| car_policy::plug::edition::name(&src))
}

/// The pick record survives both failed entry removal and a cut during rollback.
/// Only the exact installation named there can take back its script and watcher state.
pub(crate) fn restore_uninstaller(home: &Path, version: &str) -> bool {
    use car_machine::json::{Value, from_str};
    let record = home.join(car_config::names::PICK_RECORD);
    if version.is_empty()
        || version == "unknown"
        || car_platform::links::is_name_surrogate(home)
        || car_platform::links::is_name_surrogate(&record)
        || !std::fs::symlink_metadata(&record).is_ok_and(|m| m.is_file() && m.len() <= 1_048_576)
    {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(record) else {
        return false;
    };
    let Ok(Value::Object(pick)) = &from_str(&text) else {
        return false;
    };
    let Some(Value::Bool(stopped)) = pick.get("stopped") else {
        return false;
    };
    if pick.get("installed") != Some(&Value::from(version))
        || !matches!(pick.get("before"), Some(Value::Array(_)))
    {
        return false;
    }
    restore_kept(home);
    *stopped
}

fn restore_kept(home: &Path) {
    let kept = car_platform::addremove::kept_script(home);
    let copy = home.join(car_config::names::PICK_UNINSTALLER);
    let Some(folder) = kept.parent() else { return };
    if [folder, &copy]
        .iter()
        .any(|path| car_config::paths::is_link(&path.to_string_lossy()))
        || kept.exists()
        || !copy.is_file()
    {
        return;
    }
    if !folder.exists() && std::fs::create_dir(folder).is_err() {
        return;
    }
    if let Ok(bytes) = std::fs::read(copy)
        && let Ok(mut file) = std::fs::File::create_new(&kept)
        && file.write_all(&bytes).is_err()
    {
        drop(file);
        let _ = std::fs::remove_file(kept);
    }
}

/// Everything v0.6.29 writes beside the state goes with a purge, and nothing that is not its own.
#[test]
fn a_purge_names_the_receipts_the_tickets_and_the_requests() {
    let id = "a1".repeat(32);
    for name in [
        "usage-answers.sqlite",
        "usage-answers.sqlite-journal",
        "default-home.txt",
        "homes-lost.txt",
        "default-home.4242.tmp",
        "homes-lost.4242.tmp",
        ".state-new.lock",
        ".state-4242-4745-0.tmp",
        ".state-4242-4745-0.tmp-journal",
        "state.sqlite-mj0A1B2C3D9FF",
        &format!("once-words-{id}.spent"),
    ] {
        assert!(beside_the_state(name), "{name}");
    }
    for name in [
        "usage-answers.sqlite.bak",
        "default-home.md",
        "default-home.mine.tmp",
        ".state-mine.tmp",
        "once-words-mine.spent",
        "once-words-cafe.spent",
        "homes-lost.0.tmp",
        "homes-lost.4294967296.tmp",
        "default-home.001.tmp",
        ".state-1.tmp",
        "state.sqlite-mine",
    ] {
        assert!(!beside_the_state(name), "{name}");
    }
    let lock = format!("{id}.lock");
    for name in [&id, lock.as_str(), "early", "4242-4745-0.tmp"] {
        assert!(a_request(name), "{name}");
    }
    for name in [
        "notes",
        "notes.lock",
        "notes.tmp",
        ".tmp",
        "cafe",
        "cafe.lock",
        "1.tmp",
    ] {
        assert!(!a_request(name), "{name}");
    }
}

pub(crate) fn remove_links(
    outside: &dyn crate::seam::Outside,
    home: &str,
    start_menu: bool,
    io: &mut Io,
    removed: &mut Vec<String>,
) -> Result<(), CliError> {
    use crate::seam::ShortcutFailure;
    let retry = |io: &mut Io, reason: String| {
        io.say("The installed runtime was kept so this uninstall can be retried.");
        CliError(reason)
    };
    if start_menu
        && outside
            .shortcut_uninstall()
            .map_err(|e| retry(io, e.to_string()))?
    {
        removed.push("start menu entry".to_owned());
    }
    match outside.desktop_uninstall(home) {
        Ok(true) => removed.push("desktop shortcut".to_owned()),
        Ok(false) => {}
        Err(ShortcutFailure::Failed(text))
            if text == car_platform::shortcut::DESKTOP_DELETE_FAILED =>
        {
            return Err(retry(io, text));
        }
        Err(ShortcutFailure::Taken(text) | ShortcutFailure::Failed(text)) => {
            io.say(&format!("warning: {text}"))
        }
    }
    Ok(())
}

/// An archive purge takes the root proof last. Keep the original directory
/// marker beside personal files and beside files still held for a retry.
pub fn remove_data(
    paths: &Paths,
    targets: &[String],
    owned: &[String],
    purge: bool,
    io: &mut Io,
    removed: &mut Vec<String>,
) -> bool {
    use car_config::paths::OWNER_MARKER;
    let keep_proof = |dir: &Path| {
        purge && (dir == Path::new(&paths.state_dir) || dir == Path::new(&paths.logs_dir))
    };
    let mut remove = |path: &str| {
        if paths.plain(path) {
            match std::fs::remove_file(path) {
                Ok(()) => removed.push(path.to_owned()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => {
                    io.say(&format!("warning: could not delete {path}"));
                    return false;
                }
            }
        }
        true
    };
    let mut complete = true;
    for path in targets {
        let file = Path::new(path);
        if file.ends_with(OWNER_MARKER) && (!complete || file.parent().is_some_and(keep_proof)) {
            continue;
        }
        complete &= remove(path);
    }
    // Child directories are listed before their parents.
    for directory in owned {
        let dir = Path::new(directory);
        if complete && keep_proof(dir) && paths.confined(directory) {
            let marker = dir.join(OWNER_MARKER);
            if std::fs::read_dir(dir)
                .is_ok_and(|mut entries| entries.all(|e| e.is_ok_and(|item| item.path() == marker)))
            {
                complete &= remove(&marker.to_string_lossy());
            }
        }
        let _ = std::fs::remove_dir(directory);
    }
    complete
}
