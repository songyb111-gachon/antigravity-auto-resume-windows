//! The key of a data folder, as both ends of the relay and the stored records spell it. Windows is asked for the folder's
//! real name and for its lower case, so an 8.3 name, a junction and another case give one key.
use crate::{files::Fault, win};
use app_antigravity::relay::name::{HomeKind, home_key};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

/// The folder's real path without Windows' `\\?\` before it. It has to be there.
pub fn resolved(folder: &Path) -> Result<PathBuf, Fault> {
    let real = std::fs::canonicalize(folder)?;
    let Some(text) = real.to_str() else {
        return Ok(real);
    };
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => PathBuf::from(format!(r"\\{share}")),
            None => PathBuf::from(rest),
        },
        None => real,
    })
}

/// The key of `folder` for one use (`relay._home_key`, `paths.record_home_key`, `cli_sessions.home_key`). A name with half
/// a character in it is refused: the reference has a spelling for it, and nobody has such a folder.
pub fn key(kind: HomeKind, folder: &Path) -> Result<String, Fault> {
    let real = resolved(folder)?;
    let wide: Vec<u16> = real
        .as_os_str()
        .encode_wide()
        .map(|unit| {
            if unit == u16::from(b'/') {
                u16::from(b'\\')
            } else {
                unit
            }
        })
        .collect();
    let lower = win::lower(&wide).and_then(|lower| String::from_utf16(&lower).ok());
    lower.map(|text| home_key(kind, &text)).ok_or(Fault::Other)
}
