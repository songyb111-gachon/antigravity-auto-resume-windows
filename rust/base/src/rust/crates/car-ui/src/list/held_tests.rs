//! What a person sees of a list and of its closed drop-down: ledger LED6.
use super::*;
use crate::{
    clock::{Motion, Pace, TRANSITION},
    combo::{Combo, Event as Pick},
    controls::touch::BUSY_HOLD,
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme},
};
use car_platform::ui::{
    Drawing,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use std::time::Duration;

const WIDE: usize = 300;
fn place(clock: &Clock, flow: Flow, width: f32) -> Where<'_> {
    Where {
        clock,
        rect: Rect::new(0., 0., width, 90.),
        flow,
        scale: 1.,
    }
}
fn list(at: Where<'_>, columns: usize) -> List {
    let mut all: Vec<_> = (0..columns)
        .map(|i| Column::new(format!("Column {i}"), 1, 60., 60.))
        .collect();
    all[1].switch = true;
    let mut l = List::new("Pending", all, 20., 16.);
    let mut row = Row::new("0", vec!["Item".into(); columns]);
    row.switch = Some(true);
    l.replace(at, vec![row]);
    l
}
/// The list as it is drawn at the clock's moment, BGRA.
fn drawn(l: &List, at: Where<'_>) -> Vec<u8> {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let mut bitmap = Bitmap::new(&drawing, WIDE as u32, 90, 1., Ground::Opaque).unwrap();
    bitmap
        .draw(|painter| {
            let ground = skin.colour(Token::Card);
            painter.clear(ground);
            let with = Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock: at.clock,
                flow: at.flow,
                text: TextSize::default(),
                ground,
            };
            l.paint(&with, at.rect)
        })
        .unwrap();
    bitmap.pixels().unwrap()
}

// SoftCombo.OnKeyDown with Mirror.Of: the arrow that points the way the window reads takes the next choice.
#[test]
fn a_closed_drop_down_takes_the_next_choice_the_way_it_reads() {
    let clock = Clock::new(Motion::Nothing);
    for (flow, next, before) in [
        (Flow::LeftToRight, Key::Right, Key::Left),
        (Flow::RightToLeft, Key::Left, Key::Right),
    ] {
        let at = place(&clock, flow, 200.);
        let mut c = Combo::new("Theme", ["a", "b", "c"].map(String::from).into(), Some(1));
        let mut press = |key| c.handle(at, Input::KeyDown(key)).event;
        assert_eq!(press(next), Some(Pick::Changed(2)));
        assert_eq!(press(next), None, "the last");
        assert_eq!(press(before), Some(Pick::Changed(1)));
        assert_eq!(press(before), Some(Pick::Changed(0)));
        assert_eq!(press(before), None, "the first");
    }
}

