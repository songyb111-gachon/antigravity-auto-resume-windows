//! Windows calls that need a handle throughout the decision.
use super::*;
use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::Cryptography::CryptHashCertificate2,
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle, MoveFileExW},
    System::Threading::*,
};

pub fn random_id() -> Result<String> {
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut bytes = [0u8; 32];
    // Windows supplies the RNG. The buffer has the requested 32 bytes.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            bytes.as_mut_ptr(),
            32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    require(status == 0, "random work name unavailable")?;
    digest(&bytes)
}

pub fn local_drive(path: &Path) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = text(path)?.get(..3).ok_or_else(|| bad("drive root"))?;
    let wide: Vec<_> = root.encode_utf16().chain([0]).collect();
    // The validated drive root is terminated and lives for this call.
    require(
        matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, 2 | 3 | 6),
        "not a local drive",
    )
}

pub fn digest(data: &[u8]) -> Result<String> {
    let mut hash = [0_u8; 32];
    let mut size = 32;
    let len = u32::try_from(data.len()).map_err(|_| bad("oversize hash input"))?;
    // The input and SHA-256 output live until this synchronous call returns.
    if unsafe {
        CryptHashCertificate2(
            windows_sys::w!("SHA256"),
            0,
            std::ptr::null_mut(),
            data.as_ptr(),
            len,
            hash.as_mut_ptr(),
            &mut size,
        )
    } == 0
        || size != 32
    {
        return Err(io::Error::last_os_error());
    }
    Ok(hash.iter().map(|b| format!("{b:02x}")).collect())
}

fn information(file: &File) -> Result<BY_HANDLE_FILE_INFORMATION> {
    // The Windows record contains only integers and FILETIMEs, all valid at zero.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // The borrowed file owns the handle and info is one complete output record.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(info)
}

pub fn single(file: &File) -> Result<()> {
    require(information(file)?.nNumberOfLinks == 1, "hard link")
}

pub fn identity(file: &File) -> Result<(u32, u32, u32)> {
    let info = information(file)?;
    Ok((
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
    ))
}

pub fn move_to(from: &Path, to: &Path, replace: bool) -> Result<()> {
    let wide = |p: &Path| -> Result<Vec<u16>> {
        let s = text(p)?;
        require(!s.contains('\0') && s.len() < 16000, "bad move path")?;
        Ok(format!("\\\\?\\{}", s.replace('/', "\\"))
            .encode_utf16()
            .chain([0])
            .collect())
    };
    let (a, b) = (wide(from)?, wide(to)?);
    // Both local absolute paths are NUL terminated. Only settings can replace a file.
    if unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 8 | u32::from(replace)) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

struct Process(HANDLE);
impl Drop for Process {
    fn drop(&mut self) {
        // Only a successful OpenProcess constructs this owner.
        unsafe {
            CloseHandle(self.0);
        }
    }
}

impl Process {
    fn open(pid: u32, access: u32) -> Result<Self> {
        require(pid != 0 && pid != std::process::id(), "invalid helper pid")?;
        // A numeric pid with no inherited handles.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | access, 0, pid) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(h))
    }

    fn identity(&self, expected: &Path) -> Result<u64> {
        let mut image = vec![0u16; 32768];
        let mut n = 32768;
        // n is the capacity in UTF-16 units. No string pointer escapes.
        if unsafe { QueryFullProcessImageNameW(self.0, 0, image.as_mut_ptr(), &mut n) } == 0 {
            return Err(io::Error::last_os_error());
        }
        image.truncate(n as usize);
        require(
            expected.as_os_str().encode_wide().eq(image),
            "helper image mismatch",
        )?;
        use windows_sys::Win32::Foundation::FILETIME;
        let [mut born, mut exit, mut kernel, mut user] = [FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        }; 4];
        // Distinct writable FILETIMEs and a live process handle.
        if unsafe { GetProcessTimes(self.0, &mut born, &mut exit, &mut kernel, &mut user) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(u64::from(born.dwHighDateTime) << 32 | u64::from(born.dwLowDateTime))
    }
}

/// Record at launch, while the caller still owns the original child.
pub fn creation_time(pid: u32, expected: &Path) -> Result<u64> {
    Process::open(pid, 0)?.identity(expected)
}

pub fn stop(helper: Helper, expected: &Path) -> Result<()> {
    let p = Process::open(helper.pid, PROCESS_TERMINATE | 0x100000)?;
    require(
        p.identity(expected)? == helper.created,
        "helper birth mismatch",
    )?;
    // Check and terminate through the very same handle, even if the pid is reused.
    if unsafe { TerminateProcess(p.0, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SYNCHRONIZE is held, and we never publish after a failed or timed-out wait.
    require(
        unsafe { WaitForSingleObject(p.0, 5000) } == 0,
        "helper did not exit",
    )
}

/// Delete the very object we checked. No path is resolved again.
/// A file somebody made read-only goes too: it was copied or is an old copy, and it would stop every later step.
pub fn discard(file: File) -> Result<()> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
        FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FileDispositionInfo,
        FileDispositionInfoEx, SetFileInformationByHandle,
    };
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    // This handle has DELETE access and the record lives through the call.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfoEx,
            (&info as *const FILE_DISPOSITION_INFO_EX).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } != 0
    {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    // Only NTFS knows that call: invalid function, not supported, invalid parameter.
    if !matches!(error.raw_os_error(), Some(1 | 50 | 87)) {
        return Err(error);
    }
    let info = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // This handle has DELETE access and the record lives through the call.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
pub fn junction(link: &Path, to: &Path) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::System::{IO::DeviceIoControl, Ioctl::FSCTL_SET_REPARSE_POINT};
    fs::create_dir(link)?;
    let file = File::options()
        .access_mode(0x40000000)
        .custom_flags(0x02200000)
        .open(link)?;
    let dest = format!(r"\??\{}", to.display());
    let words: Vec<u16> = dest.encode_utf16().collect();
    let size = u16::try_from(words.len() * 2).unwrap();
    let mut buffer = vec![3, 0, 0, 0xA0];
    for n in [size + 12, 0, 0, size, size + 2, 0] {
        buffer.extend(n.to_le_bytes());
    }
    for n in words.into_iter().chain([0, 0]) {
        buffer.extend(n.to_le_bytes());
    }
    let mut out = 0;
    // The mount point buffer includes both UTF-16 terminators. No asynchronous I/O.
    if unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_REPARSE_POINT,
            buffer.as_ptr().cast(),
            buffer.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut out,
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
