//! The Windows calls of the advanced edition's `codex/ipc.py` (seat adv72d, D3): one connection to a named pipe, opened
//! read-write and overlapped at SECURITY_IDENTIFICATION, refused where its server is not this account's own
//! ([`server_trusted`]), and one overlapped read or write at a time with its own deadline ([`Pipe::io`]); and the
//! random request ids (`uuid.uuid4()`, [`uuid4`]).
//!
//! The pipe's name is the caller's: the caller names `\\.\pipe\codex-ipc` (the Codex Desktop's) only in
//! the product. A test names a pipe of its own; [`open`] refuses the Desktop's own name in this crate's tests and
//! wherever `CAR_NO_REAL_IPC` is set (the diffs set it), as if no app ran.

use windows::Win32::Foundation::{ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Security::{GetSidSubAuthority, GetSidSubAuthorityCount};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_MODE, OPEN_EXISTING, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::core::PCWSTR;

use crate::account::{TOKEN_QUERY, token_is_ours};
use crate::paths::wide;
use crate::win::{self, Handle};

/// The Codex Desktop app's own pipe.
pub const DESKTOP_PIPE: &str = include!("../../car-brand/src/product.in").pipe;
/// SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION.
pub const SECURITY_SQOS: u32 = 0x0010_0000 | 0x0001_0000;
const FILE_FLAG_OVERLAPPED: u32 = 0x4000_0000;

/// What a pipe call came to, in the reference's closed words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PipeError {
    /// `Stop.NO_PIPE`: not there, or not served by this account's own process.
    NoPipe,
    /// `Stop.BROKEN`.
    Broken,
    /// `Stop.NO_ANSWER`: the deadline passed (the I/O cancelled and waited out).
    NoAnswer,
}

/// Whether the Desktop's real pipe is refused here: in this crate's tests, and where `CAR_NO_REAL_IPC` is set.
fn real_refused() -> bool {
    cfg!(test)
        || std::env::var_os(include!("../../car-brand/src/product.in").env_car_no_real_ipc)
            .is_some()
}

/// One connection to a named pipe. Its fields drop in order: the event, then the pipe (`close()`'s order).
#[derive(Debug)]
pub struct Pipe {
    event: Option<Handle>,
    pipe: Option<Handle>,
}

// SAFETY: the handles are this process's own kernel objects, used from one thread at a time through `&mut`.
unsafe impl Send for Pipe {}

/// `CreateFileW(name, access, 0, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED | SECURITY_SQOS, NULL)`: the pipe, owned,
/// or the call's error (an answer of INVALID_HANDLE_VALUE or null is `Ok(None)`).
fn open_pipe(name: &str, access: u32) -> windows::core::Result<Option<Handle>> {
    let wide_name = wide(name);
    // SAFETY: `wide_name` is NUL-terminated and outlives the call.
    let opened = unsafe {
        CreateFileW(
            PCWSTR(wide_name.as_ptr()),
            access,
            FILE_SHARE_MODE(0),
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED | SECURITY_SQOS),
            None,
        )
    };
    opened.map(Handle::new)
}

/// An unnamed manual-reset event of this process's own.
fn unnamed_event() -> Option<Handle> {
    win::create_event(true, false, None)
        .0
        .ok()
        .and_then(Handle::new)
}

/// One overlapped read or write of `buffer` on `pipe`, signalling `event`, waited for `millis`; past the wait it is
/// cancelled and waited out. `Err(true)` where it never started, `Ok(None)` where the wait ran out, else whether
/// GetOverlappedResult answered and the count it moved.
fn overlapped_io(
    pipe: HANDLE,
    event: HANDLE,
    way: Way,
    buffer: &mut [u8],
    millis: u32,
) -> Result<Option<(bool, u32)>, bool> {
    let mut overlapped = OVERLAPPED {
        hEvent: event,
        ..Default::default()
    };
    let mut count = 0u32;
    // SAFETY: the buffer and `overlapped` outlive the I/O: it is waited for, or cancelled and waited out, before the
    // block ends.
    unsafe {
        let started = match way {
            Way::Read => ReadFile(pipe, Some(buffer), None, Some(&mut overlapped)),
            Way::Write => WriteFile(pipe, Some(buffer), None, Some(&mut overlapped)),
        };
        if let Err(error) = started
            && error.code() != ERROR_IO_PENDING.to_hresult()
        {
            return Err(true);
        }
        if win::wait(event, millis).0 != 0 {
            let _ = CancelIoEx(pipe, Some(&overlapped));
            let _ = GetOverlappedResult(pipe, &overlapped, &mut count, true);
            return Ok(None);
        }
        let done = GetOverlappedResult(pipe, &overlapped, &mut count, false).is_ok();
        Ok(Some((done, count)))
    }
}

