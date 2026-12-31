//! `claim-home`: whether a folder may become this product's home, and the marker that says it did.
//!
//! The answer is what lets install.ps1 move, replace and delete by name inside the folder: a claimed home's `app` is
//! moved aside, its `runtimes` removed whole. So a name counts as Windows compares it - `App` is the folder `app`
//! opens, and every name the installer writes over or deletes counts, not only the four v0.6.26 asked for. A folder that
//! cannot be read is not an empty one. (REV-INST-1, a deliberate difference from v0.6.26.)

use std::io::{ErrorKind, Read};
use std::os::windows::fs::MetadataExt;
use std::path::Path;

use crate::cli::{CliError, Io, Machine};

use super::{
    EXIT_ERROR, EXIT_OK, ICON_NAME, LAUNCHER_NAME, RUNTIME_CONFIG, recursion, runtime_home,
};

pub(super) fn before_launcher(machine: &Machine, home: &str) -> Result<(), CliError> {
    let paths = machine.paths(Some(home)).map_err(CliError)?;
    if !paths.claim_home()
        || [ICON_NAME, RUNTIME_CONFIG]
            .iter()
            .any(|name| paths.is_name_surrogate(&Path::new(home).join(name).to_string_lossy()))
    {
        return Err(CliError(super::words(machine, "setup_incomplete")));
    }
    Ok(())
}

/// Compare resolved locations so redirected profile folders count too.
pub(super) fn location(
    home: String,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<String, CliError> {
    let profile = env("USERPROFILE")
        .filter(|s| !s.is_empty())
        .map(|s| Path::new(&s).join("AppData").to_string_lossy().into_owned());
    for folder in [profile, env("LOCALAPPDATA"), env("APPDATA")]
        .into_iter()
        .flatten()
    {
        if !folder.is_empty() && car_platform::startup::inside(&home, &folder) {
            // This limit is for a new location. An older installation
            // still needs verify-home, repair and its uninstaller.
            let os = car_config::Os::here(false, std::sync::Arc::new(car_control::host::Probe));
            if car_config::Paths::new(Some(&home), "", env, os).and_then(|paths| paths.owns_home())
                != Ok(true)
            {
                return Err(CliError(super::NO_HOME.to_owned()));
            }
            break;
        }
    }
    Ok(home)
}

/// What an installation has at the top of its home, and the installer moves, writes over or deletes there.
pub const OCCUPIED_NAMES: &[&str] = &[
    "app",
    "runtime",
    "config",
    "logs",
    "runtimes",
    "uninstall",
    "accounts",
    car_config::names::SETTINGS,
    ICON_NAME,
    LAUNCHER_NAME,
    RUNTIME_CONFIG,
];

/// Whether `name`, in a folder nobody has claimed, is one an installation would take for its own. Windows drops the dots
/// and spaces at a name's end when it opens it, so `app. ` (which only a `\\?\` path can make) is taken for `app`.
fn occupies(name: &str) -> bool {
    let name = name.trim_end_matches(['.', ' ']);
    OCCUPIED_NAMES
        .iter()
        .any(|each| each.eq_ignore_ascii_case(name))
        || name.to_ascii_lowercase().contains(".old-")
}

fn ordinary(path: &Path, directory: bool) -> bool {
    // FILE_ATTRIBUTE_REPARSE_POINT also excludes junctions.
    std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.is_dir() == directory && m.file_attributes() & 0x400 == 0)
}

// Both installer generations identify themselves on the second line.
// Read only the header, never execute a script to find out whose it is.
fn our_script(path: &Path) -> bool {
    if !ordinary(path, false) {
        return false;
    }
    // A power cut can leave the temporary copy without even its first byte.
    if path
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("install.ps1.writing"))
    {
        return true;
    }
    let mut header = [0; 256];
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    let Ok(n) = file.read(&mut header) else {
        return false;
    };
    let text = String::from_utf8_lossy(&header[..n]);
    let mut lines = text.trim_start_matches('\u{feff}').lines();
    lines.next() == Some("<#")
        && lines.next().is_some_and(|line| {
            line == concat!(
                "    Installer for ",
                car_config::product_text!(marketplace),
                "."
            ) || line
                == concat!(
                    "    Installer for ",
                    car_config::product_text!(marketplace),
                    ", from v0.6.27: the Rust payload (PLAN 6.1)."
                )
        })
}

