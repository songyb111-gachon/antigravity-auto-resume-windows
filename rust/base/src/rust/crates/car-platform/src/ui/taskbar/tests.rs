//! The window here is message-only and never shown; still it is one, so these run alone, through the desktop's lock:
//! `gui_lock.sh cargo test -p car-platform --features ui --lib ui::taskbar -- --ignored`.

use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WS_OVERLAPPED,
};
use windows::core::w;

use super::*;

fn icon(size: u32, blue: u8) -> Icon {
    let pixels: Vec<u8> = (0..size * size).flat_map(|_| [blue, 40, 80, 255]).collect();
    Icon::new(size, &pixels).unwrap()
}

#[test]
fn an_icon_is_as_large_as_its_pixels_and_nothing_else_is_one() {
    for size in [16, 32, 48, 64] {
        assert_eq!(width(icon(size, 1).0), Some(size));
    }
    assert!(Icon::new(16, &[0; 12]).is_none());
    assert!(Icon::new(0, &[]).is_none());
}

struct Window(HWND);

impl Window {
    fn new() -> Window {
        // SAFETY: a window of a class Windows registers itself, message-only, destroyed below on this same thread.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Static"),
                w!(""),
                WS_OVERLAPPED,
                0,
                0,
                10,
                10,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        };
        Window(window.unwrap())
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // SAFETY: the window made above, on its own thread.
        unsafe { DestroyWindow(self.0) }.unwrap();
    }
}

#[test]
#[ignore = "opens a (message-only) window: run it through gui_lock.sh"]
fn a_window_that_has_not_both_icons_is_left_alone() {
    let window = Window::new();
    let mut button = Button::new(window.0.0 as isize);
    assert_eq!(button.size(), None);
    assert!(!button.show(7, || panic!("nothing to show it on")));
    let big = icon(48, 1);
    button.send(WM_SETICON, Which::Big, big.0);
    assert!(!button.show(7, || Some(icon(48, 2))));
    assert_eq!(button.get(Which::Big), big.0);
    button.send(WM_SETICON, Which::Big, HICON::default());
}

#[test]
#[ignore = "opens a (message-only) window: run it through gui_lock.sh"]
fn a_frame_shows_and_the_window_gets_its_own_icons_back() {
    let window = Window::new();
    let (big, small) = (icon(48, 1), icon(24, 2));
    let mut button = Button::new(window.0.0 as isize);
    button.send(WM_SETICON, Which::Big, big.0);
    button.send(WM_SETICON, Which::Small, small.0);
    assert_eq!(button.size(), Some(48));

    // At rest nothing is asked of the taskbar.
    assert!(button.show(0, || None));
    assert_eq!(
        (button.get(Which::Big), button.get(Which::Small)),
        (big.0, small.0)
    );

    let mut last = small.0;
    for key in [5, 6, 7] {
        assert!(button.show(key, || Some(icon(48, key as u8))));
        let frame = button.frame.as_ref().unwrap().0;
        assert_eq!(button.get(Which::Big), frame);
        let now = button.get(Which::Small);
        assert_ne!(
            now, last,
            "without another small icon the taskbar does not look"
        );
        last = now;
        assert!(button.show(key, || panic!("it shows already")));
        assert_eq!(button.get(Which::Small), last);
    }
    // One that cannot be made leaves what showed.
    let frame = button.get(Which::Big);
    assert!(!button.show(8, || None));
    assert_eq!(button.get(Which::Big), frame);

    // A special day's icons are the window's own while it lasts.
    let day = (icon(48, 90), icon(24, 91));
    let worn = (day.0.0, day.1.0);
    assert!(button.dress(Some(day)));
    assert_eq!((button.get(Which::Big), button.get(Which::Small)), worn);
    assert!(button.show(9, || Some(icon(48, 9))));
    assert!(button.show(0, || None));
    assert_eq!(button.get(Which::Big), worn.0);
    assert!(button.dress(None));
    assert_eq!(
        (button.get(Which::Big), button.get(Which::Small)),
        (big.0, small.0)
    );

    assert!(button.show(10, || Some(icon(48, 10))));
    drop(button);
    let button = Button::new(window.0.0 as isize);
    assert_eq!(
        (button.get(Which::Big), button.get(Which::Small)),
        (big.0, small.0)
    );
    for which in [Which::Big, Which::Small] {
        button.send(WM_SETICON, which, HICON::default());
    }
}

// tests/test_motion_window_icon.py: the window's own icon is the file beside it, in the two sizes Windows asks for.
#[test]
fn the_installed_icon_is_read_from_the_file_beside_the_window() {
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../assets");
    let (large, small) = Icon::installed(&assets.join("codex-auto-resume.ico")).unwrap();
    // SAFETY: two numbers of this PC's are read.
    let [wide, narrow] = [
        windows::Win32::UI::WindowsAndMessaging::SM_CXICON,
        windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON,
    ]
    .map(|metric| unsafe { windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(metric) });
    assert_eq!(width(large.0), Some(wide as u32));
    assert_eq!(width(small.0), Some(narrow as u32));
    assert!(Icon::installed(&assets.join("no-such.ico")).is_none());
}
