//! What `ui::device` is held to. Nothing here is on the screen.

use super::super::painter::Stamp;
use super::super::{Colour, Point};
use super::*;

const GROUND: Colour = Colour::rgb(240, 240, 240);
const AT: Duration = Duration::from_secs(5);

fn canvas(driver: Driver, host: Host) -> Canvas {
    Canvas::new(&Drawing::new().unwrap(), host, driver, 120, 80, 1.5)
}

/// A scene that has one of each thing a target owns: a brush, a shadow, a shape's edge.
fn scene(stamp: &Stamp, box_at: f32) -> impl FnMut(&Painter<'_>, Rect) {
    move |painter, area| {
        painter.fill(area, GROUND);
        painter.stamp(stamp, Pixels::new(4, 4, 60, 40));
        painter.fill_circle(Point::new(60.0, 30.0), 9.0, Colour::rgb(200, 40, 40));
        painter.fill(Rect::new(box_at, 40.0, 8.0, 8.0), Colour::rgb(20, 90, 200));
    }
}

fn stamp() -> Stamp {
    let bytes = (0..49u8).flat_map(|n| [n, n / 2, n, 2 * n]).collect();
    Stamp::new(7, 7, bytes, (3, 3), (3, 3)).unwrap()
}

#[test]
fn three_losses_within_a_minute_and_no_fewer() {
    let mut rule = LossRule::default();
    let at = |rule: &mut LossRule, seconds| rule.lost(Duration::from_secs(seconds));
    assert!(!at(&mut rule, 0));
    assert!(!at(&mut rule, 50));
    assert!(!at(&mut rule, 61), "the first was more than a minute ago");
    assert!(at(&mut rule, 110), "50, 61 and 110");
}

#[test]
fn a_lost_device_is_made_again_and_draws_the_same() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::Warp, Host::Composition);
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    let before = canvas.pixels().unwrap();
    assert!(before.as_chunks::<4>().0.contains(&[200, 90, 20, 255]));
    assert_eq!((canvas.rebuilt(), canvas.stamps()), (0, 1));

    canvas.force_loss();
    let mut asked = Vec::new();
    canvas
        .draw(
            AT,
            &[Rect::new(4.0, 40.0, 8.0, 8.0)],
            &mut |painter, area| {
                asked.push(area);
                scene(&stamp, 4.0)(painter, area);
            },
        )
        .unwrap();
    assert_eq!(canvas.rebuilt(), 1);
    assert_eq!(
        *asked.last().unwrap(),
        Rect::new(0.0, 0.0, 80.0, 80.0 / 1.5)
    );
    assert_eq!(canvas.pixels().unwrap(), before);
    assert_eq!(canvas.stamps(), 1);
}

#[test]
fn three_losses_in_a_minute_go_to_the_software_device() {
    let stamp = stamp();
    // A PC with no card starts on WARP by itself; the rule is what this is about.
    let mut canvas = canvas(Driver::Hardware, Host::Composition);
    for loss in 1..=3u64 {
        canvas.force_loss();
        canvas
            .draw(Duration::from_secs(loss), &[], &mut scene(&stamp, 4.0))
            .unwrap();
    }
    assert_eq!(canvas.rebuilt(), 3);
    assert_eq!(canvas.driver(), Driver::Warp);
    canvas
        .draw(Duration::from_secs(9), &[], &mut scene(&stamp, 4.0))
        .unwrap();
    assert_eq!(canvas.rebuilt(), 3);
}

#[test]
fn a_frame_of_parts_is_the_frame_drawn_whole() {
    let stamp = stamp();
    let mut parts = canvas(Driver::Warp, Host::Composition);
    parts.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    for step in 1..=6u8 {
        let (from, to) = (3.0 + f32::from(step), 4.0 + f32::from(step));
        let changed = [
            Rect::new(from, 40.0, 8.0, 8.0),
            Rect::new(to, 40.0, 8.0, 8.0),
        ];
        parts.wait(1000);
        parts.draw(AT, &changed, &mut scene(&stamp, to)).unwrap();
        let mut whole = canvas(Driver::Warp, Host::Composition);
        whole.draw(AT, &[], &mut scene(&stamp, to)).unwrap();
        assert!(
            parts.pixels().unwrap() == whole.pixels().unwrap(),
            "step {step}: a buffer kept what an older frame drew"
        );
    }
}

