use super::*;
use crate::ui::frame::{Caption, Hit};
use windows::Win32::UI::WindowsAndMessaging::{GetClientRect, WM_NCHITTEST};

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn installer_edges_never_resize_and_only_custom_corners_cut_the_client() {
    let _guard = alone();
    for custom in [false, true] {
        let own = custom && ours();
        for size in [600, 750, 900, 1200] {
            PRETEND.set(false);
            SHOWN.set(false);
            let (window, _book) = made(Kind::Installer { owner: None }, custom);
            let at = Pixels::new(FAR.x, FAR.y, size, size);
            window.move_to(at);
            for ready in [false, true] {
                if ready {
                    PRETEND.set(true);
                    window.drawn()
                }
                assert_eq!(window.place(), at);
                assert_eq!(window.corner() == Corner::Squircle, own);
                assert_eq!(region(&window).is_some(), own);
                let mut client = RECT::default();
                // SAFETY: a rectangle on our stack, filled by Windows for our own hidden window.
                unsafe { GetClientRect(window.handle(), &mut client).unwrap() };
                if own {
                    assert_eq!((client.right, client.bottom), (size, size));
                    assert_eq!(SHOWN.get(), ready);
                    check_cut(&window, size);
                } else {
                    assert!(client.right < size && client.bottom < size);
                    assert!(!SHOWN.get());
                }
                check_rounding(&window, own);
                for mirrored in [false, true] {
                    window.set_caption(Caption {
                        mirrored,
                        ..Default::default()
                    });
                    for i in [0, 1, size / 2, size - 2, size - 1] {
                        for (x, y) in [(i, 0), (0, i), (i, size - 1), (size - 1, i)] {
                            let point = (((at.y + y) & 65535) << 16) | ((at.x + x) & 65535);
                            assert!(!Hit::resizes(
                                send(&window, WM_NCHITTEST, 0, point as isize) as i32
                            ));
                        }
                    }
                }
            }
            state(&window, WS_MAXIMIZE, true);
            assert!(region(&window).is_none());
            state(&window, WS_MAXIMIZE, false);
            assert_eq!(region(&window).is_some(), own);
            assert_eq!(SHOWN.get(), own);
            check_rounding(&window, own);
        }
    }
}
fn check_cut(window: &Window, size: i32) {
    let end = size - 1;
    let mid = size / 2;
    // SAFETY: the region belongs to this test and is freed after the pixel probes.
    unsafe {
        let copy = CreateRectRgn(0, 0, 0, 0);
        GetWindowRgn(window.handle(), copy);
        let mask = [
            (0, 0),
            (0, end),
            (end, 0),
            (end, end),
            (0, mid),
            (end, mid),
            (mid, 0),
            (mid, end),
        ]
        .map(|(x, y)| PtInRegion(copy, x, y).as_bool());
        let _ = DeleteObject(copy.into());
        assert_eq!(mask, [false, false, false, false, true, true, true, true]);
    }
}
fn check_rounding(window: &Window, own: bool) {
    // SAFETY: the attribute writes one i32 to a local variable.
    unsafe {
        let mut corner = 0i32;
        if DwmGetWindowAttribute(
            window.handle(),
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw mut corner).cast(),
            size_of::<i32>() as u32,
        )
        .is_ok()
        {
            assert_eq!(corner, if own { DWMWCP_DONOTROUND } else { DWMWCP_ROUND }.0)
        }
    }
}
