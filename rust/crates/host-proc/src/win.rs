//! One native boundary. Query only the caller's candidates for paths and arguments.
use super::{Id, Row};
use std::{ffi::c_void, fs::File, mem::size_of, os::windows::io::AsRawHandle, path::Path};
use windows::Win32::{
    Foundation::*,
    Security::{
        Cryptography::{CERT_NAME_ATTR_TYPE, CertGetNameStringW},
        WinTrust::*,
        *,
    },
    Storage::FileSystem::*,
    System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
    UI::Shell::CommandLineToArgvW,
};
use windows::core::{PCWSTR, PWSTR};

#[cfg(test)]
pub fn junction(link: &Path, target: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn DeviceIoControl(
            h: HANDLE,
            code: u32,
            input: *const c_void,
            len: u32,
            output: *mut c_void,
            capacity: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
    }
    std::fs::create_dir(link).unwrap();
    let folder = File::options()
        .write(true)
        .custom_flags(0x02200000)
        .open(link)
        .unwrap();
    let path = target.to_str().unwrap();
    let substitute = format!(r"\??\{path}").encode_utf16().collect::<Vec<_>>();
    let display = path.encode_utf16().collect::<Vec<_>>();
    let sub = (substitute.len() * 2) as u16;
    let shown = (display.len() * 2) as u16;
    let mut data = vec![3u16, 0xa000, sub + shown + 12, 0, 0, sub, sub + 2, shown];
    data.extend(substitute);
    data.push(0);
    data.extend(display);
    data.push(0);
    let mut written = 0;
    // SAFETY: synchronous FSCTL_SET_REPARSE_POINT on our new test directory only.
    let ok = unsafe {
        DeviceIoControl(
            HANDLE(folder.as_raw_handle()),
            0x900a4,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
            std::ptr::null_mut(),
            0,
            &mut written,
            std::ptr::null_mut(),
        )
    };
    assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
}

#[cfg(test)]
pub fn deny_child(child: &std::process::Child) {
    // SAFETY: only our own live test child's process handle. An empty ACL denies new opens.
    unsafe {
        let mut acl = ACL::default();
        InitializeAcl(&mut acl, size_of::<ACL>() as u32, ACL_REVISION).unwrap();
        let mut descriptor = SECURITY_DESCRIPTOR::default();
        let sd = PSECURITY_DESCRIPTOR((&raw mut descriptor).cast());
        InitializeSecurityDescriptor(sd, 1).unwrap();
        SetSecurityDescriptorDacl(sd, true, Some(&acl), false).unwrap();
        SetKernelObjectSecurity(HANDLE(child.as_raw_handle()), DACL_SECURITY_INFORMATION, sd)
            .unwrap();
        assert!(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, child.id()).is_err());
    }
}

#[cfg(not(target_pointer_width = "64"))]
compile_error!("The process information layout needs 64-bit Windows.");

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(class: u32, data: *mut c_void, bytes: u32, used: *mut u32) -> i32;
    fn NtQueryInformationProcess(
        h: HANDLE,
        class: u32,
        data: *mut c_void,
        bytes: u32,
        used: *mut u32,
    ) -> i32;
}

fn bytes(data: &[u64], used: u32) -> Option<&[u8]> {
    if used as usize > size_of_val(data) {
        return None;
    }
    // SAFETY: initialized words, borrowed for their original lifetime, length checked above.
    Some(unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), used as usize) })
}
fn field<const N: usize>(data: &[u8], offset: usize) -> Option<[u8; N]> {
    data.get(offset..)?.first_chunk().copied()
}

// UNICODE_STRING points inside the returned buffer. Never dereference a returned address.
fn unicode<'a>(data: &'a [u8], header: &[u8]) -> Option<&'a [u8]> {
    let size = usize::from(u16::from_le_bytes(field(header, 0)?));
    if size == 0 {
        return Some(&[]);
    }
    if !size.is_multiple_of(2) {
        return None;
    }
    let start = usize::from_le_bytes(field(header, 8)?).checked_sub(data.as_ptr() as usize)?;
    data.get(start..)?.get(..size)
}

