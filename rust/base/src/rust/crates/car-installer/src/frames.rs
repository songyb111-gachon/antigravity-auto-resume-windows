use super::*;
use crate::{Facts, Flow as Route, Page, Words};
use car_platform::ui::{
    Rect,
    painter::{Bitmap, Ground},
};
use car_ui::theme::Design;

fn scene(d: &Drawing, w: Window) -> Scene {
    let setter = typesetter(d, "en", Flow::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let view = Layout {
        measure: Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale: 1.,
        },
        flow: Flow::LeftToRight,
        theme: &theme,
        work_height: 800,
        commands: Default::default(),
    }
    .build(&w);
    Scene {
        window: w,
        reveal: crate::reveal::Reveal::new(&view),
        kept: Default::default(),
        view,
        clock: Clock::new(Motion::Nothing),
        router: Router::default(),
        setter,
        skin: Skin::new(d, theme),
        work: Pixels::new(0, 0, 1000, 800),
    }
}

fn submit(s: &mut Scene, buffer: &mut Bitmap, pages: &mut Vec<Page>) {
    let page = s.view.page;
    assert_eq!(s.window.page, page);
    let lamp = s
        .view
        .tree
        .get::<car_ui::chrome::Spoken<car_ui::light::Light>>(s.view.light)
        .unwrap();
    assert_eq!(lamp.0.state(), s.window.state());
    assert!(
        s.view
            .node(if page == Page::Progress {
                Action::Log
            } else {
                Action::Forward
            })
            .is_some()
            || !s.window.log_shown
    );
    assert_eq!((s.view.room.width, s.view.room.height), (600, 600));
    Native::install(&s.view, Pixels::new(50, 60, 600, 600), |at| {
        panic!("unexpected resize {at:?}")
    });
    s.frame(|areas, draw| {
        assert!(!areas.is_empty());
        buffer.draw(|p| draw(p, Rect::new(0., 0., 600., 600.)))?;
        pages.push(page);
        Ok(Shown::Yes)
    })
    .unwrap();
}

#[test]
fn a_run_submits_one_complete_sheet_at_a_time_and_restores_the_tail() {
    let d = Drawing::new().unwrap();
    let mut s = scene(
        &d,
        Window::new(Route::setup(Facts::default(), &[]), Words::new("en")),
    );
    let mut buffer = Bitmap::new(&d, 600, 600, 1., Ground::Opaque).unwrap();
    let mut pages = vec![];
    submit(&mut s, &mut buffer, &mut pages);
    for _ in 0..2 {
        s.window.press(Action::Forward, &s.clock);
        s.refresh(Default::default(), 1.);
        submit(&mut s, &mut buffer, &mut pages);
    }
    let log = |s: &Scene| s.view.node(Action::Log).unwrap();
    assert!(
        s.view
            .tree
            .get::<Editor>(log(&s))
            .unwrap()
            .track()
            .is_none()
    );
    for n in 0..2 {
        let old = s.window.log.len();
        if n == 0 {
            for i in 0..50 {
                s.window.hear(&s.clock, &format!("line {i}"))
            }
        } else {
            s.window.hear(&s.clock, "newest");
            assert!(s.view.node(Action::Log).is_none());
        }
        s.advance(old);
        if n == 1 {
            s.window.press(Action::Toggle, &s.clock);
            s.refresh(Default::default(), 1.);
        }
        submit(&mut s, &mut buffer, &mut pages);
        let e = s.view.tree.get::<Editor>(log(&s)).unwrap();
        let text = s.window.log.replace("\r\n", "\n");
        assert_eq!(e.display(), text);
        assert_eq!(e.selection().caret, text.encode_utf16().count());
        let [first, total, visible] = e.installer_lines();
        assert!(
            first > 0 && first + visible >= total - 1,
            "{first} {total} {visible}"
        );
        assert!(e.track().is_some());
        if n == 0 {
            s.window.press(Action::Toggle, &s.clock);
            s.refresh(Default::default(), 1.);
            submit(&mut s, &mut buffer, &mut pages);
        }
    }
    s.window.ended(&s.clock, 0, false);
    s.refresh(Default::default(), 1.);
    submit(&mut s, &mut buffer, &mut pages);
    use Page::*;
    assert_eq!(
        pages,
        [
            Welcome, Options, Progress, Progress, Progress, Progress, Finish
        ]
    );
}

