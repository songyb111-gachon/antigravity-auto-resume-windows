//! What each control does when it is pressed, turned, chosen and set.

use std::time::Duration;

use car_ui::clock::{Clock, Motion, Pace};
use car_ui::controls::button::{Button, Pressed, Weight};
use car_ui::controls::check::Check;
use car_ui::controls::chip::Chip;
use car_ui::controls::choice::{Choice, Chosen, Group};
use car_ui::controls::icon::{self, Glyph, Icon};
use car_ui::controls::link::{Followed, Link};
use car_ui::controls::number::{Bounds, Number, Set};
use car_ui::controls::pill::{Pill, Touched};
use car_ui::controls::progress::{Meter, Progress};
use car_ui::controls::step::{Stage, Step};
use car_ui::controls::switch::Switch;
use car_ui::controls::tab::{PAD, PAD_LEAST, Picked, Stand, Tab, Tabs};
use car_ui::controls::{
    Ability, Access, Action, By, Control, Focus, Input, Key, Kind, Turned, Value, access, hand,
    tell,
};
use car_ui::layout::{Flow, Measuring, Style};
use car_ui::light::{Light, State};
use car_ui::theme::{Appearance, Day, Design, TextSize, Theme, Token};
use car_ui::tree::{Label, Tree, Widget};

use crate::stage::{Kit, Scene, View};

fn view(language: &'static str) -> View {
    View {
        theme: Theme::new(Appearance::Light, Design::Soft, None),
        scale: 1.5,
        text: TextSize::new(1.0),
        language,
    }
}

fn scene(widget: impl Widget, language: &'static str) -> Scene {
    let kit = Kit::new();
    let mut scene = Scene::of(widget, None);
    scene.arrange(&view(language), &kit.setter(language));
    scene
}

const LTR: Flow = Flow::LeftToRight;

/// What comes of a click with the pointer, of Space, of Enter down and of Enter up.
fn pressed_ways<C: Control>(scene: &mut Scene) -> [Option<C::Event>; 4] {
    let at = scene.within(4.0, 4.0);
    assert!(scene.tell::<C>(LTR, Input::Move(at)).is_none());
    assert!(scene.tell::<C>(LTR, Input::Down(at)).is_none());
    let click = scene.tell::<C>(LTR, Input::Up(at));
    assert!(scene.tell::<C>(LTR, Input::KeyDown(Key::Space)).is_none());
    let space = scene.tell::<C>(LTR, Input::KeyUp(Key::Space));
    let enter = scene.tell::<C>(LTR, Input::KeyDown(Key::Enter));
    let up = scene.tell::<C>(LTR, Input::KeyUp(Key::Enter));
    // Let go of outside, or given up with Escape, it was nothing.
    scene.tell::<C>(LTR, Input::Down(at));
    let away = scene.within(-9.0, 4.0);
    assert!(scene.tell::<C>(LTR, Input::Up(away)).is_none());
    scene.tell::<C>(LTR, Input::Down(at));
    scene.tell::<C>(LTR, Input::KeyDown(Key::Escape));
    assert!(scene.tell::<C>(LTR, Input::Up(at)).is_none());
    scene.tell::<C>(LTR, Input::Down(at));
    scene.tell::<C>(LTR, Input::Lost);
    assert!(scene.tell::<C>(LTR, Input::Up(at)).is_none());
    [click, space, enter, up]
}

/// Switched off or waiting for a call, nothing comes of anything.
fn dead<C: Control>(scene: &mut Scene) {
    for ability in [Ability::Off, Ability::Busy] {
        let clock = &scene.clock;
        scene
            .tree
            .change::<C>(scene.id, |control| control.set_ability(clock, ability));
        let ways = pressed_ways::<C>(scene);
        assert!(ways.iter().all(Option::is_none), "{ability:?}");
        let widget = scene.tree.get::<C>(scene.id).unwrap();
        assert!(!widget.access().tab_stop && widget.access().ability == ability);
    }
}