#[test]
fn what_changed_in_the_last_frame_is_drawn_again() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::Warp, Host::Composition);
    let whole = Rect::new(0.0, 0.0, 80.0, 80.0 / 1.5);
    let at = |x| Rect::new(x, 40.0, 8.0, 8.0);
    let mut asked = |changed: &[Rect]| {
        let mut areas = Vec::new();
        let shown = canvas.draw(AT, changed, &mut |painter, area| {
            areas.push(area);
            scene(&stamp, 4.0)(painter, area);
        });
        shown.unwrap();
        areas
    };
    assert_eq!(asked(&[]), [whole], "the first");
    assert_eq!(
        asked(&[at(0.0)]),
        [whole],
        "the other buffer has nothing yet"
    );
    assert_eq!(asked(&[at(20.0)]), [at(0.0), at(20.0)]);
    assert_eq!(asked(&[at(40.0)]), [at(20.0), at(40.0)]);
    assert_eq!(asked(&[]), [at(40.0)]);
    assert_eq!(asked(&[]), [], "nothing is left to draw");
}

#[test]
fn a_new_size_and_a_new_scale_are_drawn_whole() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::Warp, Host::Composition);
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    for (width, height, scale) in [(200, 90, 1.5), (90, 60, 1.0), (1, 1, 1.0)] {
        canvas.resize(width, height, scale);
        canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
        let pixels = canvas.pixels().unwrap();
        assert_eq!(pixels.len() as u32, width * height * 4);
        assert_eq!(pixels[..4], [240, 240, 240, 255]);
    }
    assert_eq!(canvas.rebuilt(), 0);
}

#[test]
fn a_hidden_window_holds_no_device() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::Warp, Host::Composition);
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    assert!(canvas.is_live());
    canvas.release();
    assert!(!canvas.is_live() && canvas.stamps() == 0);
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    assert_eq!(canvas.rebuilt(), 0, "hiding is not a loss");
}

#[test]
fn a_panic_while_drawing_leaves_no_half_drawn_target() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::Warp, Host::Composition);
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    let before = canvas.pixels().unwrap();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = canvas.draw(AT, &[Rect::new(0.0, 0.0, 9.0, 9.0)], &mut |_, _| {
            panic!("a paint that panics")
        });
    }));
    assert!(caught.is_err() && !canvas.is_live());
    canvas.release();
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    assert!(canvas.pixels().unwrap() == before);
}

/// A canvas both buffers of which are drawn, so that a frame with no change has nothing to draw.
fn settled(stamp: &Stamp, driver: Driver) -> Canvas {
    let mut canvas = canvas(driver, Host::Composition);
    for _ in 0..3 {
        canvas.draw(AT, &[], &mut scene(stamp, 4.0)).unwrap();
    }
    canvas
}

/// What a frame that names no change is asked to draw.
fn asked_of(canvas: &mut Canvas, stamp: &Stamp) -> Vec<Rect> {
    let mut asked = Vec::new();
    canvas
        .draw(AT, &[], &mut |painter, area| {
            asked.push(area);
            scene(stamp, 4.0)(painter, area);
        })
        .unwrap();
    asked
}

