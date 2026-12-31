//! The Windows resources this crate opens, each owned by a type that gives it back in `Drop`, and the calls on them
//! more than one module makes, each behind one small safe function (seat R2, RUSTIFY-DESIGN 1.4, 1.7 and 2
//! "car-platform").
//!
//! * [`Handle`]: a kernel handle (a process, a token, an event, a mutex, a file, a pipe, a snapshot), closed once when
//!   it is dropped - on every path, an early return, a `?` or a caught panic included. Where the reference keeps a
//!   handle open for the rest of the process on purpose (or by its own slip), [`Handle::leak`] says so in the code.
//! * [`Local`]: memory a Windows call allocated for us with `LocalAlloc` (a security descriptor, a SID, a string, an
//!   argument list), freed with `LocalFree` when dropped.
//! * The calls: [`wait`], [`last_error`], [`open_process`], [`process_times`], [`terminate`], [`close_raw`],
//!   [`create_event`], [`open_event`], [`set_event`], [`reset_event`], [`create_mutex`], [`release_mutex`],
//!   [`token_of`], [`token_information`], [`token_bytes`], [`open_mutex`], [`create_job`], [`set_job_limits`],
//!   [`assign_to_job`], [`resume_process`], [`set_timer`], [`cancel_timer`], [`power_capabilities`], [`power_status`].
//!
//! Each answers as the Windows call it wraps answers (its `WAIT_EVENT`, its `windows::core::Result`, its error
//! number): the modules keep every decision they made before, only the call and the release moved here. The handle
//! count after any number of calls, on the success and the error paths, is held by `tests/handles.rs`.

use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle};

