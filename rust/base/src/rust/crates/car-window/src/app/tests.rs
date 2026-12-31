use crate::{
    data::Data,
    header::Layout,
    hero::{Hero, word},
    plug::NoPlug,
    reopen::PAGES,
};
use car_platform::ui::{
    Drawing,
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    layout::{Flow, Measuring},
    light::State,
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme},
    tree::Room,
};
use car_words::l10n;

#[path = "editing_tests.rs"]
mod editing_tests;

#[test]
fn all_catalogs_both_scales() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let mut data = Data::new();
    let mut failures = vec![];
    for &locale in l10n::LOCALES {
        for key in crate::pages::STANDARD.map(|s| s.tab).into_iter().chain([
            "action.save",
            "action.restore",
            "note.reopen_pending",
            "status.watching",
            "status.recovery_on",
            "status.pending_none",
        ]) {
            assert!(!word(locale, key).is_empty(), "{locale} {key}");
        }
        let flow = Flow::of(locale);
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, locale, reading);
        let hero = Hero {
            headline: word(locale, "status.watching"),
            detail: format!(
                "{}   ?   {}",
                word(locale, "status.recovery_on"),
                word(locale, "status.pending_none")
            ),
            light: State::Monitoring,
            version: "0.6.29".into(),
            edition: None,
        };
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark] {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                for scale in [1., 2.] {
                    let measure = Measuring {
                        measure: &setter,
                        text: TextSize::default(),
                        scale,
                    };
                    for (width, height) in [(1000., 618.), (800., 420.)] {
                        let room = Room {
                            width: (width * scale) as i32,
                            height: (height * scale) as i32,
                            scale,
                            flow,
                        };
                        for page in PAGES {
                            data.page = page.into();
                            let layout = Layout {
                                locale,
                                room,
                                measure,
                                theme: skin.theme(),
                                clock: &clock,
                                commands: ["min", "max", "close"].map(String::from),
                                dirty: false,
                                note: page == "settings",
                            };
                            let shell = layout.build(&data, &hero, &NoPlug);
                            assert_eq!(shell.footer.is_some(), page == "settings");
                            assert!(shell.pill.is_some());
                            assert_eq!(shell.names, PAGES);
                            for line in shell.audit(&skin, measure) {
                                failures.push(format!(
                                "{design:?} {appearance:?} {locale} {scale} {width} {page} {line}"
                            ))
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} findings: {:#?}",
        failures.len(),
        &failures[..failures.len().min(25)]
    );
}

#[test]
fn unknown_switch_never_reaches_a_window() {
    assert_eq!(
        super::run(&["--settings".into(), "--unknown".into()], &NoPlug),
        2
    );
}

#[test]
fn keys_pointer_and_caption_are_routed_on_the_same_tree() {
    use super::input::{Action, Router};
    use car_platform::ui::{
        frame::Button,
        window::{Event, Held, Key, Pointer, Press},
    };
    use car_ui::{
        access::{self, Chosen, Role},
        controls::By,
    };
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let data = Data::new();
    let theme = Theme::new(Appearance::Dark, Design::Soft, None);
    let setter = Typesetter::new(&drawing, "ar", Reading::RightToLeft);
    let layout = Layout {
        locale: "ar",
        room: Room {
            width: 1000,
            height: 618,
            scale: 1.,
            flow: Flow::RightToLeft,
        },
        measure: Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale: 1.,
        },
        theme: &theme,
        clock: &clock,
        commands: ["min", "max", "close"].map(String::from),
        dirty: false,
        note: false,
    };
    let mut shell = layout.build(&data, &Hero::read("ar", &data, 0.), &NoPlug);
    let mut input = Router::default();
    let tab = shell.tabs[0];
    input.focus(&mut shell, &clock, tab, By::Keyboard);
    let (nodes, focus) = access::read(&shell.tree, &clock, super::TITLE, input.focus);
    assert_eq!(focus, Some(tab.key()));
    assert_eq!(nodes.iter().filter(|n| n.said.role == Role::Tab).count(), 6);
    assert!(
        nodes
            .iter()
            .any(|n| n.key == tab.key() && n.said.chosen == Some(Chosen::Yes))
    );
    let key = |code, control, shift| {
        Event::Key(Key {
            code,
            down: true,
            again: false,
            held: Held {
                control,
                shift,
                alt: false,
            },
        })
    };
    assert_eq!(
        input.route(&mut shell, &clock, key(37, false, false), "overview"),
        Some(Action::Page("pending"))
    );
    assert_eq!(
        input.route(&mut shell, &clock, key(9, true, true), "overview"),
        Some(Action::Page("settings"))
    );
    assert_eq!(
        input.route(&mut shell, &clock, key(116, false, false), "overview"),
        Some(Action::Refresh)
    );
    for (id, want) in [
        (shell.tabs[3], Action::Page("statistics")),
        (shell.captions[2], Action::Caption(Button::Close)),
    ] {
        let at = shell.tree.rect(id).centre();
        let large = car_platform::ui::Point::new(at.x * 2., at.y * 2.);
        assert_eq!(
            super::input::to_tree(Event::Pointer(Pointer::Moved(large)), 2.),
            Event::Pointer(Pointer::Moved(at))
        );
        let press = Press::Left;
        let down = Event::Pointer(Pointer::Down {
            at,
            press,
            twice: false,
            held: Held::default(),
        });
        assert_eq!(input.route(&mut shell, &clock, down, "overview"), None);
        assert_eq!(input.capture, Some(id));
        assert_eq!(
            input.route(
                &mut shell,
                &clock,
                Event::Pointer(Pointer::Up { at, press }),
                "overview"
            ),
            Some(want)
        );
        assert!(input.capture.is_none());
    }
    use car_ui::{
        chrome::Spoken,
        controls::{Ability, Control, button},
    };
    use std::time::Duration;
    let mut data = data;
    data.page = "settings".into();
    let mut shell = layout.build(&data, &Hero::read("ar", &data, 0.), &NoPlug);
    let mut hold = super::input::BusyHold::default();
    let ms = Duration::from_millis;
    clock.set_motion(Motion::All);
    assert_eq!(hold.follow(&mut shell, &clock, true), Some(ms(150)));
    for id in shell.footer.unwrap() {
        assert_eq!(
            shell
                .tree
                .get::<Spoken<button::Button>>(id)
                .unwrap()
                .0
                .touch()
                .ability(),
            Ability::Busy
        );
    }
    clock.tick(ms(149));
    assert_eq!(hold.follow(&mut shell, &clock, true), Some(ms(1)));
    clock.tick(ms(150));
    assert_eq!(hold.follow(&mut shell, &clock, true), Some(ms(0)));
    assert_eq!(hold.follow(&mut shell, &clock, false), None);
    clock.set_motion(Motion::Nothing);
    assert_eq!(hold.follow(&mut shell, &clock, true), Some(ms(0)));
}

#[test]
fn pill_moves_below_caption_and_returns() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let data = Data::new();
    let skin = Skin::new(
        &drawing,
        Theme::new(Appearance::Dark, Design::Classic, None),
    );
    let hero = Hero {
        version: "1234567890.1234567890.1234567890.1234567890".into(),
        ..Hero::read("en", &data, 0.)
    };
    for width in [1200, 800, 1200] {
        let measure = Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale: 1.,
        };
        let shell = Layout {
            locale: "en",
            room: Room {
                width,
                height: 618,
                scale: 1.,
                flow: Flow::LeftToRight,
            },
            measure,
            theme: skin.theme(),
            clock: &clock,
            commands: ["min", "max", "close"].map(String::from),
            dirty: false,
            note: false,
        }
        .build(&data, &hero, &NoPlug);
        let pill = shell.tree.pixels(shell.pill.unwrap());
        assert_eq!(pill.y < shell.hero.y + shell.hero.h, width == 800);
        assert_eq!(shell.audit(&skin, measure), Vec::<String>::new());
    }
}

