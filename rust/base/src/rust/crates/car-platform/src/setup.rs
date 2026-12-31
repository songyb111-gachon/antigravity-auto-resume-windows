//! Process-local services for the stand-alone archive carrier.
use std::{
    path::PathBuf,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::HMODULE,
        System::{
            Console::{GetConsoleProcessList, SetConsoleCtrlHandler},
            LibraryLoader::*,
            ProcessStatus::K32EnumProcessModules,
            SystemInformation::GetSystemDirectoryW,
            Threading::GetCurrentProcess,
        },
    },
    core::{BOOL, PCWSTR, w},
};

pub fn system32_only() -> bool {
    // SAFETY: no borrowed state escapes these calls. Empty means remove the cwd.
    unsafe {
        SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok()
            && SetDllDirectoryW(w!("")).is_ok()
    }
}

/// Load every DLL this program was linked to load late, and find every function it takes from each: the name of the first
/// that cannot be had. After an Ok no late import can fail, which would end the program with an exception nothing here
/// can catch; before it none may be called. The DLLs stay loaded. Ok where nothing was linked so (every other program).
pub fn load_late() -> Result<(), String> {
    use windows::{Win32::System::LibraryLoader::GetProcAddress, core::PCSTR};
    // SAFETY: the null module is this x64 executable, mapped whole and read-only for the life of the process, and its
    // headers and delay import table (directory 13: name at 4, name table at 16, both ending with a zero) are the linker's.
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else {
            return Err("its own image".into());
        };
        let base = module.0.cast::<u8>().cast_const();
        let long = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
        let mut row = long(long(60) + 24 + 112 + 13 * 8);
        while row != 0 && long(row + 4) != 0 {
            let name = PCSTR(base.add(long(row + 4)));
            let failed = || String::from_utf8_lossy(name.as_bytes()).into_owned();
            let dll =
                LoadLibraryExA(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| failed())?;
            let mut at = long(row + 16);
            loop {
                let symbol = base.add(at).cast::<u64>().read_unaligned();
                if symbol == 0 {
                    break;
                }
                let wanted = if symbol >> 63 == 1 {
                    PCSTR((symbol & 0xffff) as *const u8)
                } else {
                    PCSTR(base.add(symbol as usize + 2))
                };
                GetProcAddress(dll, wanted).ok_or_else(failed)?;
                at += 8;
            }
            row += 32;
        }
    }
    Ok(())
}

/// Read the filesystem's spelling, including any available 8.3 aliases.
pub fn short_path(path: &std::path::Path) -> Option<PathBuf> {
    spelled(path, true)
}

/// The same place without 8.3 aliases; None where nothing is there.
pub fn long_path(path: &std::path::Path) -> Option<PathBuf> {
    spelled(path, false)
}

/// The temporary folder as .NET names it, which is how the bootstrap and the setup before this one say it: where TEMP is
/// spelled with an 8.3 alias (`RUNNER~1`), the whole names.
pub fn temp() -> PathBuf {
    let raw = std::env::temp_dir();
    long_path(&raw).unwrap_or(raw)
}

fn spelled(path: &std::path::Path, short: bool) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Storage::FileSystem::{GetLongPathNameW, GetShortPathNameW};
    let name = windows::core::HSTRING::from(path.as_os_str());
    let mut buf = vec![0; 32768];
    // SAFETY: the binding passes the buffer's size, and name is terminated.
    let n = unsafe {
        if short {
            GetShortPathNameW(&name, Some(&mut buf))
        } else {
            GetLongPathNameW(&name, Some(&mut buf))
        }
    } as usize;
    (n > 0 && n < buf.len()).then(|| std::ffi::OsString::from_wide(&buf[..n]).into())
}
/// Release only the still-matching answer. Read and mark for deletion on
/// one exclusive handle so a later setup's replacement cannot be removed.
pub fn return_claim(home: &std::path::Path, token: &str) -> std::io::Result<()> {
    use std::{
        io::Read,
        os::windows::{
            fs::{MetadataExt, OpenOptionsExt},
            io::AsRawHandle,
        },
    };
    use windows::Win32::{
        Foundation::{GENERIC_READ, HANDLE},
        Storage::FileSystem::{
            DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
            FILE_FLAG_OPEN_REPARSE_POINT, FileDispositionInfo, SetFileInformationByHandle,
        },
    };
    if token.len() != 32
        || !token
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    {
        return Ok(());
    }
    let mut file = std::fs::OpenOptions::new()
        .access_mode(GENERIC_READ.0 | DELETE.0)
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(home.join(".setup-claim"))?;
    let m = file.metadata()?;
    if !m.is_file() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 || m.len() != 32 {
        return Ok(());
    }
    let mut bytes = [0; 32];
    file.read_exact(&mut bytes)?;
    if bytes == token.as_bytes() {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: file owns this exclusive handle and info is the exact
        // FileDispositionInfo layout for the duration of the call.
        unsafe {
            SetFileInformationByHandle(
                HANDLE(file.as_raw_handle()),
                FileDispositionInfo,
                std::ptr::from_ref(&info).cast(),
                size_of_val(&info) as u32,
            )
        }?;
    }
    Ok(())
}
pub fn system_cmd() -> std::io::Result<PathBuf> {
    Ok(system_directory()?.join("cmd.exe"))
}

