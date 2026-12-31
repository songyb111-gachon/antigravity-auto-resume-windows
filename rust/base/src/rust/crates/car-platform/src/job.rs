//! The advanced edition's job object (seat S7.3b): `courier/launch.py`'s `_job` and `adopt`, which
//! `report/github.py` and `codex/wmi_escape.py` share.
//!
//! One job object for this process, made `KILL_ON_JOB_CLOSE` the first time it is needed and never closed here, so
//! every child put in it ends with this process however this process ends. A child is started suspended
//! (`CREATE_SUSPENDED`, with `CREATE_NO_WINDOW` as every child of ours: `crate::spawn`), put in the job, then resumed
//! (`NtResumeProcess`) - so it runs no instruction outside the job. One the job will not take is ended before it runs.

use std::os::windows::io::AsRawHandle;
use std::sync::Mutex;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JobObjectExtendedLimitInformation,
};

use crate::win::{self, Handle};

/// `CREATE_SUSPENDED`.
pub const CREATE_SUSPENDED: u32 = 0x0000_0004;

/// The job's handle, as an integer (a raw handle is not `Send`).
static JOB: Mutex<Option<isize>> = Mutex::new(None);

fn error(text: &str) -> std::io::Error {
    std::io::Error::other(text.to_owned())
}

/// This process's one job object for its children: KILL_ON_JOB_CLOSE, never closed here.
fn job() -> std::io::Result<HANDLE> {
    let mut held = JOB
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(handle) = *held {
        return Ok(HANDLE(handle as *mut core::ffi::c_void));
    }
    // A job object made and given its limits (closed where it refuses them), then kept for the life of the process.
    let handle = win::create_job()
        .ok()
        .and_then(Handle::new)
        .ok_or_else(|| error("no job object"))?;
    if win::set_job_limits(
        handle.raw(),
        JobObjectExtendedLimitInformation.0,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.0,
    )
    .is_err()
    {
        return Err(error("the job object refused its limits"));
    }
    let handle = handle.leak();
    *held = Some(handle.0 as isize);
    Ok(handle)
}

/// `ntdll!NtResumeProcess`: every thread of a suspended process resumed.
fn resume(process: HANDLE) -> std::io::Result<()> {
    match win::resume_process(process) {
        Err(missing) => Err(error(missing)),
        Ok(0) => Ok(()),
        Ok(_) => Err(error("the process could not be resumed")),
    }
}

/// `adopt(process)`: `child`, started suspended, put in the job and resumed - or ended, and the error.
pub fn adopt(child: &mut crate::spawn::Child) -> std::io::Result<()> {
    let process = HANDLE(child.as_raw_handle());
    let done = job().and_then(|job| {
        // The child's own handle (PROCESS_ALL_ACCESS, std's) and this process's job.
        win::assign_to_job(job, process)
            .map_err(|_| error("the process could not be put in the job"))?;
        resume(process)
    });
    if done.is_err() {
        let _ = child.kill();
    }
    done
}

/// Whether a named mutex exists now (`OpenMutexW(SYNCHRONIZE)`), opened and never taken: the resident courier's
/// probe (`courier/resident.running`), which must not turn away a resident starting at that moment.
pub fn mutex_exists(name: &str) -> bool {
    use windows::Win32::System::Threading::SYNCHRONIZATION_SYNCHRONIZE;
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // The handle, where there is one, is closed at once.
    win::open_mutex(SYNCHRONIZATION_SYNCHRONIZE.0, &wide)
        .map(Handle::new)
        .is_ok()
}

/// Whether this process has made its job object yet (a test's question).
pub fn made() -> bool {
    JOB.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_some()
}

/// A job object of one start's own (v0.6.28-beta.2, review finding 4): `KILL_ON_JOB_CLOSE`, held by nobody else, so
/// dropping it ends the process it was given and every process that one started - a child is in its parent's job unless
/// it breaks away - where [`crate::spawn::Child::kill`] ends the one.
pub struct Tree {
    _job: Handle,
}

/// `child`, started with [`CREATE_SUSPENDED`], put in a job of its own and resumed - or ended, and the error.
pub fn own_tree(child: &mut crate::spawn::Child) -> std::io::Result<Tree> {
    let process = HANDLE(child.as_raw_handle());
    let made = win::create_job()
        .ok()
        .and_then(Handle::new)
        .ok_or_else(|| error("no job object"))
        .and_then(|job| {
            win::set_job_limits(
                job.raw(),
                JobObjectExtendedLimitInformation.0,
                JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.0,
            )
            .map_err(|_| error("the job object refused its limits"))?;
            win::assign_to_job(job.raw(), process)
                .map_err(|_| error("the process could not be put in the job"))?;
            resume(process)?;
            Ok(Tree { _job: job })
        });
    if made.is_err() {
        let _ = child.kill();
    }
    made
}

/// A Dashboard helper can start the watcher at any point. It must never be
/// assigned to a kill-on-close job, even temporarily. ChildTree.End kills
/// only on cancellation and stops descent at either watcher image.
pub fn resume_bridge(child: &mut crate::spawn::Child) -> std::io::Result<()> {
    resume(HANDLE(child.as_raw_handle())).inspect_err(|_| {
        let _ = child.kill();
    })
}

fn spared(image: &str) -> bool {
    image.eq_ignore_ascii_case(include!("../../car-brand/src/product.in").host)
        || image.eq_ignore_ascii_case(crate::startup::BUNDLED_PYTHONW[1])
}

pub fn end_bridge(child: &mut crate::spawn::Child) {
    use windows::Win32::System::Threading::{PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE};
    let born = win::process_created(HANDLE(child.as_raw_handle()));
    let root = child.id();
    let table = crate::kernel::toolhelp();
    let _ = child.kill();
    let Some(born) = born else { return };
    let mut parents = vec![(root, born)];
    let mut seen = std::collections::HashSet::from([root]);
    while let Some((parent, start)) = parents.pop() {
        for &(pid, ppid, ref image) in &table {
            if ppid != parent || spared(image) || !seen.insert(pid) {
                continue;
            }
            // Check times and terminate on the same handle. A PID can have
            // changed owners since the snapshot, including to a watcher.
            let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
            let Some(handle) = win::open_process(rights.0, pid) else {
                continue;
            };
            let Some(created) = win::process_created(handle.raw()).filter(|&t| t >= start) else {
                continue;
            };
            let Some(path) = crate::kernel::image_of(handle.raw(), 32768) else {
                continue;
            };
            if !path
                .rsplit(['\\', '/'])
                .next()
                .is_some_and(|name| name.eq_ignore_ascii_case(image))
            {
                continue;
            }
            let _ = win::terminate(handle.raw(), 1);
            parents.push((pid, created));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spawn::{Spawn, Stream, SystemStarter};

    #[test]
    fn a_child_started_suspended_runs_only_once_it_is_in_the_job() {
        // A throwaway child of the test's own: cmd.exe exiting with a code, in the job, resumed.
        let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let spawn = Spawn::new([
            format!(r"{system}\System32\cmd.exe"),
            "/c".into(),
            "exit 7".into(),
        ])
        .with_flags(CREATE_SUSPENDED)
        .with_streams(Stream::Null, Stream::Null, Stream::Null);
        let mut child = SystemStarter
            .start_listed(&spawn)
            .expect("the child starts");
        adopt(&mut child).expect("the job takes it");
        assert!(made());
        let status = child.wait().expect("it ends");
        assert_eq!(status.code(), Some(7));
    }
}