#[test]
#[ignore = "hidden main frame and provider, run only through gui_lock.sh"]
fn hidden_main_installs_the_provider_and_names_caption_commands() {
    use super::*;
    let mail = Rc::new(RefCell::new(Mail::default()));
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let window = Window::new(
        Plan {
            kind: Kind::Main,
            title: TITLE,
            at: Pixels::new(0, 0, 1000, 618),
            sizes: Sizes::new((1000., 618.), (800., 420.)),
            framed: Some(chrome::framed(&theme)),
        },
        &mail,
    )
    .unwrap();
    let _access = desktop::listen(&window, "en", |_, _, _| None).unwrap();
    assert!(!window.seen());
    let hold = window.hold_input();
    assert!(!window.enabled());
    drop(hold);
    assert!(window.enabled());
    assert!(COMMANDS.iter().all(|&b| window.word(b).is_some()));
}

// Device advances and line boxes, not rendered pixels. Keep these inputs
// independent of the test machine's fallback fonts.
struct KoreanMetrics;
impl car_ui::measure::Measure for KoreanMetrics {
    fn extent(
        &self,
        text: &str,
        q: &car_platform::ui::text::Setting,
    ) -> car_platform::ui::text::Extent {
        use car_ui::theme::Role;
        let is = |role: Role| q.style == role.style(TextSize::default());
        let height = if is(Role::Display) {
            31.000002
        } else if is(Role::Figure) {
            32.
        } else if is(Role::Title) {
            30.
        } else {
            25.
        };
        let width = if text == word("ko", "action.pause") {
            162.
        } else if text == word("ko", "nav.pending") {
            60.
        } else if text == word("ko", "overview.sent") {
            138.00001
        } else if text == "0.6.29" {
            48.
        } else {
            36.
        };
        car_platform::ui::text::Extent {
            height: height / 1.5,
            width: width / 1.5,
            lines: 1,
        }
    }
    fn narrowest(&self, _: &str, _: car_platform::ui::text::Style) -> f32 {
        12.
    }
}

