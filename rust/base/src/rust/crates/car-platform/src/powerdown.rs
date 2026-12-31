//! The power action's Windows calls: may this account do it, is anyone here, and doing it (`win/powerdown.py`).
//!
//! `poweraction` says when; this is only how, and every call is a documented Win32 function, made from the
//! watcher's own process - no program is started, no task or service is made, and nothing needs an administrator:
//!
//! * the process's token, read (`GetTokenInformation(TokenPrivileges)`): does this account hold
//!   `SeShutdownPrivilege` at all?
//! * `GetPwrCapabilities`: does Windows report a sleep state (S1, S2 or S3), and hibernation with its file there?
//! * `GetLastInputInfo` and `GetTickCount`: how long since anybody used this PC - a time, no hook, nothing typed;
//! * `WTSEnumerateSessionsW`: how many other sessions are signed in - a count, no user name read;
//! * and, to act: `SeShutdownPrivilege` enabled on the process's own token, then `SetSuspendState` or
//!   `ExitWindowsEx(EWX_POWEROFF)` with a planned application's reason. Never a force flag.
//!
//! Nothing here acts while a test runs: `act` refuses whenever it is told to refuse ([`refuse_power_actions`]), when
//! it is built for a unit test, or when `CAR_NO_POWER_ACTION` is set - the reference refuses whenever `unittest` is
//! loaded. The tests of this crate never reach the two calls that act (`SetSuspendState`, `ExitWindowsEx`).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use windows::Win32::Foundation::{GetLastError, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LUID_AND_ATTRIBUTES, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::{SYSTEM_POWER_CAPABILITIES, SetSuspendState};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::RemoteDesktop::{
    WTS_SESSION_INFOW, WTSEnumerateSessionsW, WTSFreeMemory,
};
use windows::Win32::System::Shutdown::{EWX_POWEROFF, ExitWindowsEx, SHUTDOWN_REASON};
use windows::Win32::System::SystemInformation::GetTickCount;

use crate::win::{self, Handle};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::core::{PWSTR, w};

pub const SHTDN_REASON_MAJOR_APPLICATION: u32 = 0x0004_0000;
pub const SHTDN_REASON_FLAG_PLANNED: u32 = 0x8000_0000;
const ERROR_NOT_ALL_ASSIGNED: u32 = 1300;
const TOKEN_PRIVILEGES_CLASS: i32 = 3;
const WTS_ACTIVE: i32 = 0;
const WTS_DISCONNECTED: i32 = 4;

pub const SLEEP: &str = "sleep";
pub const HIBERNATE: &str = "hibernate";
pub const SHUT_DOWN: &str = "shut_down";
pub const NO_PRIVILEGE: &str = "no_privilege";
pub const NO_SLEEP_STATE: &str = "no_sleep_state";
pub const HIBERNATE_OFF: &str = "hibernate_off";

static REFUSE: AtomicBool = AtomicBool::new(false);
static LAST_ERROR: AtomicU32 = AtomicU32::new(0);
static HAS_LAST_ERROR: AtomicBool = AtomicBool::new(false);

/// From now on `act` does nothing and answers false (a test, a probe, a dry run).
pub fn refuse_power_actions() {
    REFUSE.store(true, Ordering::SeqCst);
}

/// The variable every test runner of this repository sets (tests/sitecustomize.py, scripts/test_parts.py,
/// tests/rustdiff/core.py): the reference refuses whenever "unittest" is in sys.modules, and a Rust process the
/// Python suite starts has no sys.modules, so the suite says it this way.
pub const NO_POWER_ACTION: &str =
    include!("../../car-brand/src/product.in").env_car_no_power_action;

fn refused() -> bool {
    cfg!(test) || REFUSE.load(Ordering::SeqCst) || std::env::var_os(NO_POWER_ACTION).is_some()
}

/// Whether `act` would refuse now, asked without acting (the guard's own test).
pub fn refuses() -> bool {
    refused()
}