/// Whether `folder` is the `uninstall` folder an uninstall of ours could not take with it: the kept script and nothing
/// else, or nothing. It must not refuse the next installation, whose proof of ownership that uninstall did remove.
fn left_uninstaller(folder: &Path) -> bool {
    folder
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("uninstall"))
        && ordinary(folder, true)
        && std::fs::read_dir(folder).is_ok_and(|entries| {
            entries.into_iter().all(|entry| {
                entry.is_ok_and(|entry| {
                    let name = entry.file_name();
                    (name.eq_ignore_ascii_case("install.ps1")
                        || name.eq_ignore_ascii_case("install.ps1.writing"))
                        && our_script(&entry.path())
                })
            })
        })
}

/// The names in `home` an installation would write over, or `None` where the folder cannot be read whole.
fn occupied(home: &Path) -> Option<Vec<String>> {
    let entries = match std::fs::read_dir(home) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let mut found = Vec::new();
    for entry in entries {
        let name = entry.ok()?.file_name().to_string_lossy().into_owned();
        if occupies(&name) && !left_uninstaller(&home.join(&name)) {
            let folder = home.join(&name);
            if name.eq_ignore_ascii_case("uninstall")
                && ordinary(&folder, true)
                && let Some(script) = ["install.ps1", "install.ps1.writing"]
                    .iter()
                    .find(|script| {
                        folder.join(script).exists() && !our_script(&folder.join(script))
                    })
            {
                found.push(format!(r"{name}\{script}"));
            } else {
                found.push(name);
            }
        }
    }
    found.sort();
    Some(found)
}

/// `conflicting_autostart(home)`.
pub(super) fn conflicting_autostart(machine: &Machine, home: &str) -> Option<String> {
    let current = machine.host.startup_read().ok()??;
    if current.is_empty() || car_platform::startup::run_belongs_to(&current, home) {
        return None;
    }
    Some(current)
}

pub(super) fn active_run(command: &str) -> bool {
    let argv = car_platform::cmdline::parse_command(command);
    let Some(program) = argv.first() else {
        return true;
    };
    // Ownership has already been ruled out. Only a definitely missing file
    // is harmless. A relative name or an unquoted path with spaces can be
    // resolved differently at sign-in.
    let path = Path::new(program);
    !path.is_absolute()
        || path.extension().is_none()
        || program.contains('%')
        || (argv.len() > 1 && !command.starts_with('"'))
        || path.try_exists().unwrap_or(true)
}

/// Look only at known roots. A kept data directory alone is not an installation.
pub(super) fn second(machine: &Machine, home: &str) -> Option<String> {
    use car_platform::{
        addremove,
        registry::{Value, WinRegistry},
        startup,
    };
    let different = |root: &str| {
        Path::new(root).is_absolute()
            && !startup::same_path(root, home)
            && (super::installed(root) || startup::host_program(Path::new(root)).is_file())
    };
    if let Some(profile) = machine.env("USERPROFILE") {
        let root = Path::new(&profile).join(super::RUNTIME_DIR_NAME);
        let root = root.to_string_lossy();
        if different(&root)
            && machine
                .paths(Some(&root))
                .is_ok_and(|paths| paths.owns(&paths.home))
        {
            return Some(root.into_owned());
        }
    }
    let registry = WinRegistry::current_user();
    for edition in ["standard", "advanced"] {
        if let Ok(Some(values)) = addremove::read(&registry, edition)
            && let Some((_, Value::Str(root))) = values
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("InstallLocation"))
            && different(root)
            && addremove::owned(Some(&values), Path::new(root))
        {
            return Some(root.clone());
        }
    }
    for process in car_platform::kernel::processes_named(&[car_config::names::HOST], &[]).ok()? {
        if let Some(image) = process.path
            && let Some(root) = Path::new(&image).ancestors().nth(3).and_then(Path::to_str)
            && different(root)
            && startup::same_path(
                &image,
                &startup::host_program(Path::new(root)).to_string_lossy(),
            )
            && super::watcher_seen(machine, root).ok().flatten() == Some(true)
        {
            return Some(root.to_owned());
        }
    }
    None
}