#[test]
fn a_press_is_said_the_way_each_control_says_it() {
    let mut button = scene(Button::new("Save", Weight::Plain), "en");
    let yes = Some(Pressed);
    assert_eq!(pressed_ways::<Button>(&mut button), [yes, yes, yes, None]);
    dead::<Button>(&mut button);

    let mut link = scene(Link::new("Open settings"), "en");
    let yes = Some(Followed);
    assert_eq!(pressed_ways::<Link>(&mut link), [yes, yes, None, yes]);
    dead::<Link>(&mut link);

    let mut caption = scene(Icon::new("Close", Glyph::Close), "en");
    let yes = Some(icon::Pressed(Glyph::Close));
    assert_eq!(pressed_ways::<Icon>(&mut caption), [yes, None, None, None]);
    dead::<Icon>(&mut caption);

    let mut tab = scene(Tab::new("Overview", Stand::Strip), "en");
    let yes = Some(Picked);
    assert_eq!(pressed_ways::<Tab>(&mut tab), [yes, yes, yes, None]);
    dead::<Tab>(&mut tab);

    // A switch asks to be turned; it turns when it is told that it is so.
    let mut switch = scene(Switch::new("Notify", false), "en");
    let yes = Some(Turned(true));
    assert_eq!(pressed_ways::<Switch>(&mut switch), [yes, yes, None, None]);
    assert!(!switch.tree.get::<Switch>(switch.id).unwrap().is_on());
    let clock = &switch.clock;
    switch
        .tree
        .change::<Switch>(switch.id, |it| it.set_on(clock, true));
    let yes = Some(Turned(false));
    assert_eq!(pressed_ways::<Switch>(&mut switch), [yes, yes, None, None]);
    dead::<Switch>(&mut switch);

    let mut check = scene(Check::new("Notify", true), "en");
    assert_eq!(pressed_ways::<Check>(&mut check), [yes, yes, None, None]);
    dead::<Check>(&mut check);
}

#[test]
fn the_keyboard_is_shown_only_where_it_is_used() {
    let mut scene = scene(Button::new("Save", Weight::Plain), "en");
    let focus = |scene: &Scene| scene.tree.get::<Button>(scene.id).unwrap().access().focus;
    for (input, wanted) in [
        (Input::Focus(By::Pointer), Focus::Quiet),
        (Input::Cues, Focus::Shown),
        (Input::Blur, Focus::Away),
        (Input::Cues, Focus::Away),
        (Input::Focus(By::Keyboard), Focus::Shown),
    ] {
        scene.tell::<Button>(LTR, input);
        assert_eq!(focus(&scene), wanted, "{input:?}");
    }
}

#[test]
fn a_change_is_a_look_and_never_a_size() {
    // A switch changes by being drawn again, not by laying the page out again.
    let mut scene = scene(Switch::new("Notify", false), "en");
    let kit = Kit::new();
    scene.arrange(&view("en"), &kit.setter("en"));
    scene.tree.take_dirty();
    let before = scene.tree.pixels(scene.id);
    let clock = &scene.clock;
    scene
        .tree
        .change::<Switch>(scene.id, |it| it.set_on(clock, true));
    assert!(
        !scene.tree.is_stale(scene.room),
        "it asked for a new layout"
    );
    assert!(!scene.tree.take_dirty().is_empty(), "and it is drawn again");
    assert_eq!(scene.tree.pixels(scene.id), before);
}

fn group(chosen: Option<usize>) -> (Tree, Clock, Group, Vec<car_ui::tree::NodeId>) {
    let clock = Clock::new(Motion::All);
    let mut tree = Tree::new(Style::default(), None);
    let root = tree.root();
    let ids: Vec<_> = ["Minimal", "Safe", "Custom"]
        .into_iter()
        .map(|name| {
            let choice = Choice::new(name, "What it does.");
            tree.add(root, Style::default(), Some(Box::new(choice)))
                .unwrap()
        })
        .collect();
    let group = Group::new(&mut tree, &clock, ids.clone(), chosen);
    (tree, clock, group, ids)
}