pub fn rows() -> Option<Vec<Row>> {
    let mut size = 1024 * 1024;
    for _ in 0..5 {
        let mut words = vec![0u64; size as usize / 8];
        let mut used = 0;
        // SAFETY: SystemProcessInformation writes at most size bytes to aligned storage.
        let status =
            unsafe { NtQuerySystemInformation(5, words.as_mut_ptr().cast(), size, &mut used) };
        if status as u32 == 0xc0000004 {
            size = used
                .max(size)
                .checked_add(512 * 1024)?
                .checked_next_multiple_of(8)?;
            if size > 16 * 1024 * 1024 {
                return None;
            }
            continue;
        }
        if status != 0 {
            return None;
        }
        let data = bytes(&words, used)?;
        let mut rest = data;
        let mut result = Vec::new();
        // x64/arm64 SYSTEM_PROCESS_INFORMATION, up to SessionId. Keep no unrelated names.
        for _ in 0..32768 {
            let offset = u32::from_le_bytes(field(rest, 0)?) as usize;
            let pid = u32::try_from(u64::from_le_bytes(field(rest, 80)?)).ok()?;
            let parent = u32::try_from(u64::from_le_bytes(field(rest, 88)?)).ok()?;
            let session = u32::from_le_bytes(field(rest, 100)?);
            let created = u64::from_le_bytes(field(rest, 32)?);
            let name = unicode(data, rest.get(56..)?)?;
            let desktop = name.len() == 30
                && name.as_chunks::<2>().0.iter().zip(b"Antigravity.exe").all(
                    |(pair, expected)| {
                        pair.last() == Some(&0)
                            && pair
                                .first()
                                .is_some_and(|c| c.eq_ignore_ascii_case(expected))
                    },
                );
            result.push(Row {
                id: Id { pid, created },
                parent,
                session,
                desktop,
            });
            if offset == 0 {
                return Some(result);
            }
            if offset < 104 {
                return None;
            }
            rest = rest.get(offset..)?;
        }
    }
    None
}

struct Handle(HANDLE);

pub fn missing(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    // SAFETY: read-only probe. Close any live handle without querying its image.
    match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
        Ok(handle) => {
            drop(Handle(handle));
            false
        }
        Err(e) => e.code() == ERROR_INVALID_PARAMETER.to_hresult(),
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only owns successful OpenProcess or OpenProcessToken results.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn user(process: HANDLE) -> Option<Vec<u64>> {
    let mut token = HANDLE::default();
    let mut data = vec![0u64; 128];
    let mut used = 0;
    // SAFETY: the handle is live, and the result buffer owns the SID and its aligned header.
    unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token).ok()?;
        let token = Handle(token);
        GetTokenInformation(
            token.0,
            TokenUser,
            Some(data.as_mut_ptr().cast()),
            1024,
            &mut used,
        )
        .ok()?;
    }
    (used as usize >= size_of::<TOKEN_USER>()).then_some(data)
}