/// The reason [`available_here`] gives while [`NO_POWER_ACTION`] is set (O4).
pub const TURNED_OFF: &str = "no_power_action";

/// O4 (the maintainer's answer of 2026-11-28, an intended difference from v0.6.26, which had no such switch): whether
/// [`NO_POWER_ACTION`] is set in this process's environment, so `act` never acts.
pub fn turned_off() -> bool {
    std::env::var_os(NO_POWER_ACTION).is_some()
}

/// What the product offers (the bridge's `power-action`, the watcher's check before it counts down): [`available`],
/// except that while [`NO_POWER_ACTION`] is set no action is available, with [`TURNED_OFF`] as the reason - the product
/// never offers or arms an action it will not take.
pub fn available_here(action: &str) -> (bool, Option<&'static str>) {
    if turned_off() && [SLEEP, HIBERNATE, SHUT_DOWN].contains(&action) {
        return (false, Some(TURNED_OFF));
    }
    available(action)
}

fn token(access: windows::Win32::Security::TOKEN_ACCESS_MASK) -> Option<Handle> {
    win::token_of(win::CURRENT_PROCESS, access.0)
}

fn shutdown_luid() -> Option<LUID> {
    let mut luid = LUID::default();
    // SAFETY: a name constant and a LUID of our own.
    unsafe { LookupPrivilegeValueW(None, w!("SeShutdownPrivilege"), &mut luid) }.ok()?;
    Some(luid)
}

/// Whether this process's token holds SeShutdownPrivilege, enabled or not: Some(true), Some(false), or None.
pub fn holds_shutdown_privilege() -> Option<bool> {
    let luid = shutdown_luid()?;
    let handle = token(TOKEN_QUERY)?;
    let buffer = win::token_bytes(handle.raw(), TOKEN_PRIVILEGES_CLASS, 4..=1 << 20);
    drop(handle);
    let buffer = buffer?;
    let count = u32::from_le_bytes(buffer[..4].try_into().ok()?) as usize;
    let entry = std::mem::size_of::<LUID_AND_ATTRIBUTES>();
    if 4 + count * entry > buffer.len() {
        return None;
    }
    for index in 0..count {
        let at = 4 + index * entry;
        let low = u32::from_le_bytes(buffer[at..at + 4].try_into().ok()?);
        let high = i32::from_le_bytes(buffer[at + 4..at + 8].try_into().ok()?);
        if low == luid.LowPart && high == luid.HighPart {
            return Some(true);
        }
    }
    Some(false)
}

fn capabilities() -> Option<SYSTEM_POWER_CAPABILITIES> {
    win::power_capabilities()
}

/// (true, None) when Windows lets this account do `action` on this PC now, else (false, why): no SeShutdownPrivilege
/// (for all three, before anything else is asked), no sleep state reported, or hibernation off (or its file
/// missing). An answer that cannot be had is not an offer.
pub fn available(action: &str) -> (bool, Option<&'static str>) {
    if ![SLEEP, HIBERNATE, SHUT_DOWN].contains(&action) {
        return (false, None);
    }
    if holds_shutdown_privilege() != Some(true) {
        return (false, Some(NO_PRIVILEGE));
    }
    if action == SHUT_DOWN {
        return (true, None);
    }
    let found = capabilities();
    if action == SLEEP {
        let ok = found
            .as_ref()
            .is_some_and(|f| f.SystemS1 || f.SystemS2 || f.SystemS3);
        return if ok {
            (true, None)
        } else {
            (false, Some(NO_SLEEP_STATE))
        };
    }
    let ok = found
        .as_ref()
        .is_some_and(|f| f.SystemS4 && f.HiberFilePresent);
    if ok {
        (true, None)
    } else {
        (false, Some(HIBERNATE_OFF))
    }
}

