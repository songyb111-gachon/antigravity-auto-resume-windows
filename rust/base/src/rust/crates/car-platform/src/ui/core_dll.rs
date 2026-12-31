//! The host side of ABI 1. Keep the module loaded for process life. The watcher
//! and outstanding action workers may still be executing in it at shutdown.
use std::{env, os::windows::ffi::OsStrExt};

use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    SetDefaultDllDirectories,
};
use windows::core::{PCSTR, PCWSTR};

pub const DLL: &str = include!("../../../car-brand/src/product.in").library;
pub const ABI: i32 = 1;
type Request = unsafe extern "C" fn(*const u8, usize, *mut usize) -> *mut u8;
type Release = unsafe extern "C" fn(*mut u8, usize);

pub struct Core {
    start: Request,
    stop: unsafe extern "C" fn() -> i32,
    bridge: Request,
    next: unsafe extern "C" fn(u32, *mut usize) -> *mut u8,
    post: Request,
    free: Release,
}

fn companion(
    executable: &std::path::Path,
) -> (
    std::path::PathBuf,
    windows::Win32::System::LibraryLoader::LOAD_LIBRARY_FLAGS,
) {
    (
        executable.with_file_name(DLL),
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
    )
}
impl Core {
    pub fn load() -> Result<Self, String> {
        // SAFETY: restrict subsequent loads before resolving any host import.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|e| format!("SetDefaultDllDirectories error {}", e.code().0 & 0xffff))?;
        let (file, flags) = companion(&env::current_exe().map_err(|e| e.to_string())?);
        if !file.is_absolute() || !file.is_file() {
            return Err("no such file".into());
        }
        let wide: Vec<_> = file.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: terminated absolute path to our own companion. Only its
        // directory and System32 can supply imports. No FreeLibrary on success.
        let module = unsafe { LoadLibraryExW(PCWSTR(wide.as_ptr()), None, flags) }
            .map_err(|e| format!("LoadLibraryExW error {}", e.code().0 & 0xffff))?;
        macro_rules! export {
            ($name:literal, $ty:ty) => {{
                // SAFETY: the six fixed NUL-terminated names and exact function
                // signatures of car-host's export_core!. No address escapes.
                unsafe {
                    let address = GetProcAddress(module, PCSTR(concat!($name, "\0").as_ptr()))
                        .ok_or(concat!("missing ", $name))?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(address)
                }
            }};
        }
        Ok(Self {
            start: export!("car_start", Request),
            stop: export!("car_stop", unsafe extern "C" fn() -> i32),
            bridge: export!("car_bridge", Request),
            next: export!(
                "car_next_event",
                unsafe extern "C" fn(u32, *mut usize) -> *mut u8
            ),
            post: export!("car_post_action", Request),
            free: export!("car_free", Release),
        })
    }
    fn take(&self, call: impl FnOnce(*mut usize) -> *mut u8) -> Option<String> {
        let mut size = 0;
        let address = call(&mut size);
        if address.is_null() {
            return None;
        }
        let _reply = Reply(address, size, self.free);
        if size > i32::MAX as usize {
            return None;
        }
        // SAFETY: the ABI promises this many bytes until car_free. The guard
        // lives until the owned copy has been made, also on early return.
        let bytes = unsafe { std::slice::from_raw_parts(address, size) };
        Some(String::from_utf8_lossy(bytes).into_owned())
    }
    fn request(&self, f: Request, text: &str) -> Option<String> {
        // SAFETY: the request is borrowed for the call, the out length is local.
        self.take(|out| unsafe { f(text.as_ptr(), text.len(), out) })
    }
    pub fn start(&self, request: &str) -> Option<String> {
        self.request(self.start, request)
    }
    pub fn bridge(&self, request: &str) -> Option<String> {
        self.request(self.bridge, request)
    }
    pub fn post(&self, request: &str) -> Option<String> {
        self.request(self.post, request)
    }
    pub fn next(&self, millis: u32) -> Option<String> {
        // SAFETY: the out length belongs to take.
        self.take(|out| unsafe { (self.next)(millis, out) })
    }
    pub fn stop(&self) -> i32 {
        // SAFETY: the export takes no pointer.
        unsafe { (self.stop)() }
    }
}

struct Reply(*mut u8, usize, Release);
impl Drop for Reply {
    fn drop(&mut self) {
        // SAFETY: exact original address and length, released once.
        unsafe { (self.2)(self.0, self.1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{ptr, sync::Mutex};
    static RELEASED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
    unsafe extern "C" fn echo(p: *const u8, n: usize, out: *mut usize) -> *mut u8 {
        // SAFETY: request lends these bytes and a writable out length.
        unsafe {
            *out = n;
            let bytes = std::slice::from_raw_parts(p, n).to_vec().into_boxed_slice();
            Box::into_raw(bytes).cast()
        }
    }

    unsafe extern "C" fn next(ms: u32, out: *mut usize) -> *mut u8 {
        if ms == 250 {
            return ptr::null_mut();
        }
        // SAFETY: see echo. A synthetic oversized length must not be read.
        unsafe {
            *out = if ms == 0 { 1 } else { usize::MAX };
            Box::into_raw(Box::new(*b"x")).cast()
        }
    }
    unsafe extern "C" fn free(p: *mut u8, n: usize) {
        let len = if n == usize::MAX { 1 } else { n };
        // SAFETY: the oversized synthetic reply has one byte. All the
        // other slices have exactly the length returned by echo or next.
        unsafe { drop(Box::from_raw(ptr::slice_from_raw_parts_mut(p, len))) };
        RELEASED.lock().unwrap().push(n)
    }
    unsafe extern "C" fn stop() -> i32 {
        -1
    }
    #[test]
    fn every_non_null_reply_goes_back_once_with_its_length() {
        let core = Core {
            start: echo,
            bridge: echo,
            post: echo,
            next,
            free,
            stop,
        };
        assert_eq!(core.start("한").as_deref(), Some("한"));
        assert_eq!(core.bridge("").as_deref(), Some(""));
        assert_eq!(core.post("x").as_deref(), Some("x"));
        assert_eq!(core.stop(), -1);
        assert_eq!(core.next(250), None);
        assert_eq!(core.next(0).as_deref(), Some("x"));
        assert_eq!(core.next(1), None);
        assert_eq!(*RELEASED.lock().unwrap(), [3, 0, 1, 1, usize::MAX]);
    }
}

#[test]
fn ledger_core_companion_is_absolute_and_searches_only_beside_it_and_system32() {
    let exe = env::current_exe().unwrap();
    let (path, flags) = companion(&exe);
    assert!(path.is_absolute());
    assert_eq!(path, exe.parent().unwrap().join("car_core.dll"));
    assert_eq!(flags.0, 0x100 | 0x800);
}
