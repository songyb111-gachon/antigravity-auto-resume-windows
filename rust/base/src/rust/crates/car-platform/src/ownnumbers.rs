//! What this process holds, asked of Windows for the watcher's number line (car-watcher `numbers`, v0.6.28): its heaps,
//! its GDI and USER objects, its threads and when it started. (Its private bytes are `ownprocess::memory`, its handles
//! `win::handle_count`.)
//!
//! Each is a documented question about this process alone and each answer a number: nothing a person has written, read
//! or opened, and no other process. Nothing here fails: an answer that cannot be had is None, never a 0.

use windows::Win32::Foundation::{ERROR_SUCCESS, GetLastError, HANDLE, SetLastError};
use windows::Win32::System::Diagnostics::ProcessSnapshotting::{
    HPSS, PSS_CAPTURE_THREADS, PSS_QUERY_THREAD_INFORMATION, PSS_THREAD_INFORMATION,
    PssCaptureSnapshot, PssFreeSnapshot, PssQuerySnapshot,
};
use windows::Win32::System::Memory::{GetProcessHeap, GetProcessHeaps, HEAP_SUMMARY, HeapSummary};
use windows::Win32::System::Threading::{
    GET_GUI_RESOURCES_FLAGS, GR_GDIOBJECTS, GR_USEROBJECTS, GetGuiResources,
};

use crate::win::CURRENT_PROCESS;

/// One heap's numbers: (allocated, committed, reserved) bytes.
pub type Heap = (u64, u64, u64);

/// Every heap of this process, the process heap (the one Rust's `System` and the C runtime's `malloc` use) first.
pub fn heaps() -> Vec<Heap> {
    let mut handles = vec![HANDLE::default(); 256];
    // SAFETY: the slice is ours and the first call writes at most its length of handles, saying how many there are; the
    // second takes no argument.
    let (count, main) = unsafe { (GetProcessHeaps(&mut handles), GetProcessHeap()) };
    handles.truncate((count as usize).min(256));
    if let Ok(main) = main
        && let Some(at) = handles.iter().position(|each| *each == main)
    {
        handles.swap(0, at);
    }
    handles
        .into_iter()
        .filter_map(|heap| {
            let mut summary = HEAP_SUMMARY {
                cb: std::mem::size_of::<HEAP_SUMMARY>() as u32,
                ..Default::default()
            };
            // SAFETY: a heap of this process, listed just now; the structure is ours, sized as it says.
            let asked = unsafe { HeapSummary(heap, 0, &mut summary) };
            asked.as_bool().then_some((
                summary.cbAllocated as u64,
                summary.cbCommitted as u64,
                summary.cbReserved as u64,
            ))
        })
        .collect()
}

/// (bytes allocated, bytes committed) in every heap of this process together, or None where no heap answered. Rust, the
/// C runtime and SQLite all allocate here; the .NET heap is not one of these.
pub fn heap() -> Option<(u64, u64)> {
    let all = heaps();
    (!all.is_empty()).then(|| {
        all.iter()
            .fold((0, 0), |sum, each| (sum.0 + each.0, sum.1 + each.1))
    })
}

fn gui(kind: GET_GUI_RESOURCES_FLAGS) -> Option<u64> {
    // SAFETY: this process's pseudo handle. A 0 is an answer only where Windows set no error with it.
    let (count, error) = unsafe {
        SetLastError(ERROR_SUCCESS);
        let count = GetGuiResources(CURRENT_PROCESS, kind);
        (count, GetLastError())
    };
    (count > 0 || error == ERROR_SUCCESS).then_some(u64::from(count))
}

/// How many GDI objects this process holds.
pub fn gdi_objects() -> Option<u64> {
    gui(GR_GDIOBJECTS)
}

/// How many USER objects (windows, menus, icons, timers) this process holds.
pub fn user_objects() -> Option<u64> {
    gui(GR_USEROBJECTS)
}

/// How many threads this process has: a snapshot of its own threads, counted and freed; no other process is listed.
pub fn threads() -> Option<u64> {
    let mut snapshot = HPSS::default();
    let mut found = PSS_THREAD_INFORMATION::default();
    // SAFETY: this process's pseudo handle; the snapshot is ours and freed below, the structure is this frame's, sized
    // as passed.
    unsafe {
        if PssCaptureSnapshot(CURRENT_PROCESS, PSS_CAPTURE_THREADS, None, &mut snapshot) != 0 {
            return None;
        }
        let asked = PssQuerySnapshot(
            snapshot,
            PSS_QUERY_THREAD_INFORMATION,
            &mut found as *mut _ as *mut _,
            std::mem::size_of::<PSS_THREAD_INFORMATION>() as u32,
        );
        PssFreeSnapshot(CURRENT_PROCESS, snapshot);
        (asked == 0 && found.ThreadsCaptured > 0).then_some(u64::from(found.ThreadsCaptured))
    }
}

/// When this process was created, in whole seconds since 1970 - or None.
pub fn started() -> Option<u64> {
    Some(creation()?.as_secs())
}

/// Process creation relative to the Unix epoch, retaining FILETIME resolution.
pub fn creation() -> Option<std::time::Duration> {
    crate::win::process_created(CURRENT_PROCESS)?
        .checked_sub(crate::ownprocess::EPOCH_AS_FILETIME as u64)
        .map(|since| {
            std::time::Duration::new(since / 10_000_000, ((since % 10_000_000) * 100) as u32)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_counts_this_process_s_threads() {
        // Beside other tests' threads, which come and go: a pair they disturbed is taken again.
        for _ in 0..20 {
            let before = threads().expect("a count");
            let (tell, told) = std::sync::mpsc::channel::<()>();
            let told = std::sync::Arc::new(std::sync::Mutex::new(told));
            let held: Vec<_> = (0..4)
                .map(|_| {
                    let told = std::sync::Arc::clone(&told);
                    std::thread::spawn(move || {
                        let _ = told.lock().map(|told| told.recv());
                    })
                })
                .collect();
            let during = threads().expect("a count");
            drop(tell);
            for each in held {
                let _ = each.join();
            }
            if during == before + 4 {
                return;
            }
        }
        panic!("four threads more were never counted");
    }

    #[test]
    fn a_snapshot_leaves_no_handle_behind() {
        for _ in 0..20 {
            let before = crate::win::handle_count().expect("handles");
            for _ in 0..200 {
                threads().expect("a count");
            }
            if crate::win::handle_count().expect("handles") < before + 100 {
                return;
            }
        }
        panic!("the snapshots' handles were kept");
    }

    #[test]
    fn this_process_started_just_now() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("after 1970")
            .as_secs();
        let started = started().expect("a start");
        assert!(started <= now + 1 && now - started.min(now) < 3600);
    }

    #[test]
    fn the_heaps_are_summed() {
        let (allocated, committed) = heap().expect("a heap");
        assert!(allocated > 0 && committed >= allocated / 2);
        assert!(gdi_objects().is_some() && user_objects().is_some());
    }
}
