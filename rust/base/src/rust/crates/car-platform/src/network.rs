//! Whether Windows reports this PC connected to the internet (`win/network.py`).
//!
//! One question, asked of the Network List Manager through COM - `INetworkListManager::GetConnectivity` - which
//! answers from what Windows already knows: nothing is sent, no host is named and no socket is opened, and it is
//! asked only while "Wait for an internet connection" is on. The reference reached the interface through a vtable
//! slot number (13); here it is the typed interface of the `windows` crate (D3), so the slot cannot drift.
//!
//! COM comes up multithreaded on the calling thread for the question, or is used as it is where the thread already
//! has it another way, and goes down again only if this brought it up; the interface pointer is released whatever
//! happens (it is a smart pointer here).
//!
//! `internet()` is true when Windows reports IPv4 or IPv6 internet connectivity, false when it reports neither, and
//! None when it could not be asked, which the engine takes as not asked at all.

use windows::Win32::Networking::NetworkListManager::{INetworkListManager, NetworkListManager};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};

pub const IPV4_INTERNET: i32 = 0x40;
pub const IPV6_INTERNET: i32 = 0x400;
/// COM is up on this thread in another mode (`RPC_E_CHANGED_MODE`).
const RPC_E_CHANGED_MODE: i32 = -2147417850;

/// NLM_CONNECTIVITY's flags as Windows reports them now, or None.
pub fn connectivity() -> Option<i32> {
    // SAFETY: COM initialisation of this thread, undone at the end only where this call did it, after the interface
    // (the Network List Manager's typed class and interface, called while live) is dropped.
    unsafe {
        let code = CoInitializeEx(None, COINIT_MULTITHREADED).0;
        if code != 0 && code != 1 && code != RPC_E_CHANGED_MODE {
            return None;
        }
        let answer = (|| {
            let manager: INetworkListManager = CoCreateInstance(
                &NetworkListManager,
                None,
                CLSCTX_INPROC_SERVER | CLSCTX_LOCAL_SERVER,
            )
            .ok()?;
            manager.GetConnectivity().ok().map(|flags| flags.0)
        })();
        if code == 0 || code == 1 {
            CoUninitialize();
        }
        answer
    }
}

/// True when Windows reports internet over IPv4 or IPv6, false when it reports neither, None when it could not be
/// asked.
pub fn internet() -> Option<bool> {
    connectivity().map(|flags| flags & (IPV4_INTERNET | IPV6_INTERNET) != 0)
}

/// `socket.getfqdn()` as smtplib names this PC in its EHLO (the advanced courier's mail, seat S7.3d): Windows' DNS
/// fully qualified name of this computer (`GetComputerNameExW(ComputerNameDnsFullyQualified)`), else its NetBIOS name,
/// else `localhost`. Nothing is resolved and no socket is opened.
pub fn fqdn() -> String {
    use windows::Win32::System::SystemInformation::{
        ComputerNameDnsFullyQualified, ComputerNameNetBIOS, GetComputerNameExW,
    };
    use windows::core::PWSTR;
    for kind in [ComputerNameDnsFullyQualified, ComputerNameNetBIOS] {
        let mut size = 0u32;
        let mut buffer: Vec<u16>;
        let mut got: u32;
        // SAFETY: the first call only asks the size (it fails with ERROR_MORE_DATA and sets `size`); the second is
        // given `buffer`, `got` units long.
        let read = unsafe {
            let _ = GetComputerNameExW(kind, None, &mut size);
            if size == 0 {
                continue;
            }
            buffer = vec![0u16; size as usize + 1];
            got = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
            GetComputerNameExW(kind, Some(PWSTR(buffer.as_mut_ptr())), &mut got)
        };
        if read.is_ok() {
            buffer.truncate(got as usize);
            let name = String::from_utf16_lossy(&buffer);
            if !name.is_empty() {
                return name;
            }
        }
    }
    "localhost".to_owned()
}

/// `socket.gethostname()` as CPython reads it on Windows: `GetComputerNameExW(ComputerNamePhysicalDnsHostname)` - the
/// DNS host name, not the NetBIOS `%COMPUTERNAME%` (15 characters at most, and absent from an environment without it).
/// None where Windows does not answer (Python's OSError).
pub fn host_name() -> Option<String> {
    use windows::Win32::System::SystemInformation::{
        ComputerNamePhysicalDnsHostname, GetComputerNameExW,
    };
    let mut size: u32 = 0;
    // SAFETY: the size query (no buffer), then a buffer of the size it asked for.
    unsafe {
        let _ = GetComputerNameExW(ComputerNamePhysicalDnsHostname, None, &mut size);
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; size as usize + 1];
        let mut length = buffer.len() as u32;
        GetComputerNameExW(
            ComputerNamePhysicalDnsHostname,
            Some(windows::core::PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
        .ok()?;
        buffer.truncate(length as usize);
        Some(String::from_utf16_lossy(&buffer))
    }
}

/// `socket.getaddrinfo(name, None, socket.AF_INET)`'s addresses, in the order Windows gives them (one per entry, as
/// it lists them); None where the lookup fails (Python's `socket.gaierror`, an OSError).
pub fn ipv4_addresses(name: &str) -> Option<Vec<[u8; 4]>> {
    use windows::Win32::Networking::WinSock::{
        ADDRINFOW, AF_INET, FreeAddrInfoW, GetAddrInfoW, SOCKADDR_IN, WSACleanup, WSADATA,
        WSAStartup,
    };
    /// One `WSAStartup` given back when dropped, whichever way the lookup ends.
    struct Started;
    impl Drop for Started {
        fn drop(&mut self) {
            // SAFETY: made only after a WSAStartup that succeeded, and dropped once.
            unsafe { WSACleanup() };
        }
    }
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let hints = ADDRINFOW {
        ai_family: i32::from(AF_INET.0),
        ..Default::default()
    };
    let mut found: *mut ADDRINFOW = std::ptr::null_mut();
    // SAFETY: Winsock brought up for the call (counted, as std and the listener do), a NUL-ended name, hints that live
    // for the call, and the list it gives read and freed once.
    unsafe {
        let mut data = WSADATA::default();
        if WSAStartup(0x0202, &mut data) != 0 {
            return None;
        }
        let _started = Started;
        if GetAddrInfoW(
            windows::core::PCWSTR(wide.as_ptr()),
            windows::core::PCWSTR::null(),
            Some(&hints),
            &mut found,
        ) != 0
        {
            return None;
        }
        let mut addresses = Vec::new();
        let mut at = found;
        while !at.is_null() {
            let entry = &*at;
            if entry.ai_family == i32::from(AF_INET.0)
                && !entry.ai_addr.is_null()
                && entry.ai_addrlen >= std::mem::size_of::<SOCKADDR_IN>()
            {
                let address = &*(entry.ai_addr.cast::<SOCKADDR_IN>());
                addresses.push(address.sin_addr.S_un.S_addr.to_ne_bytes());
            }
            at = entry.ai_next;
        }
        FreeAddrInfoW(Some(found.cast_const()));
        Some(addresses)
    }
}
