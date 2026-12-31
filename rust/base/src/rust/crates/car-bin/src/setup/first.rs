//! A first archive installation can be a reinstall over kept recovery settings.
use super::CliError;
use std::{fs, path::Path};

const RECORD: &str = car_config::names::INSTALLING;

pub(super) struct First {
    pub fresh: bool,
}

pub(super) fn read(home: &str) -> Result<Option<First>, CliError> {
    let root = Path::new(home);
    if !root
        .join(car_config::names::APP_DIR)
        .join(RECORD)
        .try_exists()
        .map_err(|e| CliError(e.to_string()))?
    {
        return Ok(None);
    }
    // A tag left after the root record was retired carries no choices of its own.
    let record = match fs::read_to_string(root.join(RECORD)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(CliError(e.to_string())),
    };
    let mut fields = record.split(' ');
    if !matches!(fields.next(), Some("first" | "first-advanced")) {
        return Ok(None);
    }
    // Records from earlier builds don't say. An existing database wins in that case.
    let watch = fields.next().unwrap_or_default();
    let fresh = watch.ends_with("-new")
        || (matches!(watch, "running" | "stopped") && marked_new(root))
        || !root
            .join("config/state.sqlite")
            .try_exists()
            .map_err(|e| CliError(e.to_string()))?;
    Ok(Some(First { fresh }))
}

// A choice can outlive a record replaced by an older installer. Only the
// publication it names can authorize enabling a database that already exists.
fn marked_new(root: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    let path = root.join(format!("{RECORD}.choice"));
    let Ok(record) = fs::metadata(root.join(RECORD)) else {
        return false;
    };
    fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 32)
        && !car_config::paths::is_link(&path.to_string_lossy())
        && fs::read_to_string(path)
            .is_ok_and(|line| line == format!("new {}", record.last_write_time()))
}

/// An earlier first setup may have registered Run before it could commit.
/// Even --replace-existing does not give an off answer another home's value.
pub(super) fn clear_startup(machine: &super::Machine, home: &str) -> Result<(), CliError> {
    let host = &machine.host;
    if host
        .startup_read()
        .map_err(|e| CliError(e.message))?
        .is_some_and(|value| car_platform::startup::belongs_to(&value, home))
    {
        host.startup_uninstall().map_err(|e| CliError(e.message))?;
    }
    Ok(())
}

/// Publish the new edition before the watcher can run. The archive still owns the
/// install lock and will retire this record after checking the replacement.
pub(super) fn commit(
    home: &str,
    edition: &str,
    version: &str,
    startup: bool,
    running: bool,
) -> Result<(), CliError> {
    use std::io::Write;
    let root = Path::new(home);
    let temp = root.join(format!("{RECORD}.writing"));
    // A cut before rename may have left this one staging file behind. Never open it for writing.
    if fs::symlink_metadata(&temp).is_ok_and(|m| m.is_file())
        && !car_config::paths::is_link(&temp.to_string_lossy())
    {
        fs::remove_file(&temp).map_err(|e| CliError(e.to_string()))?;
    }
    let mut file = fs::File::create_new(&temp).map_err(|e| CliError(e.to_string()))?;
    let save = || -> std::io::Result<()> {
        let sign_in = if startup { "on" } else { "off" };
        let watcher = if running { "running" } else { "stopped" };
        write!(file, "{edition} {watcher} {sign_in} {version}")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, root.join(RECORD))
    };
    save()
        .inspect(|_| {
            let _ = fs::remove_file(root.join(format!("{RECORD}.choice")));
        })
        .inspect_err(|_| {
            let _ = fs::remove_file(&temp);
        })
        .map_err(|error| CliError(error.to_string()))
}
