//! The Restart Manager, read and never used to restart anything (`win/inventory.py`).
//!
//! It answers one question - which processes hold a file open - and this product only ever asks it. Nothing here
//! shuts down, restarts or registers a restart.

use windows::Win32::Foundation::{ERROR_MORE_DATA, WIN32_ERROR};
use windows::Win32::System::RestartManager::{RM_PROCESS_INFO, RmGetList, RmRegisterResources};
use windows::core::PCWSTR;

use crate::paths::wide;
use car_machine::domain::errors::AdapterError;

/// A process that holds a resource: its id and creation FILETIME. Only these leave; names and content are not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Holder {
    pub pid: u32,
    pub created: u64,
}

/// Documented Restart Manager inventory ONLY. Never shutdown/restart APIs. Windows creates temporary session
/// metadata; `RmEndSession` always releases it. With several paths, all are registered in the one session, and the
/// answer is every process holding any of them, each once.
pub fn resource_users(paths: &[&str]) -> Result<Vec<Holder>, AdapterError> {
    let Ok(session) = crate::restart::start_session() else {
        return Err(AdapterError("resource_session_failed"));
    };
    let names: Vec<Vec<u16>> = paths.iter().map(|path| wide(path)).collect();
    let files: Vec<PCWSTR> = names.iter().map(|name| PCWSTR(name.as_ptr())).collect();
    // SAFETY: the NUL-terminated names outlive registration.
    let registered = unsafe { RmRegisterResources(session, Some(&files), None, None) };
    // SAFETY: inventory sets count to the length of the writable slice on every call.
    let result = inventory(registered, |array, needed, count| unsafe {
        RmGetList(session, needed, count, Some(array.as_mut_ptr()), &mut 0)
    });
    // The session started above, always ended.
    let _ = crate::restart::end_session(session);
    result
}

fn inventory(
    registered: WIN32_ERROR,
    mut list: impl FnMut(&mut [RM_PROCESS_INFO], &mut u32, &mut u32) -> WIN32_ERROR,
) -> Result<Vec<Holder>, AdapterError> {
    if registered != WIN32_ERROR(0) {
        return Err(AdapterError("resource_registration_failed"));
    }
    // The first array replaces the count probe. Larger lists still get three retries.
    let mut needed = 16;
    for attempt in 0..=3 {
        let mut array = vec![RM_PROCESS_INFO::default(); needed as usize];
        let mut count = needed;
        let answer = list(&mut array, &mut needed, &mut count);
        if answer == WIN32_ERROR(0) {
            return Ok(array[..count as usize]
                .iter()
                .map(|info| Holder {
                    pid: info.Process.dwProcessId,
                    created: (u64::from(info.Process.ProcessStartTime.dwHighDateTime) << 32)
                        | u64::from(info.Process.ProcessStartTime.dwLowDateTime),
                })
                .collect());
        }
        if attempt < 3 && (answer != ERROR_MORE_DATA || needed > 1024) {
            return Err(AdapterError("resource_inventory_failed"));
        }
    }
    Err(AdapterError("resource_inventory_unstable"))
}

#[cfg(test)]
mod tests;

/// Whether the Restart Manager functions `resource_users` calls can be resolved: a structural check that starts no
/// session and registers no resource. They are linked in (`rstrtmgr.dll` ships with every supported Windows), so this
/// asks that the library loads.
pub fn restart_manager_available() -> bool {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    use windows::core::{PCSTR, w};
    // SAFETY: loads a system DLL by name, from System32 only (kept loaded, as before), and asks it for each name
    // constant, NUL-terminated.
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("rstrtmgr.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return false;
        };
        [
            "RmStartSession\0",
            "RmRegisterResources\0",
            "RmGetList\0",
            "RmEndSession\0",
        ]
        .iter()
        .all(|name| GetProcAddress(library, PCSTR(name.as_ptr())).is_some())
    }
}
