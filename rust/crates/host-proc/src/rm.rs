//! Restart Manager query for processes holding a file open (`win/inventory.py resource_users`).
//! Read-only inventory only: never calls shutdown, restart or registration-for-restart functions.
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{null, null_mut};

const ERROR_SUCCESS: u32 = 0;
const ERROR_MORE_DATA: u32 = 234;
const MAX_PROCESSES: u32 = 1024;
const MAX_TRIES: usize = 3;
const SESSION_KEY_LEN: usize = 33;
const APP_NAME_LEN: usize = 256;
const SVC_NAME_LEN: usize = 64;

#[repr(C)]
#[derive(Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UniqueProcess {
    pid: u32,
    start_time: FileTime,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ProcessInfo {
    process: UniqueProcess,
    app_name: [u16; APP_NAME_LEN],
    service_short_name: [u16; SVC_NAME_LEN],
    app_type: i32,
    app_status: u32,
    ts_session_id: u32,
    restartable: i32,
}

impl Default for ProcessInfo {
    fn default() -> Self {
        Self {
            process: UniqueProcess {
                pid: 0,
                start_time: FileTime { low: 0, high: 0 },
            },
            app_name: [0; APP_NAME_LEN],
            service_short_name: [0; SVC_NAME_LEN],
            app_type: 0,
            app_status: 0,
            ts_session_id: 0,
            restartable: 0,
        }
    }
}

#[link(name = "rstrtmgr")]
unsafe extern "system" {
    fn RmStartSession(session: *mut u32, flags: u32, session_key: *mut u16) -> u32;
    fn RmRegisterResources(
        session: u32,
        files_count: u32,
        file_names: *const *const u16,
        applications_count: u32,
        applications: *const UniqueProcess,
        services_count: u32,
        service_names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        session: u32,
        needed: *mut u32,
        count: *mut u32,
        affected: *mut ProcessInfo,
        reboot_reasons: *mut u32,
    ) -> u32;
    fn RmEndSession(session: u32) -> u32;
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: the handle was returned by a successful RmStartSession and is closed once here.
        unsafe {
            RmEndSession(self.0);
        }
    }
}

fn wide_nul(path: &OsStr) -> Option<Vec<u16>> {
    let mut wide = Vec::new();
    for unit in path.encode_wide() {
        if unit == 0 {
            return None;
        }
        wide.push(unit);
    }
    wide.push(0);
    Some(wide)
}

/// Whether any process currently holds `path` open, without opening `path` itself.
/// Returns `None` if Windows refuses the query, reports over 1,024 holders, or does not settle in 3 tries.
pub fn is_held(path: &Path) -> Option<bool> {
    // The CLI only asks if there was a holder, even where Windows
    // cannot give enough information to identify it.
    query(&[path], false).map(|rows| !rows.is_empty())
}

/// Return both parts of RM_UNIQUE_PROCESS. A pid alone could designate a replacement.
pub fn holders(paths: &[&Path]) -> Option<Vec<(u32, u64)>> {
    query(paths, true)
}

fn query(paths: &[&Path], identify: bool) -> Option<Vec<(u32, u64)>> {
    if paths.is_empty() {
        return Some(Vec::new());
    }
    if paths.len() > 4096 {
        return None;
    }
    let wide: Vec<_> = paths
        .iter()
        .map(|p| wide_nul(p.as_os_str()))
        .collect::<Option<_>>()?;
    let names: Vec<_> = wide.iter().map(|p| p.as_ptr()).collect();
    let n = u32::try_from(names.len()).ok()?;
    let mut handle: u32 = 0;
    let mut key = [0u16; SESSION_KEY_LEN];
    // SAFETY: valid out-pointer for the session handle and a 33-wchar key buffer (CCH_RM_SESSION_KEY + 1).
    if unsafe { RmStartSession(&mut handle, 0, key.as_mut_ptr()) } != ERROR_SUCCESS {
        return None;
    }
    let session = Session(handle);
    // SAFETY: names and all terminated paths live through registration.
    if unsafe { RmRegisterResources(session.0, n, names.as_ptr(), 0, null(), 0, null()) }
        != ERROR_SUCCESS
    {
        return None;
    }
    let mut needed: u32 = 0;
    let mut count: u32 = 0;
    let mut reasons: u32 = 0;
    // SAFETY: passing null `affected` with `count == 0` queries the required buffer size.
    let mut result =
        unsafe { RmGetList(session.0, &mut needed, &mut count, null_mut(), &mut reasons) };
    if result == ERROR_SUCCESS {
        return (!identify || count == 0 && reasons == 0).then(Vec::new);
    }
    for _ in 0..MAX_TRIES {
        if result != ERROR_MORE_DATA || needed == 0 || needed > MAX_PROCESSES {
            return None;
        }
        let len = usize::try_from(needed).ok()?;
        let mut entries = vec![ProcessInfo::default(); len];
        count = needed;
        // SAFETY: `entries` has room for `count` `RM_PROCESS_INFO` elements and stays valid for the call.
        result = unsafe {
            RmGetList(
                session.0,
                &mut needed,
                &mut count,
                entries.as_mut_ptr(),
                &mut reasons,
            )
        };
        if result == ERROR_SUCCESS {
            if identify && reasons != 0 {
                return None;
            }
            return entries
                .get(..usize::try_from(count).ok()?)?
                .iter()
                .map(|entry| {
                    let p = entry.process;
                    let time = u64::from(p.start_time.high) << 32 | u64::from(p.start_time.low);
                    (!identify || p.pid != 0 && time != 0).then_some((p.pid, time))
                })
                .collect();
        }
    }
    None
}

#[test]
fn process_info_matches_windows_layout() {
    assert_eq!(std::mem::size_of::<FileTime>(), 8);
    assert_eq!(std::mem::size_of::<UniqueProcess>(), 12);
    assert_eq!(std::mem::size_of::<ProcessInfo>(), 668);
}

#[test]
fn wide_nul_rejects_interior_nul() {
    assert!(wide_nul(OsStr::new("C:\\Work\\file.lock")).is_some());
    assert!(wide_nul(OsStr::new("C:\\Work\\bad\0.lock")).is_none());
}
