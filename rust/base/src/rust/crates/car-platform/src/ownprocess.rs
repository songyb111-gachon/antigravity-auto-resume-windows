//! What Windows is asked about the watcher's own process, and about this sign-in (`win/ownprocess.py`).
//!
//! Three documented Win32 questions, each about this process or this PC and none about anything a person has
//! written, read or opened: `K32GetProcessMemoryInfo` of this process only (private memory committed now, and the
//! peak), `GetTokenInformation(TokenStatistics)` of this process's own token (the number Windows gives this sign-in -
//! a counter, new for every sign-in, naming no one), and `GetTickCount64` (how long ago Windows started).
//!
//! Nothing here reads a setting or decides anything, and nothing here fails: an answer that cannot be had is None.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Security::{GetTokenInformation, TOKEN_INFORMATION_CLASS, TOKEN_STATISTICS};
use windows::Win32::System::ProcessStatus::{
    K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::GetCurrentProcess;

use crate::win;

const TOKEN_STATISTICS_CLASS: i32 = 10;

/// (private bytes now, the most private bytes so far) of this process, or None.
pub fn memory() -> Option<(u64, u64)> {
    memory_of(None)
}

/// (private bytes now, the most private bytes so far) of the process `process` opens (it needs
/// `PROCESS_QUERY_LIMITED_INFORMATION`), or of this process where None; None where Windows refuses. The one call both
/// the watcher's own reading and the Dashboard's reading of the running watcher make.
pub fn memory_of(process: Option<HANDLE>) -> Option<(u64, u64)> {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX {
        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // SAFETY: this process's pseudo handle or the caller's open handle; the structure is ours, sized as it says.
    let asked = unsafe {
        K32GetProcessMemoryInfo(
            process.unwrap_or_else(|| GetCurrentProcess()),
            &mut counters as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            counters.cb,
        )
    };
    if !asked.as_bool() {
        return None;
    }
    let private = counters.PrivateUsage as u64;
    Some((private, private.max(counters.PeakPagefileUsage as u64)))
}

/// The number Windows gives this sign-in, as 16 hex digits, or None.
pub fn sign_in() -> Option<String> {
    let token = HANDLE(-4isize as *mut _); // GetCurrentProcessToken(): a pseudo-handle, needs no closing
    let mut statistics = TOKEN_STATISTICS::default();
    let mut needed = 0u32;
    // SAFETY: the structure is ours and as large as the size passed.
    unsafe {
        GetTokenInformation(
            token,
            TOKEN_INFORMATION_CLASS(TOKEN_STATISTICS_CLASS),
            Some(&mut statistics as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_STATISTICS>() as u32,
            &mut needed,
        )
    }
    .ok()?;
    let luid = statistics.AuthenticationId;
    Some(format!("{:08x}{:08x}", luid.HighPart as u32, luid.LowPart))
}

/// When Windows started, by the wall clock, in seconds - or None.
pub fn booted_at() -> Option<f64> {
    // SAFETY: a plain query.
    let since = unsafe { GetTickCount64() };
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs_f64();
    Some(now - since as f64 / 1000.0)
}

/// 100-ns intervals between 1601-01-01 (FILETIME) and 1970-01-01 (the epoch).
pub(crate) const EPOCH_AS_FILETIME: i64 = 116_444_736_000_000_000;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
/// How long before a heartbeat's `started_at` the watcher's process may have been created (a runtime that loads for a
/// while first), and how long after (the clocks' own difference).
const WATCHER_CREATED_BEFORE: f64 = 300.0;
const WATCHER_CREATED_AFTER: f64 = 5.0;
/// The longest image path a read of the running watcher takes: 1024 units, a 2 KiB buffer; a longer one is no value.
const IMAGE_UNITS: usize = 1024;

/// The private bytes process `pid` holds now - the measure the heartbeat's peak is of - when that process is the watcher
/// a heartbeat describes: still running, created within a few minutes before the watcher's recorded start (Windows
/// reuses an id the moment its process ends), and running one of the `images` (file names, any case). Anywhere else, and
/// where Windows refuses, None: never a zero. One `OpenProcess` for limited query, one `GetProcessTimes`, one
/// `QueryFullProcessImageName`, one `GetProcessMemoryInfo`, one close; no thread, no timer. The Rust lane's process guard
/// ([`crate::realworld::NO_REAL_PROCESSES`]) reads nothing of this PC.
pub fn watcher_private_bytes(pid: u32, started_at: f64, images: &[&str]) -> Option<u64> {
    if crate::realworld::stand_in_processes().is_some() {
        return None;
    }
    private_bytes_of(pid, started_at, images)
}

/// [`watcher_private_bytes`] without the lane's guard, for a test that starts a process of its own.
pub fn private_bytes_of(pid: u32, started_at: f64, images: &[&str]) -> Option<u64> {
    if pid == 0 || !started_at.is_finite() {
        return None;
    }
    let handle = win::open_process(PROCESS_QUERY_LIMITED_INFORMATION, pid)?;
    let [created, exited, ..] = win::process_times(handle.raw())?;
    if created == 0 || exited != 0 {
        return None;
    }
    let created = (created as i64 - EPOCH_AS_FILETIME) as f64 / 1e7;
    if created > started_at + WATCHER_CREATED_AFTER || started_at - created > WATCHER_CREATED_BEFORE
    {
        return None;
    }
    let image = crate::kernel::image_of(handle.raw(), IMAGE_UNITS)?;
    let name = image.rsplit(['\\', '/']).next().unwrap_or_default();
    if !images.iter().any(|each| name.eq_ignore_ascii_case(each)) {
        return None;
    }
    memory_of(Some(handle.raw())).map(|(private, _)| private)
}