/// `Channel(name)`: the pipe opened, its server checked, its event made.
pub fn open(name: &str) -> Result<Pipe, PipeError> {
    open_with(name, &mut server_trusted)
}

/// [`open`] with the check of the pipe's server as the caller has it (the reference reads `server_trusted` from its
/// module at the call, so a test's replacement is the one asked - seat proxy5d, the advanced proxy): `trusted` is
/// handed the server's pid (None where it cannot be read) before anything is written.
pub fn open_with(
    name: &str,
    trusted: &mut dyn FnMut(Option<u32>) -> bool,
) -> Result<Pipe, PipeError> {
    if real_refused() && name.eq_ignore_ascii_case(DESKTOP_PIPE) {
        return Err(PipeError::NoPipe);
    }
    let Ok(Some(pipe)) = open_pipe(name, GENERIC_READ.0 | GENERIC_WRITE.0) else {
        return Err(PipeError::NoPipe);
    };
    if !trusted(server_pid(pipe.raw())) {
        return Err(PipeError::NoPipe);
    }
    let Some(event) = unnamed_event() else {
        return Err(PipeError::Broken);
    };
    Ok(Pipe {
        event: Some(event),
        pipe: Some(pipe),
    })
}

/// `server_pid(k32, pipe)`: the process serving the pipe, or None.
fn server_pid(pipe: HANDLE) -> Option<u32> {
    let mut found = 0u32;
    // SAFETY: an open pipe handle and a valid out parameter.
    let asked = unsafe { GetNamedPipeServerProcessId(pipe, &mut found) };
    (asked.is_ok() && found != 0).then_some(found)
}

/// `information(token, kind)`: the token's information of that class, or None. The SIDs it holds point into it, so
/// it is kept for as long as they are read (seat R2: it was copied out and dropped before, the SIDs then read from
/// freed memory).
fn information(token: &Handle, kind: i32) -> Option<Vec<u64>> {
    win::token_information(token.raw(), kind, 1..=65536)
}

fn integrity(buffer: &[u64]) -> Option<u32> {
    let sid = win::sid_at(buffer);
    // SAFETY: a SID inside the token information buffer, which outlives these reads.
    unsafe {
        let count = *GetSidSubAuthorityCount(sid);
        if count == 0 {
            return None;
        }
        Some(*GetSidSubAuthority(sid, u32::from(count) - 1))
    }
}

/// `server_trusted(pid)`: the process runs as this account, in this Windows session, at no lower integrity than this
/// process and outside an AppContainer. False wherever anything cannot be read.
pub fn server_trusted(pid: Option<u32>) -> bool {
    let Some(pid) = pid.filter(|pid| *pid > 0) else {
        return false;
    };
    let ours = win::token_of(win::CURRENT_PROCESS, TOKEN_QUERY);
    // PROCESS_QUERY_LIMITED_INFORMATION on a pid.
    let process = win::open_process(0x1000, pid);
    let theirs = process
        .as_ref()
        .and_then(|process| win::token_of(process.raw(), TOKEN_QUERY));
    let (ours, theirs) = (ours.as_ref(), theirs.as_ref());
    (|| {
        let (ours, theirs) = (ours?, theirs?);
        let (mut session, mut own_session) = (0u32, 0u32);
        // SAFETY: valid out parameters.
        unsafe {
            ProcessIdToSessionId(pid, &mut session).ok()?;
            ProcessIdToSessionId(std::process::id(), &mut own_session).ok()?;
        }
        if session != own_session {
            return Some(false);
        }
        if !token_is_ours(theirs.raw()) {
            return Some(false);
        }
        let (level, own_level) = (information(theirs, 25)?, information(ours, 25)?);
        let (theirs_level, own) = (integrity(&level)?, integrity(&own_level)?);
        if theirs_level < own {
            return Some(false);
        }
        let contained = win::le_bytes(&information(theirs, 29)?);
        Some(u32::from_le_bytes([contained[0], contained[1], contained[2], contained[3]]) == 0)
    })()
    .unwrap_or(false)
}

