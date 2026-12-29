//! Only the presence probe, the system's path lookup, console signals and
//! the hash of a published file need Windows calls here.
use std::{path::PathBuf, ptr, sync::atomic::Ordering};
use windows_sys::Win32::{
    Foundation::{ERROR_ENVVAR_NOT_FOUND, GetLastError, SetLastError},
    Security::Cryptography::CryptHashCertificate2,
    System::{Console::*, Environment::GetEnvironmentVariableW},
};

pub fn has_address() -> Option<bool> {
    present(windows_sys::w!("ANTIGRAVITY_LS_ADDRESS"))
}

pub fn has_extension_list() -> Option<bool> {
    present(windows_sys::w!("PATHEXT"))
}

fn present(name: *const u16) -> Option<bool> {
    // SAFETY: both callers supply terminated literals. There is no output
    // buffer. Even an explicitly empty value counts as present.
    unsafe {
        SetLastError(0);
        if GetEnvironmentVariableW(name, ptr::null_mut(), 0) != 0 {
            return Some(true);
        }
        match GetLastError() {
            ERROR_ENVVAR_NOT_FOUND => Some(false),
            0 => Some(true),
            _ => None,
        }
    }
}

unsafe extern "C" {
    fn _wsearchenv_s(name: *const u16, variable: *const u16, result: *mut u16, size: usize) -> i32;
}

/// Let the runtime search PATH. Never enumerate the environment.
pub fn search(name: &str) -> Option<Option<PathBuf>> {
    let mut result = vec![0u16; 32768];
    let name: Vec<_> = name.encode_utf16().chain([0]).collect();
    // SAFETY: terminated input strings and the exact capacity in wide characters.
    let code = unsafe {
        _wsearchenv_s(
            name.as_ptr(),
            windows_sys::w!("PATH"),
            result.as_mut_ptr(),
            result.len(),
        )
    };
    match code {
        2 => Some(None), // ENOENT
        0 => {
            let end = result.iter().position(|&unit| unit == 0)?;
            let path = String::from_utf16(result.get(..end)?).ok()?;
            Some(Some(PathBuf::from(path)))
        }
        _ => None,
    }
}

extern "system" fn control(code: u32) -> i32 {
    if matches!(
        code,
        CTRL_C_EVENT
            | CTRL_BREAK_EVENT
            | CTRL_CLOSE_EVENT
            | CTRL_LOGOFF_EVENT
            | CTRL_SHUTDOWN_EVENT
    ) {
        super::STOP_SIGNAL.store(true, Ordering::SeqCst);
        1
    } else {
        0
    }
}

pub fn listen() {
    // A GUI program has no console of its own. Attach only if the parent
    // already has one. No console is allocated.
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
        SetConsoleCtrlHandler(None, 0);
        SetConsoleCtrlHandler(Some(control), 1);
    }
}

pub fn digest(data: &[u8]) -> Option<String> {
    let mut hash = [0u8; 32];
    let mut size = 32;
    let len = u32::try_from(data.len()).ok()?;
    // SAFETY: both buffers are live for the call and sized in bytes.
    let ok = unsafe {
        CryptHashCertificate2(
            windows_sys::w!("SHA256"),
            0,
            ptr::null_mut(),
            data.as_ptr(),
            len,
            hash.as_mut_ptr(),
            &mut size,
        )
    };
    (ok != 0 && size == 32).then(|| hash.iter().map(|b| format!("{b:02x}")).collect())
}

#[test]
fn console_stop() {
    assert_eq!(control(99), 0);
    for signal in [CTRL_C_EVENT, CTRL_BREAK_EVENT, CTRL_CLOSE_EVENT] {
        assert_eq!(control(signal), 1);
        assert!(super::STOP_SIGNAL.swap(false, Ordering::SeqCst));
    }
}
