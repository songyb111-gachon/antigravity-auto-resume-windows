//! Read Antigravity's `<home>/.gemini/config/config.json` without ever writing or retaining its contents.
use super::{Home, allowed};
use crate::files::{self, Fault};
use app_antigravity::settings::{self, MAX_CONFIG_BYTES, QueuedDelivery};
use std::path::{Path, PathBuf};

/// `<home>/.gemini/config/config.json`, beside the desktop data folder (`<home>/.gemini/antigravity`).
pub fn config_path(data_home: &Path) -> Option<PathBuf> {
    Some(data_home.parent()?.join("config").join("config.json"))
}

/// Read `userSettings.queuedMessageDeliveryStrategy` for `home`.
///
/// Missing, linked, oversized, forbidden or damaged files return [`QueuedDelivery::Unknown`]: Antigravity writes this
/// file on first start, so absence is never taken as a default.
pub fn queued_delivery(home: &Home) -> QueuedDelivery {
    let Some(gemini) = home.root().parent() else {
        return QueuedDelivery::Unknown;
    };
    if files::plain_folder(gemini, false).is_err() {
        return QueuedDelivery::Unknown;
    }
    let Some(path) = config_path(home.root()) else {
        return QueuedDelivery::Unknown;
    };
    read_queued_delivery(&path)
}

/// Read `userSettings.queuedMessageDeliveryStrategy` from `path` directly with the same bounds, link and path guards.
pub fn read_queued_delivery(path: &Path) -> QueuedDelivery {
    let Ok(raw) = read_bytes(path) else {
        return QueuedDelivery::Unknown;
    };
    settings::queued_delivery(&raw)
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, Fault> {
    let _held = files::parents(path, false)?;
    let parent = path.parent().ok_or(Fault::NotPlain)?;
    files::plain_folder(parent, false)?;
    let real = allowed(path)?;
    if real.to_str().is_none_or(|text| text.starts_with('\\')) {
        return Err(Fault::Refused);
    }
    files::read_capped(path, MAX_CONFIG_BYTES)
}