// tests/test_gui_mirrored_window.py: a list wider than it is starts at its first column, at the side it reads from.
#[test]
fn a_list_wider_than_it_is_starts_at_its_first_column() {
    let clock = Clock::new(Motion::Nothing);
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        let at = place(&clock, flow, 170.);
        let mut l = list(at, 5);
        let v = l.view(at);
        assert!(!v.tracks[1].is_empty(), "it scrolls sideways");
        let first = v.heads[0];
        let last = v.heads[4];
        if flow == Flow::LeftToRight {
            assert_eq!(first.x, at.rect.x);
            assert!(last.end_x() > at.rect.end_x());
        } else {
            assert_eq!(first.end_x(), at.rect.end_x());
            assert!(last.x < at.rect.x);
        }
        let at = place(&clock, flow, 210.);
        l.replace(
            at,
            (0..40)
                .map(|i| Row::new(i.to_string(), vec!["Title".into(); 5]))
                .collect(),
        );
        let first = l.view(at).heads[0];
        l.char_width = 7.;
        assert!(l.wheel(
            at,
            if flow == Flow::LeftToRight { 120 } else { -120 },
            Wheel::Lines(3),
            true
        ));
        assert_ne!(l.view(at).heads[0], first);
        let wide = place(&clock, flow, 680.);
        let back = l.view(wide);
        assert!(back.tracks[1].is_empty());
        assert_eq!(l.rows().len(), 40);
        assert!(!back.tracks[0].is_empty());
        let mut order = [0, 1, 2, 3, 4];
        order.sort_by_key(|&i| back.heads[i].x as i32);
        assert_eq!(
            order,
            if flow == Flow::LeftToRight {
                [0, 1, 2, 3, 4]
            } else {
                [4, 3, 2, 1, 0]
            }
        );
        assert_eq!(back.heads[order[0]].x, back.body.x);
        assert_eq!(back.heads[order[4]].end_x(), back.body.end_x());
        for head in &back.heads {
            for row in 0..40 {
                let cell = back.cell(row, *head);
                assert_eq!((cell.x, cell.w), (head.x, head.w));
            }
        }
        // Held to its width, as Install another version's is, it has no bar across.
        l.within = true;
        let v = l.view(at);
        assert!(v.tracks[1].is_empty());
        assert_eq!(v.heads.iter().map(|h| h.w).sum::<f32>(), v.body.w);
    }
}

// Dashboard.PendingSwitch and BusyHold: past the moment the switch says it waits, and the answer gives it back.
#[test]
fn a_switch_dims_only_when_its_answer_is_awaited_past_the_moment() {
    let clock = Clock::new(Motion::All);
    let at = place(&clock, Flow::LeftToRight, WIDE as f32);
    let mut l = list(at, 2);
    clock.tick(Duration::from_secs(1));
    let rest = drawn(&l, at);
    // In time: nothing shows, and nothing is left moving.
    l.awaiting(&clock, "0", true);
    clock.tick(Duration::from_millis(1100));
    assert!(drawn(&l, at) == rest);
    l.awaiting(&clock, "0", false);
    clock.take_pace();
    assert!(drawn(&l, at) == rest);
    assert_eq!(clock.take_pace(), Pace::Still);
    // Late: it fades, the switch and nothing else, and comes back with the answer.
    let since = Duration::from_secs(2);
    clock.tick(since);
    l.awaiting(&clock, "0", true);
    clock.tick(since + BUSY_HOLD + TRANSITION / 2);
    let half = drawn(&l, at);
    clock.tick(since + BUSY_HOLD + TRANSITION);
    let dim = drawn(&l, at);
    assert!(half != rest && half != dim && dim != rest);
    let switch = l.view(at).heads[1];
    for (i, (a, b)) in rest.chunks(4).zip(dim.chunks(4)).enumerate() {
        let (x, y) = ((i % WIDE) as f32, i / WIDE);
        assert!(a == b || x >= switch.x && x < switch.end_x() && (20..55).contains(&y));
    }
    l.awaiting(&clock, "0", false);
    clock.tick(since * 2);
    assert!(drawn(&l, at) == rest);
}