pub fn system_directory() -> std::io::Result<PathBuf> {
    let mut path = vec![0; 32768];
    // SAFETY: the binding passes the supplied slice's size.
    let n = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
    if n == 0 || n >= path.len() {
        return Err(std::io::Error::last_os_error());
    }
    Ok(PathBuf::from(String::from_utf16_lossy(&path[..n])))
}

/// The executable's own read-only RT_RCDATA 101 remains mapped for its lifetime.
pub fn archive_resource() -> Option<&'static [u8]> {
    // SAFETY: integer resource identifiers (MAKEINTRESOURCE), null module is
    // this executable. LockResource returns exactly SizeofResource bytes.
    unsafe {
        let key = FindResourceW(None, PCWSTR(101 as *const u16), PCWSTR(10 as *const u16));
        if key.0.is_null() {
            return None;
        }
        let n = SizeofResource(None, key) as usize;
        if n == 0 || n > isize::MAX as usize {
            return None;
        }
        let data = LockResource(LoadResource(None, key).ok()?);
        if data.is_null() {
            return None;
        }
        Some(std::slice::from_raw_parts(data.cast(), n))
    }
}

/// Report only modules of this process for the loader audit.
pub fn loaded_modules() -> std::io::Result<Vec<String>> {
    let mut modules = vec![HMODULE::default(); 128];
    let size = std::mem::size_of::<HMODULE>();
    loop {
        let mut needed = 0;
        // SAFETY: byte count covers only the live buffer, pseudo handle is ours.
        unsafe {
            K32EnumProcessModules(
                GetCurrentProcess(),
                modules.as_mut_ptr(),
                (modules.len() * size) as u32,
                &mut needed,
            )
            .ok()?
        };
        let count = needed as usize / size;
        if count <= modules.len() {
            modules.truncate(count);
            break;
        }
        modules.resize(count, HMODULE::default());
    }
    let mut buf = vec![0; 32768];
    modules
        .into_iter()
        .map(|module| {
            // SAFETY: these handles are only queried, never dereferenced or freed.
            let n = unsafe { GetModuleFileNameW(Some(module), &mut buf) } as usize;
            if n == 0 || n >= buf.len() {
                return Err(std::io::Error::last_os_error());
            }
            Ok(String::from_utf16_lossy(&buf[..n]))
        })
        .collect()
}

pub fn console_processes() -> u32 {
    // SAFETY: the binding passes the array length.
    unsafe { GetConsoleProcessList(&mut [0; 2]) }
}

#[cfg(feature = "ui")]
pub fn tell(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
    let line: Vec<_> = text.encode_utf16().chain([0]).collect();
    // SAFETY: both strings are terminated and live throughout the modal call.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(line.as_ptr()),
            crate::wide_name::wide_name!(include!("../../car-brand/src/product.in").name),
            MB_ICONERROR,
        );
    }
}

static CLOSED: OnceLock<Instant> = OnceLock::new();
static DONE: AtomicBool = AtomicBool::new(false);
static OUTLIVE: AtomicBool = AtomicBool::new(false);

pub fn closing() -> bool {
    CLOSED.get().is_some()
}
pub fn left() -> Duration {
    Duration::from_millis(4500)
        .saturating_sub(CLOSED.get().map_or(Duration::ZERO, Instant::elapsed))
}
pub fn outlive_ctrl_c() {
    OUTLIVE.store(true, Ordering::Release)
}
pub fn wait_parent(pid: u32) {
    const SYNCHRONIZE: u32 = 0x00100000;
    if crate::realworld::stand_in_processes().is_none()
        && let Some(parent) = crate::win::open_process(SYNCHRONIZE, pid)
    {
        crate::win::wait(parent.raw(), 15_000);
    }
}
pub fn cleaned() {
    DONE.store(true, Ordering::Release)
}
pub fn watch() {
    // SAFETY: installed once for the carrier's lifetime. Only static state.
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(heard), true);
    }
}
extern "system" fn heard(kind: u32) -> BOOL {
    std::panic::catch_unwind(|| match kind {
        0 | 1 => OUTLIVE.load(Ordering::Acquire).into(),
        2 | 5 | 6 => {
            CLOSED.get_or_init(Instant::now);
            while !DONE.load(Ordering::Acquire) && !left().is_zero() {
                std::thread::sleep(left().min(Duration::from_millis(10)));
            }
            false.into()
        }
        _ => false.into(),
    })
    .unwrap_or_default()
}

#[cfg(test)]
#[test]
fn a_short_spelling_of_the_temporary_folder_is_said_whole() {
    let folder =
        std::env::temp_dir().join(format!("car long name of a test {}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let whole = long_path(&folder);
    // Where the disk keeps no aliases the short spelling is the whole one.
    let back = short_path(&folder).and_then(|short| long_path(&short));
    std::fs::remove_dir(&folder).unwrap();
    assert!(
        whole
            .as_ref()
            .unwrap()
            .ends_with(folder.file_name().unwrap())
    );
    assert_eq!(back, whole);
    assert_eq!(whole.unwrap().parent().unwrap(), temp());
    assert_eq!(long_path(&folder), None, "nothing is there any more");
}

#[cfg(test)]
mod tests;
