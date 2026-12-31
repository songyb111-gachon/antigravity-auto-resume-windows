use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{CreateEventW, SetEvent};

use super::*;

fn event() -> OwnedHandle {
    // SAFETY: an event of this test's own, and the value takes it over.
    unsafe {
        let made = CreateEventW(None, false, false, None).unwrap();
        OwnedHandle::from_raw_handle(made.0)
    }
}

#[test]
fn a_time_is_never_waited_shorter_than_asked() {
    assert_eq!(millis(Duration::ZERO), 0);
    assert_eq!(millis(Duration::from_micros(1)), 1);
    assert_eq!(millis(Duration::from_micros(16_001)), 17);
    assert_eq!(millis(Duration::MAX), u32::MAX - 1, "and never for ever");
}

#[test]
fn a_chain_that_is_ready_ends_the_sleep_and_one_that_is_lost_does_not_hold_it() {
    let (first, second) = (event(), event());
    let ready = [first.as_handle(), second.as_handle()];
    let began = Instant::now();
    // SAFETY: the test's own event.
    unsafe { SetEvent(HANDLE(second.as_raw_handle())) }.unwrap();
    rest(Until::Frame(&ready));
    assert!(began.elapsed() < FRAME, "{:?}", began.elapsed());
    let began = Instant::now();
    rest(Until::Frame(&ready));
    let slept = began.elapsed();
    assert!(slept >= FRAME / 2 && slept < FRAME * 20, "{slept:?}");
}

#[test]
fn what_is_sent_to_a_window_that_went_comes_back() {
    let waker = Waker::of(HWND::default());
    waker.end();
    let (sender, inbox) = waker.channel::<u32>();
    assert_eq!(sender.send(7), Err(7));
    assert!(inbox.take().is_empty());
    assert!(!waker.wake());
}

#[test]
fn an_inbox_that_went_takes_nothing_and_lets_go_of_what_it_had() {
    // A thread's queue is posted to where there is no window: this test's own, which nobody reads.
    let waker = Waker::of(HWND::default());
    let (sender, inbox) = waker.channel::<std::sync::Arc<()>>();
    let value = std::sync::Arc::new(());
    assert!(sender.send(value.clone()).is_ok());
    assert_eq!(std::sync::Arc::strong_count(&value), 2);
    drop(inbox);
    assert_eq!(std::sync::Arc::strong_count(&value), 1);
    assert!(sender.send(value).is_err());
}

#[test]
fn the_loop_ends_when_it_is_told_to() {
    std::thread::spawn(|| {
        assert_eq!(pump(), Going::On);
        stop(3);
        rest(Until::Message);
        assert_eq!(pump(), Going::Over(3));
    })
    .join()
    .unwrap();
}

#[test]
fn nothing_after_a_press_or_tab_is_handled_before_the_turn_that_moves_the_keyboard() {
    use windows::Win32::UI::WindowsAndMessaging::{PM_NOREMOVE, WM_APP};
    const NEXT: u32 = WM_APP + 9;
    let waits = |message: u32, key: u16| {
        std::thread::spawn(move || {
            let (mut found, all) = (MSG::default(), pump());
            assert_eq!(all, Going::On);
            // SAFETY: messages of this thread's own queue, for no window.
            unsafe {
                PostMessageW(None, message, WPARAM(key.into()), LPARAM(0)).unwrap();
                PostMessageW(None, NEXT, WPARAM(0), LPARAM(0)).unwrap();
                assert_eq!(pump(), Going::On);
                PeekMessageW(&mut found, None, NEXT, NEXT, PM_NOREMOVE).as_bool()
            }
        })
        .join()
        .unwrap()
    };
    assert!(waits(WM_LBUTTONDOWN, 0) && waits(WM_LBUTTONDBLCLK, 0));
    assert!(waits(WM_RBUTTONDOWN, 0) && waits(WM_KEYDOWN, VK_TAB.0));
    assert!(!waits(WM_KEYDOWN, 0x41) && !waits(WM_APP + 8, 0));
}
