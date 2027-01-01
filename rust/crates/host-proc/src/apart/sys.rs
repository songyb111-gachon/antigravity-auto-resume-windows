//! Win32 calls for `apart`: listed-handle CreateProcessW, pipe, wait, and job query.
use std::{
    io,
    mem::size_of,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, HANDLE_FLAG_INHERIT,
            SetHandleInformation, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        Security::SECURITY_ATTRIBUTES,
        Storage::FileSystem::{
            CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
        },
        System::{
            JobObjects::{
                IsProcessInJob, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
                JobObjectExtendedLimitInformation, QueryInformationJobObject,
            },
            Pipes::CreatePipe,
            Threading::{
                CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS,
                DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
                GetExitCodeProcess, InitializeProcThreadAttributeList,
                LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
                TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
            },
        },
    },
    core::{PCWSTR, PWSTR, w},
};

fn os_error(err: &windows::core::Error) -> io::Error {
    let code = err.code().0 as u32;
    if code & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((code & 0xFFFF) as i32)
    } else {
        io::Error::other(err.message())
    }
}

fn open_inheritable_nul() -> io::Result<OwnedHandle> {
    let attrs = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: true.into(),
    };
    // SAFETY: NUL is a static wide string and `attrs` lives across the call.
    let handle = unsafe {
        CreateFileW(
            w!("NUL"),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            Some(&attrs),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .map_err(|e| os_error(&e))?;
    // SAFETY: fresh kernel handle owned uniquely from here.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

fn create_listed(
    line: &mut [u16],
    cwd: &[u16],
    flags: u32,
    streams: [HANDLE; 3],
    listed: &[HANDLE],
) -> io::Result<PROCESS_INFORMATION> {
    let mut size = 0usize;
    // SAFETY: size query only writes `size`.
    let _ = unsafe { InitializeProcThreadAttributeList(None, 1, None, &mut size) };
    let words = size.div_ceil(size_of::<usize>()).max(1);
    let mut storage = vec![0usize; words];
    let attr_list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
    // SAFETY: `storage` is pointer-aligned, holds `size` bytes, and outlives the list.
    unsafe { InitializeProcThreadAttributeList(Some(attr_list), 1, None, &mut size) }
        .map_err(|e| os_error(&e))?;

    // SAFETY: `listed` outlives `CreateProcessW`; byte length matches the slice.
    let updated = unsafe {
        UpdateProcThreadAttribute(
            attr_list,
            0,
            PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
            Some(listed.as_ptr().cast()),
            std::mem::size_of_val(listed),
            None,
            None,
        )
    };
    if let Err(err) = updated {
        // SAFETY: initialized list deleted once before `storage` drops.
        unsafe { DeleteProcThreadAttributeList(attr_list) };
        return Err(os_error(&err));
    }

    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = streams[0];
    startup.StartupInfo.hStdOutput = streams[1];
    startup.StartupInfo.hStdError = streams[2];
    startup.lpAttributeList = attr_list;

    let mut info = PROCESS_INFORMATION::default();
    let all_flags = PROCESS_CREATION_FLAGS(flags | EXTENDED_STARTUPINFO_PRESENT.0);
    // SAFETY: all wide buffers are NUL-terminated and live across the call; `line` is mutable;
    // `startup` carries `EXTENDED_STARTUPINFO_PRESENT` with `cb == size_of::<STARTUPINFOEXW>()`.
    let made = unsafe {
        windows::Win32::System::Threading::CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            all_flags,
            None,
            PCWSTR(cwd.as_ptr()),
            (&raw const startup).cast(),
            &mut info,
        )
    };
    // SAFETY: initialized list deleted once before `storage` drops.
    unsafe { DeleteProcThreadAttributeList(attr_list) };
    drop(storage);
    made.map_err(|e| os_error(&e))?;
    Ok(info)
}

pub fn spawn_middle(line: &mut [u16], cwd: &[u16]) -> io::Result<(OwnedHandle, OwnedHandle)> {
    let nul = open_inheritable_nul()?;
    let (mut read_end, mut write_end) = (HANDLE::default(), HANDLE::default());
    // SAFETY: output handles are written by CreatePipe and wrapped in OwnedHandle below.
    unsafe { CreatePipe(&mut read_end, &mut write_end, None, 0) }.map_err(|e| os_error(&e))?;
    // SAFETY: fresh pipe handles owned uniquely from here.
    let read_owned = unsafe { OwnedHandle::from_raw_handle(read_end.0) };
    let write_owned = unsafe { OwnedHandle::from_raw_handle(write_end.0) };
    // Mark only the child's write end inheritable; the read end stays private.
    // SAFETY: `write_end` is a valid handle owned by this function.
    unsafe { SetHandleInformation(write_end, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }
        .map_err(|e| os_error(&e))?;

    let nul_raw = HANDLE(nul.as_raw_handle());
    let write_raw = HANDLE(write_owned.as_raw_handle());
    let listed = [nul_raw, write_raw];
    let info = create_listed(
        line,
        cwd,
        CREATE_NO_WINDOW.0,
        [nul_raw, write_raw, nul_raw],
        &listed,
    )?;
    // Drop child handles immediately so EOF arrives as soon as the middle process exits.
    drop(write_owned);
    drop(nul);
    // SAFETY: thread handle closed once; process handle owned uniquely.
    let process = unsafe {
        let _ = CloseHandle(info.hThread);
        OwnedHandle::from_raw_handle(info.hProcess.0)
    };
    Ok((process, read_owned))
}

pub fn spawn_detached(line: &mut [u16], cwd: &[u16]) -> io::Result<u32> {
    let nul = open_inheritable_nul()?;
    let nul_raw = HANDLE(nul.as_raw_handle());
    let listed = [nul_raw];
    let flags = DETACHED_PROCESS.0 | CREATE_NEW_PROCESS_GROUP.0 | CREATE_NO_WINDOW.0;
    let info = create_listed(line, cwd, flags, [nul_raw, nul_raw, nul_raw], &listed)?;
    // SAFETY: both handles returned by CreateProcessW closed once; nothing waits on the target.
    unsafe {
        let _ = CloseHandle(info.hThread);
        let _ = CloseHandle(info.hProcess);
    }
    Ok(info.dwProcessId)
}

pub fn wait_handle(process: &OwnedHandle, timeout: Duration) -> io::Result<bool> {
    let millis = u32::try_from(timeout.as_millis())
        .ok()
        .filter(|&ms| ms < u32::MAX)
        .unwrap_or(u32::MAX - 1);
    // SAFETY: live process handle owned by caller.
    match unsafe { WaitForSingleObject(HANDLE(process.as_raw_handle()), millis) } {
        WAIT_OBJECT_0 => Ok(true),
        WAIT_TIMEOUT => Ok(false),
        _ => Err(io::Error::last_os_error()),
    }
}

pub fn terminate(process: &OwnedHandle) {
    // SAFETY: live process handle owned by caller.
    let _ = unsafe { TerminateProcess(HANDLE(process.as_raw_handle()), 1) };
}

pub fn exit_code(process: &OwnedHandle) -> io::Result<u32> {
    let mut code = 0u32;
    // SAFETY: live process handle owned by caller; `code` is written by the call.
    unsafe { GetExitCodeProcess(HANDLE(process.as_raw_handle()), &mut code) }
        .map_err(|e| os_error(&e))?;
    Ok(code)
}

pub fn job_facts() -> (Option<bool>, Option<u32>) {
    let mut inside = windows::core::BOOL(0);
    // SAFETY: querying current process pseudo-handle into stack BOOL.
    if unsafe { IsProcessInJob(GetCurrentProcess(), None, &mut inside) }.is_err() {
        return (None, None);
    }
    if !inside.as_bool() {
        return (Some(false), None);
    }
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    // SAFETY: NULL job handle queries the current process's immediate job into `limits`.
    let ok = unsafe {
        QueryInformationJobObject(
            None,
            JobObjectExtendedLimitInformation,
            (&raw mut limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            None,
        )
    }
    .is_ok();
    let flags = ok.then_some(limits.BasicLimitInformation.LimitFlags.0);
    (Some(true), flags)
}