#[test]
fn one_of_several_is_chosen_and_the_arrows_go_round() {
    let (mut tree, clock, mut group, ids) = group(Some(1));
    let state = |tree: &Tree| -> Vec<(bool, bool)> {
        ids.iter()
            .map(|id| {
                let choice = tree.get::<Choice>(*id).unwrap();
                (choice.is_chosen(), choice.access().tab_stop)
            })
            .collect()
    };
    assert_eq!(state(&tree), [(false, false), (true, true), (false, false)]);
    for (from, key, to) in [
        (1, Key::Down, Some(2)),
        (2, Key::Right, Some(0)),
        (0, Key::Up, Some(2)),
        (2, Key::Left, Some(1)),
        (1, Key::Home, None),
        (1, Key::Space, None),
    ] {
        let next = group.arrow(ids[from], key);
        assert_eq!(next, to.map(|to| (to, ids[to])), "{from} {key:?}");
    }
    // Space or a click asks for one; the one that is chosen asks for nothing.
    let space = |tree: &mut Tree, id| {
        tell::<Choice>(tree, id, &clock, LTR, Input::KeyDown(Key::Space));
        tell::<Choice>(tree, id, &clock, LTR, Input::KeyUp(Key::Space)).event
    };
    assert_eq!(space(&mut tree, ids[1]), None);
    assert_eq!(space(&mut tree, ids[2]), Some(Chosen));
    group.choose(&mut tree, &clock, group.position(ids[2]));
    assert_eq!(group.chosen(), Some(2));
    assert_eq!(state(&tree), [(false, false), (false, false), (true, true)]);
    group.choose(&mut tree, &clock, None);
    let first = [(false, true), (false, false), (false, false)];
    assert_eq!(
        state(&tree),
        first,
        "none chosen, the Tab key finds the first"
    );
    group.choose(&mut tree, &clock, Some(9));
    assert_eq!(group.chosen(), None);
}

const PERCENT: Bounds = Bounds {
    least: 0,
    most: 100,
    step: 5,
};

#[test]
fn a_number_goes_up_and_down_and_stays_inside() {
    let mut scene = scene(Number::new("Minutes", 95, PERCENT), "en");
    let key = |scene: &mut Scene, key| scene.tell::<Number>(LTR, Input::KeyDown(key));
    let set = |scene: &mut Scene, to| {
        scene
            .tree
            .change::<Number>(scene.id, |number| number.set(to));
        scene.tree.get::<Number>(scene.id).unwrap().now()
    };
    assert_eq!(key(&mut scene, Key::Up), Some(Set(100)));
    assert_eq!(key(&mut scene, Key::Down), Some(Set(90)));
    assert_eq!(key(&mut scene, Key::Enter), None);
    assert_eq!(set(&mut scene, 98), 98);
    assert_eq!(
        key(&mut scene, Key::Up),
        Some(Set(100)),
        "never past the end"
    );
    assert_eq!(set(&mut scene, 700), 100);
    assert_eq!(key(&mut scene, Key::Up), None, "it is there");
    assert_eq!(set(&mut scene, -3), 0);
    scene.tree.change::<Number>(scene.id, |number| {
        number.set_bounds(Bounds {
            least: 10,
            ..PERCENT
        })
    });
    assert_eq!(scene.tree.get::<Number>(scene.id).unwrap().now(), 10);
}

#[test]
fn its_buttons_are_at_its_end_and_go_on_while_held() {
    for (language, x) in [("en", 77.0), ("ar", 11.0)] {
        let mut scene = scene(Number::new("Minutes", 50, PERCENT), language);
        let flow = Flow::of(language);
        let (up, down) = (scene.within(x, 9.0), scene.within(x, 26.0));
        let words = scene.within(88.0 - x, 9.0);
        assert_eq!(scene.tell::<Number>(flow, Input::Down(words)), None);
        assert_eq!(scene.tell::<Number>(flow, Input::Held), None);
        scene.tell::<Number>(flow, Input::Up(words));
        assert_eq!(scene.tell::<Number>(flow, Input::Move(up)), None);
        assert_eq!(scene.tell::<Number>(flow, Input::Down(up)), Some(Set(55)));
        assert_eq!(scene.tell::<Number>(flow, Input::Held), Some(Set(55)));
        scene.tell::<Number>(flow, Input::Move(words));
        let held = scene.tell::<Number>(flow, Input::Held);
        assert_eq!(held, None, "off the buttons it waits");
        scene.tell::<Number>(flow, Input::Move(down));
        assert_eq!(scene.tell::<Number>(flow, Input::Held), Some(Set(45)));
        assert_eq!(scene.tell::<Number>(flow, Input::Up(down)), None);
        assert_eq!(scene.tell::<Number>(flow, Input::Held), None);
        dead::<Number>(&mut scene);
    }
}