use windows::Win32::Foundation::{
    CloseHandle, FILETIME, GetLastError, HANDLE, HLOCAL, LocalFree, WAIT_EVENT,
};
use windows::Win32::Security::{TOKEN_ACCESS_MASK, TOKEN_INFORMATION_CLASS};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS, SetInformationJobObject,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Power::{
    GetPwrCapabilities, GetSystemPowerStatus, SYSTEM_POWER_CAPABILITIES, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Threading::{
    CancelWaitableTimer, CreateEventW, CreateMutexW, GetProcessTimes, OpenEventW, OpenProcess,
    OpenProcessToken, PROCESS_ACCESS_RIGHTS, ReleaseMutex, ResetEvent,
    SYNCHRONIZATION_ACCESS_RIGHTS, SetEvent, SetWaitableTimer, TerminateProcess,
    WaitForSingleObject,
};
use windows::core::{PCWSTR, s, w};

/// This process's own pseudo handle (`GetCurrentProcess()`): never closed, valid on every thread.
pub const CURRENT_PROCESS: HANDLE = HANDLE(-1isize as *mut c_void);
/// This process's own token's pseudo handle (`GetCurrentProcessToken()`): never closed.
pub const CURRENT_PROCESS_TOKEN: HANDLE = HANDLE(-4isize as *mut c_void);

/// A kernel handle this crate opened, closed once when dropped (std's `OwnedHandle`, so it may cross threads).
#[derive(Debug)]
pub struct Handle(OwnedHandle);

impl Handle {
    /// Owns `raw`, a handle a call of this crate just opened and handed to nothing else; None for the null handle and
    /// `INVALID_HANDLE_VALUE`, which no successful call answers.
    pub fn new(raw: HANDLE) -> Option<Handle> {
        if raw.is_invalid() {
            return None;
        }
        // SAFETY: `raw` is open, not a pseudo handle (both excluded above or never passed), and owned by no other
        // value: this one closes it, once.
        Some(Handle(unsafe { OwnedHandle::from_raw_handle(raw.0) }))
    }

    /// The handle, still owned here, for a call to read or wait on.
    pub fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    /// Gives the handle up without closing it: it stays open until the process ends, as the reference leaves it.
    pub fn leak(self) -> HANDLE {
        HANDLE(self.0.into_raw_handle())
    }
}

impl From<Handle> for OwnedHandle {
    fn from(handle: Handle) -> OwnedHandle {
        handle.0
    }
}

/// Memory a Windows call allocated for the caller with `LocalAlloc`, freed with `LocalFree` when dropped.
#[derive(Debug)]
pub struct Local(*mut c_void);

impl Local {
    /// Owns `pointer`, which a Windows call just answered for the caller to `LocalFree`; None for null.
    ///
    /// # Safety
    /// `pointer` is null or came from `LocalAlloc` (the call's documentation says the caller frees it with
    /// `LocalFree`) and nothing else frees it.
    pub unsafe fn new(pointer: *mut c_void) -> Option<Local> {
        (!pointer.is_null()).then_some(Local(pointer))
    }

    pub fn ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: `new`'s contract: LocalAlloc's memory, freed here once.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

/// `WaitForSingleObject(handle, millis)`: its answer. Waiting on a handle that is not open answers `WAIT_FAILED`.
pub fn wait(handle: HANDLE, millis: u32) -> WAIT_EVENT {
    // SAFETY: no memory is passed; a stale or foreign handle value only makes the wait fail.
    unsafe { WaitForSingleObject(handle, millis) }
}

/// `GetLastError()` of the calling thread, as its number.
pub fn last_error() -> u32 {
    // SAFETY: reads the calling thread's last-error value.
    unsafe { GetLastError() }.0
}

/// `OpenProcess(access, FALSE, pid)`: the process, owned; None where Windows refused.
pub fn open_process(access: u32, pid: u32) -> Option<Handle> {
    // SAFETY: plain values in; the handle that comes back is owned by the answer.
    Handle::new(unsafe { OpenProcess(PROCESS_ACCESS_RIGHTS(access), false, pid) }.ok()?)
}

/// `OpenProcess(access, inherit, pid)` as a ctypes caller sees it: the raw handle value (0 where refused), not owned.
pub fn open_process_raw(access: u32, inherit: bool, pid: u32) -> HANDLE {
    // SAFETY: plain values in; the caller owns and closes what comes back (`close_raw`).
    unsafe { OpenProcess(PROCESS_ACCESS_RIGHTS(access), inherit, pid) }.unwrap_or_default()
}

/// `GetProcessTimes(handle)`: the creation FILETIME as one number, or None.
pub fn process_created(handle: HANDLE) -> Option<u64> {
    process_times(handle).map(|[creation, ..]| creation)
}

/// `GetProcessTimes(handle)`: creation, exit, kernel and user FILETIMEs, each as one number; None where refused.
pub fn process_times(handle: HANDLE) -> Option<[u64; 4]> {
    let mut times = [FILETIME::default(); 4];
    let [creation, exit, kernel, user] = &mut times;
    // SAFETY: four FILETIMEs of this frame.
    unsafe { GetProcessTimes(handle, creation, exit, kernel, user) }.ok()?;
    Some(times.map(|time| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)))
}

/// `TerminateProcess(handle, code)`: whether Windows took it.
pub fn terminate(handle: HANDLE, code: u32) -> windows::core::Result<()> {
    // SAFETY: no memory is passed; a handle without the right only makes the call fail.
    unsafe { TerminateProcess(handle, code) }
}

/// `CloseHandle(handle)` of a raw value a caller keeps as a number (the advanced edition's ctypes-shaped seams);
/// whether Windows took it. Every handle this crate owns itself is a [`Handle`] instead.
pub fn close_raw(handle: HANDLE) -> bool {
    // SAFETY: the caller's own handle value, closed at its word; a stale value only makes the call fail.
    unsafe { CloseHandle(handle) }.is_ok()
}

/// `CreateEventW(NULL, manual_reset, initial, name)` and whether the name existed (`ERROR_ALREADY_EXISTS` read right
/// after the call, as every caller reads it). `name` NUL-terminated, or None for an unnamed event.
pub fn create_event(
    manual_reset: bool,
    initial: bool,
    name: Option<&[u16]>,
) -> (windows::core::Result<HANDLE>, bool) {
    let name = name.map_or(PCWSTR::null(), |name| PCWSTR(name.as_ptr()));
    // SAFETY: `name` is null or NUL-terminated and outlives the call; the last error is read on this thread at once.
    unsafe {
        let made = CreateEventW(None, manual_reset, initial, name);
        (
            made,
            GetLastError().0 == crate::kernel::ERROR_ALREADY_EXISTS,
        )
    }
}

/// `OpenEventW(access, inherit, name)`, `name` NUL-terminated.
pub fn open_event(access: u32, inherit: bool, name: &[u16]) -> windows::core::Result<HANDLE> {
    // SAFETY: `name` is NUL-terminated and outlives the call.
    unsafe {
        OpenEventW(
            SYNCHRONIZATION_ACCESS_RIGHTS(access),
            inherit,
            PCWSTR(name.as_ptr()),
        )
    }
}

/// `SetEvent(handle)`.
pub fn set_event(handle: HANDLE) -> windows::core::Result<()> {
    // SAFETY: no memory is passed.
    unsafe { SetEvent(handle) }
}

/// `ResetEvent(handle)`.
pub fn reset_event(handle: HANDLE) -> windows::core::Result<()> {
    // SAFETY: no memory is passed.
    unsafe { ResetEvent(handle) }
}

/// `CreateMutexW(NULL, FALSE, name)` and whether the name existed (`ERROR_ALREADY_EXISTS`, read at once).
pub fn create_mutex(name: &[u16]) -> (windows::core::Result<HANDLE>, bool) {
    // SAFETY: `name` is NUL-terminated and outlives the call; the last error is read on this thread at once.
    unsafe {
        let made = CreateMutexW(None, false, PCWSTR(name.as_ptr()));
        (
            made,
            GetLastError().0 == crate::kernel::ERROR_ALREADY_EXISTS,
        )
    }
}

/// `ReleaseMutex(handle)`: fails for a thread that does not hold it.
pub fn release_mutex(handle: HANDLE) -> windows::core::Result<()> {
    // SAFETY: no memory is passed.
    unsafe { ReleaseMutex(handle) }
}

/// `OpenProcessToken(process, access)`: the token, owned; None where refused.
pub fn token_of(process: HANDLE, access: u32) -> Option<Handle> {
    let mut token = HANDLE::default();
    // SAFETY: a valid out parameter of this frame.
    unsafe { OpenProcessToken(process, TOKEN_ACCESS_MASK(access), &mut token) }.ok()?;
    Handle::new(token)
}

/// `GetTokenInformation(token, class)`: asked for its size first, then read into a buffer of words, aligned for the
/// pointers the structures begin with, where the size is within `sizes` (each caller's own bounds); None otherwise or
/// where the read failed. The structures point into the buffer itself (a SID after its TOKEN_USER), so a SID is read
/// with [`sid_at`] while the buffer lives, and plain numbers from [`le_bytes`] or [`token_bytes`].
pub fn token_information(
    token: HANDLE,
    class: i32,
    sizes: std::ops::RangeInclusive<u32>,
) -> Option<Vec<u64>> {
    token_read(token, class, sizes).map(|(buffer, _)| buffer)
}

/// [`token_information`] as exactly the bytes the size query asked for (no pointer in them is read).
pub fn token_bytes(
    token: HANDLE,
    class: i32,
    sizes: std::ops::RangeInclusive<u32>,
) -> Option<Vec<u8>> {
    let (buffer, size) = token_read(token, class, sizes)?;
    let mut bytes = le_bytes(&buffer);
    bytes.truncate(size as usize);
    Some(bytes)
}

fn token_read(
    token: HANDLE,
    class: i32,
    sizes: std::ops::RangeInclusive<u32>,
) -> Option<(Vec<u64>, u32)> {
    let class = TOKEN_INFORMATION_CLASS(class);
    let mut needed = 0u32;
    // SAFETY: the size query passes no buffer; the read passes one of `size` bytes, which outlives the call.
    unsafe {
        let _ = windows::Win32::Security::GetTokenInformation(token, class, None, 0, &mut needed);
        if !sizes.contains(&needed) {
            return None;
        }
        let size = needed;
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        windows::Win32::Security::GetTokenInformation(
            token,
            class,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &mut needed,
        )
        .ok()?;
        Some((buffer, size))
    }
}

/// The SID whose address begins a token structure (TOKEN_USER, TOKEN_MANDATORY_LABEL): valid while `buffer` lives.
pub fn sid_at(buffer: &[u64]) -> windows::Win32::Security::PSID {
    windows::Win32::Security::PSID(buffer.first().copied().unwrap_or(0) as usize as *mut c_void)
}

/// The buffer's bytes in memory order, for reading the numbers in it.
pub fn le_bytes(buffer: &[u64]) -> Vec<u8> {
    buffer.iter().flat_map(|word| word.to_le_bytes()).collect()
}

/// `OpenMutexW(access, FALSE, name)`, `name` NUL-terminated.
pub fn open_mutex(access: u32, name: &[u16]) -> windows::core::Result<HANDLE> {
    // SAFETY: `name` is NUL-terminated and outlives the call.
    unsafe {
        windows::Win32::System::Threading::OpenMutexW(
            SYNCHRONIZATION_ACCESS_RIGHTS(access),
            false,
            PCWSTR(name.as_ptr()),
        )
    }
}

/// `CreateJobObjectW(NULL, NULL)`: an unnamed job object of this process's own.
pub fn create_job() -> windows::core::Result<HANDLE> {
    // SAFETY: no attributes, no name.
    unsafe { CreateJobObjectW(None, PCWSTR::null()) }
}

/// `SetInformationJobObject(job, class, &info, sizeof(info))` with a JOBOBJECT_EXTENDED_LIMIT_INFORMATION whose only
/// limit is `limit_flags`.
pub fn set_job_limits(job: HANDLE, class: i32, limit_flags: u32) -> windows::core::Result<()> {
    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT(limit_flags);
    // SAFETY: `info` outlives the call and its size is passed.
    unsafe {
        SetInformationJobObject(
            job,
            JOBOBJECTINFOCLASS(class),
            (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    }
}

/// `AssignProcessToJobObject(job, process)`.
pub fn assign_to_job(job: HANDLE, process: HANDLE) -> windows::core::Result<()> {
    // SAFETY: no memory is passed.
    unsafe { AssignProcessToJobObject(job, process) }
}

/// `ntdll!NtResumeProcess(process)`: its NTSTATUS, or which of ntdll and the function could not be found.
pub fn resume_process(process: HANDLE) -> Result<i32, &'static str> {
    type Resume = unsafe extern "system" fn(HANDLE) -> i32;
    // SAFETY: ntdll is loaded in every process; NtResumeProcess's signature is NTSTATUS(HANDLE).
    unsafe {
        let ntdll = GetModuleHandleW(w!("ntdll.dll")).map_err(|_| "no ntdll")?;
        let found = GetProcAddress(ntdll, s!("NtResumeProcess")).ok_or("no NtResumeProcess")?;
        let resume: Resume = std::mem::transmute::<_, Resume>(found);
        Ok(resume(process))
    }
}

/// `SetWaitableTimer(timer, &due, period, NULL, NULL, resume)` (`due` relative where negative, in 100 ns steps).
pub fn set_timer(timer: HANDLE, due: i64, period: i32, resume: bool) -> windows::core::Result<()> {
    // SAFETY: `due` outlives the call; no completion routine.
    unsafe { SetWaitableTimer(timer, &due, period, None, None, resume) }
}

/// `CancelWaitableTimer(timer)`.
pub fn cancel_timer(timer: HANDLE) -> windows::core::Result<()> {
    // SAFETY: no memory is passed.
    unsafe { CancelWaitableTimer(timer) }
}

/// `QueryUnbiasedInterruptTime`, in 100 ns steps (it stands still while the PC sleeps): None where it answered FALSE.
pub fn unbiased_interrupt_time() -> Option<u64> {
    interrupt_times().map(|(_, awake)| awake)
}

/// `QueryInterruptTime` and `QueryUnbiasedInterruptTime`, in 100 ns steps since this PC started: the first counts the
/// time it slept, the second does not. No clock a person or a time server sets is in either.
pub fn interrupt_times() -> Option<(u64, u64)> {
    use windows::Win32::System::WindowsProgramming as counts;
    let mut awake = 0u64;
    // SAFETY: a u64 of this frame.
    let (elapsed, told) = unsafe {
        let told = counts::QueryUnbiasedInterruptTime(&mut awake);
        (counts::QueryInterruptTime(), told)
    };
    told.as_bool().then_some((elapsed, awake))
}

/// `GetPwrCapabilities`: None where Windows would not say.
pub fn power_capabilities() -> Option<SYSTEM_POWER_CAPABILITIES> {
    let mut found = SYSTEM_POWER_CAPABILITIES::default();
    // SAFETY: a structure of this frame.
    unsafe { GetPwrCapabilities(&mut found) }.then_some(found)
}

/// `GetSystemPowerStatus`: None where Windows would not say.
pub fn power_status() -> Option<SYSTEM_POWER_STATUS> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: a structure of this frame.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    Some(status)
}

/// `GetProcessHandleCount` of this process: how many handles it holds now (the property tests' reading), or None.
pub fn handle_count() -> Option<u32> {
    let mut count = 0u32;
    // SAFETY: this process's pseudo handle and a u32 of this frame.
    unsafe {
        windows::Win32::System::Threading::GetProcessHandleCount(CURRENT_PROCESS, &mut count)
    }
    .ok()?;
    Some(count)
}

/// `QueryThreadCycleTime` of the calling thread: the CPU cycles it has run (the waits' benchmark reading), or None.
pub fn thread_cycles() -> Option<u64> {
    let mut cycles = 0u64;
    // SAFETY: the calling thread's pseudo handle (-2) and a u64 of this frame.
    unsafe {
        windows::Win32::System::WindowsProgramming::QueryThreadCycleTime(
            HANDLE(-2isize as *mut c_void),
            &mut cycles,
        )
    }
    .ok()?;
    Some(cycles)
}

/// Cancel a pipe worker's pending synchronous I/O. The call may race its first read.
pub fn cancel_synchronous_io(thread: &std::thread::JoinHandle<()>) {
    // SAFETY: the borrowed JoinHandle owns the thread handle for this entire call.
    unsafe {
        let _ = windows::Win32::System::IO::CancelSynchronousIo(HANDLE(thread.as_raw_handle()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaked_handle_is_the_same_value_and_still_open() {
        let (made, _) = create_event(true, false, None);
        let raw = made.unwrap();
        let owned = Handle::new(raw).unwrap();
        assert_eq!(owned.raw(), raw);
        let kept = owned.leak();
        assert_eq!(kept, raw);
        assert!(
            close_raw(kept),
            "a leaked handle stays open until closed by hand"
        );
    }

    #[test]
    fn no_handle_is_owned_for_null_or_invalid() {
        assert!(Handle::new(HANDLE::default()).is_none());
        assert!(Handle::new(HANDLE(-1isize as *mut c_void)).is_none());
    }
}
