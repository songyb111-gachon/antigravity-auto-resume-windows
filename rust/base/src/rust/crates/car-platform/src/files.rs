//! `os.replace` and `os.rename` as CPython makes them on Windows: `MoveFileExW`, and nothing more (review 5, S2).
//!
//! `std::fs::rename` retries MoveFileExW's ERROR_ACCESS_DENIED with a POSIX-semantics `FileRenameInfoEx` rename,
//! which replaces a target another handle holds open with FILE_SHARE_DELETE; Python stops with PermissionError 5 (the
//! settings save then answers "cannot save settings"). These are the product's: car-codex calls them, and the binaries
//! hand them to car-policy (`settings::os::Os::replace`) and car-config (`Logbook::with_rename`), which cannot reach
//! this crate (PLAN 1.3); car-machine's `pyfile::{replace, rename}` are the std-only defaults where nothing is handed in.
//! `file_index` is `os.stat(path).st_ino`, which std's stable surface cannot read (car-control's `SystemHost::file_id`).

use std::path::Path;

use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, MOVE_FILE_FLAGS,
    MOVEFILE_REPLACE_EXISTING, MoveFileExW, OPEN_EXISTING,
};
use windows::core::PCWSTR;

use crate::paths::wide_file;
use crate::win::Handle;

mod mapped;
pub use mapped::{mapped_header, regular_identity};

/// `CreateFileW(name, FILE_READ_ATTRIBUTES, every share, NULL, OPEN_EXISTING, flags, NULL)`: the file, owned (closed
/// when dropped), or the call's error. `name` NUL-terminated.
pub(crate) fn open_attributes(name: &[u16], flags: u32) -> windows::core::Result<Option<Handle>> {
    // SAFETY: `name` is NUL-terminated and outlives the call.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(flags),
            None,
        )
    };
    opened.map(Handle::new)
}

/// `GetFileInformationByHandle` of what `path` names, links followed (opened for FILE_READ_ATTRIBUTES with every
/// share and FILE_FLAG_BACKUP_SEMANTICS, so a folder opens too); None where it cannot be opened or read.
pub(crate) fn information(path: &Path) -> Option<BY_HANDLE_FILE_INFORMATION> {
    information_at(&wide_file(path))
}

fn information_at(name: &[u16]) -> Option<BY_HANDLE_FILE_INFORMATION> {
    let handle = open_attributes(name, FILE_FLAG_BACKUP_SEMANTICS.0).ok()??;
    mapped::inspect(handle.raw(), None)
}

fn move_file(from: &Path, to: &Path, flags: MOVE_FILE_FLAGS) -> std::io::Result<()> {
    let (from, to) = (wide_file(from), wide_file(to));
    // SAFETY: both names are NUL-terminated and outlive the call.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), flags) }
        .map_err(|error| std::io::Error::from_raw_os_error(error.code().0 & 0xFFFF))
}

/// `os.replace(from, to)`: MoveFileExW(MOVEFILE_REPLACE_EXISTING) alone - a target another handle holds open is not
/// replaced (PermissionError 5), whatever that handle shares.
pub fn replace(from: &Path, to: &Path) -> std::io::Result<()> {
    move_file(from, to, MOVEFILE_REPLACE_EXISTING)
}

/// `os.rename(from, to)`: MoveFileExW with no flag - an existing target is not replaced (FileExistsError 183).
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    move_file(from, to, MOVE_FILE_FLAGS(0))
}

/// `os.stat(path).st_ino`: the file index of what `path` names (links followed, as `stat` follows them),
/// `nFileIndexHigh << 32 | nFileIndexLow` - read the way `homelock::folder_identity` reads a folder's (CreateFileW for
/// FILE_READ_ATTRIBUTES with every share, GetFileInformationByHandle). A new file is a new index, even where NTFS
/// tunnelling hands it the old file's creation time. None where Windows will not say (no such file, no access).
pub fn file_index(path: &Path) -> Option<u128> {
    file_identity(path).map(|(_, index)| u128::from(index))
}

/// `(os.stat(path).st_dev, os.stat(path).st_ino)` as `os.path.samefile` compares them (store/ledger.py `_same_file`):
/// the volume's serial number and the file index, links followed. None where `stat` would raise OSError.
pub fn file_identity(path: &Path) -> Option<(u32, u64)> {
    information(path).map(identity)
}

/// Prepare an absolute image path once for the host pump. Reopen it on
/// each look so an installer replacing the file is still detected.
pub fn image_probe(path: &Path) -> impl Fn() -> Option<(u32, u64)> + use<> {
    let name = wide_file(path);
    move || information_at(&name).map(identity)
}

fn identity(found: BY_HANDLE_FILE_INFORMATION) -> (u32, u64) {
    (
        found.dwVolumeSerialNumber,
        (u64::from(found.nFileIndexHigh) << 32) | u64::from(found.nFileIndexLow),
    )
}
