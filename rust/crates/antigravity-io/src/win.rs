//! The Windows calls the standard library has no safe word for. Each is one call with buffers of this module's own,
//! and nothing of it leaves the module but plain values.
use std::fs::File;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;

const LOWER: u32 = 0x0000_0100; // LCMAP_LOWERCASE
const SYSTEM_RANDOM: u32 = 0x0000_0002; // BCRYPT_USE_SYSTEM_PREFERRED_RNG

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetTickCount64() -> u64;
    fn LCMapStringEx(
        locale: *const u16,
        flags: u32,
        source: *const u16,
        source_length: i32,
        target: *mut u16,
        target_length: i32,
        version: *const core::ffi::c_void,
        reserved: *const core::ffi::c_void,
        sort: isize,
    ) -> i32;
}
#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(
        algorithm: *const core::ffi::c_void,
        buffer: *mut u8,
        length: u32,
        flags: u32,
    ) -> i32;
}

/// Time since Windows started. It never goes back, nobody can set it, and Windows documents that it counts the time the PC
/// sleeps, which the standard library does not promise of `Instant`.
pub fn since_boot() -> Duration {
    // SAFETY: no argument, no failure.
    Duration::from_millis(unsafe { GetTickCount64() })
}

/// What kind of link an opened entry is. `None` where Windows does not say.
pub fn link_kind(entry: &File) -> Option<u32> {
    let mut found = [0u32; 2]; // FILE_ATTRIBUTE_TAG_INFO: the attributes, then the tag
    // SAFETY: a live handle, and a buffer of the eight bytes this class writes.
    let ok = unsafe {
        GetFileInformationByHandleEx(entry.as_raw_handle(), 9, found.as_mut_ptr().cast(), 8)
    };
    (ok != 0).then_some(found[1])
}

/// 32 fresh lowercase hex digits (`uuid4().hex` in the reference). `None` where Windows gives no random bytes.
pub fn nonce() -> Option<String> {
    let mut bytes = [0u8; 16];
    // SAFETY: the buffer is this function's and as long as it says; no algorithm handle is needed with this flag.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null(),
            bytes.as_mut_ptr(),
            bytes.len() as u32,
            SYSTEM_RANDOM,
        )
    };
    (status == 0).then(|| bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Lower case as Windows itself makes it for no language in particular, which is what Python's `os.path.normcase` asks for.
/// Rust's own lower case differs for a few letters, and the key of a folder has to be the published one.
pub fn lower(text: &[u16]) -> Option<Vec<u16>> {
    if text.is_empty() {
        return Some(Vec::new());
    }
    let length = i32::try_from(text.len()).ok()?;
    let mut out = vec![0u16; text.len()];
    let invariant = [0u16];
    // SAFETY: both buffers live through the call and are as long as they say. This mapping keeps the length, and Windows
    // fails the call where the target is too short.
    let made = unsafe {
        LCMapStringEx(
            invariant.as_ptr(),
            LOWER,
            text.as_ptr(),
            length,
            out.as_mut_ptr(),
            length,
            std::ptr::null(),
            std::ptr::null(),
            0,
        )
    };
    (made == length).then_some(out)
}

// FILE_ID_INFO is a volume serial number followed by a 128-bit file identifier.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FileId {
    volume: u64,
    index: [u8; 16],
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandleEx(
        handle: *mut core::ffi::c_void,
        class: i32,
        data: *mut core::ffi::c_void,
        length: u32,
    ) -> i32;
    fn SetFileInformationByHandle(
        handle: *mut core::ffi::c_void,
        class: i32,
        data: *const core::ffi::c_void,
        length: u32,
    ) -> i32;
}

// Like car_machine::pyfile::extended, only for the Windows call. The target is already absolute.
pub(crate) fn rename_target(path: &std::path::Path) -> std::path::PathBuf {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Component, Prefix};
    let name = || path.as_os_str().encode_wide();
    if name().count() <= 239 {
        return path.to_owned();
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return path.to_owned();
    };
    let (head, skip) = match prefix.kind() {
        Prefix::Disk(_) => (r"\\?\", 0),
        Prefix::UNC(..) => (r"\\?\UNC\", 2),
        _ => return path.to_owned(),
    };
    let wide: Vec<_> = head.encode_utf16().chain(name().skip(skip)).collect();
    std::ffi::OsString::from_wide(&wide).into()
}

/// Rename the very file this handle holds. `to` is a whole path, and nothing that stands there is replaced.
pub(crate) fn rename_held(file: &File, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    // FILE_RENAME_INFO on 64-bit Windows: flags at 0, no root folder at 8, the name's length in bytes at 16, the name at 20.
    const _: () = assert!(size_of::<usize>() == 8);
    const NAME: usize = 20;
    let name: Vec<u8> = to
        .as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect();
    let length = u32::try_from(name.len()).map_err(std::io::Error::other)?;
    let mut data = vec![0_u8; NAME - 4];
    data.extend(length.to_le_bytes());
    data.extend(name);
    data.extend([0, 0]);
    let size = u32::try_from(data.len()).map_err(std::io::Error::other)?;
    // The structure begins with fields of eight bytes.
    let words: Vec<u64> = data
        .chunks(8)
        .map(|part| {
            let mut word = [0; 8];
            for (out, byte) in word.iter_mut().zip(part) {
                *out = *byte;
            }
            u64::from_le_bytes(word)
        })
        .collect();
    // SAFETY: the borrowed file stays open, and `words` holds the whole structure, aligned, for the time of the call.
    // FileRenameInfo is 3.
    let ok =
        unsafe { SetFileInformationByHandle(file.as_raw_handle(), 3, words.as_ptr().cast(), size) };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) fn file_id(file: &std::fs::File) -> std::io::Result<FileId> {
    let mut id = FileId {
        volume: 0,
        index: [0; 16],
    };
    // SAFETY: the borrowed file remains open and FileIdInfo (18) writes this exact C layout.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            18,
            (&raw mut id).cast(),
            std::mem::size_of::<FileId>() as u32,
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(id)
    }
}

impl FileId {
    pub(crate) fn bytes(self) -> [u8; 24] {
        let mut bytes = [0; 24];
        for (out, b) in bytes
            .iter_mut()
            .zip(self.volume.to_le_bytes().into_iter().chain(self.index))
        {
            *out = b;
        }
        bytes
    }
}
