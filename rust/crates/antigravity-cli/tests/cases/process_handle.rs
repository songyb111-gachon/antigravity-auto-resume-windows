//! Whether a stand-in still lives, asked of its process and not of a file it might write later.
use super::*;
use std::os::windows::io::RawHandle;

const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 258;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
    fn WaitForSingleObject(handle: RawHandle, ms: u32) -> u32;
    fn CloseHandle(handle: RawHandle) -> i32;
}

pub(super) struct ProcHandle(RawHandle);
impl ProcHandle {
    pub(super) fn from_pid_file(path: &Path) -> Self {
        let pid: u32 = fs::read_to_string(path).unwrap().trim().parse().unwrap();
        let raw = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
        assert!(!raw.is_null(), "OpenProcess failed for pid {pid}");
        Self(raw)
    }
    pub(super) fn assert_alive(&self) {
        assert_eq!(unsafe { WaitForSingleObject(self.0, 0) }, WAIT_TIMEOUT);
    }
    pub(super) fn assert_exited(&self) {
        assert_eq!(
            unsafe { WaitForSingleObject(self.0, 15_000) },
            WAIT_OBJECT_0
        );
    }
}
impl Drop for ProcHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub(super) fn assert_no_byte_written(root: &Path, label: &str) {
    assert!(!root.join("received").exists(), "{label}: received exists");
    assert!(
        !root.join("received-byte").exists(),
        "{label}: received-byte exists"
    );
}
