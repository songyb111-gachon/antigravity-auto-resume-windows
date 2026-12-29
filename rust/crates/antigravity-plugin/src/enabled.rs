use antigravity_io::{
    data,
    files::{self, Sharing},
};
use app_antigravity::relay::{MAX_RECORD, worker::plugin_enabled};
use std::path::Path;

pub fn check(data: &Path) -> Option<bool> {
    let path = data.parent()?.join("config").join("config.json");
    let safe = data::allowed(&path).ok()?;
    let raw = files::read(&safe, MAX_RECORD, Sharing::ReadersOnly).ok()?;
    Some(plugin_enabled(Some(&raw)))
}
