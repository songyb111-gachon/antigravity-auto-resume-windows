//! `Path.is_symlink()` as the bundled Python reads it on Windows: the one link probe of the core (D3).
//!
//! A link is a reparse point whose tag is `IO_REPARSE_TAG_SYMLINK`, and nothing else. A junction
//! (`IO_REPARSE_TAG_MOUNT_POINT`) - a moved profile, a folder linked elsewhere - is a folder to Python 3.12 and later,
//! and so to the core wherever the reference asks `is_symlink()`: car-store's "State paths must not be symbolic links"
//! and car-config's `Paths.ensure()`, `claim_home()`, `owns_home()` and the Codex folders. Rust's
//! `FileType::is_symlink()` counts every name-surrogate tag, junctions included, and std gives no reparse tag, so
//! the tag is read the way CPython's `os.lstat` reads it (`win32_xstat_slow_impl`): `CreateFileW` with
//! `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` and `GetFileInformationByHandleEx(FileAttributeTagInfo)`,
//! falling back to `FindFirstFileW` where the file cannot be opened (access denied, a sharing violation).
//!
//! What the reference's `config.is_link` asks - any reparse point at all - is a different question and is car-config's
//! own (`paths::is_link`, attributes only); it needs no tag.
//!
//! car-store and car-config do not depend on this crate (PLAN 1.3): each defines the trait it takes (`Links`), and the
//! harness and the entry points implement both over [`is_symlink`].

use std::path::Path;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FileAttributeTagInfo, FindClose, FindFirstFileW,
    GetFileInformationByHandleEx, WIN32_FIND_DATAW,
};
use windows::core::{HRESULT, PCWSTR};

use crate::paths::wide_file;

/// `IO_REPARSE_TAG_SYMLINK`.
pub const SYMLINK_TAG: u32 = 0xA000_000C;
/// `IO_REPARSE_TAG_MOUNT_POINT`: a junction.
pub const MOUNT_POINT_TAG: u32 = 0xA000_0003;

/// Whether Python's `Path(path).is_symlink()` is true: false for a path that cannot be looked at, for a junction and
/// for any other reparse point that is not a symbolic link.
pub fn is_symlink(path: &Path) -> bool {
    reparse_tag(path) == Some(SYMLINK_TAG)
}

/// The bit of a reparse tag that says the point is a name surrogate: it stands for another file system entity by name
/// (a symbolic link, a junction), as against a placeholder, a dedup point or the like, which are the file itself.
pub const NAME_SURROGATE_BIT: u32 = 0x2000_0000;

/// Whether `path` is a symbolic link or a junction - any reparse point that is a name surrogate - and not another
/// kind of reparse point (a cloud placeholder is a file of its own). What a state or log folder must not be, where
/// `is_symlink` alone lets a junction through (F1, AUDIT-v0628).
pub fn is_name_surrogate(path: &Path) -> bool {
    reparse_tag(path).is_some_and(|tag| tag & NAME_SURROGATE_BIT != 0)
}

/// The reparse tag of `path` itself, not followed; None for no reparse point or a path that cannot be looked at.
pub fn reparse_tag(path: &Path) -> Option<u32> {
    use std::os::windows::fs::MetadataExt;
    // A path that is no reparse point needs no call: the attributes std reads say so.
    let attributes = std::fs::symlink_metadata(path).ok()?.file_attributes();
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
        return None;
    }
    let name = wide_file(path);
    let opened = crate::files::open_attributes(
        &name,
        FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0,
    );
    let handle = match opened {
        Ok(Some(handle)) => handle,
        Ok(None) => return None,
        Err(error) => {
            let denied = HRESULT::from_win32(ERROR_ACCESS_DENIED.0);
            let busy = HRESULT::from_win32(ERROR_SHARING_VIOLATION.0);
            if error.code() != denied && error.code() != busy {
                return None;
            }
            return found_tag(&name);
        }
    };
    let mut information = FILE_ATTRIBUTE_TAG_INFO::default();
    // SAFETY: `handle` is open and `information` is a FILE_ATTRIBUTE_TAG_INFO of the size given.
    let read = unsafe {
        GetFileInformationByHandleEx(
            handle.raw(),
            FileAttributeTagInfo,
            (&mut information as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of::<FILE_ATTRIBUTE_TAG_INFO>() as u32,
        )
    };
    drop(handle);
    (read.is_ok() && information.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
        .then_some(information.ReparseTag)
}

/// The tag a directory listing gives (`WIN32_FIND_DATAW.dwReserved0`), for a file that cannot be opened.
fn found_tag(name: &[u16]) -> Option<u32> {
    let mut data = WIN32_FIND_DATAW::default();
    // SAFETY: `name` is NUL-terminated; `data` is a writable WIN32_FIND_DATAW; the search handle FindFirstFileW gives
    // is closed at once with FindClose.
    unsafe {
        let search = FindFirstFileW(PCWSTR(name.as_ptr()), &mut data).ok()?;
        let _ = FindClose(search);
    }
    (data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0).then_some(data.dwReserved0)
}
