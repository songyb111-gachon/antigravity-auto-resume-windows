//! Native hooks for the two repeat harnesses, included by path in their test binaries.
//! The harness supplies rusqlite and installs the callbacks before its first connection.

use std::ffi::{c_int, c_void};
use std::sync::OnceLock;

use rusqlite::ffi;

static SQLITE: OnceLock<Methods> = OnceLock::new();
const DEEP: usize = 48;

unsafe extern "system" {
    fn RtlCaptureStackBackTrace(
        skip: u32,
        count: u32,
        frames: *mut *mut c_void,
        hash: *mut u32,
    ) -> u16;
}

struct Methods {
    own: ffi::sqlite3_mem_methods,
    made: fn(usize, usize),
    gone: fn(usize),
}
// SAFETY: SQLite's own functions, called from any thread by SQLite itself; its one pointer is never read here.
unsafe impl Send for Methods {}
// SAFETY: as above, and nothing is ever written to it.
unsafe impl Sync for Methods {}

/// Install the recorder before the first connection of this process.
pub fn observe_sqlite(made: fn(usize, usize), gone: fn(usize)) {
    let mut own = std::mem::MaybeUninit::<ffi::sqlite3_mem_methods>::uninit();
    // SAFETY: SQLite fills the structure in, and takes ours before it has been initialized; both live for ever.
    unsafe {
        assert_eq!(ffi::sqlite3_shutdown(), ffi::SQLITE_OK);
        assert_eq!(
            ffi::sqlite3_config(ffi::SQLITE_CONFIG_GETMALLOC, own.as_mut_ptr()),
            ffi::SQLITE_OK
        );
        let own = own.assume_init();
        assert!(
            SQLITE.set(Methods { own, made, gone }).is_ok(),
            "started once"
        );
        let ours = ffi::sqlite3_mem_methods {
            xMalloc: Some(taken),
            xFree: Some(given),
            xRealloc: Some(changed),
            ..own
        };
        assert_eq!(
            ffi::sqlite3_config(ffi::SQLITE_CONFIG_MALLOC, &ours),
            ffi::SQLITE_OK
        );
    }
}

fn sqlite() -> &'static Methods {
    SQLITE.get().expect("SQLite's own")
}

unsafe extern "C" fn taken(size: c_int) -> *mut c_void {
    // SAFETY: SQLite's own function and argument.
    unsafe {
        let at = sqlite().own.xMalloc.expect("malloc")(size);
        if !at.is_null() {
            (sqlite().made)(at as usize, size as usize);
        }
        at
    }
}

unsafe extern "C" fn given(at: *mut c_void) {
    (sqlite().gone)(at as usize);
    // SAFETY: SQLite's own function and block.
    unsafe { sqlite().own.xFree.expect("free")(at) }
}

unsafe extern "C" fn changed(at: *mut c_void, size: c_int) -> *mut c_void {
    (sqlite().gone)(at as usize);
    // SAFETY: SQLite's own function, block and size; a block that could not be moved is forgotten here, which only a
    // process out of memory meets.
    unsafe {
        let moved = sqlite().own.xRealloc.expect("realloc")(at, size);
        if !moved.is_null() {
            (sqlite().made)(moved as usize, size as usize);
        }
        moved
    }
}

/// A key for the calling stack, without allocating in the recorder.
pub fn stack_key() -> u64 {
    let mut frames = [std::ptr::null_mut(); DEEP];
    // SAFETY: the array is as long as told.
    let count = unsafe {
        RtlCaptureStackBackTrace(1, DEEP as u32, frames.as_mut_ptr(), std::ptr::null_mut())
    };
    frames[..usize::from(count)]
        .iter()
        .fold(0xCBF2_9CE4_8422_2325_u64, |all, frame| {
            (all ^ *frame as u64)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .rotate_left(29)
        })
}