#[test]
fn what_a_screen_reader_is_told_is_on_every_control() {
    let clock = Clock::new(Motion::Nothing);
    let mut bar = Progress::new("Installing");
    bar.set(&clock, 0.42);
    let bounds = Value::Number {
        now: 50,
        least: 0,
        most: 100,
    };
    let of = |widget: Box<dyn Widget>, kind, name: &str, value: Value<'_>, action, stop| {
        let told = access(&*widget).unwrap();
        let wanted = Access {
            kind,
            name,
            help: told.help,
            value,
            action,
            ability: Ability::Ready,
            focus: Focus::Away,
            tab_stop: stop,
        };
        assert_eq!(told, wanted);
        assert_eq!(widget.name(), name);
    };
    let none = Value::None;
    let button = Button::new("Save", Weight::Primary);
    of(
        Box::new(button),
        Kind::Button,
        "Save",
        none,
        Action::Press,
        true,
    );
    let icon = Icon::new("Close", Glyph::Close);
    of(
        Box::new(icon),
        Kind::Button,
        "Close",
        none,
        Action::Press,
        false,
    );
    let link = Link::new("Guide");
    of(
        Box::new(link),
        Kind::Link,
        "Guide",
        none,
        Action::Press,
        true,
    );
    let switch = Switch::new("Notify", true);
    let on = Value::On(true);
    of(
        Box::new(switch),
        Kind::Switch,
        "Notify",
        on,
        Action::Toggle,
        true,
    );
    let check = Check::new("Sound", false);
    let off = Value::On(false);
    of(
        Box::new(check),
        Kind::CheckBox,
        "Sound",
        off,
        Action::Toggle,
        true,
    );
    let number = Number::new("Minutes", 50, PERCENT);
    of(
        Box::new(number),
        Kind::Spinner,
        "Minutes",
        bounds,
        Action::Set,
        true,
    );
    let chip = Chip::new("Verified", Token::Success);
    of(
        Box::new(chip),
        Kind::Text,
        "Verified",
        none,
        Action::None,
        false,
    );
    let step = Step::new("Step 2, done", "2", Stage::Done);
    of(
        Box::new(step),
        Kind::Text,
        "Step 2, done",
        none,
        Action::None,
        false,
    );
    let part = Value::Percent(42);
    of(
        Box::new(bar),
        Kind::Progress,
        "Installing",
        part,
        Action::None,
        false,
    );
    let meter = Meter::new("5 hours", Some(58.0));
    of(
        Box::new(meter),
        Kind::Meter,
        "5 hours",
        part,
        Action::None,
        false,
    );
    let light = Light::new("Watching", State::Monitoring);
    of(
        Box::new(light),
        Kind::Status,
        "Watching",
        none,
        Action::None,
        false,
    );
    let (tree, _, _, ids) = group(Some(0));
    let told = tree.get::<Choice>(ids[0]).unwrap().access();
    assert_eq!((told.kind, told.help), (Kind::Radio, "What it does."));
    assert_eq!(told.value, Value::Chosen(true));
    assert!(access(tree.get::<Choice>(ids[0]).unwrap()).is_some());
    let label = Label::new("words", car_ui::theme::Role::Body, Token::Ink);
    assert!(access(&label).is_none());
}

#[test]
fn words_that_do_not_fit_go_on_in_the_next_line() {
    let kit = Kit::new();
    let setter = kit.setter("ko");
    let measuring = |text| Measuring {
        measure: &setter,
        text: TextSize::new(text),
        scale: 1.0,
    };
    let long = "끊긴 대화를 자동으로 이어서 진행하기";
    let controls: [Box<dyn Widget>; 4] = [
        Box::new(Button::new(long, Weight::Plain)),
        Box::new(Switch::new(long, true)),
        Box::new(Check::new(long, true)),
        Box::new(Link::new(long)),
    ];
    for control in &controls {
        let with = measuring(1.0);
        let widths = control.widths(&with);
        assert!(widths.least < widths.ideal, "it can be narrower");
        let one = control.height(&with, widths.ideal);
        let more = control.height(&with, widths.ideal * 0.6);
        assert!(more > one + 10.0, "{one} {more}");
        // Larger letters make it larger.
        let large = measuring(2.25);
        assert!(control.widths(&large).ideal > widths.ideal * 1.4);
        assert!(control.height(&large, control.widths(&large).ideal) > one);
    }
}