/// As a run writes them: a line, a frame, the next line. The live check of v0.6.29-beta.4 saw the log stand at its first
/// lines from the first one that no longer fitted.
#[test]
fn a_log_that_grows_by_a_line_a_frame_stands_at_its_newest() {
    let d = Drawing::new().unwrap();
    for scale in [1., 1.25, 1.5, 2.] {
        let mut w = Window::new(Route::setup(Facts::default(), &[]), Words::new("en"));
        let c = Clock::new(Motion::Nothing);
        w.press(Action::Forward, &c);
        w.press(Action::Forward, &c);
        let mut s = scene(&d, w);
        s.refresh(Default::default(), scale);
        let (wide, high) = (s.view.room.width, s.view.room.height);
        let mut buffer = Bitmap::new(&d, wide as u32, high as u32, scale, Ground::Opaque).unwrap();
        let all = Rect::new(0., 0., wide as f32 / scale, high as f32 / scale);
        let mut show = |s: &mut Scene| {
            Native::install(&s.view, Pixels::new(0, 0, wide, high), |_| {});
            s.frame(|_, draw| {
                buffer.draw(|p| draw(p, all))?;
                Ok(Shown::Yes)
            })
            .unwrap();
        };
        show(&mut s);
        for n in 0..30 {
            let old = s.window.log.len();
            s.window.hear(&s.clock, &format!("line {n}"));
            s.advance(old);
            show(&mut s);
            let id = s.view.node(Action::Log).unwrap();
            let e = s.view.tree.get::<Editor>(id).unwrap();
            let [first, total, visible] = e.installer_lines();
            assert!(
                first + visible >= total - 1,
                "{scale}: after line {n} {first} {total} {visible}"
            );
        }
    }
}

#[test]
fn removal_and_refusal_override_a_minimised_launch_before_the_first_frame() {
    let d = Drawing::new().unwrap();
    // Follow the real entry points to the first frame drawn below. A call
    // only in a test or after the pump starts cannot present that frame.
    let removal = include_str!("remove.rs");
    assert!(removal.contains("live::present(w,"));
    assert!(removal.contains("live::repeatable(w,"));
    assert!(removal.contains("installer::allow_foreground,"));
    let live = include_str!("live.rs");
    let mut rest = live;
    for step in [
        "let initial = live.native.show()?;",
        "live.native.handle.come_forward();",
        "Ok(Some(live))",
        "Live::open(window, None, work)?",
        "events::pump()",
    ] {
        rest = rest
            .split_once(step)
            .unwrap_or_else(|| panic!("missing or out of order: {step}"))
            .1;
    }
    let native = include_str!("native.rs");
    assert!(native.contains("self.handle.show(how);"));
    for refused in [false, true] {
        let mut s = scene(
            &d,
            Window::new(
                Route::setup(Facts::default(), &["-Uninstall"]),
                Words::new("en"),
            ),
        );
        if refused {
            s.window.ended(&s.clock, crate::NOT_STARTED, false);
            s.refresh(Default::default(), 1.);
        }
        let mut hint = Show::Minimised;
        let mut pages = vec![];
        let mut buffer = Bitmap::new(&d, 600, 600, 1., Ground::Opaque).unwrap();
        Native::present(|how| {
            hint = how;
            assert_eq!(hint, Show::Normal);
            submit(&mut s, &mut buffer, &mut pages);
        });
        assert_eq!(pages, [if refused { Page::Finish } else { Page::Confirm }]);
    }
}
#[test]
fn the_log_wraps_one_long_line_and_only_scrolls_vertically() {
    let d = Drawing::new().unwrap();
    let mut w = Window::new(Route::setup(Facts::default(), &[]), Words::new("en"));
    let c = Clock::new(Motion::Nothing);
    w.press(Action::Forward, &c);
    w.press(Action::Forward, &c);
    w.log = format!("first\r\n{}\r\nlast", "wrap ".repeat(400));
    let mut s = scene(&d, w);
    let mut buffer = Bitmap::new(&d, 600, 600, 1., Ground::Opaque).unwrap();
    submit(&mut s, &mut buffer, &mut vec![]);
    let id = s.view.node(Action::Log).unwrap();
    let e = s.view.tree.get::<Editor>(id).unwrap();
    let rect = s.view.tree.rect(id);
    let track = e.track().unwrap();
    assert!(track.w < track.h && track.h <= rect.h);
    assert!(track.x > rect.x + rect.w / 2.);
    let [first, _, _] = e.installer_lines();
    assert!(first > 3, "long input stayed on one line");
}
