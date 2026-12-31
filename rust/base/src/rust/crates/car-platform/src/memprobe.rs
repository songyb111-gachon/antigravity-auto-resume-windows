//! The soak's memory probe (seat soakmem), built only with the feature `soak-probe`: what this process's heaps hold.
//!
//! Never in a shipped build (car-host's `abi_exports` reads the release DLL for the probe's variable). It
//! reads this process's address space, and `ownnumbers`' heaps beside it; nothing of any other process is read.

use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_IMAGE, MEM_MAPPED, MEM_PRIVATE, MEMORY_BASIC_INFORMATION,
    PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_READWRITE, PAGE_WRITECOPY, VirtualQuery,
};

/// Every heap's numbers: the number line of the shipped watcher asks them too (`ownnumbers`).
pub use crate::ownnumbers::{Heap, heaps};

/// Whether this process's own heap is the segment heap - read, so that no check passes for having lost its manifest.
/// HeapQueryInformation says the same of both; the heap's own signature, 16 bytes in, does not.
pub fn segment_heap() -> bool {
    // SAFETY: both kinds of heap begin with a header longer than this, readable for as long as the process runs.
    let signature = unsafe {
        std::ptr::read_volatile(
            (windows::Win32::System::Memory::GetProcessHeap()
                .expect("the process heap")
                .0 as *const u8)
                .add(16)
                .cast::<u32>(),
        )
    };
    assert!(
        [0xddee_ddee, 0xffee_ffee].contains(&signature),
        "a heap of neither kind: {signature:#x}"
    );
    signature == 0xddee_ddee
}

/// Writes a program's manifest into a scratch copy of the program (the repeat check's own heap).
pub fn write_manifest(program: &std::path::Path, manifest: &[u8]) -> windows::core::Result<()> {
    use windows::Win32::System::LibraryLoader::{
        BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
    };
    use windows::core::PCWSTR;

    let wide = crate::paths::wide_os(program.as_os_str());
    let size = u32::try_from(manifest.len()).expect("a manifest fits in a resource");
    // RT_MANIFEST is 24 and a program's own manifest is number 1, both as MAKEINTRESOURCE spells them.
    // SAFETY: the strings and the bytes outlive the calls. The update is ended even if a resource could not be written.
    unsafe {
        let update = BeginUpdateResourceW(PCWSTR(wide.as_ptr()), false)?;
        let written = UpdateResourceW(
            update,
            PCWSTR(std::ptr::without_provenance(24)),
            PCWSTR(std::ptr::without_provenance(1)),
            0,
            Some(manifest.as_ptr().cast()),
            size,
        );
        if let Err(error) = written {
            let _ = EndUpdateResourceW(update, true);
            return Err(error);
        }
        EndUpdateResourceW(update, false)
    }
}

/// One allocation of this process's address space (its regions under one allocation base, `VirtualQuery`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allocation {
    /// `MEM_PRIVATE`, `MEM_MAPPED` or `MEM_IMAGE` (`MEMORY_BASIC_INFORMATION.Type`).
    pub kind: u32,
    pub base: u64,
    /// Bytes committed in it.
    pub committed: u64,
    /// Of those, the bytes whose protection lets them be written or copied on write: what Windows charges as this
    /// process's private commit for an image or a mapped view.
    pub writable: u64,
    /// Bytes it spans, committed or not.
    pub span: u64,
}

pub const PRIVATE: u32 = MEM_PRIVATE.0;
pub const MAPPED: u32 = MEM_MAPPED.0;
pub const IMAGE: u32 = MEM_IMAGE.0;

/// Every allocation of this process's address space, in address order. The heaps' segments are private ones; what no
/// heap counts is here too (the .NET runtime's heaps, thread stacks, the images' written pages, mapped sections).
pub fn allocations() -> Vec<Allocation> {
    let writable =
        PAGE_READWRITE.0 | PAGE_WRITECOPY.0 | PAGE_EXECUTE_READWRITE.0 | PAGE_EXECUTE_WRITECOPY.0;
    let mut found: Vec<Allocation> = Vec::new();
    let mut at: usize = 0;
    loop {
        let mut region = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: a question about this process's own address space; the structure is ours, sized as passed.
        let size = unsafe {
            VirtualQuery(
                Some(at as *const core::ffi::c_void),
                &mut region,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if size == 0 || region.RegionSize == 0 {
            break;
        }
        if region.State != MEM_FREE {
            let base = region.AllocationBase as u64;
            let length = region.RegionSize as u64;
            let committed = if region.State == MEM_COMMIT {
                length
            } else {
                0
            };
            let written = if region.Protect.0 & writable != 0 {
                committed
            } else {
                0
            };
            match found.last_mut() {
                Some(last) if last.base == base && last.kind == region.Type.0 => {
                    last.committed += committed;
                    last.writable += written;
                    last.span += length;
                }
                _ => found.push(Allocation {
                    kind: region.Type.0,
                    base,
                    committed,
                    writable: written,
                    span: length,
                }),
            }
        }
        match (region.BaseAddress as usize).checked_add(region.RegionSize) {
            Some(next) if next > at => at = next,
            _ => break,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_process_heap_holds_what_is_allocated_on_it() {
        // The heap is the whole process's: a test beside this one may free its own blocks between the two readings, so a
        // pair that such a free disturbed is taken again. A probe that does not see the blocks fails every time.
        let mut seen = Vec::new();
        for _ in 0..20 {
            let before = heaps();
            assert!(!before.is_empty());
            let held: Vec<Vec<u8>> = (0..64).map(|_| vec![7u8; 64 * 1024]).collect();
            let after = heaps();
            assert!(after[0].1 >= after[0].0 && after[0].2 >= after[0].1);
            drop(held);
            if after[0].0 >= before[0].0 + 60 * 64 * 1024 {
                return;
            }
            seen.push((before[0], after[0]));
        }
        panic!("{seen:?}");
    }

    #[test]
    fn a_private_allocation_is_found_with_what_it_commits() {
        // The one allocation that holds these bytes, by its address: the process's sum moves with whatever the tests beside
        // this one allocate and free.
        let held = vec![7u8; 8 << 20];
        let at = held.as_ptr() as u64;
        let all = allocations();
        let found: Vec<&Allocation> = all
            .iter()
            .filter(|each| each.base <= at && at < each.base + each.span)
            .collect();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].kind, PRIVATE, "{found:?}");
        assert!(found[0].committed >= 8 << 20, "{found:?}");
        assert!(found[0].writable >= 8 << 20, "{found:?}");
        assert!(
            all.iter()
                .any(|each| each.kind == IMAGE && each.writable > 0)
        );
        drop(held);
    }
}
