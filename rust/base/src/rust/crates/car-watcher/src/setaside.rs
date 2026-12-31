//! `setaside.py`: what an update moved aside and could not delete, swept when the watcher starts (v0.6.18) and from
//! the Dashboard's bridge (v0.6.24).
//!
//! An update moves `app`, `runtime` and the Dashboard's files aside as `<name>.old-<stamp>` before it copies the new
//! ones, and deletes them once the copy is in place - unless something still had them open. The watcher sweeps them
//! as it starts, once it holds its mutex. It touches nothing in a home that is not provably ours, while an
//! installation runs (or whether one does cannot be told), while the installer's copy journal is there, that is not a
//! direct child named `<name>.old-<14 digits>`, or that is a link or junction; a folder any running program's file
//! lies in is left for a later look, and every folder is left where that list cannot be made.

use std::path::{Path, PathBuf};

use car_config::Paths;
use car_machine::pyfile::unlink;
use car_machine::pyval::Py;

/// install.ps1 `$Journal`.
pub const JOURNAL: &str = car_config::names::JOURNAL;

/// The log line, with its two counts.
pub const SWEPT_LINE: &str = "set-aside copies an update left: %d removed, %d still in use";

/// `SET_ASIDE.fullmatch(name)`: `[^\\/]+\.old-\d{14}(\.sweep)?` - `\d` being any Unicode decimal digit, as `re`
/// reads a `str` pattern.
pub fn is_set_aside(name: &str) -> bool {
    // A name ending `.sweep` has no digit last, so it can match only with the group: stripping it is the one reading.
    matches_old(name.strip_suffix(".sweep").unwrap_or(name))
}

fn matches_old(body: &str) -> bool {
    let chars: Vec<char> = body.chars().collect();
    if chars.len() < 14 {
        return false;
    }
    let (head, digits) = chars.split_at(chars.len() - 14);
    if !digits.iter().all(|c| car_machine::pytext::is_digit(*c)) {
        return false;
    }
    // `[^\\/]+` then `.old-`: the head ends with `.old-` and has at least one character before it, none a slash.
    let head: String = head.iter().collect();
    match head.strip_suffix(".old-") {
        Some(name) => !name.is_empty() && !head.contains(['\\', '/']),
        None => false,
    }
}

/// `candidates(home)`: the set-aside copies directly under `home`, by name, in `sorted(iterdir())`'s order; links
/// and junctions are never one.
pub fn candidates(home: &str) -> Vec<String> {
    let Ok(listing) = std::fs::read_dir(home) else {
        return Vec::new();
    };
    let mut entries: Vec<String> = Vec::new();
    for entry in listing {
        let Ok(entry) = entry else {
            // `iterdir` raises mid-listing: `sorted(...)` raises, and `candidates` answers [].
            return Vec::new();
        };
        entries.push(entry.file_name().to_string_lossy().into_owned());
    }
    // PureWindowsPath orders by its case-folded parts; every entry has the same parent, so the name decides.
    entries.sort_by(|a, b| {
        let (left, right) = (
            car_platform::paths::normcase(a),
            car_platform::paths::normcase(b),
        );
        left.cmp(&right)
    });
    entries
        .into_iter()
        .filter(|name| is_set_aside(name))
        .map(|name| join(home, &name))
        .filter(|path| !car_config::paths::is_link(path) && installer_backup(Path::new(path)))
        .collect()
}

// A timestamp alone does not identify an installer backup. Only the two
// program trees can be renamed to .sweep while being removed.
fn installer_backup(path: &Path) -> bool {
    let Some((base, tail)) = path
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.split_once(".old-"))
    else {
        return false;
    };
    let stamp = tail.strip_suffix(".sweep").unwrap_or(tail);
    if !stamp.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    match base {
        "app" | "runtime" => path.is_dir(),
        car_config::names::SETTINGS | car_config::names::ICON => stamp == tail && path.is_file(),
        _ => false,
    }
}

