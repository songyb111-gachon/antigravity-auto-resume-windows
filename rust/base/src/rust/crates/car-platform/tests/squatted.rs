//! Seat R2's audit FIX (AUDIT-v0628, "KeptMutex closes a squatted mutex once"): a named mutex a lower-integrity
//! process made first is refused, and its handle is closed - no leak - by `sync::KeptMutex` and `sync::Mutex` alike.
//! The reference's `ReportMutex` then closes the same value a second time; no test can see that second close: outside a
//! debugger `CloseHandle` of a value already closed fails silently, and Windows' strict handle checks
//! (ProcessStrictHandleCheckPolicy) do not cover it (seat R2 tried: a second close put back into KeptMutex passed).
//! In car-platform the handle is a `win::Handle`, closed once by its drop, by construction.
//!
//! The squat is made here, not by another process: this process creates the mutex first with a Low mandatory label
//! (`S:(ML;;NW;;;LW)`, which a process may give an object below its own level), exactly what a Low process's object
//! looks like.

use car_platform::{kernel, names, sync, win};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW};
use windows::core::PCWSTR;

/// A named object held for the duration of a check.
fn low_label(name: &str, event: bool) -> win::Handle {
    let sddl: Vec<u16> = "S:(ML;;NW;;;LW)".encode_utf16().chain([0]).collect();
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: NUL-terminated strings of this frame; the descriptor is freed when `_descriptor` drops, after the
    // create call that reads it.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .expect("the SDDL");
        let _descriptor = win::Local::new(descriptor.0);
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let name = PCWSTR(wide.as_ptr());
        let raw = if event {
            CreateEventW(Some(&attributes), true, true, name)
        } else {
            CreateMutexW(Some(&attributes), false, name)
        };
        win::Handle::new(raw.unwrap()).unwrap()
    }
}

// Run in the handle-count test so neither check disturbs the other's process totals.
fn update_notices(own: u32) {
    use sync::UpdateNotice;
    let me = "S-1-5-21-1-2-3-1001";
    for owner in [me, "S-1-5-32-544", "S-1-5-18"] {
        assert!(kernel::trusted_owner(Some(owner), Some(me)));
    }
    for owner in [Some("S-1-5-21-1-2-3-1002"), Some("S-1-1-0"), None] {
        assert!(!kernel::trusted_owner(owner, Some(me)));
    }
    assert!(!kernel::trusted_owner(Some(me), None));

    let name = format!(r"Local\car-platform-update-{own}");
    let low = low_label(&name, true);
    assert!(kernel::integrity_rid(low.raw()).unwrap() < kernel::SECURITY_MANDATORY_MEDIUM_RID);
    assert!(UpdateNotice::listen(&name).is_none());
    drop(low);
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let (made, existed) = win::create_event(true, true, Some(&wide));
    assert!(!existed, "the refused event has no remaining handles");
    let ordinary = win::Handle::new(made.unwrap()).unwrap();
    let listener = UpdateNotice::listen(&name);
    // Low-integrity test processes also create Low events by default.
    if kernel::integrity_rid(ordinary.raw()).unwrap() < kernel::SECURITY_MANDATORY_MEDIUM_RID {
        assert!(listener.is_none());
    } else {
        assert!(listener.expect("listen to this account's event").raised());
    }
}

#[test]
fn a_squatted_mutex_is_refused_and_its_handle_closed_once() {
    let own = std::process::id();
    update_notices(own);
    let kept_name = format!("car-platform-squatted-kept-{own}");
    let squatter = low_label(&kept_name, false);
    assert!(
        kernel::integrity_rid(squatter.raw()).unwrap() < kernel::SECURITY_MANDATORY_MEDIUM_RID,
        "the stand-in squatter carries a Low label"
    );
    let home = std::env::temp_dir().to_string_lossy().into_owned();
    let watcher = format!("car-platform-squatted-{own}");
    let _watcher_squatter = low_label(&names::mutex_name_for(&home, &watcher), false);
    for _ in 0..10 {
        assert_eq!(sync::KeptMutex::new(&kept_name).take(), Err(sync::Busy));
        let mut mutex = sync::Mutex::for_home(&home, &watcher, 0.0);
        assert_eq!(
            mutex.enter().unwrap_err().0,
            "named_object_squatted",
            "the watcher's own mutex is refused the same way"
        );
    }
    let before = win::handle_count().unwrap();
    for _ in 0..1_000 {
        assert_eq!(sync::KeptMutex::new(&kept_name).take(), Err(sync::Busy));
        assert!(sync::Mutex::for_home(&home, &watcher, 0.0).enter().is_err());
    }
    assert_eq!(
        win::handle_count().unwrap(),
        before,
        "each refusal closed its handle"
    );
}