pub struct Process(Handle);
impl Process {
    pub fn open(row: Row) -> Option<Self> {
        // SAFETY: read-only process rights, non-inheritable handle, live output parameters.
        unsafe {
            let h = Handle(
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    false,
                    row.id.pid,
                )
                .ok()?,
            );
            let (mut start, mut exit, mut kernel, mut cpu) = Default::default();
            GetProcessTimes(h.0, &mut start, &mut exit, &mut kernel, &mut cpu).ok()?;
            let time = (u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime);
            let mut session = 0;
            ProcessIdToSessionId(std::process::id(), &mut session).ok()?;
            if time == 0 || time != row.id.created || row.session != session {
                return None;
            }
            let own = user(GetCurrentProcess())?;
            let other = user(h.0)?;
            // SAFETY: both buffers retain the TOKEN_USER structures and their pointed-to SIDs.
            EqualSid(
                (*(own.as_ptr().cast::<TOKEN_USER>())).User.Sid,
                (*(other.as_ptr().cast::<TOKEN_USER>())).User.Sid,
            )
            .ok()?;
            Some(Self(h))
        }
    }
    pub fn live(&self) -> bool {
        // SAFETY: the owned handle includes synchronize access. Never wait for exit.
        unsafe { WaitForSingleObject(self.0.0, 0) == WAIT_TIMEOUT }
    }
    pub fn image(&self) -> Option<String> {
        let mut buf = vec![0u16; 32768];
        let mut count = 32768;
        // SAFETY: live handle and count equals writable UTF-16 capacity.
        unsafe {
            QueryFullProcessImageNameW(
                self.0.0,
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
            NtQueryInformationProcess(self.0.0, 60, data.as_mut_ptr().cast(), 65552, &mut used)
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

fn wide(text: &str) -> Option<Vec<u16>> {
    if text.is_empty() || text.len() > 131072 || text.contains('\0') {
        return None;
    }
    let buf: Vec<_> = text.encode_utf16().chain([0]).collect();
    (buf.len() <= 32768).then_some(buf)
}

pub fn arguments(command: &str) -> Option<Vec<String>> {
    let input = wide(command)?;
    let mut count = 0;
    // SAFETY: terminated input; the API returns count terminated arguments in a single allocation.
    unsafe {
        let ptr = CommandLineToArgvW(PCWSTR(input.as_ptr()), &mut count);
        if ptr.is_null() {
            return None;
        }
        let result = if (1..=4096).contains(&count) {
            std::slice::from_raw_parts(ptr, count as usize)
                .iter()
                .map(|arg| arg.to_string().ok())
                .collect()
        } else {
            None
        };
        let _ = LocalFree(Some(HLOCAL(ptr.cast())));
        result
    }
}

pub fn fixed(root: &str) -> Option<bool> {
    let path = wide(root)?;
    // SAFETY: terminated local drive root.
    Some(unsafe { GetDriveTypeW(PCWSTR(path.as_ptr())) } == 3)
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Stamp(pub u64, pub [u8; 16], pub u64, pub i64, pub i64);

pub fn stamp(file: &File) -> Option<Stamp> {
    let h = HANDLE(file.as_raw_handle());
    let mut id = FILE_ID_INFO::default();
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    let mut basic = FILE_BASIC_INFO::default();
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 * 1024 {
        return None;
    }
    // SAFETY: each output structure matches its requested information class and size.
    unsafe {
        GetFileInformationByHandle(h, &mut info).ok()?;
        if info.nNumberOfLinks != 1 {
            return None;
        }
        GetFileInformationByHandleEx(
            h,
            FileIdInfo,
            (&raw mut id).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
        .ok()?;
        GetFileInformationByHandleEx(
            h,
            FileBasicInfo,
            (&raw mut basic).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
        .ok()?;
    }
    if id.FileId.Identifier == [0; 16] {
        return None;
    }
    Some(Stamp(
        id.VolumeSerialNumber,
        id.FileId.Identifier,
        meta.len(),
        basic.LastWriteTime,
        basic.ChangeTime,
    ))
}

// Adapted from car-platform/src/authenticode.rs. Keep the verified file open through the check.
#[link(name = "wintrust")]
unsafe extern "system" {
    fn WTHelperProvDataFromStateData(state: HANDLE) -> *mut c_void;
    fn WTHelperGetProvSignerFromChain(
        data: *mut c_void,
        index: u32,
        counter: i32,
        which: u32,
    ) -> *mut CRYPT_PROVIDER_SGNR;
}

fn common_name(state: HANDLE) -> Option<String> {
    // SAFETY: walk only non-null provider entries before the trust state is closed.
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
        if signer.is_null() {
            return None;
        }
        let cert = WTHelperGetProvCertFromChain(signer, 0).as_ref()?.pCert;
        if cert.is_null() {
            return None;
        }
        let oid = Some(c"2.5.4.3".as_ptr().cast());
        let n = CertGetNameStringW(cert, CERT_NAME_ATTR_TYPE, 0, oid, None);
        if !(2..=512).contains(&n) {
            return None;
        }
        let mut name = vec![0u16; n as usize];
        if CertGetNameStringW(cert, CERT_NAME_ATTR_TYPE, 0, oid, Some(&mut name)) != n {
            return None;
        }
        name.pop();
        String::from_utf16(&name).ok()
    }
}

pub fn signature(path: &Path, file: &File) -> Option<Option<String>> {
    let name = wide(path.to_str()?)?;
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(name.as_ptr()),
        hFile: HANDLE(file.as_raw_handle()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        // No revocation, cache-only retrieval, disable MD2/MD4.
        dwProvFlags: WINTRUST_DATA_PROVIDER_FLAGS(0x3010),
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: all pointed-to data and the borrowed file survive until CLOSE, even on refusal.
    unsafe {
        let status = WinVerifyTrust(HWND::default(), &mut action, (&raw mut data).cast());
        let result = match status as u32 {
            0 => common_name(data.hWVTStateData).map(Some),
            0x800b0100 | 0x80096010 | 0x80096011 => Some(None),
            _ => None,
        };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &mut action, (&raw mut data).cast());
        result
    }
}

pub fn original(path: &Path) -> Option<String> {
    let buf = wide(path.to_str()?)?;
    let name = PCWSTR(buf.as_ptr());
    // SAFETY: terminated file name, bounded output of the size reported by Windows.
    unsafe {
        let n = GetFileVersionInfoSizeW(name, None);
        if !(1..=1024 * 1024).contains(&n) {
            return None;
        }
        let mut data = vec![0u64; (n as usize).div_ceil(8)];
        let start = data.as_mut_ptr().cast();
        GetFileVersionInfoW(name, Some(0), n, start).ok()?;
        let query = |key: &str, chars: bool| -> Option<&[u8]> {
            let mut value = std::ptr::null_mut();
            let mut length = 0;
            let sub = wide(key)?;
            // SAFETY: version block lives through all queries. Check the returned range before reading.
            if !VerQueryValueW(start, PCWSTR(sub.as_ptr()), &mut value, &mut length).as_bool() {
                return None;
            }
            let offset = (value as usize).checked_sub(start as usize)?;
            bytes(&data, n)?
                .get(offset..)?
                .get(..(length as usize).checked_mul(if chars { 2 } else { 1 })?)
        };
        let lang = query(r"\VarFileInfo\Translation", false)?;
        let language = u16::from_le_bytes(field(lang, 0)?);
        let page = u16::from_le_bytes(field(lang, 2)?);
        let key = format!(r"\StringFileInfo\{language:04x}{page:04x}\OriginalFilename");
        let value = query(&key, true)?;
        let mut units = value
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| Some(u16::from_le_bytes(field(p, 0)?)))
            .collect::<Option<Vec<_>>>()?;
        if units.pop() != Some(0) {
            return None;
        }
        String::from_utf16(&units).ok()
    }
}