fn join(home: &str, name: &str) -> String {
    Path::new(home).join(name).to_string_lossy().into_owned()
}

/// `_holds_a_program(entry, images)`: whether a running program's file lies inside the folder, by full path,
/// case-blind.
fn holds_a_program(entry: &str, images: &[String]) -> bool {
    let resolved = car_platform::paths::realpath(entry);
    let inside = format!(
        "{}\\",
        car_platform::paths::normcase(&resolved).trim_end_matches(['\\', '/'])
    );
    images
        .iter()
        .any(|image| car_platform::paths::normcase(image).starts_with(&inside))
}

/// What the sweep asks of this machine: whether an installation runs (None: it cannot be told), and the images of
/// every running process this account can look at (None: no list).
pub trait Machine {
    fn installing(&self) -> Option<bool>;
    fn running(&self) -> Option<Vec<String>>;
    /// `os.rename(entry, target)`: refused while anything in it is open.
    fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        car_platform::files::rename(from, to)
    }
}

/// This PC.
pub struct ThisMachine;

impl Machine for ThisMachine {
    fn installing(&self) -> Option<bool> {
        Some(car_platform::homelock::install_in_progress())
    }

    fn running(&self) -> Option<Vec<String>> {
        car_platform::kernel::running_images()
    }
}

/// `shutil.rmtree(target)` as CPython does it on Windows: depth first, a file removed with `os.unlink` (refused for a
/// read-only file, as `DeleteFileW` refuses it), a link or junction removed as itself and never followed, a folder
/// with `os.rmdir` once empty; the first refusal ends it.
pub fn rmtree(target: &Path) -> std::io::Result<()> {
    std::fs::symlink_metadata(target)?;
    if link_like(target) {
        // rmtree refuses a link given as its own top ("Cannot call rmtree on a symbolic link"), OSError.
        return Err(std::io::Error::other(
            "Cannot call rmtree on a symbolic link",
        ));
    }
    remove_tree(target)
}

/// `_rmtree_islink`, and what `os.walk(..., followlinks=_walk_symlinks_as_files)` reports as a file: a symbolic link
/// or a junction, never another kind of reparse point.
fn link_like(path: &Path) -> bool {
    matches!(
        car_platform::links::reparse_tag(path),
        Some(car_platform::links::SYMLINK_TAG | car_platform::links::MOUNT_POINT_TAG)
    )
}

/// The entry's own FILE_ATTRIBUTE_DIRECTORY, a link's included: `Py_DeleteFileW` removes such a link with
/// `RemoveDirectoryW`.
#[cfg(windows)]
fn folder_attribute(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_attributes() & 0x10 != 0)
}

#[cfg(not(windows))]
fn folder_attribute(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_dir())
}