#[test]
fn the_first_frame_after_a_panic_or_a_loss_is_drawn_whole() {
    let stamp = stamp();
    let whole = Rect::new(0.0, 0.0, 80.0, 80.0 / 1.5);
    let corner = Rect::new(0.0, 0.0, 8.0, 8.0);
    let mut canvas = settled(&stamp, Driver::Warp);
    let before = canvas.pixels().unwrap();
    assert_eq!(asked_of(&mut canvas, &stamp), [], "at rest");

    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = canvas.draw(AT, &[corner], &mut |_, _| panic!("a paint that panics"));
    }));
    assert!(caught.is_err());
    assert_eq!(asked_of(&mut canvas, &stamp), [whole], "after a panic");
    assert!(canvas.pixels().unwrap() == before);

    let mut canvas = settled(&stamp, Driver::Warp);
    canvas.force_loss();
    let mut asked = Vec::new();
    canvas
        .draw(AT, &[corner], &mut |painter, area| {
            asked.push(area);
            scene(&stamp, 4.0)(painter, area);
        })
        .unwrap();
    assert_eq!(asked, [corner, whole], "drawn in vain, then whole");
    assert!(canvas.pixels().unwrap() == before);
}

#[test]
fn a_loss_while_the_window_is_resized_counts() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::Hardware, Host::Composition);
    for loss in 1..=3u32 {
        canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
        canvas.force_loss();
        canvas.resize(120 + loss, 80, 1.5);
        assert!(!canvas.is_live(), "what could not be resized is held on to");
        canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
        assert_eq!(canvas.rebuilt(), loss);
    }
    assert_eq!(canvas.driver(), Driver::Warp);
}

#[test]
fn what_could_not_be_drawn_is_answered_and_the_rest_is_shown() {
    let stamp = stamp();
    let mut canvas = settled(&stamp, Driver::Warp);
    let missing = DrawError {
        step: "a text that cannot be laid out",
        code: 7,
    };
    let answer = canvas.draw(AT, &[Rect::new(0.0, 0.0, 9.0, 9.0)], &mut |painter, _| {
        painter.clear(Colour::rgb(1, 2, 3));
        painter.fail(missing);
        painter.fail(DrawError {
            step: "a later one",
            code: 8,
        });
    });
    assert_eq!(answer, Err(missing));
    assert_eq!(canvas.pixels().unwrap()[..4], [3, 2, 1, 255]);
    assert!(canvas.is_live() && canvas.rebuilt() == 0);
    let whole = Rect::new(0.0, 0.0, 80.0, 80.0 / 1.5);
    assert_eq!(asked_of(&mut canvas, &stamp), [whole]);
}

#[test]
fn canvases_draw_with_one_device_for_as_long_as_one_of_them_draws() {
    let stamp = stamp();
    let drawing = Drawing::new().unwrap();
    let one_of = || Canvas::new(&drawing, Host::Composition, Driver::Warp, 120, 80, 1.5);
    let device_of = |canvas: &Canvas| Rc::downgrade(&canvas.held.as_ref().unwrap().graphics);
    let (mut one, mut other) = (one_of(), one_of());
    one.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    other.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    let first = device_of(&one);
    assert!(first.ptr_eq(&device_of(&other)), "a device for each");

    one.force_loss();
    one.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    let second = device_of(&one);
    assert!(!second.ptr_eq(&first), "what was lost is drawn with again");
    other.force_loss();
    other.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    assert!(second.ptr_eq(&device_of(&other)), "one again");
    assert!(one.pixels().unwrap() == other.pixels().unwrap());

    one.release();
    assert!(second.upgrade().is_some());
    other.release();
    assert!(first.upgrade().is_none() && second.upgrade().is_none());
}

#[test]
fn areas_that_meet_are_one() {
    let one = Pixels::new(0, 0, 10, 10);
    let apart = Pixels::new(50, 50, 5, 5);
    assert_eq!(
        merged([one, apart, Pixels::new(5, 5, 10, 10)].into_iter()),
        [apart, Pixels::new(0, 0, 15, 15)]
    );
    // Two that do not meet, joined by a third.
    let far = Pixels::new(20, 0, 10, 10);
    assert_eq!(
        merged([one, far, Pixels::new(8, 0, 14, 4)].into_iter()),
        [Pixels::new(0, 0, 30, 10)]
    );
}