#[test]
fn dashboard_and_overview_follow_the_windows_device_measurements() {
    use car_platform::ui::{Pixels, frame::Bounds};
    use car_ui::tree::Widget;
    let clock = Clock::new(Motion::Nothing);
    let mut data = Data::new();
    data.now = 1_800_000_000.;
    data.still_shift = Some(0.);
    data.complete(
        crate::data::Read::Dashboard,
        crate::data::tests::golden("dashboard"),
        0,
    );
    let mut hero = Hero::read("ko", &data, data.now);
    hero.version = "0.6.29".into();
    hero.edition = None;
    let m = Measuring {
        measure: &KoreanMetrics,
        text: TextSize::default(),
        scale: 1.5,
    };
    assert_eq!(m.up(31.000002 / 1.5), 31);
    assert_eq!(m.up(31.1 / 1.5), 32);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        let layout = Layout {
            room: Room {
                width: 1500,
                height: 927,
                scale: 1.5,
                flow,
            },
            locale: "ko",
            clock: &clock,
            theme: &theme,
            measure: m,
            commands: Default::default(),
            dirty: false,
            note: false,
        };
        let s = layout.build(&data, &hero, &NoPlug);
        let bounds = |id| {
            let mut rect = s.tree.pixels(id);
            if flow == Flow::RightToLeft {
                rect.x = 1500 - rect.x - rect.w
            }
            rect
        };
        let at = |key| bounds(s.nodes.id(key).unwrap());
        assert_eq!(bounds(s.labels[0]), Pixels::new(93, 44, 1194, 31));
        assert_eq!(bounds(s.labels[1]).y, 78);
        assert_eq!(bounds(s.pill.unwrap()), Pixels::new(1381, 152, 92, 37));
        for (&id, (x, w)) in s.tabs.iter().zip([
            (21, 112),
            (136, 136),
            (275, 112),
            (390, 112),
            (505, 112),
            (620, 112),
        ]) {
            assert_eq!(bounds(id), Pixels::new(x, 141, w, 59));
        }
        assert_eq!(at("overview.now"), Pixels::new(24, 209, 715, 331));
        assert_eq!(at("overview.waiting"), Pixels::new(759, 209, 715, 331));
        assert_eq!(at("overview.week"), Pixels::new(24, 560, 715, 331));
        assert_eq!(at("overview.recent"), Pixels::new(759, 560, 715, 331));
        assert_eq!(at("overview.recovery").x, 228);
        assert_eq!(at("overview.toggle"), Pixels::new(51, 465, 232, 51));
        assert_eq!(at("nav.pending"), Pixels::new(786, 465, 168, 51));
        assert!(!s.tree.page(s.page).unwrap().extents().overflows());
        assert_eq!(crate::header::Card.overhang(), 34.);
        let short = Layout {
            room: Room {
                height: 630,
                ..layout.room
            },
            ..layout
        }
        .build(&data, &hero, &NoPlug);
        let extent = short.tree.page(short.page).unwrap().extents();
        assert_eq!(extent.viewport, 430);
        // OverviewHeights gives up the comfort allowance before scrolling.
        let row = |key| short.tree.pixels(short.nodes.id(key).unwrap());
        assert_eq!(extent.extent, 9 + 295 + 20 + 288 + 26);
        assert_eq!(row("overview.week").bottom() + 26, 200 + extent.extent);
        let bar = short.tree.track(short.page).unwrap();
        let px = |d: f32| (d * m.scale).round_ties_even() as i32;
        assert_eq!(px(bar.x), if flow == Flow::RightToLeft { 4 } else { 1478 });
        assert_eq!((px(bar.y), px(bar.w), px(bar.h)), (204, 18, 422));
    }
}