pub(super) fn refuse(machine: &Machine, io: &mut Io, other: &str) {
    // The first sentence is specific to a Run value. Keep the reason and remedy.
    let message = super::words(machine, "conflict");
    io.say(
        message
            .split_once(['.', '\u{3002}'])
            .map_or(&message, |(_, tail)| tail.trim()),
    );
    io.say(&format!("  {other}"));
}

pub fn cmd_claim_home(machine: &Machine, io: &mut Io) -> Result<i32, CliError> {
    let home = runtime_home(machine)?;
    let paths = machine.paths(Some(&home)).map_err(CliError)?;
    if paths.owns_home().map_err(recursion)? {
        io.say("owned");
        io.say(&paths.home);
        return Ok(EXIT_OK);
    }
    if let Some(other) = second(machine, &home) {
        io.say("second-installation");
        refuse(machine, io, &other);
        return Ok(EXIT_ERROR);
    }
    let mut there = occupied(Path::new(&home));
    // A log marker proves only this one folder, never a neighbouring app.
    if let Some(names) = &mut there
        && paths.owns(&paths.logs_dir)
    {
        names.retain(|name| !name.eq_ignore_ascii_case("logs"));
    }
    let free = there.as_ref().is_some_and(Vec::is_empty);
    if !free || !paths.claim_home() {
        io.say("not-owned");
        io.say(&home);
        for name in there.unwrap_or_default() {
            io.say(&name);
        }
        return Ok(EXIT_ERROR);
    }
    io.say("claimed");
    io.say(&paths.home);
    Ok(EXIT_OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_counts_as_windows_compares_it() {
        for name in [
            "app",
            "App",
            "APP",
            "Runtimes",
            "Config",
            "accounts",
            "Uninstall",
            "RUNTIME.JSON",
            "app.old-20260101",
            "Runtime.OLD-1",
            "App.",
            "runtimes ",
            "RUNTIME. .",
        ] {
            assert!(occupies(name), "{name}");
        }
        for name in ["notes.txt", "application", "apps", "photos", "old-app"] {
            assert!(!occupies(name), "{name}");
        }
    }

    #[test]
    fn our_temporary_copy_can_be_empty_or_cut_short() {
        let home =
            std::env::temp_dir().join(format!("car-v0629-fixbeta2-copy-{}", std::process::id()));
        let folder = home.join("uninstall");
        std::fs::create_dir_all(&folder).unwrap();
        for bytes in ["", "<#\r\n    Instal"] {
            std::fs::write(folder.join("install.ps1.writing"), bytes).unwrap();
            assert_eq!(occupied(&home), Some(vec![]));
            std::fs::write(folder.join("install.ps1"), bytes).unwrap();
            assert_eq!(
                occupied(&home),
                Some(vec![r"uninstall\install.ps1".to_owned()])
            );
            std::fs::remove_file(folder.join("install.ps1")).unwrap();
        }
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_listed_is_not_an_empty_one() {
        let place = std::env::temp_dir().join(format!("car-claim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&place);
        assert_eq!(occupied(&place), Some(Vec::new()), "no folder yet");
        std::fs::create_dir_all(place.join("App")).unwrap();
        assert_eq!(occupied(&place), Some(vec!["App".to_owned()]));
        // What an uninstall of ours could leave behind is not somebody's folder; anything more in it is.
        std::fs::create_dir_all(place.join("uninstall")).unwrap();
        let script = place.join("uninstall").join("install.ps1");
        std::fs::write(&script, b"# somebody's script").unwrap();
        assert_eq!(
            occupied(&place),
            Some(vec!["App".to_owned(), r"uninstall\install.ps1".to_owned()])
        );
        std::fs::write(
            &script,
            b"<#\r\n    Installer for codex-auto-resume-windows.\r\n",
        )
        .unwrap();
        assert_eq!(occupied(&place), Some(vec!["App".to_owned()]));
        std::fs::write(place.join("uninstall").join("notes.txt"), b"x").unwrap();
        assert_eq!(
            occupied(&place),
            Some(vec!["App".to_owned(), "uninstall".to_owned()])
        );
        let file = place.join("a file");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(occupied(&file), None, "a file in the folder's place");
        std::fs::remove_dir_all(&place).unwrap();
    }
}
