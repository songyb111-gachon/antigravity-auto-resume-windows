//! Real windows, never shown: hidden, off every screen, with [`PRETEND`] where a rule asks whether a window is shown.
//! One at a time, for they count what the whole process holds.

mod acts;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use windows::Win32::Foundation::{LRESULT, POINT, RECT, SIZE};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources, GetProcessHandleCount,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::WindowsAndMessaging::*;

use super::*;
use crate::ui::Point;
use crate::ui::dpi::PerMonitor;
use crate::ui::edge::Route;
use crate::ui::edge::rim::tests::quick;
use crate::ui::frame::{Bounds, Placed};
use crate::ui::r#loop::{Going, Until, pump, rest};

thread_local! {
    /// Hidden windows count as shown on this thread.
    pub(in crate::ui) static PRETEND: Cell<bool> = const { Cell::new(false) };
    /// The messages Windows was handed on this thread, each with its last parameter.
    pub(in crate::ui) static HANDED: RefCell<Vec<(u32, isize)>> = const { RefCell::new(Vec::new()) };
}

/// One test at a time, on a thread that counts pixels as the window programs do by their manifest.
pub(in crate::ui) fn alone() -> (PerMonitor, MutexGuard<'static, ()>) {
    static ONE: Mutex<()> = Mutex::new(());
    PRETEND.set(false);
    let one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    (PerMonitor::enter(), one)
}

/// Writes down what it is told; `then` may do something about it.
#[derive(Default)]
pub(in crate::ui) struct Book {
    pub told: Vec<Event>,
    pub window: Option<Window>,
    pub then: Option<fn(&mut Book, &Event)>,
}

impl Receiver for Book {
    fn event(&mut self, _: Id, event: Event) {
        self.told.push(event.clone());
        if let Some(then) = self.then {
            then(self, &event);
        }
    }
}

/// Far from any monitor.
pub(in crate::ui) const FAR: Pixels = Pixels {
    x: -30000,
    y: -30000,
    w: 500,
    h: 400,
};

