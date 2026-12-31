//! A repair may outlive the Dashboard that launched it.
use super::{CliError, Machine};
use car_platform::sync::KeptMutex;

pub(super) struct Guard(KeptMutex);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.give()
    }
}

pub(super) fn enter(machine: &Machine) -> Result<Option<Guard>, CliError> {
    if machine.env(car_config::names::ENV_SETUP_REPAIR).as_deref() != Some("1") {
        return Ok(None);
    }
    hold(car_platform::names::INSTALL_LOCK)
        .map(Some)
        .map_err(|_| CliError(super::words(machine, "setup_incomplete")))
}

fn hold(name: &str) -> Result<Guard, car_platform::sync::Busy> {
    let gate = KeptMutex::new(name);
    // The caller releases its preflight lock as soon as CreateProcess returns.
    // A child scheduled first must still acquire the lock before doing any work.
    for _ in 0..100 {
        if gate.take().is_ok() {
            return Ok(Guard(gate));
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    gate.take()?;
    Ok(Guard(gate))
}

#[cfg(test)]
#[test]
fn hunt_the_child_owns_repair_even_when_the_caller_is_gone() {
    let name = format!("car-repair-test-{}", std::process::id());
    let parent = KeptMutex::new(&name);
    parent.take().unwrap();
    parent.give();
    drop(parent);
    let child = hold(&name).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| assert!(KeptMutex::new(&name).take().is_err()));
    });
    drop(child);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let next = KeptMutex::new(&name);
            next.take().unwrap();
            next.give();
        });
    });
}

pub(super) fn startup_enabled(machine: &Machine, home: &str) -> bool {
    machine
        .paths(Some(home))
        .map(|paths| machine.control(paths).startup_enabled())
        .unwrap_or(false)
}

use car_config::Paths;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn plain(paths: &Paths, file: &Path) -> Result<bool, CliError> {
    let text = file.to_string_lossy();
    match fs::symlink_metadata(file) {
        Ok(m) => Ok(m.is_file() && !paths.is_name_surrogate(&text) && paths.confined(&text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(CliError(e.to_string())),
    }
}

fn removal(paths: &Paths) -> Result<Option<(PathBuf, Option<PathBuf>)>, CliError> {
    let root = Path::new(&paths.home);
    let note = root.join(car_config::names::REMOVING);
    if !plain(paths, &note)? {
        return Ok(None);
    }
    let sign = root.join("config/sign-in-left.txt");
    let saved = !paths.is_name_surrogate(&paths.state_dir) && plain(paths, &sign)?;
    Ok(Some((note, saved.then_some(sign))))
}

fn word(path: &Path) -> Result<String, CliError> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(65).read_to_end(&mut bytes))
        .map_err(|e| CliError(e.to_string()))?;
    Ok(if bytes.len() > 64 {
        String::new()
    } else {
        String::from_utf8_lossy(&bytes).trim().to_owned()
    })
}

pub(super) fn restore_sign_in(paths: &Paths) -> Result<bool, CliError> {
    let Some((note, Some(sign))) = removal(paths)? else {
        return Ok(false);
    };
    Ok(word(&note)? != "purge" && word(&sign)? == "on")
}

/// Recheck both files after restoring Run. A held removal note must leave the answer available for retry.
pub(super) fn retire_removal(paths: &Paths) -> Result<(), CliError> {
    if let Some((note, sign)) = removal(paths)? {
        fs::remove_file(note).map_err(|e| CliError(e.to_string()))?;
        if let Some(sign) = sign {
            fs::remove_file(sign).map_err(|e| CliError(e.to_string()))?;
        }
    }
    Ok(())
}
