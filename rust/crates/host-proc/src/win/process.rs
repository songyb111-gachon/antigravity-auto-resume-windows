use super::*;
use std::os::windows::io::{FromRawHandle, OwnedHandle};

/// One process held open without taking an inventory or reading arguments.
pub struct Pin {
    process: Process,
    id: Id,
}

impl Pin {
    pub fn current() -> Option<Self> {
        Self::open(std::process::id())
    }

    pub fn open(pid: u32) -> Option<Self> {
        let (process, id, _) = Process::query(pid)?;
        process.live().then_some(Self { process, id })
    }

    pub fn id(&self) -> Id {
        self.id
    }

    /// Reject an exited parent whose number now belongs to a younger process.
    pub fn parent(&self) -> Option<Self> {
        let mut basic = [0u64; 6];
        let mut used = 0;
        // SAFETY: on 64-bit Windows PROCESS_BASIC_INFORMATION occupies six
        // aligned words. Only the two integer process numbers are used.
        let result = unsafe {
            NtQueryInformationProcess(
                self.process.handle(),
                0,
                basic.as_mut_ptr().cast(),
                48,
                &mut used,
            )
        };
        let [_, _, _, _, pid, parent] = basic;
        if result != 0 || used != 48 || pid != u64::from(self.id.pid) || parent == pid {
            return None;
        }
        let parent = Self::open(u32::try_from(parent).ok()?)?;
        (parent.id.created < self.id.created && self.process.live()).then_some(parent)
    }

    pub fn image(&self) -> Option<std::path::PathBuf> {
        self.process.image().map(Into::into)
    }

    pub fn alive(&self) -> Option<bool> {
        // SAFETY: the held process handle has synchronize access.
        match unsafe { WaitForSingleObject(self.process.handle(), 0) } {
            WAIT_TIMEOUT => Some(true),
            WAIT_OBJECT_0 => Some(false),
            _ => None,
        }
    }
}

pub struct Process(OwnedHandle);
impl Process {
    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
    pub fn open(row: Row) -> Option<Self> {
        let (process, id, session) = Self::query(row.id.pid)?;
        (id == row.id && session == row.session).then_some(process)
    }
    fn query(pid: u32) -> Option<(Self, Id, u32)> {
        // SAFETY: read-only process rights, non-inheritable handle, live output parameters.
        unsafe {
            let h = OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                false,
                pid,
            )
            .ok()?;
            let process = Self(OwnedHandle::from_raw_handle(h.0));
            let (mut start, mut exit, mut kernel, mut cpu) = Default::default();
            GetProcessTimes(h, &mut start, &mut exit, &mut kernel, &mut cpu).ok()?;
            let time = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
            let mut session = 0;
            ProcessIdToSessionId(std::process::id(), &mut session).ok()?;
            let mut other_session = 0;
            ProcessIdToSessionId(pid, &mut other_session).ok()?;
            if time == 0 || session != other_session {
                return None;
            }
            let own = user(GetCurrentProcess())?;
            let other = user(h)?;
            // SAFETY: both buffers retain the TOKEN_USER structures and their pointed-to SIDs.
            EqualSid(
                (*(own.as_ptr().cast::<TOKEN_USER>())).User.Sid,
                (*(other.as_ptr().cast::<TOKEN_USER>())).User.Sid,
            )
            .ok()?;
            Some((process, Id { pid, created: time }, session))
        }
    }
    pub fn live(&self) -> bool {
        // SAFETY: the owned handle includes synchronize access. Never wait for exit.
        unsafe { WaitForSingleObject(self.handle(), 0) == WAIT_TIMEOUT }
    }
    pub fn image(&self) -> Option<String> {
        let mut buf = vec![0u16; 32768];
        let mut count = 32768;
        // SAFETY: live handle and count equals writable UTF-16 capacity.
        unsafe {
            QueryFullProcessImageNameW(
                self.handle(),
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut count,
            )
            .ok()?;
        }
        String::from_utf16(buf.get(..count as usize)?).ok()
    }
    pub fn command(&self) -> Option<String> {
        let mut data = vec![0u64; 8194];
        let mut used = 0;
        // SAFETY: ProcessCommandLineInformation copies into this fixed buffer, including its header.
        if unsafe {
            NtQueryInformationProcess(
                self.handle(),
                60,
                data.as_mut_ptr().cast(),
                65552,
                &mut used,
            )
        } != 0
        {
            return None;
        }
        let raw = bytes(&data, used)?;
        let units = unicode(raw, raw)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| Some(u16::from_le_bytes(field(p, 0)?)))
            .collect::<Option<Vec<_>>>()?;
        String::from_utf16(&units).ok()
    }
}