// SoftSkeleton in a mirrored list: each bar at the side its column reads from.
#[test]
fn mirrored_the_waiting_bars_stand_at_each_columns_right() {
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        // Nothing moves, so that the bars are one colour.
        let clock = Clock::new(Motion::Nothing);
        let at = place(&clock, flow, WIDE as f32);
        let mut l = list(at, 3);
        l.wait.owner(&clock, true);
        l.wait.begin(&clock);
        clock.tick(Duration::from_secs(1));
        let picture = drawn(&l, at);
        let v = l.view(at);
        assert_eq!(v.heads.len(), 3);
        assert_eq!(v.body.y, 20.);
        assert_eq!(v.cell(0, v.body).h, 35.);
        assert_eq!(v.body.h, 70.);
        for (i, y) in [37, 72].into_iter().enumerate() {
            assert_eq!(v.placeholder(i, v.body).h, 35.);
            let row = &picture[y * WIDE * 4..(y + 1) * WIDE * 4];
            let card = &row[..4];
            for (j, head) in v.heads.iter().enumerate() {
                let bar: Vec<_> = (head.x as usize..head.end_x() as usize)
                    .filter(|x| &row[x * 4..x * 4 + 4] != card)
                    .collect();
                let (first, last) = (bar[0] as f32, bar[bar.len() - 1] as f32 + 1.);
                let share = [[0.78, 0.66, 0.6], [0.44, 0.7, 0.78]][i][j];
                assert!((last - first - (head.w - 14.) * share).abs() <= 2.);
                let (near, far) = (first - head.x, head.end_x() - last);
                assert!(
                    if flow == Flow::LeftToRight {
                        (near - 10.).abs() <= 1. && far > near
                    } else {
                        (far - 10.).abs() <= 1. && near > far
                    },
                    "{flow:?} {j}: {near} {far}"
                );
            }
        }
    }
}

#[test]
fn forty_rows_take_only_a_vertical_bar_on_the_very_first_fill() {
    let clock = Clock::new(Motion::Nothing);
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        let at = place(&clock, flow, 680.);
        let mut l = list(at, 5);
        l.replace(at, vec![]);
        let empty = l.view(at);
        assert!(empty.tracks.iter().all(|r| r.is_empty()));
        for count in 1..=40 {
            l.replace(
                at,
                (0..count)
                    .map(|i| Row::new(i.to_string(), vec!["Title".into(); 5]))
                    .collect(),
            );
            let shown = l.view(at);
            assert!(shown.tracks[1].is_empty());
            assert!(shown.heads.iter().map(|r| r.w).sum::<f32>() <= shown.body.w);
        }
        assert_eq!(l.rows().len(), 40);
        let filled = l.view(at);
        assert!(!filled.tracks[0].is_empty());
        assert!(filled.body.w < empty.body.w);
    }
}

// The same list can outlive a request. Only an owner which actually painted a bar can fade.
#[test]
fn a_wait_counts_from_first_show_and_stops_asking_after_the_fade() {
    let c = Clock::new(Motion::All);
    let at = place(&c, Flow::LeftToRight, WIDE as f32);
    let mut l = list(at, 3);
    let ms = Duration::from_millis;
    l.wait.begin(&c);
    c.tick(ms(500));
    drawn(&l, at);
    assert_eq!((l.wait.strength(&c), c.take_pace()), (0., Pace::Still));
    for base in [500, 1000] {
        c.tick(ms(base));
        l.wait.owner(&c, true);
        l.wait.begin(&c);
        c.tick(ms(base + 149));
        drawn(&l, at);
        assert_eq!((l.wait.strength(&c), c.take_pace()), (0., Pace::Breath));
        for offset in [150, 220] {
            c.tick(ms(base + offset));
            drawn(&l, at);
            assert_eq!((l.wait.strength(&c), c.take_pace()), (1., Pace::Breath));
        }
        if base == 500 {
            l.wait.owner(&c, false);
            drawn(&l, at);
            assert_eq!((l.wait.strength(&c), c.take_pace()), (0., Pace::Still));
            l.wait.owner(&c, true);
            drawn(&l, at);
            assert_eq!((l.wait.strength(&c), c.take_pace()), (1., Pace::Breath));
            l.wait.owner(&c, false);
            l.wait.end(&c);
            assert_eq!((l.wait.strength(&c), c.take_pace()), (0., Pace::Still));
        }
    }
    l.wait.end(&c);
    let mut last = 1.;
    for offset in [20, 40, 80, 120, 140] {
        c.tick(ms(1220 + offset));
        let now = l.wait.strength(&c);
        assert!(now > 0. && now < last);
        last = now;
        c.take_pace();
    }
    c.tick(ms(1380));
    drawn(&l, at);
    assert_eq!((l.wait.strength(&c), c.take_pace()), (0., Pace::Still));
}
