//! The edge of real windows that are never shown: what would come on the screen is written down in [`SHOWN`].

mod letters;
mod setup;

use std::cell::Cell;

use windows::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows::Win32::Graphics::Gdi::{
    CreateRectRgn, DeleteObject, GetWindowRgn, GetWindowRgnBox, PtInRegion, RGN_ERROR,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, IsWindowVisible, SW_PARENTOPENING, SendMessageW, WINDOW_STYLE,
    WM_NCACTIVATE, WM_NCPAINT, WM_SETTEXT, WM_STYLECHANGING, WS_CAPTION, WS_MAXIMIZE, WS_MINIMIZE,
};

use windows::Win32::Foundation::RECT;

use super::*;
use crate::ui::device::Host;
use crate::ui::edge::rim::margin;
use crate::ui::frame::Sizes;
use crate::ui::window::tests::{FAR, HANDED, PRETEND, alone, made, plan, send, state};
use crate::ui::window::{Event, Fault, Kind, Window};

thread_local! {
    /// Whether the companion last shown or hidden on this thread would be on the screen.
    pub(super) static SHOWN: Cell<bool> = const { Cell::new(false) };
}

/// Whether this Windows has a corner of ours at all: not before Windows 11, nor in a session from afar.
fn ours() -> bool {
    Corner::of(Room::now(true), Stance::Normal) == Corner::Squircle
}

fn edge(window: &Window) -> Rc<Edge> {
    window.edge_of().unwrap()
}

fn region(window: &Window) -> Option<Pixels> {
    let mut bound = RECT::default();
    // SAFETY: one rectangle of this frame is written.
    let kind = unsafe { GetWindowRgnBox(window.handle(), &mut bound) };
    (kind != RGN_ERROR).then(|| super::super::screen::from_rect(&bound))
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_companion_is_where_the_window_is_in_the_same_message() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    if !ours() {
        assert_eq!(region(&window), None);
        return;
    }
    for at in [
        FAR,
        Pixels::new(-29000, -30000, 500, 400),
        Pixels::new(-29000, -29000, 640, 480),
    ] {
        window.move_to(at);
        let out = margin(window.dpi().scale());
        let companion = place(edge(&window).companion_handle().unwrap());
        assert_eq!(
            companion,
            Pixels::new(at.x - out, at.y - out, at.w + 2 * out, at.h + 2 * out)
        );
        assert_eq!(region(&window), Some(Pixels::new(0, 0, at.w, at.h)));
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_corner_is_let_go_while_maximised_or_minimised_and_cut_again() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    if !ours() {
        return;
    }
    PRETEND.set(true);
    window.drawn();
    assert!(SHOWN.get(), "the edge comes on with the window");
    // Windows takes a minimised window back only by showing it, so that way ends the test.
    for bits in [WS_MAXIMIZE, WS_MAXIMIZE, WS_MINIMIZE] {
        state(&window, bits, true);
        assert_eq!((window.corner(), region(&window)), (Corner::Round, None));
        assert!(
            !SHOWN.get(),
            "no shadow over the middle of a maximised window"
        );
        if bits == WS_MAXIMIZE {
            state(&window, bits, false);
            assert_eq!(window.corner(), Corner::Squircle);
            assert!(region(&window).is_some() && SHOWN.get());
        }
    }
    let corners: Vec<Event> = std::mem::take(&mut book.borrow_mut().told)
        .into_iter()
        .filter(|event| matches!(event, Event::Corner(_)))
        .collect();
    let (round, own) = (
        Event::Corner(Corner::Round),
        Event::Corner(Corner::Squircle),
    );
    assert_eq!(
        corners,
        [&round, &own, &round, &own, &round].map(Event::clone)
    );
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_companion_never_comes_before_its_window_nor_by_windows_own_hand() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    if !ours() {
        return;
    }
    PRETEND.set(true);
    SHOWN.set(false);
    window.move_to(Pixels::new(-30000, -30000, 520, 420));
    assert!(
        !SHOWN.get(),
        "the window is held off the screen until it is drawn"
    );
    let companion = edge(&window).companion_handle().unwrap();
    // As Windows brings back what a window owns when it is no longer minimised.
    let opening = || {
        let mut place = WINDOWPOS {
            flags: SWP_SHOWWINDOW,
            ..Default::default()
        };
        // SAFETY: messages to a window of this test's, one with a structure of this frame.
        unsafe {
            SendMessageW(
                companion,
                WM_WINDOWPOSCHANGING,
                None,
                Some(LPARAM((&raw mut place) as isize)),
            );
            SendMessageW(
                companion,
                WM_SHOWWINDOW,
                Some(WPARAM(1)),
                Some(LPARAM(SW_PARENTOPENING.0 as isize)),
            );
            assert!(!IsWindowVisible(companion).as_bool());
        }
        place.flags.contains(SWP_SHOWWINDOW)
    };
    assert!(!opening());
    window.drawn();
    PRETEND.set(false);
    assert!(!opening(), "nor beside a hidden window");
    // SAFETY: questions to a window of this test's.
    unsafe {
        let over = SendMessageW(companion, WM_NCHITTEST, None, None).0;
        assert_eq!(over, HTTRANSPARENT as isize, "the pointer goes through it");
        let active = SendMessageW(companion, WM_MOUSEACTIVATE, None, None).0;
        assert_eq!(active, MA_NOACTIVATE as isize);
    }
}

/// Whether the window had its caption each time a style of it was about to change.
fn styles(window: &Window) -> Rc<RefCell<Vec<bool>>> {
    let styles = Rc::new(RefCell::new(Vec::new()));
    let (seen, handle) = (styles.clone(), window.handle());
    window.answer_with(Box::new(move |message, w, _| {
        if message == WM_STYLECHANGING && w.0 as i32 == GWL_STYLE.0 {
            // SAFETY: a question about the test's own window.
            let now = unsafe { GetWindowLongPtrW(handle, GWL_STYLE) };
            seen.borrow_mut().push(now as u32 & WS_CAPTION.0 != 0);
        }
        None
    }));
    styles
}

/// What Windows is handed of the two messages it paints its frame at.
fn handed(window: &Window) -> Vec<(u32, isize)> {
    HANDED.take();
    send(window, WM_NCPAINT, 1, 0);
    assert_eq!(send(window, WM_NCACTIVATE, 1, 0), 1);
    let handed = HANDED.take();
    let frame = |(message, _): &(u32, isize)| [WM_NCPAINT, WM_NCACTIVATE].contains(message);
    handed.into_iter().filter(frame).collect()
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn under_windows_own_corner_its_frame_is_its_own_affair() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, false);
    let styles = styles(&window);
    let title: Vec<u16> = "another\0".encode_utf16().collect();
    assert_eq!(send(&window, WM_SETTEXT, 0, title.as_ptr() as isize), 1);
    assert!(styles.borrow().is_empty());
    assert_eq!(handed(&window), [(WM_NCPAINT, 0), (WM_NCACTIVATE, 0)]);
}