/// Seconds since anybody last used this PC's keyboard or mouse, or None.
pub fn idle_seconds() -> Option<f64> {
    let mut last = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: a structure of this frame with its size set; then a plain query.
    let (read, now) = unsafe { (GetLastInputInfo(&mut last).as_bool(), GetTickCount()) };
    if !read {
        return None;
    }
    Some(f64::from(now.wrapping_sub(last.dwTime)) / 1000.0) // both wrap after 49.7 days
}

/// How many sessions other than this one, and other than the services' session 0, are signed in - active or
/// disconnected - or None.
pub fn other_sessions() -> Option<usize> {
    let mut own = 0u32;
    let mut listing: *mut WTS_SESSION_INFOW = std::ptr::null_mut();
    let mut count = 0u32;
    // SAFETY: out values of this frame; the listing WTSEnumerateSessionsW allocates is read only at indexes below the
    // count it returned, and freed once with WTSFreeMemory.
    unsafe {
        ProcessIdToSessionId(std::process::id(), &mut own).ok()?;
        WTSEnumerateSessionsW(None, 0, 1, &mut listing, &mut count).ok()?;
        let total = (0..count as usize)
            .map(|index| &*listing.add(index))
            .filter(|session| {
                session.SessionId != 0
                    && session.SessionId != own
                    && [WTS_ACTIVE, WTS_DISCONNECTED].contains(&session.State.0)
            })
            .count();
        WTSFreeMemory(listing as *mut _);
        Some(total)
    }
}

/// The Windows error number the last `act` that was refused ended with, or None.
pub fn last_error() -> Option<u32> {
    HAS_LAST_ERROR
        .load(Ordering::SeqCst)
        .then(|| LAST_ERROR.load(Ordering::SeqCst))
}

fn remember_error() {
    LAST_ERROR.store(win::last_error(), Ordering::SeqCst);
    HAS_LAST_ERROR.store(true, Ordering::SeqCst);
}

fn privilege(handle: HANDLE, luid: LUID, enabled: bool) -> bool {
    let change = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: if enabled {
                SE_PRIVILEGE_ENABLED
            } else {
                windows::Win32::Security::TOKEN_PRIVILEGES_ATTRIBUTES(0)
            },
        }],
    };
    // SAFETY: the structure is this frame's; the last error is read on this thread right after.
    unsafe {
        AdjustTokenPrivileges(handle, false, Some(&change), 0, None, None).is_ok()
            && GetLastError().0 != ERROR_NOT_ALL_ASSIGNED
    }
}

/// Do `action` now: true when Windows took it. Sleep and hibernate return once this PC wakes; a shut down returns at
/// once, before any program has answered - so a refused one looks taken. Refused (false) wherever a test could be
/// running, and for an action that is not one of the three.
pub fn act(action: &str) -> bool {
    // The Rust lane's guard (seat coreport2): refused and recorded where `CAR_NO_REAL_POWER` is set.
    if crate::realworld::power_refused(action) {
        return false;
    }
    if refused() || ![SLEEP, HIBERNATE, SHUT_DOWN].contains(&action) {
        return false;
    }
    HAS_LAST_ERROR.store(false, Ordering::SeqCst);
    let Some(luid) = shutdown_luid() else {
        return false;
    };
    let Some(handle) = token(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY) else {
        remember_error();
        return false;
    };
    let enabled = privilege(handle.raw(), luid, true);
    let done = if !enabled {
        remember_error();
        false
    } else {
        // SAFETY: the one call that powers the PC off or suspends it, reached only past `refused()`.
        let done = unsafe {
            if action == SHUT_DOWN {
                ExitWindowsEx(
                    EWX_POWEROFF,
                    SHUTDOWN_REASON(SHTDN_REASON_MAJOR_APPLICATION | SHTDN_REASON_FLAG_PLANNED),
                )
                .is_ok()
            } else {
                SetSuspendState(action == HIBERNATE, false, false)
            }
        };
        if !done {
            remember_error();
        }
        done
    };
    if enabled {
        privilege(handle.raw(), luid, false);
    }
    drop(handle);
    done
}

#[allow(dead_code)]
fn _unused(_: PWSTR) {}
