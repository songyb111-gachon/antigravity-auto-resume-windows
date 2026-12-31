use super::*;
use crate::{
    clock::{Motion, TRANSITION},
    combo::{Combo, Command, Event as Pick},
};
#[test]
fn moving_the_popup_under_the_pointer_does_not_take_keyboard_cues() {
    // SoftCombo.cs:1180-1181,1822-1827
    let clock = Clock::new(Motion::All);
    let mut c = Combo::new("Field", vec!["A".into(), "B".into()], Some(1));
    c.expand(&clock, true);
    c.cursor((-300, 450));
    c.arrange(crate::combo::DropList {
        card: car_platform::ui::Pixels::new(-310, 440, 100, 80),
        scale: 1.,
        above: false,
        rows: 2,
        pitch: 36,
        pill: 32,
        column: Rect::new(8., 8., 84., 68.),
        track: Rect::default(),
    });
    c.pointer_at(
        &clock,
        Flow::LeftToRight,
        Input::Move(Point::new(10., 10.)),
        (-300, 450),
    );
    assert_eq!(c.highlight(), 1);
    c.pointer_at(
        &clock,
        Flow::LeftToRight,
        Input::Move(Point::new(11., 10.)),
        (-299, 450),
    );
    assert_eq!(c.highlight(), 0);
}

fn place(clock: &Clock) -> Where<'_> {
    Where {
        clock,
        rect: Rect::new(0., 0., 300., 160.),
        flow: Flow::LeftToRight,
        scale: 1.,
    }
}
fn pending(at: Where<'_>) -> List {
    let mut switch = Column::new("Auto", 1, 80., 80.);
    switch.switch = true;
    let mut l = List::new(
        "Pending",
        vec![Column::new("Name", 1, 80., 80.), switch],
        20.,
        16.,
    );
    l.replace(
        at,
        (0..20)
            .map(|i| {
                let mut r = Row::new(i.to_string(), vec![format!("Item {i}")]);
                r.switch = Some(false);
                r
            })
            .collect(),
    );
    l
}
#[test]
fn pending_targets_survive_only_their_own_record() {
    // DashboardPages.cs:535-569, DashboardActions.cs:383-412, DashboardData.cs:970-1019.
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut l = pending(at);
    assert_eq!(l.selected().unwrap().key, "0");
    assert_eq!(l.context(at, Context::Double(Point::new(200., 25.))), None);
    for command in [
        Context::Right(Point::new(10., 65.)),
        Context::Menu,
        Context::ShiftF10,
        Context::Double(Point::new(10., 65.)),
    ] {
        assert_eq!(l.context(at, command), Some(Event::Menu("1".into())));
    }
    l.show(at, 10);
    let mut rows = l.rows.clone();
    rows.swap(7, 8);
    rows.swap(1, 12);
    l.replace(at, rows);
    assert_eq!(l.view(at).first, 8);
    assert_eq!(l.focused, Some(12));
    assert_eq!(l.menu_target().unwrap().key, "1");
    l.reveal_selection(at);
    assert!(l.view(at).rows().contains(&12));
    let mut rows = l.rows.clone();
    rows.remove(12);
    l.replace(at, rows);
    assert!(l.selected().is_none() && l.menu_target().is_none());
    l.replace(at, vec![]);
    l.replace(at, vec![Row::new("new", vec![])]);
    assert!(l.selected().is_none());
}
#[test]
fn one_switch_crossfade_and_one_request() {
    // SoftList.cs:935-966, Dashboard.cs:3728-3755, DashboardActions.cs:600-627.
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut l = pending(at);
    let p = Point::new(200., 25.);
    l.handle(at, Input::Move(p));
    clock.tick(PRESS);
    l.handle(at, Input::Down(p));
    l.replace(at, l.rows.clone());
    assert_eq!(l.held, Some(0));
    assert_eq!(
        l.handle(at, Input::Up(p)).event,
        Some(Event::Toggle("0".into()))
    );
    l.handle(at, Input::Move(Point::new(200., 65.)));
    clock.tick(TRANSITION);
    let first = l.warmth(&clock, 0);
    assert!(first > 0. && first < 1.);
    assert_eq!(first + l.warmth(&clock, 1), 1.);
    l.replace(at, l.rows.clone());
    assert_eq!(first, l.warmth(&clock, 0));
    l.awaiting(&clock, "0", true);
    l.choose(at, 1);
    assert_eq!(l.handle(at, Input::KeyDown(Key::Space)).event, None);
}
#[test]
fn history_asks_only_on_a_pick_and_holds_missing_ids() {
    // SoftCombo.cs:518-526, DashboardData.cs:1628-1653,1944-1979.
    let clock = Clock::new(Motion::Nothing);
    let at = place(&clock);
    let mut c = Combo::new(
        "Date",
        vec!["All".into(), "Today".into(), "Custom".into()],
        Some(0),
    );
    c.pick_only_last = true;
    assert_eq!(
        c.command(&clock, Command::Page(true)),
        Some(Pick::Changed(1))
    );
    assert_eq!(c.handle(at, Input::KeyDown(Key::Down)).event, None);
    c.select(Some(0));
    assert_eq!(
        c.handle(at, Input::KeyDown(Key::End)).event,
        Some(Pick::Changed(1))
    );
    c.expand(&clock, true);
    c.handle(at, Input::KeyDown(Key::End));
    assert_eq!(c.close(&clock, true), Some(Pick::Picked(2)));
    let mut filter = Combo::new("Project", vec![], None);
    filter.choices("All", vec![("a".into(), "Alpha".into())]);
    filter.select(Some(1));
    filter.choices("Any", vec![("b".into(), "Beta".into())]);
    assert_eq!(filter.id(), Some("a"));
    filter.choices("Any", vec![("a".into(), "New".into())]);
    assert_eq!(filter.value(), "New");
    // SoftCombo.cs:605-623
    for client in [true, false] {
        filter.expand(&clock, true);
        assert_eq!(filter.outside(&clock, client), client);
        assert!(!filter.is_open());
    }
}

