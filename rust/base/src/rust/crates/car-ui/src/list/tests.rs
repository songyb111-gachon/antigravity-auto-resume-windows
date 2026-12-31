use super::*;
use crate::combo::{Combo, Command, DropList, Event as Pick};
use car_platform::ui::{
    Pixels,
    dpi::Dpi,
    screen::{Monitor, Screens},
};

#[test]
fn combo_chooses_a_monitor_and_only_whole_rows_at_each_scale() {
    // SoftCombo.cs:1134-1178. Brand.cs:63-64,135.
    for dpi in [96, 120, 144, 192, 240] {
        let monitor = |x, dpi| Monitor {
            whole: Pixels::new(x, 0, 900, 800),
            work: Pixels::new(x, 0, 900, 760),
            dpi: Dpi::new(dpi),
            first: x == 0,
        };
        let screens = Screens(vec![monitor(-900, dpi), monitor(0, 96)]);
        for lang in ["ar", "he", "fa", "en"] {
            let place = |y| {
                DropList::place(
                    &screens,
                    Pixels::new(-900, y, 170, 35),
                    Flow::of(lang),
                    10000,
                    8,
                    16.,
                    100.,
                )
                .unwrap()
            };
            let d = place(700);
            assert!(d.above);
            assert!(!place(0).above);
            let px = |n: f32| (n * dpi as f32 / 96.).round_ties_even() as i32;
            assert_eq!(d.card.x, -900);
            assert_eq!(
                d.card.h,
                px(8.) * 2 + d.rows as i32 * (px(16.) + 2 * px(8.) + px(4.)) - px(4.)
            );
            assert!(d.card.y >= 0);
            assert_eq!(d.track.x < d.column.x, lang != "en");
        }
    }
}
#[test]
fn combo_keeps_focus_cancels_and_commits_only_once() {
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut c = Combo::new(
        "Choice",
        vec!["Able".into(), "Amber".into(), "Beta".into()],
        Some(2),
    );
    c.handle(at, Input::Focus(crate::controls::By::Keyboard));
    assert!(!c.wheel(120, Wheel::Lines(3)));
    assert_eq!(c.command(&clock, Command::AltArrow), Some(Pick::Opened));
    assert_eq!(c.frame(&clock), (0, 4));
    clock.tick(crate::clock::TRANSITION);
    assert_eq!(c.frame(&clock), (255, 0));
    // SoftCombo.cs:334-371,398-435,1258-1270.
    c.command(&clock, Command::Letter('a'));
    c.command(&clock, Command::Letter('a'));
    assert_eq!(c.highlight(), 1);
    c.handle(at, Input::KeyDown(Key::Escape));
    assert_eq!(c.selected(), Some(2));
    assert!(c.touch().ringed());
    clock.tick(crate::clock::TRANSITION + PRESS);
    assert_eq!(c.frame(&clock).0, 0);
    c.command(&clock, Command::F4);
    c.handle(at, Input::KeyDown(Key::Home));
    assert_eq!(
        c.handle(at, Input::KeyDown(Key::Enter)).event,
        Some(Pick::Picked(0))
    );
    assert_eq!(c.close(&clock, true), None);
    assert_eq!(c.said().opened, Some(access::Opened::Closed));
}
use crate::clock::Motion;
fn place(clock: &Clock) -> Where<'_> {
    Where {
        clock,
        rect: Rect::new(0., 0., 300., 160.),
        flow: Flow::LeftToRight,
        scale: 1.,
    }
}
#[test]
fn ten_thousand_rows_only_lay_out_the_visible_range() {
    let clock = Clock::new(Motion::Nothing);
    let at = place(&clock);
    let mut list = List::new("History", vec![Column::new("Title", 1, 48., 96.)], 20., 16.);
    list.replace(
        at,
        (0..10000)
            .map(|i| Row::new(i.to_string(), vec![format!("Item {i}")]))
            .collect(),
    );
    // Dashboard.cs:3259, SoftList.cs:1665. Four 35 px rows fit below this fixture header.
    assert_eq!(list.view(at).rows().count(), 4);
    list.handle(at, Input::KeyDown(Key::End));
    assert_eq!(list.view(at).rows(), 9996..10000);
    assert!(list.wheel(at, -120, Wheel::Lines(3), false));
    list.handle(at, Input::KeyDown(Key::Home));
    list.handle(at, Input::Move(Point::new(20., 25.)));
    let mut rows = list.rows().to_vec();
    rows.swap(0, 1);
    list.replace(at, rows);
    assert_eq!(list.selected().unwrap().key, "0");
    assert_eq!(list.hot, Some(1));
    assert_eq!(list.letter(at, 'i'), Some(Event::Selected("2".into())));
    for s in [1., 1.25, 1.5, 2., 2.5] {
        let a = Where { scale: s, ..at };
        assert_eq!(list.view(a).step, (34. * s).round_ties_even() as i32 + 1);
        for lang in ["ar", "he", "fa"] {
            let b = Where {
                flow: Flow::of(lang),
                ..a
            };
            assert_eq!(list.view(b).heads[0].end_x().round(), 300.);
        }
    }
}
#[test]
fn switch_waits_for_its_answer_and_glow_takes_a_press() {
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut c = Column::new("Auto", 1, 80., 80.);
    c.switch = true;
    let mut l = List::new("Pending", vec![c], 20., 16.);
    let mut r = Row::new("key", vec!["a".into()]);
    r.switch = Some(false);
    l.replace(at, vec![r.clone()]);
    let p = Point::new(10., 25.);
    l.handle(at, Input::Move(p));
    // SoftList.cs:868,984; Dashboard.cs:3708-3716.
    clock.tick(std::time::Duration::from_millis(79));
    assert!(l.glow.moves(&clock));
    clock.tick(PRESS);
    assert_eq!(l.glow.value(&clock), 1.);
    l.handle(at, Input::Down(p));
    assert_eq!(
        l.handle(at, Input::Up(p)).event,
        Some(Event::Toggle("key".into()))
    );
    assert_eq!(l.switches["key"].turn.target(), 0.);
    r.switch = Some(true);
    l.replace(at, vec![r]);
    assert_eq!(l.switches["key"].turn.target(), 1.);
    l.handle(at, Input::Down(p));
    l.handle(at, Input::Move(Point::new(10., 100.)));
    l.handle(at, Input::Move(p));
    assert!(!l.switches["key"].press.press().is_down());
    assert_eq!(l.handle(at, Input::Up(p)).event, None);
    // DashboardPages.cs:512-519,533. This list commits on key down.
    assert_eq!(
        l.handle(at, Input::KeyDown(Key::Space)).event,
        Some(Event::Toggle("key".into()))
    );
    assert_eq!(l.handle(at, Input::KeyDown(Key::Space)).event, None);
    assert_eq!(l.handle(at, Input::KeyUp(Key::Space)).event, None);
}
#[test]
fn column_floors_and_a_whole_timestamp() {
    // Dashboard.cs:3333,3379. Even at the narrowest, the time stays whole.
    let mut cols = [
        Column::new("Time", 1, 64., 110.),
        Column::new("Text", 2, 70., 320.),
    ];
    assert_eq!(fit(&cols, 160, 1.), [64, 96]);
    cols[0].whole = true;
    assert_eq!(fit(&cols, 160, 1.), [110, 50]);
    assert_eq!(fit(&cols, 100, 1.), [110, 48]);
    assert_eq!(fit(&cols, 460, 1.), [120, 340]);
}
