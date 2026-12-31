//! Where a listed start puts its program: this process's own desktop, or - for a test of the windows (`ui::elsewhere`,
//! feature `repeat-probe`; a shipped build has none of it) - one that is made for it and nobody looks at.
use windows::Win32::System::Threading::STARTUPINFOW;

#[cfg(feature = "repeat-probe")]
thread_local! {
    static DESKTOP: std::cell::RefCell<Option<Vec<u16>>> = const { std::cell::RefCell::new(None) };
}

/// What Windows is told of a new program before its streams.
pub(super) fn startup() -> STARTUPINFOW {
    STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        #[cfg(feature = "repeat-probe")]
        lpDesktop: DESKTOP.with_borrow(|name| {
            let name = name.as_ref().map(|name| name.as_ptr().cast_mut());
            windows::core::PWSTR(name.unwrap_or_default())
        }),
        ..Default::default()
    }
}

/// What this thread starts in `start` stands on the desktop of this name.
#[cfg(feature = "repeat-probe")]
pub fn on_desktop<R>(name: &str, start: impl FnOnce() -> R) -> R {
    let name = crate::paths::wide_os(std::ffi::OsStr::new(&format!("WinSta0\\{name}")));
    DESKTOP.set(Some(name));
    let started = start();
    DESKTOP.set(None);
    started
}