#[test]
fn eight_small_turns_of_the_wheel_are_a_notch() {
    let clock = Clock::new(Motion::Nothing);
    let at = place(&clock);
    let mut l = pending(at);
    for _ in 0..8 {
        assert!(l.wheel(at, -15, Wheel::Lines(3), false));
    }
    assert_eq!(l.view(at).first, 3);
}
#[test]
fn list_moves_in_rows_and_native_pages() {
    // SoftList.cs:2090-2118,2318-2326, SoftLayout.cs:593-602,801-820.
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut l = pending(at);
    assert!(l.wheel(at, 120, Wheel::Lines(3), false));
    assert!(l.wheel(at, -20, Wheel::Lines(3), false));
    assert_eq!(l.view(at).first, 0);
    l.wheel(at, -120, Wheel::Lines(3), false);
    assert_eq!(l.view(at).first, 3);
    let r = l.view(at).tracks[0];
    let p = Point::new(r.centre().x, r.end_y() - 2.);
    l.handle(at, Input::Down(p));
    assert_eq!(l.view(at).first, 7);
    l.handle(at, Input::Held);
    assert_eq!(l.view(at).first, 11);
    l.handle(at, Input::Up(p));
}
#[test]
fn resize_tilt_and_heading_release() {
    // Dashboard.cs:3287-3295, SoftList.cs:1928-1947,2180-2256, DashboardPages.cs:651-663.
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut l = pending(at);
    let w = l.view(at).heads[0].w;
    let a = Where {
        rect: Rect::new(0., 0., 155., 160.),
        ..at
    };
    let v = l.view(a);
    assert_eq!(v.heads[0].w, w);
    assert!(v.heading(Point::new(145., 10.)).is_none());
    l.char_width = 7.;
    assert!(l.wheel(a, 120, Wheel::Lines(3), true));
    assert_eq!(l.view(a).heads[0].x, -21.);
    let b = Where {
        rect: Rect::new(0., 0., 151., 160.),
        ..a
    };
    assert_eq!(l.view(b).heads[0].x, 0.);
    l.wait.begin(&clock);
    let p = Point::new(20., 10.);
    assert_eq!(l.handle(b, Input::Down(p)).event, None);
    assert_eq!(l.handle(b, Input::Up(Point::new(145., 10.))).event, None);
    l.handle(b, Input::Down(p));
    assert_eq!(l.handle(b, Input::Up(p)).event, Some(Event::Heading(0)));
    assert_eq!(
        l.perform(b, Some(&providers::Part::Heading(0)), access::Act::Press),
        Some(Event::Heading(0))
    );
}
#[test]
fn prefix_focus_and_partial_page() {
    // Dashboard.cs:3244-3253 (single-select native Details), SoftCombo.cs:398-435.
    let clock = Clock::new(Motion::All);
    let at = Where {
        rect: Rect::new(0., 0., 300., 155.),
        ..place(&clock)
    };
    let mut l = pending(at);
    l.page(at, true);
    assert_eq!(l.focused, Some(2));
    l.modified(at, Key::Down, true, false);
    assert_eq!((l.focused, l.selected), (Some(3), Some(2)));
    l.modified(at, Key::Down, false, true);
    assert_eq!((l.focused, l.selected), (Some(4), Some(4)));
    l.rows[6].cells[0] = "Amber".into();
    l.rows[7].cells[0] = "Able".into();
    l.letter(at, 'a');
    l.letter(at, 'b');
    assert_eq!(l.focused, Some(7));
    let mut c = Combo::new("Field", vec!["Isparta".into(), "Izmir".into()], Some(0));
    c.locale = "tr-TR".into();
    c.expand(&clock, true);
    c.command(&clock, Command::Letter('ı'));
    assert_eq!(c.highlight(), 1);
}