pub(in crate::ui) fn plan(kind: Kind<'_>, corner: bool) -> Plan<'_> {
    Plan {
        kind,
        title: "a test's",
        at: FAR,
        sizes: Sizes::new((500.0, 400.0), (200.0, 150.0)),
        framed: Some(Framed {
            route: Route::Region,
            corner,
            look: quick(),
        }),
    }
}

pub(in crate::ui) fn made(kind: Kind<'_>, corner: bool) -> (Window, Rc<RefCell<Book>>) {
    let book = Rc::new(RefCell::new(Book::default()));
    let window = Window::new(plan(kind, corner), &book).unwrap();
    book.borrow_mut().told.clear();
    (window, book)
}

pub(in crate::ui) fn send(window: &Window, message: u32, w: usize, l: isize) -> isize {
    // SAFETY: a message to a window of this test's; a pointer in it is to a value of the caller's frame.
    unsafe { SendMessageW(window.handle(), message, Some(WPARAM(w)), Some(LPARAM(l))) }.0
}

fn told(book: &Rc<RefCell<Book>>) -> Vec<Event> {
    std::mem::take(&mut book.borrow_mut().told)
}

fn at(x: i32, y: i32) -> isize {
    ((y & 0xFFFF) << 16 | x & 0xFFFF) as isize
}

fn client_of(window: &Window) -> Pixels {
    let (mut rect, mut from) = (RECT::default(), POINT::default());
    // SAFETY: values of this frame are written.
    unsafe {
        GetClientRect(window.handle(), &mut rect).unwrap();
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(window.handle(), &mut from);
    }
    Pixels::new(from.x, from.y, rect.right, rect.bottom)
}

/// Sets or takes the bits Windows sets as it maximises a window, and has it look: nothing is shown.
pub(in crate::ui) fn state(window: &Window, bits: WINDOW_STYLE, on: bool) {
    // SAFETY: bits of the test's own window.
    unsafe {
        let style = GetWindowLongPtrW(window.handle(), GWL_STYLE);
        let bits = bits.0 as isize;
        let style = if on { style | bits } else { style & !bits };
        SetWindowLongPtrW(window.handle(), GWL_STYLE, style);
    }
    reframe(window.handle());
}

/// The command a caption button posted, taken out of the line before Windows does it.
fn posted_command(window: &Window) -> Option<u32> {
    let mut message = MSG::default();
    // SAFETY: a structure of this frame.
    unsafe {
        PeekMessageW(
            &mut message,
            Some(window.handle()),
            WM_SYSCOMMAND,
            WM_SYSCOMMAND,
            PM_REMOVE,
        )
    }
    .as_bool()
    .then_some(message.wParam.0 as u32)
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn two_hundred_windows_leave_nothing_behind() {
    let _alone = alone();
    let held = || {
        let mut handles = 0;
        // SAFETY: counts of this process.
        unsafe {
            let process = GetCurrentProcess();
            GetProcessHandleCount(process, &mut handles).unwrap();
            [
                GetGuiResources(process, GR_USEROBJECTS),
                GetGuiResources(process, GR_GDIOBJECTS),
                handles,
            ]
        }
    };
    let round = |turn: usize| {
        let book = Rc::new(RefCell::new(Book::default()));
        let mut plan = plan(Kind::Main, true);
        if let Some(framed) = &mut plan.framed
            && turn % 2 == 1
        {
            framed.route = Route::Composed;
        }
        let owner = Window::new(plan, &book).unwrap();
        owner.move_to(Pixels::new(-30000, -30000, 600 + turn as i32 % 7, 400));
        let (dialog, _told) = made(
            Kind::Dialog {
                owner: &owner,
                sizable: false,
                holds: true,
            },
            true,
        );
        let (picture, _told) = made(
            Kind::Picture {
                owner: Some(&owner),
                through: true,
            },
            false,
        );
        picture
            .lay(&Picture::new((40, 30)).unwrap(), (-30000, -30000), 255)
            .unwrap();
        // Every other time the owner goes first, and takes its windows with it.
        if turn % 4 < 2 {
            drop(dialog);
        }
        drop(owner);
        let _ = pump();
    };
    (0..20).for_each(round);
    let before = held();
    (0..200).for_each(round);
    let after = held();
    for (before, after) in before.into_iter().zip(after) {
        assert!(
            after < before + 50,
            "{before} before, {after} after 200 rounds"
        );
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_is_found_by_the_name_every_program_of_ours_looks_for() {
    let _alone = alone();
    let (main, _book) = made(Kind::Main, true);
    let class = |window: &Window| {
        let mut name = [0u16; 64];
        // SAFETY: a text of this frame is written.
        let length = unsafe { GetClassNameW(window.handle(), &mut name) };
        String::from_utf16_lossy(&name[..length as usize])
    };
    assert!(class(&main).starts_with(crate::handover::FORMS_CLASS));
    for kind in [
        Kind::Dialog {
            owner: &main,
            sizable: true,
            holds: false,
        },
        Kind::Popup { owner: Some(&main) },
        Kind::Ear,
    ] {
        let (other, _book) = made(kind, true);
        assert!(!class(&other).starts_with(crate::handover::FORMS_CLASS));
        assert_ne!(other.id(), main.id());
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn what_an_event_makes_happen_is_told_after_it_and_in_order() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, false);
    book.borrow_mut().then = Some(|book, event| {
        if *event == Event::Close
            && let Some(window) = &book.window
        {
            // Each of these sends messages before it returns.
            window.move_to(Pixels::new(-30000, -30000, 640, 480));
            window.move_to(Pixels::new(-30000, -30000, 320, 240));
            assert_eq!(book.told, [Event::Close], "nothing is told inside an event");
        }
    });
    let handle = window.handle();
    book.borrow_mut().window = Some(window);
    // SAFETY: the test's own window.
    unsafe { SendMessageW(handle, WM_CLOSE, None, None) };
    let told = told(&book);
    let widths: Vec<bool> = told
        .iter()
        .filter_map(|event| match event {
            Event::Resized { size, .. } => Some(size.0 > 500),
            _ => None,
        })
        .collect();
    assert_eq!((&told[0], &widths[..]), (&Event::Close, &[true, false][..]));
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn what_happens_while_the_receiver_is_busy_is_told_once_it_is_not() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, false);
    let busy = book.borrow_mut();
    send(&window, WM_CLOSE, 0, 0);
    send(&window, WM_POWERBROADCAST, 10, 0);
    drop(busy);
    assert!(told(&book).is_empty());
    assert_eq!(pump(), Going::On);
    assert_eq!(told(&book), [Event::Close, Event::Around(Around::Power)]);
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_may_end_in_an_event_of_its_own() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    let handle = window.handle();
    {
        let mut book = book.borrow_mut();
        book.window = Some(window);
        book.then = Some(|book, event| {
            if *event == Event::Close {
                book.window = None;
            }
        });
    }
    // SAFETY: the test's own window, and a question about what is left of it.
    unsafe {
        SendMessageW(handle, WM_CLOSE, None, None);
        assert!(!IsWindow(Some(handle)).as_bool());
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_panic_in_an_event_ends_that_event_alone() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, false);
    book.borrow_mut().then = Some(|_, event| assert_ne!(*event, Event::Close, "a test's panic"));
    send(&window, WM_CLOSE, 0, 0);
    send(&window, WM_POWERBROADCAST, 10, 0);
    assert_eq!(
        told(&book),
        [
            Event::Close,
            Event::Fault(Fault::Panicked),
            Event::Around(Around::Power)
        ]
    );
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_that_is_open_takes_a_request_and_a_hidden_one_does_not() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    window.open_to_others(|request| request.page.as_deref() != Some("nowhere"));
    let ask = |page: &str| {
        let mut bytes: Vec<u8> = page.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let copy = COPYDATASTRUCT {
            dwData: crate::handover::OPEN_REQUEST_MARK,
            cbData: bytes.len() as u32,
            lpData: bytes.as_mut_ptr().cast(),
        };
        send(&window, WM_COPYDATA, 0, (&raw const copy) as isize)
    };
    assert_eq!(
        ask("history"),
        0,
        "nobody uses a window that is not there yet"
    );
    PRETEND.set(true);
    assert_eq!(ask("nowhere"), 0);
    assert_eq!(ask("history"), crate::handover::OPEN_REQUEST_TAKEN as isize);
    let request = Request::read("history");
    assert!(told(&book).contains(&Event::Open(request)));
}

/// A caption 200 pixels wide with its three buttons at the end.
#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_nobody_can_see_says_so_once_for_all_reasons() {
    let _alone = alone();
    let (mut window, book) = made(Kind::Main, true);
    PRETEND.set(true);
    window.move_to(FAR);
    assert!(!window.seen(), "shown, and still held off the screen");
    window.drawn();
    let seen = |book: &Rc<RefCell<Book>>| -> Vec<bool> {
        told(book)
            .into_iter()
            .filter_map(|event| match event {
                Event::Seen(seen) => Some(seen),
                _ => None,
            })
            .collect()
    };
    assert_eq!(seen(&book), [true]);
    send(&window, WM_WTSSESSION_CHANGE, WTS_SESSION_LOCK as usize, 0);
    window.covered();
    assert_eq!(seen(&book), [false]);
    send(
        &window,
        WM_WTSSESSION_CHANGE,
        WTS_SESSION_UNLOCK as usize,
        0,
    );
    let covered = !window.seen();
    send(&window, WM_APP + 5, 0, 0);
    assert_eq!(seen(&book), [true]);
    assert!(
        covered,
        "Windows says when the screen shows something again"
    );
    state(&window, WS_MINIMIZE, true);
    assert_eq!(seen(&book), [false]);
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_dialog_holds_its_owner_until_the_last_is_gone() {
    let _alone = alone();
    let (owner, _book) = made(Kind::Main, true);
    let dialog = |holds| {
        made(
            Kind::Dialog {
                owner: &owner,
                sizable: false,
                holds,
            },
            true,
        )
        .0
    };
    let (first, second) = (dialog(true), dialog(true));
    assert!(!owner.enabled());
    drop(first);
    assert!(!owner.enabled());
    drop(second);
    assert!(owner.enabled());
    let _beside = dialog(false);
    assert!(owner.enabled());
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn another_thread_rings_once_for_all_it_brought() {
    let _alone = alone();
    let (window, book) = made(Kind::Ear, false);
    let (sender, inbox) = window.waker().channel();
    let other = std::thread::spawn(move || (0..1000).all(|each| sender.send(each).is_ok()));
    assert!(other.join().unwrap());
    // The rest ends at once, for something waits.
    rest(Until::Time(Duration::from_secs(20)));
    assert_eq!(pump(), Going::On);
    assert_eq!(told(&book), [Event::Woken]);
    assert!(inbox.take().into_iter().eq(0..1000));
    let waker = window.waker();
    drop(window);
    assert!(!waker.wake(), "the window is gone");
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_surface_takes_no_keyboard_and_a_new_window_is_not_painted_by_windows() {
    let _alone = alone();
    let (picture, _book) = made(
        Kind::Picture {
            owner: None,
            through: false,
        },
        false,
    );
    assert_eq!(
        send(&picture, WM_MOUSEACTIVATE, 0, 0),
        MA_NOACTIVATE as isize
    );
    let (main, _book) = made(Kind::Main, true);
    assert_eq!(send(&main, WM_ERASEBKGND, 0, 0), 1);
    assert_eq!(
        peer::cloaked(main.handle()) & 1,
        1,
        "held off the screen until it is drawn"
    );
    assert!(peer::held_off(main.number()));
    main.drawn();
    assert_eq!(peer::cloaked(main.handle()), 0);
}

/// Fails at whatever it is told.
struct Angry;
impl modal::Observer for Angry {
    fn notify(&self, _: bool, _: modal::Signal) {
        panic!("a test's panic")
    }
    fn input(&self, _: &Event) -> bool {
        false
    }
    fn fading(&self) -> bool {
        false
    }
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_window_whose_last_messages_fail_is_gone_all_the_same() {
    let _alone = alone();
    let (window, book) = made(Kind::Main, true);
    let (waker, inner) = (window.waker(), Rc::downgrade(&window.inner));
    let angry: Rc<dyn modal::Observer> = Rc::new(Angry);
    window.observe(&angry, true);
    drop(book);
    // It is told once by the drop itself, whose panic is its caller's; what is held to here is what the messages leave.
    assert!(catch_unwind(AssertUnwindSafe(|| drop(window))).is_err());
    assert!(!waker.wake(), "nobody is woken any more");
    assert_eq!(inner.strong_count(), 0, "nothing of it is kept");
}

#[test]
fn a_handle_nobody_can_wait_for_does_not_turn_the_loop_without_rest() {
    // SAFETY: a number that is no handle is only refused.
    let none = unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(0xDEAD0 as *mut _) };
    let start = std::time::Instant::now();
    for _ in 0..10 {
        rest(Until::Frame(&[none]));
    }
    assert!(start.elapsed() > Duration::from_millis(50));
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn a_command_is_named_without_its_letter_and_its_keys() {
    for (menu, name) in [
        ("Mi&nimize", Some("Minimize")),
        ("&Close\tAlt+F4", Some("Close")),
        (
            "\u{CD5C}\u{C18C}\u{D654}(&N)",
            Some("\u{CD5C}\u{C18C}\u{D654}"),
        ),
        (
            "\u{6700}\u{5C0F}\u{5316} \u{FF08}&N\u{FF09}",
            Some("\u{6700}\u{5C0F}\u{5316}"),
        ),
        ("Save && &close", Some("Save & close")),
        ("One (two)", Some("One (two)")),
        ("&\t", None),
        ("", None),
    ] {
        assert_eq!(answer::command_name(menu).as_deref(), name, "{menu:?}");
    }
    let _alone = alone();
    let (window, _book) = made(Kind::Main, true);
    let word = window.word(Button::Close).unwrap();
    assert!(!word.is_empty() && !word.contains(['&', '\t']), "{word:?}");
}

#[test]
fn ledger_owned_dialog_has_no_taskbar_button() {
    let _alone = alone();
    let (parent, _) = made(Kind::Main, false);
    for sizable in [true, false] {
        let dialog = Kind::Dialog {
            owner: &parent,
            sizable,
            holds: true,
        };
        assert_eq!(dialog.owner(), Some(parent.handle()));
        let (_, ex) = dialog.styles();
        assert!(!ex.contains(WS_EX_APPWINDOW));
        assert!(ex.contains(WS_EX_CONTROLPARENT));
        assert_eq!(ex.contains(WS_EX_DLGMODALFRAME), !sizable);
    }
}
#[test]
fn ledger_busy_cursor_hands_disabled_hit_to_windows() {
    let _alone = alone();
    let (w, _) = made(Kind::Main, false);
    for cursor in [Cursor::Wait, Cursor::Starting] {
        w.inner.cursor.set(cursor);
        let l = at(-2, WM_MOUSEMOVE as i32);
        HANDED.with_borrow_mut(Vec::clear);
        assert_eq!(send(&w, WM_SETCURSOR, w.number() as usize, l), 1);
        assert!(HANDED.with_borrow(|v| v.contains(&(WM_SETCURSOR, l))));
    }
}
/// test_gui_v0626_window_fixes: over the edges Windows shows how the window is resized, busy or not; everywhere else a busy
/// window's pointer waits.
#[test]
fn a_busy_pointer_leaves_the_edges_to_windows() {
    let _alone = alone();
    let (w, _) = made(Kind::Main, false);
    let ask = |hit: u32| {
        let (to, l) = (
            WPARAM(w.number() as usize),
            LPARAM(at(hit as i32, WM_MOUSEMOVE as i32)),
        );
        w.inner.cursor(w.handle(), WM_SETCURSOR, to, l)
    };
    for (cursor, busy) in [(Cursor::Wait, true), (Cursor::Arrow, false)] {
        w.inner.cursor.set(cursor);
        for edge in [
            HTLEFT,
            HTRIGHT,
            HTTOP,
            HTBOTTOM,
            HTTOPLEFT,
            HTTOPRIGHT,
            HTBOTTOMLEFT,
            HTBOTTOMRIGHT,
        ] {
            assert!(ask(edge).is_none(), "{edge}");
        }
        assert_eq!(ask(HTCLIENT), Some(LRESULT(1)));
        assert_eq!(
            shown_now(),
            standard(if busy { IDC_WAIT } else { IDC_ARROW })
        );
        assert_eq!(
            ask(HTCAPTION),
            busy.then_some(LRESULT(1)),
            "the caption is Windows' at rest"
        );
    }
}
fn shown_now() -> HCURSOR {
    // SAFETY: a question.
    unsafe { GetCursor() }
}
fn standard(name: windows::core::PCWSTR) -> HCURSOR {
    // SAFETY: one of Windows' own, shared and never freed.
    unsafe { LoadCursorW(None, name) }.unwrap()
}
/// A wait that ends changes the pointer that rests on the window at once: no move is waited for.
#[test]
fn a_resting_pointer_is_asked_again() {
    let _alone = alone();
    let (w, _) = made(Kind::Main, false);
    let at = client_of(&w);
    let at = POINT {
        x: at.x + at.w / 2,
        y: at.y + at.h / 2,
    };
    for (cursor, name) in [
        (Cursor::Wait, IDC_WAIT),
        (Cursor::Arrow, IDC_ARROW),
        (Cursor::Starting, IDC_APPSTARTING),
    ] {
        w.set_cursor(cursor);
        input::ask_again(w.handle(), at);
        assert_eq!(shown_now(), standard(name), "{cursor:?}");
    }
}
