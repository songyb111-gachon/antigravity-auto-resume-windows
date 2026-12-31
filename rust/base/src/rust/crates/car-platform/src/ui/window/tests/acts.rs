//! What a window answers to the pointer, the keys, a size and a scale.

use super::*;

fn caption() -> Caption {
    let button = |x| {
        Some(Placed {
            at: Pixels::new(x, 10, 40, 30),
            on: true,
        })
    };
    Caption {
        minimise: button(300),
        maximise: button(350),
        close: button(400),
        solid: vec![Pixels::new(100, 100, 50, 50)],
        mirrored: false,
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn windows_is_told_what_the_pointer_is_over() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    window.set_caption(caption());
    let client = client_of(&window);
    let over =
        |x: i32, y: i32| send(&window, WM_NCHITTEST, 0, at(client.x + x, client.y + y)) as u32;
    assert_eq!(
        over(360, 20),
        HTMAXBUTTON,
        "its snap layouts open from here"
    );
    assert_eq!(over(310, 20), HTCLIENT);
    assert_eq!(over(120, 120), HTCLIENT);
    assert_eq!(over(60, 60), HTCAPTION);
    assert_eq!(over(0, client.h / 2), HTLEFT);
    assert_eq!(over(client.w - 1, client.h / 2), HTRIGHT);
    assert_eq!(over(client.w / 2, client.h - 1), HTBOTTOM);
    assert_eq!(over(client.w / 2, 0), HTTOP);
    assert_eq!(over(1, 1), HTTOPLEFT);
    state(&window, WS_MAXIMIZE, true);
    let client = client_of(&window);
    let over =
        |x: i32, y: i32| send(&window, WM_NCHITTEST, 0, at(client.x + x, client.y + y)) as u32;
    assert_eq!(
        over(0, client.h / 2),
        HTCAPTION,
        "a maximised window is not resized"
    );
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_maximise_button_acts_only_where_it_was_pressed() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    let (maximise, caption) = (HTMAXBUTTON as usize, HTCAPTION as usize);
    use crate::ui::frame::Look;
    let looks = |looks: &[Look]| -> Vec<Event> {
        looks
            .iter()
            .map(|look| Event::Caption(Button::Maximise, *look))
            .collect()
    };
    assert_eq!(send(&window, WM_NCLBUTTONDOWN, maximise, 0), 0);
    assert_eq!(told(&book), looks(&[Look::Down]));
    send(&window, WM_NCLBUTTONUP, maximise, 0);
    assert_eq!(told(&book), looks(&[Look::Under]));
    assert_eq!(posted_command(&window), Some(SC_MAXIMIZE));
    send(&window, WM_NCLBUTTONDOWN, maximise, 0);
    send(&window, WM_NCMOUSEMOVE, caption, 0);
    send(&window, WM_NCLBUTTONUP, maximise, 0);
    assert_eq!(posted_command(&window), None, "pressed, left, and let go");
    state(&window, WS_MAXIMIZE, true);
    send(&window, WM_NCLBUTTONDOWN, maximise, 0);
    send(&window, WM_NCLBUTTONUP, maximise, 0);
    assert_eq!(
        posted_command(&window),
        Some(SC_RESTORE),
        "maximised, it restores"
    );
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_keeps_its_size_through_scales_and_never_grows() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    window.set_sizes(Sizes::new((501.0, 401.0), (200.0, 150.0)));
    let scale = |dots: u32| {
        let mut size = SIZE::default();
        assert_eq!(
            send(
                &window,
                WM_GETDPISCALEDSIZE,
                dots as usize,
                (&raw mut size) as isize
            ),
            1
        );
        let to = RECT {
            left: -30000,
            top: -30000,
            right: -30000 + size.cx,
            bottom: -30000 + size.cy,
        };
        send(
            &window,
            WM_DPICHANGED,
            (dots << 16 | dots) as usize,
            (&raw const to) as isize,
        );
        assert_eq!(window.dpi(), Dpi::new(dots));
        let client = client_of(&window);
        (client.w, client.h)
    };
    let own = window.dpi().dots();
    let first = scale(own);
    for dots in [120, 144, 168, 192, 240, 288] {
        let (w, h) = scale(dots);
        assert_eq!(
            (w, h),
            (Dpi::new(dots).pixels(501.0), Dpi::new(dots).pixels(401.0))
        );
    }
    assert_eq!(scale(own), first);
    assert_eq!(window.sizes().kept(), (501.0, 401.0));
    let told = told(&book);
    let scaled = told
        .iter()
        .position(|event| *event == Event::Scaled(Dpi::new(120)));
    let size = (Dpi::new(120).pixels(501.0), Dpi::new(120).pixels(401.0));
    let resized = told
        .iter()
        .position(|event| matches!(event, Event::Resized { size: to, .. } if *to == size));
    assert!(
        scaled < resized,
        "the scale is told before the size that goes with it"
    );
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_size_is_the_client_areas_whatever_frame_is_round_it() {
    let _alone = alone();
    for corner in [true, false] {
        let (window, _book) = made(Kind::Main, corner);
        window.set_sizes(Sizes::new((400.0, 300.0), (200.0, 150.0)));
        let (dpi, client) = (window.dpi(), client_of(&window));
        assert_eq!((client.w, client.h), (dpi.pixels(400.0), dpi.pixels(300.0)));
        assert_eq!(
            client.y,
            window.place().y,
            "no caption of Windows' above it"
        );
        // SAFETY: MINMAXINFO is plain numbers.
        let mut info = MINMAXINFO::default();
        send(&window, WM_GETMINMAXINFO, 0, (&raw mut info) as isize);
        let frame = window.inner.frame(dpi);
        assert_eq!(
            (info.ptMinTrackSize.x, info.ptMinTrackSize.y),
            (
                dpi.pixels(200.0) + frame.left + frame.right,
                dpi.pixels(150.0) + frame.bottom
            )
        );
        assert_eq!(
            frame == Edges::default(),
            window.corner() == Corner::Squircle
        );
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_maximised_window_has_its_client_area_below_what_hangs_past_the_screen() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    let before = (window.place(), client_of(&window));
    let kept = window.sizes().kept();
    for _ in 0..3 {
        state(&window, WS_MAXIMIZE, true);
        let (whole, client) = (window.place(), client_of(&window));
        let hang = client.x - whole.x;
        assert!(hang > 0, "Windows' frame is back");
        assert_eq!(
            (client.y, client.right()),
            (whole.y + hang, whole.right() - hang)
        );
        assert_eq!(window.sizes().kept(), kept, "nobody made it this large");
        state(&window, WS_MAXIMIZE, false);
        assert_eq!(
            (window.place(), client_of(&window)),
            before,
            "and it comes back as it was"
        );
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn letters_come_whole_and_control_characters_never() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, false);
    for unit in "a\u{8}\u{D55C}\u{1F600}\r\u{7f}!".encode_utf16() {
        send(&window, WM_CHAR, unit.into(), 0);
    }
    send(&window, WM_CHAR, 0xDE00, 0);
    let text: String = told(&book)
        .into_iter()
        .filter_map(|event| match event {
            Event::Text(letter) => Some(letter),
            _ => None,
        })
        .collect();
    assert_eq!(text, "a\u{D55C}\u{1F600}!");
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_pointer_and_the_keys_are_told_in_dips() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, false);
    let dpi = window.dpi();
    let (x, y) = (dpi.pixels(30.0), dpi.pixels(-4.0));
    let point = Point::new(dpi.dips(x), dpi.dips(y));
    send(&window, WM_LBUTTONDBLCLK, 0, at(x, y));
    send(&window, WM_XBUTTONUP, 1 << 16, at(x, y));
    send(&window, WM_MOUSELEAVE, 0, 0);
    send(&window, WM_KEYDOWN, 0x25, 1 << 30);
    send(&window, WM_KEYUP, 0x25, 1 << 30);
    let place = client_of(&window);
    send(
        &window,
        WM_MOUSEHWHEEL,
        (-60i32 << 16) as u32 as usize,
        at(place.x + x, place.y + y),
    );
    send(&window, WM_CONTEXTMENU, 0, -1);
    let held = Held::default();
    let key = |down, again| {
        Event::Key(Key {
            code: 0x25,
            down,
            again,
            held,
        })
    };
    assert_eq!(
        told(&book),
        [
            Event::Pointer(Pointer::Down {
                at: point,
                press: Press::Left,
                twice: true,
                held
            }),
            Event::Pointer(Pointer::Up {
                at: point,
                press: Press::Back
            }),
            Event::Pointer(Pointer::Left),
            key(true, true),
            key(false, false),
            Event::Pointer(Pointer::Wheel {
                at: point,
                notches: -0.5,
                across: true,
                held
            }),
            Event::Menu(None),
        ]
    );
}