/// Which way one I/O goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Read,
    Write,
}

impl Pipe {
    /// `_io(call, buffer, size, seconds)`: one overlapped read or write, waited for `int(seconds * 1000)` ms; the
    /// count it moved. Past the wait it is cancelled and waited out: NoAnswer.
    pub fn io(&mut self, way: Way, buffer: &mut [u8], seconds: f64) -> Result<usize, PipeError> {
        let (Some(pipe), Some(event)) = (&self.pipe, &self.event) else {
            return Err(PipeError::Broken);
        };
        let _ = win::reset_event(event.raw());
        let millis = (seconds * 1000.0) as i64;
        let millis = millis.clamp(0, i64::from(u32::MAX - 1)) as u32;
        match overlapped_io(pipe.raw(), event.raw(), way, buffer, millis) {
            Err(_) => Err(PipeError::Broken),
            Ok(None) => Err(PipeError::NoAnswer),
            Ok(Some((false, _))) => Err(PipeError::Broken),
            Ok(Some((true, count))) => Ok(count as usize),
        }
    }

    /// `close()`: the event, then the pipe.
    pub fn close(&mut self) {
        self.event = None;
        self.pipe = None;
    }
}

/// `str(uuid.uuid4())`: 122 random bits from the system's preferred generator, version 4, RFC 4122 variant.
pub fn uuid4() -> String {
    let mut bytes = [0u8; 16];
    // The same one call of the system's preferred generator; a refusal leaves the bytes zero, as before.
    let _ = crate::random::fill(&mut bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// What the measurement MIPC's look found of a pipe (`measure._ipc_look`): each a boolean.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub exists: bool,
    pub opened: bool,
    pub frame_read: bool,
    pub no_answer: bool,
}

/// `_ipc_look(found)`: the pipe opened for reading alone (GENERIC_READ, overlapped, SECURITY_IDENTIFICATION), its
/// server checked, then one read of the 4-byte frame header waited for at most `wait_ms` and cancelled - and waited
/// out - where none came; the pipe closed whatever happened. Nothing is ever written. A pipe that is there but cannot
/// be opened now `exists`; one served by a process that is not this account's own `exists` and is looked at no further.
/// The Desktop's own name is refused as [`open`] refuses it (as if no app ran).
pub fn look(name: &str, wait_ms: u32) -> Look {
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND};
    let mut found = Look::default();
    if real_refused() && name.eq_ignore_ascii_case(DESKTOP_PIPE) {
        return found;
    }
    let pipe = match open_pipe(name, GENERIC_READ.0) {
        Ok(Some(handle)) => handle,
        Ok(None) => return found,
        Err(error) => {
            let code = error.code();
            if code != ERROR_FILE_NOT_FOUND.to_hresult()
                && code != ERROR_PATH_NOT_FOUND.to_hresult()
            {
                found.exists = true;
            }
            return found;
        }
    };
    if !server_trusted(server_pid(pipe.raw())) {
        found.exists = true;
        return found;
    }
    found.exists = true;
    found.opened = true;
    let Some(event) = unnamed_event() else {
        return found;
    };
    let mut header = [0u8; 4];
    match overlapped_io(pipe.raw(), event.raw(), Way::Read, &mut header, wait_ms) {
        Ok(None) => found.no_answer = true,
        Ok(Some((true, count))) => found.frame_read = count == 4,
        Ok(Some((false, _))) | Err(_) => {}
    }
    drop(event);
    drop(pipe);
    found
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_desktop_pipe_is_refused_in_a_test() {
        assert_eq!(
            super::open(super::DESKTOP_PIPE).err(),
            Some(super::PipeError::NoPipe)
        );
        assert_eq!(
            super::open(r"\\.\PIPE\CODEX-IPC").err(),
            Some(super::PipeError::NoPipe)
        );
    }

    #[test]
    fn uuid4_has_the_version_and_variant() {
        let made = super::uuid4();
        assert_eq!(made.len(), 36);
        assert_eq!(&made[14..15], "4");
        assert!(matches!(&made[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(made, super::uuid4());
    }
}
