//! The press as a table, and the glides that follow it.

use super::*;
use crate::clock::{Motion, Pace};

const ON: Point = Point::new(5.0, 5.0);
const OFF: Point = Point::new(50.0, 5.0);
const RECT: Rect = Rect::new(0.0, 0.0, 40.0, 34.0);

fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

/// One row: the inputs, what the last of them clicks, whether it is down after it, and whether it was the control's.
type Row = (Keys, &'static [Input], bool, bool, bool);

use Input::{Blur, Down, KeyDown, KeyUp, Leave, Lost, Move, Up};

const PRESSES: &[Row] = &[
    (Keys::Button, &[Move(ON)], false, false, true),
    (Keys::Button, &[Move(ON), Down(ON)], false, true, true),
    (Keys::Button, &[Down(ON), Up(ON)], true, false, true),
    // Off it the press is not lost, only not shown; back on it is.
    (Keys::Button, &[Down(ON), Move(OFF)], false, false, true),
    (
        Keys::Button,
        &[Down(ON), Move(OFF), Move(ON)],
        false,
        true,
        true,
    ),
    (
        Keys::Button,
        &[Down(ON), Move(OFF), Move(ON), Up(ON)],
        true,
        false,
        true,
    ),
    (
        Keys::Button,
        &[Down(ON), Move(OFF), Up(OFF)],
        false,
        false,
        true,
    ),
    (Keys::Button, &[Down(ON), Lost, Up(ON)], false, false, false),
    (
        Keys::Button,
        &[Down(ON), KeyDown(Key::Escape)],
        false,
        false,
        true,
    ),
    (
        Keys::Button,
        &[Down(ON), KeyDown(Key::Escape), Up(ON)],
        false,
        false,
        false,
    ),
    (Keys::Button, &[Down(OFF), Up(ON)], false, false, false),
    (Keys::Button, &[Down(ON), Leave], false, false, false),
    // Keys.
    (Keys::Button, &[KeyDown(Key::Space)], false, true, true),
    (
        Keys::Button,
        &[KeyDown(Key::Space), KeyDown(Key::Space)],
        false,
        true,
        true,
    ),
    (
        Keys::Button,
        &[KeyDown(Key::Space), KeyUp(Key::Space)],
        true,
        false,
        true,
    ),
    (Keys::Button, &[KeyDown(Key::Enter)], true, true, true),
    (
        Keys::Button,
        &[KeyDown(Key::Enter), KeyDown(Key::Enter)],
        false,
        true,
        true,
    ),
    (
        Keys::Button,
        &[KeyDown(Key::Enter), KeyUp(Key::Enter)],
        false,
        false,
        true,
    ),
    (
        Keys::Button,
        &[KeyDown(Key::Space), KeyDown(Key::Escape), KeyUp(Key::Space)],
        false,
        false,
        false,
    ),
    (
        Keys::Button,
        &[KeyDown(Key::Space), Blur, KeyUp(Key::Space)],
        false,
        false,
        false,
    ),
    // The pointer that holds it is not let go of by the keyboard leaving, nor a second hold begun.
    (Keys::Button, &[Down(ON), Blur, Up(ON)], true, false, true),
    (
        Keys::Button,
        &[Down(ON), KeyDown(Key::Space), KeyUp(Key::Space)],
        false,
        true,
        false,
    ),
    (Keys::Button, &[KeyDown(Key::Escape)], false, false, false),
    (Keys::Button, &[KeyDown(Key::Down)], false, false, false),
    (Keys::Link, &[KeyDown(Key::Enter)], false, true, true),
    (
        Keys::Link,
        &[KeyDown(Key::Enter), KeyUp(Key::Enter)],
        true,
        false,
        true,
    ),
    (
        Keys::Link,
        &[KeyDown(Key::Space), KeyUp(Key::Space)],
        true,
        false,
        true,
    ),
    (Keys::Space, &[KeyDown(Key::Enter)], false, false, false),
    (
        Keys::Space,
        &[KeyDown(Key::Space), KeyUp(Key::Space)],
        true,
        false,
        true,
    ),
    (Keys::None, &[KeyDown(Key::Space)], false, false, false),
];

#[test]
fn a_press_follows_the_table() {
    for (keys, inputs, click, down, taken) in PRESSES {
        let mut press = Press::default();
        let mut last = Felt::default();
        for input in *inputs {
            last = press.feel(*input, |at| RECT.contains(at), *keys);
        }
        assert_eq!(
            (last.click, press.is_down(), last.taken),
            (*click, *down, *taken),
            "{keys:?} {inputs:?}"
        );
    }
}

#[test]
fn the_ring_is_for_whoever_came_by_the_keyboard() {
    let mut press = Press::default();
    let mut after = |input| {
        press.feel(input, |_| false, Keys::Button);
        press.focus()
    };
    assert_eq!(after(Input::Cues), Focus::Away);
    assert_eq!(after(Input::Focus(By::Pointer)), Focus::Quiet);
    assert_eq!(after(Input::Cues), Focus::Shown, "a key was used since");
    assert_eq!(after(Blur), Focus::Away);
    assert_eq!(after(Input::Focus(By::Keyboard)), Focus::Shown);
}

fn feel(touch: &mut Touch, clock: &Clock, input: Input) -> (Felt, Option<Change>) {
    touch.feel(
        Where {
            clock,
            rect: RECT,
            flow: Flow::LeftToRight,
            scale: 1.0,
        },
        input,
    )
}

#[test]
fn each_look_glides_in_its_own_time_and_then_the_clock_sleeps() {
    let clock = Clock::new(Motion::All);
    let mut touch = Touch::new(Keys::Button);
    assert_eq!(feel(&mut touch, &clock, Move(ON)).1, Some(Change::Look));
    clock.take_pace();
    clock.tick(ms(80));
    let half = touch.looks(&clock);
    assert!(half.hot > 0.5 && half.hot < 1.0, "{half:?}: it eases out");
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(ms(160));
    assert_eq!(touch.looks(&clock).hot, 1.0);
    assert_eq!(clock.take_pace(), Pace::Still);

    feel(&mut touch, &clock, Down(ON));
    clock.tick(ms(200));
    assert!((0.1..1.0).contains(&touch.looks(&clock).down));
    clock.tick(ms(240));
    assert_eq!(touch.looks(&clock).down, 1.0, "in half the time");
    // Turned round half way: from where it is.
    feel(&mut touch, &clock, Up(ON));
    clock.tick(ms(260));
    let going = touch.looks(&clock).down;
    feel(&mut touch, &clock, Down(ON));
    assert!((touch.looks(&clock).down - going).abs() < 1e-6);
}

#[test]
fn nothing_glides_where_nothing_may() {
    let clock = Clock::new(Motion::Nothing);
    let mut touch = Touch::new(Keys::Button);
    feel(&mut touch, &clock, Move(ON));
    feel(&mut touch, &clock, Down(ON));
    let there = Looks {
        hot: 1.0,
        down: 1.0,
        live: 1.0,
    };
    assert_eq!(touch.looks(&clock), there);
    touch.set_ability(&clock, Ability::Busy);
    assert_eq!(touch.looks(&clock).live, 0.0, "nor does it wait");
    assert_eq!(clock.take_pace(), Pace::Still);
}

#[test]
fn a_call_that_is_over_soon_shows_nothing() {
    let clock = Clock::new(Motion::All);
    let mut touch = Touch::new(Keys::Button);
    touch.set_ability(&clock, Ability::Busy);
    assert_eq!(feel(&mut touch, &clock, Down(ON)).0, Felt::default());
    clock.tick(ms(149));
    assert_eq!(touch.looks(&clock).live, 1.0);
    assert_eq!(clock.take_pace(), Pace::Frame, "it has to be asked again");
    let mut soon = touch;
    assert_eq!(soon.set_ability(&clock, Ability::Ready), Some(Change::Look));
    assert_eq!(soon.looks(&clock).live, 1.0);
    clock.take_pace();
    clock.tick(ms(200));
    assert_eq!(soon.looks(&clock).live, 1.0);
    assert_eq!(clock.take_pace(), Pace::Still);

    assert!(!touch.looks_ready(&clock), "its shadow went with the hold");
    clock.tick(ms(230));
    let fading = touch.looks(&clock).live;
    assert!(fading > 0.0 && fading < 0.5, "{fading}");
    clock.tick(ms(310));
    assert_eq!(touch.looks(&clock).live, 0.0);
    clock.take_pace();
    touch.looks(&clock);
    assert_eq!(clock.take_pace(), Pace::Still);
    // And back again, gliding.
    touch.set_ability(&clock, Ability::Ready);
    clock.tick(ms(340));
    assert!((0.05..1.0).contains(&touch.looks(&clock).live));
}

#[test]
fn one_that_is_switched_off_is_let_go_of() {
    let clock = Clock::new(Motion::All);
    let mut touch = Touch::new(Keys::Button);
    feel(&mut touch, &clock, Down(ON));
    assert_eq!(touch.set_ability(&clock, Ability::Off), Some(Change::Look));
    assert_eq!(touch.press().hold(), Hold::None);
    assert_eq!(touch.set_ability(&clock, Ability::Off), None);
    assert!(!feel(&mut touch, &clock, Up(ON)).0.click);
    clock.tick(ms(160));
    assert_eq!(touch.looks(&clock).live, 0.0, "with no wait");
    // Usable again under the pointer: it is warm at once.
    touch.set_ability(&clock, Ability::Ready);
    clock.tick(ms(400));
    assert_eq!(touch.looks(&clock).hot, 1.0);
}

#[test]
fn ledger_ring_follows_presses_even_outside_the_control() {
    use car_platform::ui::window::{Event, Key as Virtual, Pointer, Press as Mouse};
    let clock = Clock::new(Motion::Nothing);
    let mut tree = crate::tree::Tree::new(Default::default(), None);
    let mut touch = Touch::new(Keys::Button);
    feel(&mut touch, &clock, Input::Focus(By::Keyboard));
    for (i, press) in [
        Mouse::Left,
        Mouse::Right,
        Mouse::Middle,
        Mouse::Back,
        Mouse::Forward,
    ]
    .into_iter()
    .enumerate()
    {
        assert!(touch.shows_ring(&clock));
        cues(
            &mut tree,
            &clock,
            &Event::Pointer(Pointer::Down {
                at: OFF,
                press,
                twice: i > 1,
                held: Default::default(),
            }),
        );
        cues(&mut tree, &clock, &Event::Pointer(Pointer::Moved(ON)));
        assert!(!touch.shows_ring(&clock));
        assert_eq!(touch.press().focus(), Focus::Shown);
        cues(
            &mut tree,
            &clock,
            &Event::Key(Virtual {
                code: 9,
                down: true,
                again: false,
                held: Default::default(),
            }),
        );
    }
    assert!(touch.shows_ring(&clock));
}
