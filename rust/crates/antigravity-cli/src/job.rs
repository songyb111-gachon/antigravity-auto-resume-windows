//! Start suspended so even the first instruction is subject to the job.
use std::mem::size_of;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

#[repr(C)]
#[derive(Default)]
struct Limits {
    process_time: i64,
    job_time: i64,
    flags: u32,
    minimum: usize,
    maximum: usize,
    active: u32,
    affinity: usize,
    priority: u32,
    scheduling: u32,
    counters: [u64; 6],
    memory: [usize; 4],
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attributes: RawHandle, name: *const u16) -> RawHandle;
    fn SetInformationJobObject(job: RawHandle, class: u32, data: *const Limits, size: u32) -> i32;
    fn AssignProcessToJobObject(job: RawHandle, child: RawHandle) -> i32;
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtResumeProcess(child: RawHandle) -> i32;
}

/// Shared handle to a `KILL_ON_CLOSE` job object so either the owner or the follower can end the tree once.
pub(crate) struct Stopper(Mutex<Option<OwnedHandle>>);
impl Stopper {
    fn new(job: OwnedHandle) -> Self {
        Self(Mutex::new(Some(job)))
    }
    /// Close the job handle, terminating every process assigned to it. Idempotent.
    pub(crate) fn stop(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

pub(crate) struct Tree {
    pub child: Child,
    job: Arc<Stopper>,
}
impl Tree {
    pub(crate) fn stopper(&self) -> Arc<Stopper> {
        Arc::clone(&self.job)
    }
}
impl Drop for Tree {
    fn drop(&mut self) {
        self.job.stop();
    }
}
pub(crate) fn start(cmd: &mut Command, single: bool) -> Option<Tree> {
    let limits = Limits {
        flags: 0x2000 | if single { 8 } else { 0 },
        active: 1,
        ..Limits::default()
    };
    // SAFETY: unnamed job with default attributes. The returned handle has one owner.
    let raw = unsafe { CreateJobObjectW(null_mut(), std::ptr::null()) };
    if raw.is_null() {
        return None;
    }
    // SAFETY: fresh non-null job, never inherited.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let size = u32::try_from(size_of::<Limits>()).ok()?;
    // SAFETY: class 9 takes a JOBOBJECT_EXTENDED_LIMIT_INFORMATION with this C layout.
    if unsafe { SetInformationJobObject(raw, 9, &limits, size) } == 0 {
        return None;
    }
    let child = cmd.creation_flags(0x0800_0004).spawn().ok()?;
    // SAFETY: both handles stay owned here. Resume only after successful assignment.
    let resumed = unsafe {
        AssignProcessToJobObject(raw, child.as_raw_handle()) != 0
            && NtResumeProcess(child.as_raw_handle()) == 0
    };
    let child = released(child, resumed, |mut child| {
        let _ = child.kill();
    })?;
    Some(Tree {
        child,
        job: Arc::new(Stopper::new(job)),
    })
}

/// A suspended child that could not enter the job is outside its protection.
/// Closing the job alone would leave it behind.
fn released<T>(child: T, resumed: bool, kill: impl FnOnce(T)) -> Option<T> {
    if resumed {
        Some(child)
    } else {
        kill(child);
        None
    }
}

#[test]
fn a_child_windows_would_not_resume_is_ended_without_reading_it() {
    for resumed in [false, true] {
        let mut ended = false;
        let child = released(b"reading", resumed, |_| ended = true);
        assert_eq!(ended, !resumed);
        assert_eq!(child, resumed.then_some(b"reading"));
    }
}