#[test]
fn a_call_that_is_over_at_once_shows_nothing() {
    let kit = Kit::new();
    let (view, setter) = (view("en"), kit.setter("en"));
    let skin = kit.skin(&view);
    let mut scene = Scene::of(Button::new("Save", Weight::Plain), None);
    let rest = crate::stage::draw(&kit, &view, &setter, &skin, &mut scene).pixels;
    let set = |scene: &mut Scene, ability| {
        let clock = &scene.clock;
        scene
            .tree
            .change::<Button>(scene.id, |button| button.set_ability(clock, ability));
    };
    set(&mut scene, Ability::Busy);
    scene.clock.tick(Duration::from_millis(140));
    let held = crate::stage::draw(&kit, &view, &setter, &skin, &mut scene).pixels;
    assert!(held == rest, "it flickers");
    set(&mut scene, Ability::Ready);
    let back = crate::stage::draw(&kit, &view, &setter, &skin, &mut scene);
    assert!(back.pixels == rest && back.pace == car_ui::clock::Pace::Still);
}

fn tabs(stand: Stand) -> (Tree, Clock, Tabs, Vec<car_ui::tree::NodeId>) {
    let clock = Clock::new(Motion::All);
    let mut tree = Tree::new(Style::default(), None);
    let root = tree.root();
    let ids: Vec<_> = ["Overview", "Statistics", "Settings"]
        .into_iter()
        .map(|name| {
            let tab = Box::new(Tab::new(name, stand));
            tree.add(root, Style::default(), Some(tab)).unwrap()
        })
        .collect();
    (tree, clock, Tabs::new(ids.clone(), stand), ids)
}

#[test]
fn arrows_go_along_the_tabs_as_they_are_read_and_open_nothing() {
    for (stand, flow, key, to) in [
        (Stand::Strip, LTR, Key::Right, Some(1)),
        (Stand::Strip, LTR, Key::Left, Some(2)),
        (Stand::Strip, LTR, Key::Down, Some(1)),
        (Stand::Strip, Flow::RightToLeft, Key::Right, Some(2)),
        (Stand::Strip, Flow::RightToLeft, Key::Left, Some(1)),
        (Stand::Strip, Flow::RightToLeft, Key::Down, Some(1)),
        (Stand::Column, Flow::RightToLeft, Key::Right, Some(1)),
        (Stand::Column, Flow::RightToLeft, Key::Up, Some(2)),
        (Stand::Strip, LTR, Key::Home, None),
    ] {
        let (mut tree, clock, mut tabs, ids) = tabs(stand);
        tabs.choose(&mut tree, &clock, Some(0));
        let next = tabs.arrow(ids[0], key, flow);
        assert_eq!(
            next,
            to.map(|to: usize| ids[to]),
            "{stand:?} {flow:?} {key:?}"
        );
        assert_eq!(tabs.chosen(), Some(0));
    }
}

#[test]
fn choosing_a_tab_moves_none_of_them() {
    let kit = Kit::new();
    for language in ["en", "ko", "ja", "ru", "ar"] {
        let words = match language {
            "ko" => "설정",
            "ja" => "設定",
            "ru" => "Настройки",
            "ar" => "الإعدادات",
            _ => "Settings",
        };
        let mut scene = scene(Tab::new(words, Stand::Strip), language);
        let before = scene.tree.pixels(scene.id);
        let clock = &scene.clock;
        scene
            .tree
            .change::<Tab>(scene.id, |tab| tab.set_chosen(clock, true));
        assert!(
            !scene.tree.is_stale(scene.room),
            "{language}: laid out anew"
        );
        scene.tree.change::<Tab>(scene.id, |tab| {
            assert!(tab.is_chosen());
            tab.set_pad(PAD_LEAST)
        });
        scene.arrange(&view(language), &kit.setter(language));
        let close = scene.tree.pixels(scene.id);
        let given = (2.0 * (PAD * 1.5 - 14.0)) as i32;
        assert_eq!(close.w, before.w - given, "{language}: 27 to 14 a side");
        scene.tree.change::<Tab>(scene.id, |tab| tab.set_pad(PAD));
        scene.arrange(&view(language), &kit.setter(language));
        assert_eq!(scene.tree.pixels(scene.id), before, "{language}");
    }
}