/// A removal that found nothing to remove: rmtree passes over it.
fn gone(result: std::io::Result<()>) -> std::io::Result<()> {
    match result {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// `os.walk(folder, topdown=False)` with each folder's subfolders removed before its files, as rmtree does; a link
/// or junction is a file there, and `os.unlink` removes a folder link as itself (`RemoveDirectoryW`).
fn remove_tree(folder: &Path) -> std::io::Result<()> {
    let mut folders: Vec<PathBuf> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let listing = match std::fs::read_dir(folder) {
        Ok(listing) => listing,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in listing {
        let path = entry?.path();
        if !link_like(&path) && path.is_dir() {
            folders.push(path);
        } else {
            files.push(path);
        }
    }
    for child in &folders {
        remove_tree(child)?;
    }
    for child in &files {
        if folder_attribute(child) {
            gone(std::fs::remove_dir(child))?;
        } else {
            gone(unlink(child))?;
        }
    }
    gone(std::fs::remove_dir(folder))
}

/// `sweep(paths, log, installing=..., running=...)`: delete what an update set aside in `paths.home`, where nothing
/// holds it. (swept, left in use). `Err("RecursionError")` where `owns_home` raises it (a runtime.json nested past
/// what `json.loads` reads): the reference's sweep does not catch it either (portfixc).
pub fn sweep(paths: &Paths, log: Option<&dyn Fn(&str)>, machine: &dyn Machine) -> Py<(i64, i64)> {
    let home = &paths.home;
    let found = candidates(home);
    if found.is_empty() {
        return Ok((0, 0));
    }
    if Path::new(home).join(JOURNAL).exists()
        || machine.installing() != Some(false)
        || !paths.owns_home()?
    {
        return Ok((0, 0));
    }
    let mut images: Option<Option<Vec<String>>> = None;
    let (mut swept, mut left) = (0, 0);
    for entry in found {
        if !paths.confined(&entry) || car_config::paths::is_link(&entry) {
            continue;
        }
        let path = Path::new(&entry);
        let outcome: std::io::Result<()> = (|| {
            if path.is_dir() {
                let listed = images.get_or_insert_with(|| machine.running());
                match listed {
                    None => return Err(std::io::Error::other("held")),
                    Some(list) if holds_a_program(&entry, list) => {
                        return Err(std::io::Error::other("held"));
                    }
                    Some(_) => {}
                }
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let target = if name.ends_with(".sweep") {
                    path.to_path_buf()
                } else {
                    path.with_file_name(format!("{name}.sweep"))
                };
                if target != path {
                    machine.rename(path, &target)?;
                }
                rmtree(&target)
            } else {
                unlink(path)
            }
        })();
        match outcome {
            Ok(()) => swept += 1,
            Err(_) => left += 1,
        }
    }
    if let Some(log) = log {
        log(&format!(
            "set-aside copies an update left: {swept} removed, {left} still in use"
        ));
    }
    Ok((swept, left))
}

/// `controlcli.SWEEP_AFTER`: when the long-lived bridge looks for what an update set aside, in seconds after the one
/// before - first once the window's first reads are on their way, then while something is still in use.
pub const SWEEP_AFTER: [f64; 5] = [3.0, 10.0, 30.0, 120.0, 600.0];

/// `controlcli.sweep_soon(control, wait=time.sleep)` (v0.6.24, seat guardfix): [`sweep`] - every gate it has - on a
/// thread of its own, from the Dashboard's long-lived bridge (`bridge serve`), after each of [`SWEEP_AFTER`]'s waits,
/// until a look leaves nothing set aside under the home (asked of what is there, not of what the sweep said) or the last
/// wait has passed. An update over a stopped watcher starts no watcher, so this is the only sweep of the renamed
/// `.old-<stamp>` window. Nothing is logged or said to the window; a failure (a panic here, an exception there) ends
/// the sweep alone. The thread is the process's to end, as a daemon thread is: the bridge never waits for it.
pub fn sweep_soon<M: Machine + Send + 'static>(
    paths: Paths,
    machine: M,
    wait: impl Fn(f64) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    // A deep stack (car_machine::stack, AUDIT-v0628 :195): the sweep reads the installation's files.
    car_machine::stack::try_spawn_deep("set-aside sweep", move || {
        // D15: a wait that raises ends the thread, as it escaped the reference's thread; quietly, with no line.
        crate::fail::quietly(|| {
            for delay in SWEEP_AFTER {
                wait(delay);
                // A sweep that raises (seat portfixc's RecursionError, Integration 16's merge) ends the sweep, as the
                // reference's `except Exception: return` does; so does a look that leaves nothing set aside.
                let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    sweep(&paths, None, &machine).is_err() || candidates(&paths.home).is_empty()
                }));
                match looked {
                    Ok(false) => {}
                    Ok(true) | Err(_) => return,
                }
            }
        })
    })
    .ok()
}