#[test]
fn partial_close_stays_put_and_short_monitor_keeps_a_row() {
    // SoftCombo.cs:1131-1151,1247-1271,1699-1704,1840-1856, SoftMenu.cs:453-464.
    use car_platform::ui::{
        Pixels,
        dpi::Dpi,
        screen::{Monitor, Screens},
    };
    let work = Pixels::new(0, 0, 300, 42);
    let screens = Screens(vec![Monitor {
        whole: work,
        work,
        dpi: Dpi::new(96),
        first: true,
    }]);
    let d = crate::combo::DropList::place(
        &screens,
        Pixels::new(10, 4, 150, 22),
        Flow::LeftToRight,
        20,
        8,
        16.,
        50.,
    )
    .unwrap();
    assert_eq!((d.card.y, d.card.h), (30, 48));
    let clock = Clock::new(Motion::All);
    let mut c = Combo::new("Field", vec!["Word".into(); 20], Some(10));
    c.expand(&clock, true);
    c.arrange(d);
    let y = c.offset(&clock);
    c.pointer(
        &clock,
        Flow::LeftToRight,
        Input::Down(Point::new(d.track.centre().x, d.track.y - 1.)),
    );
    assert_eq!(c.offset(&clock), y);
    let mut m = crate::menu::Menu::tray("Tray", vec![], 16.);
    m.show(&clock, false);
    clock.tick(PRESS / 4);
    let rise = c.frame(&clock).1;
    assert!(rise > 0);
    m.close(&clock);
    c.close(&clock, false);
    clock.tick(PRESS);
    assert_eq!(m.frame(&clock, 1.).1, rise);
    assert_eq!(c.frame(&clock).1, rise);
}
#[test]
fn skeleton_needs_a_visible_owner_and_a_paint() {
    // SoftSkeleton.cs:59-76,133-155,176-195; SoftList.cs:1699-1741.
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut list = pending(at);
    list.show(at, 10);
    let before = list.view(at).first;
    list.wait.owner(&clock, false);
    list.wait.begin(&clock);
    clock.tick(TRANSITION);
    list.wait.owner(&clock, true);
    assert_eq!(list.wait.strength(&clock), 0.);
    clock.tick(TRANSITION * 2);
    list.wait.end(&clock);
    assert_eq!(list.wait.strength(&clock), 0.);
    list.wait.begin(&clock);
    clock.tick(TRANSITION * 3);
    assert_eq!(list.wait.strength(&clock), 1.);
    assert_eq!(list.view(at).first, before);
    list.wait.end(&clock);
    let v = list.view(at);
    assert_eq!(v.placeholder(0, v.body).y, 20.);
}
#[test]
fn caption_never_times_out() {
    // SoftChrome.cs:428,1217-1253, Dashboard.cs:1282-1315.
    use crate::tip::{DELAY, Event, Tip};
    let clock = Clock::new(Motion::All);
    let mut t = Tip::caption("Close");
    t.enter(&clock, PRESS);
    assert_eq!(t.deadline(), Some(DELAY));
    clock.tick(DELAY);
    assert_eq!(t.tick(&clock), Some(Event::Opened));
    assert_eq!(t.deadline(), None);
    clock.tick(DELAY * 10);
    assert_eq!(t.alpha(&clock), 255);
    t.leave(&clock);
    assert_eq!(t.alpha(&clock), 0);
    assert!(!t.native_placement(true));
    assert!(Tip::new("Body", DELAY).native_placement(true));
}

#[test]
fn a_refresh_is_not_a_mouse_move() {
    // DashboardPages.cs:526-534,562-568; SoftList.cs:955-984.
    let clock = Clock::new(Motion::All);
    let at = place(&clock);
    let mut l = pending(at);
    let p = Point::new(200., 65.);
    l.handle(at, Input::Down(p));
    let mut rows = l.rows.clone();
    rows.swap(1, 2);
    l.replace(at, rows);
    assert_eq!(l.held, Some(2));
    assert!(l.switches["1"].press.press().is_down());
    assert_eq!(l.handle(at, Input::Up(p)).event, None);
    assert_eq!(l.secondary_down(at, p), Some(Event::Selected("2".into())));
    // DashboardData.cs:931-967. An in-place answer changes only that record.
    let mut row = l.rows[1].clone();
    row.switch = Some(true);
    assert!(l.update_row(at, row).is_some());
    assert_eq!(l.switches["2"].turn.target(), 1.);
    assert_eq!(l.selected().unwrap().key, "2");
}
