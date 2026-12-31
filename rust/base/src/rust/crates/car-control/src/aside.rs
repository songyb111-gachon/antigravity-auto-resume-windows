//! `control/policy.py`'s `set_aside` and `_prune_set_aside`: where Restore defaults keeps a settings file the
//! product cannot read before it writes the defaults (v0.6.23, audit K1) - beside it, never over another.

use std::path::{Path, PathBuf};

use car_policy::settings::SettingsError;
use car_policy::settings::homes::{LOST, lost};
use car_policy::settings::os::Os;

use crate::host::Host;

pub const SET_ASIDE_PREFIX: &str = car_config::names::ASIDE;
/// The newest few are kept and a new copy deletes the older ones (v0.6.26).
pub const SET_ASIDE_KEEP: usize = 5;

/// `time.strftime("%Y%m%dT%H%M%SZ", time.gmtime(seconds))`.
pub fn stamp(seconds: f64) -> String {
    let whole = seconds.floor() as i64;
    let days = whole.div_euclid(86_400);
    let rest = whole.rem_euclid(86_400);
    // Howard Hinnant's civil_from_days.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = if month <= 2 { year + 1 } else { year };
    format!(
        "{year:04}{month:02}{day:02}T{:02}{:02}{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

/// Restore and uninstall recognize exactly the same timestamps and collision suffixes.
fn parsed(name: &str) -> Option<(String, u64)> {
    let rest = name.strip_prefix(SET_ASIDE_PREFIX)?.strip_suffix(".json")?;
    if !car_config::paths::settings_backup(rest) {
        return None;
    }
    let (stamp, n) = rest.split_once('-').unwrap_or((rest, "0"));
    Some((stamp.to_owned(), n.parse().ok()?))
}

fn is_link(path: &Path) -> bool {
    car_config::paths::is_link(&path.to_string_lossy())
}

/// `_prune_set_aside(folder, made)`: delete all but the newest `SET_ASIDE_KEEP` copies, oldest first; the copy
/// just made is always one of those kept.
pub(crate) fn prune(folder: &Path, made: &Path) {
    let mut found: Vec<(String, u64, PathBuf)> = Vec::new();
    let Ok(listing) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in listing {
        let Ok(entry) = entry else { return };
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some((stamp, number)) = parsed(&name) else {
            continue;
        };
        let path = entry.path();
        if Some(name.as_str()) != made.file_name().and_then(|each| each.to_str())
            && path.is_file()
            && !is_link(&path)
        {
            found.push((stamp, number, path));
        }
    }
    found.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    let drop = found.len().saturating_sub(SET_ASIDE_KEEP - 1);
    for (_, _, path) in found.into_iter().take(drop) {
        let _ = std::fs::remove_file(path);
    }
}

fn refused() -> SettingsError {
    SettingsError::Refused("the settings file could not be set aside; nothing was written".into())
}

/// The word that the list of Codex homes is lost, taken back where the restore it was said for does not come about.
pub(crate) struct HomesLost(Option<PathBuf>);

impl HomesLost {
    /// Said before the list goes with a settings file that cannot be read: the watcher then takes no home for one a
    /// person removed, whenever it looks and whatever ends in between. One said before stands whatever comes of this.
    pub(crate) fn say(path: &Path) -> Result<HomesLost, SettingsError> {
        let said = path.with_file_name(LOST);
        match std::fs::File::create_new(&said) {
            Ok(_) => Ok(HomesLost(Some(said))),
            Err(error)
                if error.kind() == std::io::ErrorKind::AlreadyExists
                    && path.parent().is_some_and(lost) =>
            {
                // Another unreadable restore can lose homes recovered since the first.
                replace_loss(&said, "").map_err(|_| refused())?;
                Ok(HomesLost(None))
            }
            Err(_) => Err(refused()),
        }
    }

    pub(crate) fn stands(mut self) {
        self.0 = None;
    }
}

impl Drop for HomesLost {
    fn drop(&mut self) {
        if let Some(said) = self.0.take() {
            let _ = std::fs::remove_file(said);
        }
    }
}

// Replace the note atomically under the settings hold. An interrupted save leaves the wider protection.
fn replace_loss(path: &Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = std::fs::File::create_new(&temp)?;
    let written = file
        .write_all(contents.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    written
        .and_then(|_| car_machine::pyfile::replace(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

/// None means the original blanket protection (also when a note cannot be read).
pub fn unresolved_homes(folder: &Path) -> Option<std::collections::BTreeSet<String>> {
    if !lost(folder) {
        return Some(Default::default());
    }
    let text = std::fs::read_to_string(folder.join(LOST)).ok()?;
    text.strip_prefix("pending\n")?
        .lines()
        .map(|line| {
            (line.len() == 64 && line.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| line.to_owned())
        })
        .collect()
}

/// Held from before the list save so that a busy note refuses the edit before anything changes.
pub(crate) struct HomesListed(PathBuf, std::fs::File);

impl HomesListed {
    /// None where nothing is said; an error where it cannot be taken away now, before anything is saved.
    pub(crate) fn before(path: &Path) -> std::io::Result<Option<HomesListed>> {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        const READ_ONLY: u32 = 0x1;
        const DELETE: u32 = 0x0001_0000;
        if !path.parent().is_some_and(lost) {
            return Ok(None);
        }
        let said = path.with_file_name(LOST);
        let found = std::fs::symlink_metadata(&said)?;
        if found.file_attributes() & READ_ONLY != 0 {
            let mut allowed = found.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            // Windows' attribute alone: no rights change
            allowed.set_readonly(false);
            std::fs::set_permissions(&said, allowed)?;
        }
        let mut options = std::fs::OpenOptions::new();
        let held = options.access_mode(DELETE).share_mode(7).open(&said)?;
        Ok(Some(HomesListed(said, held)))
    }

    /// Each Add saves the whole list. Keep the keys still missing across restarts.
    pub(crate) fn over(self, missing: Vec<String>) -> bool {
        let HomesListed(said, held) = self;
        if missing.is_empty() {
            std::fs::remove_file(said).is_ok()
        } else {
            drop(held);
            replace_loss(&said, &format!("pending\n{}\n", missing.join("\n"))).is_ok()
        }
    }
}

/// `set_aside(path)`: the settings file copied to `settings.unreadable-<UTC time>.json` beside it: its new path,
/// or None when there is no file (a link is never followed).
pub fn set_aside(
    host: &dyn Host,
    os: &dyn Os,
    path: &Path,
    now: f64,
) -> Result<Option<PathBuf>, SettingsError> {
    if !path.is_file() || os.is_symlink(path) {
        return Ok(None);
    }
    let mut source = host.open_file(path).map_err(|_| refused())?;
    let when = stamp(now);
    for number in 0..100 {
        let suffix = if number > 0 {
            format!("-{number}")
        } else {
            String::new()
        };
        let aside = path.with_file_name(format!("{SET_ASIDE_PREFIX}{when}{suffix}.json"));
        // A name that is taken by anything is passed over, a link to nowhere too: nothing is written through it.
        if std::fs::symlink_metadata(&aside).is_ok() {
            continue;
        }
        match host.create_file(&aside) {
            Ok(mut file) => {
                if std::io::copy(&mut source, &mut file)
                    .and_then(|_| file.sync_all())
                    .is_err()
                {
                    drop(file);
                    let _ = std::fs::remove_file(&aside);
                    return Err(refused());
                }
                return Ok(Some(aside));
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(refused()),
        }
    }
    Err(refused())
}