/// The watcher's start sweep looks again (v0.6.27-beta.6, seat setupfive; the beta.2 live acceptance's second round,
/// note 1): where its one look at start left something set aside under the home, [`sweep_soon`] looks again after each
/// of [`SWEEP_AFTER`]'s waits, as the Dashboard's bridge does. The watcher an install, an update or a Repair starts runs
/// its first sweep while that installer still holds the install lock, so the gate is closed, and the copy the installer
/// could not delete a moment before (a program file still held as it tried) stayed until the next installer run or the
/// next Dashboard: a Repair with "Open the Dashboard" unticked left `app.old-<stamp>` about 7 minutes, until the uninstall
/// after it. Nothing set aside: no thread. Nothing is ever ended to free a copy; one still in use waits for a later look.
pub fn look_again<M: Machine + Send + 'static>(
    paths: Paths,
    machine: M,
    wait: impl Fn(f64) + Send + 'static,
) -> Option<std::thread::JoinHandle<()>> {
    if candidates(&paths.home).is_empty() {
        return None;
    }
    sweep_soon(paths, machine, wait)
}

/// The watcher's sweep as it starts (`sweep_set_aside`): [`sweep`] on this PC, then, where that one look left anything,
/// [`look_again`] on a thread of its own (v0.6.27-beta.6, seat setupfive). The sweep's answer is the first look's, as
/// the watcher's `World` takes it: a failure is the class raised with the recursion's text.
pub fn sweep_at_start(paths: &Paths, log: Option<&dyn Fn(&str)>) -> crate::fail::Res<()> {
    let swept = sweep(paths, log, &ThisMachine);
    let swept = swept.map(|_| ()).map_err(|class| {
        crate::fail::Fault::named(class, car_machine::compat::RECURSION_TEXT.to_owned())
    });
    if swept.is_ok() {
        let _ = look_again(paths.clone(), ThisMachine, |seconds| {
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds))
        });
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An install that holds its lock for the first `closed` looks, and has ended after them.
    struct Ending(std::sync::Arc<std::sync::atomic::AtomicUsize>, usize);

    impl Machine for Ending {
        fn installing(&self) -> Option<bool> {
            let looked = self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(looked < self.1)
        }
        fn running(&self) -> Option<Vec<String>> {
            Some(Vec::new())
        }
    }

    /// Seat setupfive: the watcher's start sweep ran while the Repair's installer held its lock and left `app.old-<stamp>`;
    /// it looks again, and takes the copy once the installer has ended - with no thread where nothing was set aside.
    #[test]
    fn the_watchers_sweep_looks_again_once_the_installer_that_started_it_has_ended() {
        let (home, paths) = owned_home("again");
        assert!(
            look_again(paths.clone(), Gate(Some(false)), |_| {}).is_none(),
            "a thread with nothing set aside"
        );
        let old = home.join("app.old-20261208223737");
        std::fs::create_dir_all(old.join("bin")).unwrap();
        std::fs::write(
            old.join("bin").join(car_config::names::LAUNCHER),
            b"old core",
        )
        .unwrap();
        let looks = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let waited = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = std::sync::Arc::clone(&waited);
        look_again(
            paths,
            Ending(std::sync::Arc::clone(&looks), 2),
            move |delay| kept.lock().unwrap().push(delay),
        )
        .expect("a look again where something is set aside")
        .join()
        .unwrap();
        assert!(
            !old.exists(),
            "the copy stayed once the installer had ended"
        );
        assert_eq!(*waited.lock().unwrap(), SWEEP_AFTER[..3].to_vec());
        let _ = std::fs::remove_dir_all(&home);
    }

    struct Gate(Option<bool>);

    impl Machine for Gate {
        fn installing(&self) -> Option<bool> {
            self.0
        }
        fn running(&self) -> Option<Vec<String>> {
            Some(Vec::new())
        }
    }

    fn owned_home(name: &str) -> (std::path::PathBuf, Paths) {
        let home = std::env::temp_dir().join(format!("car-guardfix-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        let text = home.to_string_lossy().into_owned();
        let no_env = |_: &str| None;
        let paths = Paths::new(
            Some(&text),
            &text,
            &no_env,
            car_config::Os::here(false, std::sync::Arc::new(crate::app::Probe)),
        )
        .unwrap();
        assert!(paths.claim_home());
        (home, paths)
    }

    fn waits(paths: Paths, gate: Option<bool>) -> Vec<f64> {
        let waited = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let kept = std::sync::Arc::clone(&waited);
        sweep_soon(paths, Gate(gate), move |delay| {
            kept.lock().unwrap().push(delay)
        })
        .unwrap()
        .join()
        .unwrap();
        waited.lock().unwrap().clone()
    }

    /// Seat guardfix: the long-lived bridge's sweep, as controlcli.sweep_soon - the first look after 3 s takes what an
    /// update left and stops; a closed gate (an install running) looks at every wait and leaves the copy.
    #[test]
    fn the_bridges_sweep_takes_what_an_update_left_and_looks_again_while_a_gate_is_closed() {
        let (home, paths) = owned_home("soon");
        let old = home.join(format!(
            "{}.old-20261201010203",
            car_config::names::SETTINGS
        ));
        std::fs::write(&old, b"old window").unwrap();
        assert_eq!(waits(paths.clone(), Some(true)), SWEEP_AFTER.to_vec());
        assert!(old.exists(), "swept while an install runs");
        assert_eq!(waits(paths, Some(false)), vec![SWEEP_AFTER[0]]);
        assert!(!old.exists(), "the set-aside window is left");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// D15: a wait that panics ends the sweep's thread quietly: it joins clean, having looked at nothing.
    #[test]
    fn a_wait_that_panics_ends_the_sweep_quietly() {
        let (home, paths) = owned_home("waitpanic");
        let old = home.join(format!(
            "{}.old-20261201010203",
            car_config::names::SETTINGS
        ));
        std::fs::write(&old, b"old window").unwrap();
        let ended = sweep_soon(paths, Gate(Some(false)), |_| panic!("OSError: the wait"))
            .unwrap()
            .join();
        assert!(ended.is_ok(), "the wait's panic was not caught");
        assert!(old.exists(), "swept after a wait that raised");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn startup_keeps_unrelated_timestamped_backups() {
        let (home, paths) = owned_home("backups");
        let backup = home.join("config.old-20261227091500");
        std::fs::create_dir(&backup).unwrap();
        let kept = [
            backup.join("notes"),
            home.join("notes.old-20261227091500"),
            home.join("a.old-20261227091500.sweep"),
            home.join("app.old-20261227091501"),
        ];
        for file in &kept {
            std::fs::write(file, b"manual").unwrap();
        }
        let moved = home.join("runtime.old-20261227091500.sweep");
        std::fs::create_dir(&moved).unwrap();
        assert_eq!(sweep(&paths, None, &Gate(Some(false))).unwrap(), (1, 0));
        assert!(!moved.exists());
        assert_eq!(waits(paths, Some(false)), vec![SWEEP_AFTER[0]]);
        for file in &kept {
            assert_eq!(std::fs::read(file).unwrap(), b"manual");
        }
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn names() {
        for good in [
            "app.old-20261126010203",
            "runtime.old-20261126010203.sweep",
            "a.b.old-20261126010203",
            "x.old-٢٠٢٦١١٢٦٠١٠٢٠٣",
        ] {
            assert!(is_set_aside(good), "{good}");
        }
        for bad in [
            ".old-20261126010203",
            "app.old-2026112601020",
            "app.old-202611260102034",
            "app.old-20261126010203.sweep.sweep",
            "app.old-20261126010203x",
            "app.OLD-20261126010203",
            "app",
        ] {
            assert!(!is_set_aside(bad), "{bad}");
        }
    }
}