#[test]
fn a_press_on_the_version_is_told_as_it_goes_down() {
    let mut scene = scene(Pill::new("v0.6.29", Some("Advanced")), "en");
    let at = scene.within(4.0, 4.0);
    assert_eq!(scene.tell::<Pill>(LTR, Input::Move(at)), None);
    assert_eq!(scene.tell::<Pill>(LTR, Input::Down(at)), Some(Touched));
    assert_eq!(scene.tell::<Pill>(LTR, Input::Up(at)), None);
    let away = scene.within(-4.0, 4.0);
    assert_eq!(scene.tell::<Pill>(LTR, Input::Down(away)), None);
    let is = scene.tree.get::<Pill>(scene.id).unwrap().access();
    assert_eq!((is.kind, is.name), (Kind::Text, "v0.6.29 Advanced"));
    assert!(!is.tab_stop && is.action == Action::None);
}

#[test]
fn the_version_hints_only_on_a_day_and_only_where_things_move() {
    let theme = |appearance| Theme::new(appearance, Design::Soft, None);
    let light = theme(Appearance::Light);
    let day = Some(Day::Christmas);
    let at = Duration::from_millis;
    let clock = Clock::new(Motion::All);
    let mut pill = Pill::new("v0.6.29", None);
    assert!(pill.follow(&clock, &light, None).is_none() && !hand(&pill));
    let contrast = theme(Appearance::Contrast(crate::common::SYSTEM));
    assert!(pill.follow(&clock, &contrast, day).is_none());
    assert!(pill.follow(&clock, &light, day).is_some() && hand(&pill));
    // Each second it is told again, and goes on.
    let mut tops = Vec::new();
    for ms in (0..14_000).step_by(33) {
        clock.tick(at(ms));
        pill.follow(&clock, &light, day);
        let up = pill.nudge(&clock);
        assert!((0.0..=3.0).contains(&up));
        assert!(ms % 7000 > 6019 || up == 0.0, "{ms}: {up}");
        tops.push(up);
    }
    assert!(tops.iter().any(|up| *up > 2.9), "it never got up");
    // The PC saves its battery in the middle of a nudge: it comes down and stays.
    clock.tick(at(14_000 + 6200));
    let up = pill.nudge(&clock);
    assert!(up > 0.0);
    clock.set_motion(Motion::OnceOnly);
    pill.follow(&clock, &light, day);
    assert_eq!(pill.nudge(&clock), up, "it jumped");
    clock.tick(at(14_000 + 6700));
    assert_eq!(pill.nudge(&clock), 0.0);
    clock.tick(at(21_000 + 6200));
    pill.follow(&clock, &light, day);
    assert_eq!(pill.nudge(&clock), 0.0, "it went on");
    clock.set_motion(Motion::Nothing);
    pill.follow(&clock, &light, day);
    assert!(!hand(&pill) || pill.nudge(&clock) == 0.0);
    assert_eq!(clock.take_pace(), Pace::Still);
}

#[test]
fn the_pointer_is_a_hand_over_what_is_pressed_in_the_page() {
    let mut button = Button::new("Save", Weight::Plain);
    assert!(hand(&button));
    button.set_ability(&Clock::new(Motion::All), Ability::Off);
    assert!(!hand(&button));
    for (widget, wanted) in [
        (Box::new(Link::new("Open")) as Box<dyn Widget>, true),
        (Box::new(Switch::new("Notify", true)), true),
        (Box::new(Check::new("Notify", true)), true),
        (Box::new(Choice::new("Safe", "")), true),
        (Box::new(Tab::new("Overview", Stand::Column)), true),
        (Box::new(Icon::new("Close", Glyph::Close)), false),
        (Box::new(Chip::new("Verified", Token::Success)), false),
    ] {
        assert_eq!(hand(&*widget), wanted, "{}", widget.name());
    }
}