/// Defect C: Windows' classic caption came over the window.
#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn windows_paints_nothing_of_its_own_frame_under_a_corner_of_ours() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    if !ours() {
        return;
    }
    let (handle, styles) = (window.handle(), styles(&window));
    let title: Vec<u16> = "another\0".encode_utf16().collect();
    assert_eq!(send(&window, WM_SETTEXT, 0, title.as_ptr() as isize), 1);
    assert_eq!(*styles.borrow(), [true, false], "taken off, and put back");
    // SAFETY: a question about the test's own window.
    let style = WINDOW_STYLE(unsafe { GetWindowLongPtrW(handle, GWL_STYLE) } as u32);
    assert!(style.contains(WS_CAPTION));
    styles.borrow_mut().clear();
    let handed = handed(&window);
    assert_eq!(handed, [(WM_NCACTIVATE, -1)], "active, and not painted");
}

/// Defect A: beside our corner another one of Windows' showed, so what is behind did not.
#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn windows_rounds_no_corner_under_ours() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    let asked = |window: &Window| {
        let mut corner = 0i32;
        // SAFETY: the number is of this frame and as large as the attribute.
        let asked = unsafe {
            DwmGetWindowAttribute(
                window.handle(),
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw mut corner).cast(),
                size_of::<i32>() as u32,
            )
        };
        asked.is_ok().then_some(corner)
    };
    if !ours() || asked(&window).is_none() {
        return;
    }
    assert_eq!(asked(&window), Some(DWMWCP_DONOTROUND.0));
    state(&window, WS_MAXIMIZE, true);
    assert_eq!(asked(&window), Some(DWMWCP_ROUND.0));
    state(&window, WS_MAXIMIZE, false);
    assert_eq!(asked(&window), Some(DWMWCP_DONOTROUND.0));
    // A pixel past the corner is not the window's: what is behind it is seen, and takes the click.
    // SAFETY: a region of this test's, filled with a copy and freed.
    unsafe {
        let copy = CreateRectRgn(0, 0, 0, 0);
        GetWindowRgn(window.handle(), copy);
        assert!(!PtInRegion(copy, 0, 0).as_bool());
        assert!(PtInRegion(copy, 0, 200).as_bool());
        let _ = DeleteObject(copy.into());
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_corner_that_cannot_be_made_is_windows_own_from_then_on() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    if !ours() {
        return;
    }
    let edge = edge(&window);
    edge.state.borrow_mut().cut = Box::new(Broken);
    window.move_to(Pixels::new(-30000, -30000, 510, 400));
    assert_eq!(window.corner(), Corner::Round);
    let told = std::mem::take(&mut book.borrow_mut().told);
    assert!(
        told.contains(&Event::Fault(Fault::Edge(BROKEN))),
        "{told:?}"
    );
    window.move_to(Pixels::new(-30000, -30000, 520, 400));
    assert_eq!(window.corner(), Corner::Round);
    assert!(
        !book
            .borrow()
            .told
            .iter()
            .any(|event| matches!(event, Event::Fault(_)))
    );
}

