//! One file handle for the identity and (when requested) both copies of a shared header.
use super::*;
use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
use std::sync::atomic::{Ordering, fence};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_READ, MapViewOfFile, PAGE_READONLY, UnmapViewOfFile,
};

type Copies = [[u32; 12]; 2];

fn regular(info: &BY_HANDLE_FILE_INFORMATION) -> bool {
    info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 && info.nNumberOfLinks == 1
}

/// Identity of an ordinary file with just one name. Never follow a reparse point.
pub fn regular_identity(path: &Path) -> Option<(u32, u64)> {
    let file = open_attributes(&wide_file(path), FILE_FLAG_OPEN_REPARSE_POINT.0).ok()??;
    let info = inspect(file.raw(), None)?;
    regular(&info).then(|| identity(info))
}

/// Read the first 48-byte header, then the second. ReadFile
/// need not see another process's mapped writes. No view or handle escapes.
pub fn mapped_header(path: &Path) -> Option<((u32, u64), Copies)> {
    let file = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let mut copies = Copies::default();
    let info = inspect(HANDLE(file.as_raw_handle()), Some(&mut copies))?;
    Some((identity(info), copies))
}

pub(super) fn inspect(
    handle: HANDLE,
    copies: Option<&mut Copies>,
) -> Option<BY_HANDLE_FILE_INFORMATION> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the caller owns the live file throughout. The metadata buffer is
    // local. Map only a checked prefix, read-only, at the aligned start of the
    // file. Read volatile copies without forming references into shared memory.
    // Once mapped there is no early return before unmapping the original view.
    unsafe {
        GetFileInformationByHandle(handle, &mut info).ok()?;
        if let Some([first, second]) = copies {
            let bytes = size_of::<Copies>();
            if !regular(&info) || (info.nFileSizeHigh == 0 && info.nFileSizeLow < bytes as u32) {
                return None;
            }
            let mapping =
                Handle::new(CreateFileMappingW(handle, None, PAGE_READONLY, 0, 0, None).ok()?)?;
            let view = MapViewOfFile(mapping.raw(), FILE_MAP_READ, 0, 0, bytes);
            if view.Value.is_null() {
                return None;
            }
            let start = view.Value.cast::<[u32; 12]>();
            *first = start.read_volatile();
            fence(Ordering::SeqCst);
            *second = start.add(1).read_volatile();
            UnmapViewOfFile(view).ok()?;
        }
    }
    Some(info)
}