#[test]
fn a_six_line_note_is_announced_in_full() {
    use car_ui::{
        theme::{Role, Token},
        tree::{Label, Widget},
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let room = Room {
        scale: 1.5,
        width: 1200,
        height: 630,
        flow: Flow::LeftToRight,
    };
    let m = crate::page::measure(&setter, room);
    let words = word("en", "note.reopen_pending").repeat(9);
    let note = Label::new(&words, Role::Body, Token::Secondary);
    let tall = note.height(&m, 160.);
    let line = Label::new("Ag", Role::Body, Token::Ink).height(&m, 160.);
    let note = note.note(6);
    assert!(tall > note.height(&m, 160.));
    assert_eq!(note.height(&m, 160.), 6. * line);
    assert_eq!(note.said().name, words);
    assert_eq!(note.said().live, car_ui::access::Live::Polite);
}

#[path = "age_tests.rs"]
mod age;
#[path = "cards_tests.rs"]
mod cards;
#[path = "hidden_scene.rs"]
mod hidden_scene;
#[path = "keys_tests.rs"]
mod keys;
#[path = "looks_tests.rs"]
mod looks;
#[path = "mend_tests.rs"]
mod mend;
#[path = "pill_tests.rs"]
mod pill;
#[path = "reader_tests.rs"]
mod reader;
#[path = "save_tests.rs"]
mod save;
#[path = "steady_tests.rs"]
mod steady;
fn with_settings_scene(run: impl FnOnce(&mut super::Surface<'_>, &mut super::Scene, &mut Data)) {
    let drawing = Drawing::new().unwrap();
    let clock = std::rc::Rc::new(Clock::new(Motion::Nothing));
    let mut data = Data::new();
    data.now = 1800000000.;
    data.still_shift = Some(0.);
    data.load("settings", "general", 0, 0);
    let mut surface = super::Surface {
        book: Default::default(),
        locale: "en",
        plug: &NoPlug,
        skin: Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None)),
        egg_day: None,
        setter: Typesetter::new(&drawing, "en", Reading::LeftToRight),
        room: Room {
            width: 1000,
            height: 618,
            scale: 1.,
            flow: Flow::LeftToRight,
        },
        commands: ["min", "max", "close"].map(String::from),
    };
    let hero = Hero::read("en", &data, 0.);
    let mut scene = super::Scene {
        providers: Default::default(),
        shell: surface.build(&data, &clock, &hero),
        router: Default::default(),
        clock,
        hero,
    };
    scene.focus_page("settings", car_ui::controls::By::Pointer);
    run(&mut surface, &mut scene, &mut data)
}
fn ready(surface: &mut super::Surface<'_>, s: &mut super::Scene, d: &mut Data) {
    use crate::data::{Read, tests::golden};
    d.complete(Read::Describe, golden("describe"), 0);
    d.complete(Read::Settings, golden("settings"), 0);
    d.editors_ready();
    surface.contents(s, d);
}
/// WindowReopen.Reopen: no input is taken from here on, and the window says it is at work.
#[test]
fn a_window_that_waits_for_the_next_one_says_it_is_at_work() {
    use car_platform::ui::window::Cursor;
    use car_ui::{chrome::Spoken, light::Light, theme::Day};
    with_settings_scene(|_, s, _| {
        let words = s.hero.headline.clone();
        for (before, after) in [
            (State::Monitoring, State::Checking),
            (State::Waiting, State::Checking),
            (State::Recovering, State::Checking),
            (State::Paused, State::Checking),
            (State::Idle, State::Idle),
            (State::Attention, State::Attention),
        ] {
            let hero = Hero {
                light: before,
                ..s.hero.clone()
            };
            s.update(hero.clone());
            s.shell.tree.take_dirty();
            assert_eq!(s.at_work(), Cursor::Starting);
            assert_eq!(s.hero.light, after, "{before:?}");
            assert_eq!(s.hero.headline, words);
            assert_eq!(
                s.shell
                    .tree
                    .get::<Spoken<Light>>(s.shell.light)
                    .unwrap()
                    .0
                    .state(),
                after
            );
            assert_eq!(s.damage(true), before != after, "it is drawn at once");
            // It stays after all: the next turn's facts give the light back.
            s.update(hero);
            assert_eq!(s.hero.light, before);
        }
        let tab = s.shell.tabs[1];
        assert_eq!(s.pointer(false, None), Cursor::Arrow);
        s.router.hover = s.shell.pill;
        assert_eq!(s.pointer(false, None), Cursor::Arrow);
        if s.shell.pill.is_some() {
            assert_eq!(s.pointer(false, Some(Day::NewYear)), Cursor::Hand);
        }
        s.router.hover = Some(tab);
        assert_eq!(s.pointer(false, None), Cursor::Hand);
        assert_eq!(s.pointer(true, None), Cursor::Wait);
    })
}

#[test]
fn the_status_light_speaks_every_new_headline() {
    use car_ui::{chrome::Spoken, light::Light, tree::Widget};
    with_settings_scene(|surface, scene, data| {
        let check = |s: &super::Scene| {
            let light = s.shell.tree.get::<Spoken<Light>>(s.shell.light).unwrap();
            assert!(!s.hero.headline.is_empty());
            assert_eq!(light.0.name(), s.hero.headline);
        };
        check(scene);
        scene.update(Hero {
            headline: "Recovery paused".into(),
            ..scene.hero.clone()
        });
        check(scene);
        surface.rebuild(
            scene,
            data,
            Hero {
                headline: "Recovery resumed".into(),
                ..scene.hero.clone()
            },
        );
        check(scene);
    });
}

#[path = "dismiss_tests.rs"]
mod dismiss_tests;

#[path = "first_frame_tests.rs"]
mod first_frame_tests;
#[path = "switch_tests.rs"]
mod switch_tests;
#[path = "tab_faces.rs"]
mod tab_faces;