const BROKEN: DrawError = DrawError {
    step: "a test's",
    code: 0,
};

struct Broken;

impl Cut for Broken {
    fn cover(&self) -> rim::Cover {
        rim::Cover::Edge
    }

    fn cut(&mut self, _: &Rim) -> Drawn<()> {
        Err(BROKEN)
    }

    fn whole(&mut self) {}

    fn holds(&self) -> bool {
        true
    }

    fn show(&mut self, _: Option<&Content>) -> Drawn<()> {
        Ok(())
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_too_small_for_four_corners_has_none_and_a_switch_off_makes_none() {
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    assert_eq!(region(&window).is_some(), ours());
    // Windows lets no window with a frame be smaller than about 130 by 90.
    window.set_sizes(Sizes::new((60.0, 60.0), (10.0, 10.0)));
    let round = Look {
        radius: 90.0,
        ..rim::tests::soft()
    };
    window.dress(round, false);
    assert_eq!(region(&window), None);
    assert_eq!(edge(&window).span(), 0);
    let (window, _book) = made(Kind::Main, false);
    assert_ne!(window.corner(), Corner::Squircle);
    assert_eq!(region(&window), None);
    assert!(edge(&window).companion_handle().is_none());
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_composed_by_its_alpha_needs_no_region_and_only_a_shadow() {
    let _alone = alone();
    let book = Rc::new(RefCell::new(crate::ui::window::tests::Book::default()));
    let mut plan = plan(Kind::Main, true);
    if let Some(framed) = &mut plan.framed {
        framed.route = Route::Composed;
    }
    let window = Window::new(plan, &book).unwrap();
    assert_eq!(window.host(), Host::Composition);
    assert_eq!(region(&window), None);
    assert_eq!(edge(&window).companion_handle().is_some(), ours());
    window.show_content(None).unwrap();
    assert!(
        book.borrow()
            .told
            .iter()
            .all(|event| !matches!(event, Event::Fault(_)))
    );
}

#[test]
fn gdi_makes_the_region_of_exactly_the_windows_own_pixels() {
    for scale in [1.0, 1.5, 2.0] {
        let size = ((96.0 * scale) as i32, (84.0 * scale) as i32);
        let rim = Corners::default().rim(&rim::tests::soft(), size, scale);
        let region = cut::region_of(&rim).unwrap();
        for y in -1..=size.1 {
            for x in -1..=size.0 {
                // SAFETY: a question about a region of this test's.
                let within = unsafe { PtInRegion(region, x, y) }.as_bool();
                assert_eq!(within, rim.own(x, y), "{x}, {y} at {scale}");
            }
        }
        // SAFETY: freed once; no window took it.
        let _ = unsafe { DeleteObject(region.into()) };
    }
}

/// Two threads in one companion's picture was one freeing what the other wrote into.
#[test]
fn an_edge_and_its_window_never_leave_their_thread() {
    trait Stays<Proof> {
        fn stays(&self) {}
    }
    struct Sent;
    impl<T: ?Sized> Stays<()> for std::marker::PhantomData<T> {}
    impl<T: ?Sized + Send> Stays<Sent> for std::marker::PhantomData<T> {}
    // Does not compile for a type that can be sent: both would answer.
    std::marker::PhantomData::<Edge>.stays();
    std::marker::PhantomData::<Window>.stays();
    std::marker::PhantomData::<Picture>.stays();
}
