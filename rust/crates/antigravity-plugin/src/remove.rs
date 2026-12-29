//! Safe removal of the installed Antigravity plugin and its empty `sidecar_data` folder
//! (`scripts/plugin_setup.py:remove_antigravity_plugin`).
use crate::payload::PLUGIN_NAME;
use plug_inst::{Action, Helper, Original, Outcome, Product, Site};
use std::{fs, io, os::windows::fs::MetadataExt, path::Path};

const REPARSE_POINT: u32 = 0x400;

/// What happened to Antigravity's `sidecar_data/antigravity-auto-resume` directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidecarData {
    /// It was an empty plain directory and was removed.
    Removed,
    /// It did not exist.
    Missing,
    /// It was left in place (non-empty, a link, or held).
    Left,
}

/// Outcome of removing the Antigravity plugin.
#[derive(Debug)]
pub enum RemoveOutcome {
    /// Our plugin was removed.
    Removed {
        outcome: Outcome,
        sidecar_data: SidecarData,
    },
    /// No plugin was installed; empty `sidecar_data` was still checked.
    NotInstalled { sidecar_data: SidecarData },
    /// The plugin path is occupied by something this installer does not own; left in place.
    Foreign { reason: String },
    /// A file in the plugin folder is held open (e.g. Antigravity is running); not forced.
    Held { error: io::Error },
    /// Another I/O or site-configuration failure.
    Failed(io::Error),
}

fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// Check the app-owned plugin store chain (`root.parent.parent`, `root.parent`, `root`),
/// matching `plugin_setup.plugin_destination`.
fn check_plugin_store(root: &Path) -> io::Result<()> {
    let config_dir = root
        .parent()
        .ok_or_else(|| bad("plugin store has no parent"))?;
    let gemini_dir = config_dir
        .parent()
        .ok_or_else(|| bad("plugin store has no grandparent"))?;
    for dir in [gemini_dir, config_dir, root] {
        match fs::symlink_metadata(dir) {
            Ok(meta) => {
                if meta.file_attributes() & REPARSE_POINT != 0 || !meta.is_dir() {
                    return Err(bad(
                        "The Antigravity plugin store contains a link or a non-directory",
                    ));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

/// Remove `<antigravity_home>/sidecar_data/antigravity-auto-resume` only when it is an empty
/// plain directory and none of the three folders is a reparse point.
fn clean_sidecar_data(antigravity_home: &Path) -> SidecarData {
    let sidecar_root = antigravity_home.join("sidecar_data");
    let data = sidecar_root.join(PLUGIN_NAME);
    match plug_inst::remove_empty_dir(&[antigravity_home, &sidecar_root], &data) {
        Ok(true) => SidecarData::Removed,
        Ok(false) => SidecarData::Missing,
        Err(_) => SidecarData::Left,
    }
}

fn is_held(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

fn is_foreign_target(error: &io::Error) -> bool {
    if error.kind() != io::ErrorKind::InvalidData {
        return false;
    }
    let text = error.to_string();
    text.starts_with("plugin differs:")
        || matches!(
            text.as_str(),
            "foreign plugin folder"
                | "invalid ownership"
                | "ownership mark"
                | "reparse point"
                | "unsafe directory"
                | "unsafe file"
                | "hard link"
                | "incomplete release"
                | "plugin.json changed"
                | "unknown plugin.json"
                | "plugin.json version"
                | "previous plugin changed"
                | "no published release"
        )
}

/// Remove the Antigravity plugin if owned, leaving foreign or held copies untouched, and
/// removing `sidecar_data/antigravity-auto-resume` only when it is an empty plain directory.
pub fn remove_antigravity_plugin(
    site: &Site,
    antigravity_home: &Path,
    helper: Option<Helper>,
    originals: &[Original],
) -> RemoveOutcome {
    if !matches!(site.product, Product::Antigravity) {
        return RemoveOutcome::Failed(bad("expected Product::Antigravity"));
    }
    if let Err(err) = check_plugin_store(&site.parent) {
        return RemoveOutcome::Failed(err);
    }
    // A fresh PC may have no plugins folder yet; skip plug-inst unless a prior run left `active`.
    let active = site.state.join("active");
    if !site.parent.exists() && !active.exists() {
        return RemoveOutcome::NotInstalled {
            sidecar_data: clean_sidecar_data(antigravity_home),
        };
    }
    match site.with_originals(Action::Uninstall, helper, originals) {
        Ok(outcome) if outcome.archive.is_some() => RemoveOutcome::Removed {
            outcome,
            sidecar_data: clean_sidecar_data(antigravity_home),
        },
        Ok(_) => RemoveOutcome::NotInstalled {
            sidecar_data: clean_sidecar_data(antigravity_home),
        },
        Err(error) if is_held(&error) => RemoveOutcome::Held { error },
        Err(error) if is_foreign_target(&error) => RemoveOutcome::Foreign {
            reason: error.to_string(),
        },
        Err(error) => RemoveOutcome::Failed(error),
    }
}