/// The same on a window's own chain. The window is message-only and never shown; still it is one, so this runs
/// alone, through the desktop's lock:
/// `gui_lock.sh cargo test -p car-platform --features ui --lib ui::device -- --ignored`.
#[test]
#[ignore = "opens a (message-only) window: run it through gui_lock.sh"]
fn a_window_that_is_never_shown_recovers_too() {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WS_OVERLAPPED,
    };
    use windows::core::w;
    // SAFETY: a window of a class Windows registers itself, message-only, destroyed below on this same thread.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("Static"),
            w!(""),
            WS_OVERLAPPED,
            0,
            0,
            120,
            80,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
    .unwrap();
    let stamp = stamp();
    for driver in [Driver::Hardware, Driver::Warp] {
        let mut canvas = canvas(driver, Host::Window(window.0 as isize));
        canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
        let before = canvas.pixels().unwrap();
        canvas.force_loss();
        canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
        assert_eq!(canvas.rebuilt(), 1);
        assert!(canvas.pixels().unwrap() == before);
        canvas.resize(150, 90, 1.5);
        canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
        assert_eq!(canvas.driver(), driver);
    }
    // SAFETY: the window made above, on its own thread.
    unsafe { DestroyWindow(window) }.unwrap();
}

/// Beta.4's Dashboard drew on every move of the pointer: 40 places stood free after 40 such frames, and all that moved in
/// it was 37 frames behind the hand from then on.
#[test]
fn frames_drawn_faster_than_the_screen_takes_them_stand_in_no_line() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::OURS, Host::Composition);
    for step in 0..40u8 {
        let x = f32::from(step);
        let changed = [Rect::new(x, 40.0, 9.0, 8.0)];
        canvas.draw(AT, &changed, &mut scene(&stamp, x)).unwrap();
    }
    std::thread::sleep(Duration::from_millis(800));
    let place = &canvas.held.as_ref().unwrap().place;
    assert!(
        place.places() <= 1,
        "more than one frame could be under way"
    );
}

#[test]
fn a_frame_is_due_once_the_last_one_is_on_its_way() {
    let stamp = stamp();
    let mut canvas = canvas(Driver::OURS, Host::Composition);
    assert!(canvas.ready().is_none() && canvas.is_free(), "the first");
    canvas.draw(AT, &[], &mut scene(&stamp, 4.0)).unwrap();
    assert!(canvas.ready().is_some());
    assert!(canvas.wait(1000), "the chain gave none back");
    assert!(canvas.ready().is_none(), "it is taken");
    assert!(canvas.is_free() && canvas.is_free(), "and kept");
    // What a wait of the loop's own took is not waited for again.
    let began = std::time::Instant::now();
    for _ in 0..3 {
        let changed = [Rect::new(4.0, 40.0, 8.0, 8.0)];
        canvas.draw(AT, &changed, &mut scene(&stamp, 4.0)).unwrap();
        let place = [canvas.ready().unwrap()];
        let ended = crate::ui::r#loop::rest(crate::ui::r#loop::Until::Frame(&place));
        assert_eq!(ended, Some(0));
        canvas.take();
    }
    assert!(
        began.elapsed() < Duration::from_millis(280),
        "{:?}",
        began.elapsed()
    );
}

#[test]
fn a_chain_that_gives_no_place_back_is_drawn_on_all_the_same() {
    // A thread's handle is signalled when it ends, and this one waits for as long as the test holds the other end.
    let (_hold, held) = std::sync::mpsc::channel::<()>();
    let place = Place::new(std::thread::spawn(move || held.recv()).into());
    assert!(place.is_free(), "nothing was drawn yet");
    place.use_up();
    assert!(!place.is_free());
    std::thread::sleep(Duration::from_millis(110));
    assert!(place.is_free());
    place.use_up();
    let began = std::time::Instant::now();
    place.use_up();
    let waited = began.elapsed();
    assert!(
        waited >= Duration::from_millis(90) && waited < Duration::from_secs(5),
        "{waited:?}"
    );
}
