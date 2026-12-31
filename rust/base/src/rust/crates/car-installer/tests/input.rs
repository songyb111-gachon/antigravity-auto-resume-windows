use car_installer::{
    input::{Response, Router},
    native::typesetter,
    view::{Layout, View},
    window::{Action, Effect, Window},
    *,
};
use car_platform::ui::{
    Drawing,
    clipboard::Clipboard,
    window::{Event, Held, Key, Pointer, Press},
};
use car_ui::{
    access::kept::Kept,
    clock::Clock,
    edit::Clicks,
    layout::{Flow as Direction, Measuring},
    scroll::Wheel,
    theme::{Appearance, Design, TextSize, Theme},
    tree::NodeId,
};
use std::time::Duration;

struct NoClipboard;
impl Clipboard for NoClipboard {
    fn available(&self) -> bool {
        false
    }
    fn put(&mut self, _: &str) -> bool {
        panic!()
    }
    fn get(&mut self) -> Option<String> {
        panic!()
    }
}

struct Input<'a> {
    layout: Layout<'a>,
    w: Window,
    v: View,
    router: Router,
    clock: Clock,
}
impl Input<'_> {
    fn event(&mut self, event: Event) -> Response {
        let clicks = Clicks {
            wheel: Wheel::Lines(3),
            interval: Duration::from_millis(500),
            width: 4.,
            height: 4.,
        };
        let response = self
            .router
            .event(
                &mut self.v,
                &mut self.w,
                &self.clock,
                &event,
                &clicks,
                &mut NoClipboard,
            )
            .unwrap();
        if response.layout {
            self.v = self.layout.build(&self.w)
        }
        response
    }
    fn key(&mut self, code: u16, shift: bool) -> Effect {
        let mut effect = Effect::None;
        for down in [true, false] {
            let r = self.event(Event::Key(Key {
                code,
                down,
                again: false,
                held: Held {
                    shift,
                    ..Default::default()
                },
            }));
            if r.effect != Effect::None {
                effect = r.effect
            }
        }
        effect
    }
    fn click(&mut self, a: Action) -> Effect {
        let at = self.v.tree.rect(self.v.node(a).unwrap()).centre();
        let press = Press::Left;
        let down = self.event(Event::Pointer(Pointer::Down {
            at,
            press,
            twice: false,
            held: Held::default(),
        }));
        assert_eq!(down.capture, Some(true));
        let up = self.event(Event::Pointer(Pointer::Up { at, press }));
        assert_eq!(up.capture, Some(false));
        up.effect
    }
}

fn with_input(flow: Flow, test: impl FnOnce(&mut Input<'_>)) {
    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let flow_dir = Direction::of("en");
    let t = typesetter(&drawing, "en", flow_dir);
    let layout = Layout {
        measure: Measuring {
            measure: &t,
            scale: 1.,
            text: TextSize::default(),
        },
        flow: flow_dir,
        theme: &theme,
        work_height: 0,
        commands: Default::default(),
    };
    let w = Window::new(flow, Words::new("en"));
    let v = layout.build(&w);
    test(&mut Input {
        layout,
        w,
        v,
        router: Router::default(),
        clock: Clock::at_moment(Duration::ZERO),
    });
}
#[test]
fn cancel_request_cannot_toggle_purge() {
    let facts = Facts {
        installed: Some(Edition::Standard),
        shortcut: true,
        version: "0.6.29".into(),
        from: "0.6.29".into(),
        ..Default::default()
    };
    with_input(Flow::setup(facts, &[]), |u| {
        u.click(Action::Remove);
        assert_eq!(u.w.page, Page::Maintain);
        let mut kept = Kept::default();
        let told = |u: &Input<'_>, kept: &mut Kept, a: Action| {
            let own = u.v.node(a).unwrap();
            let keys = u.v.published(&u.w, &u.clock, kept).0;
            let found = keys.iter().find(|n| kept.node(n.key) == Some(own));
            found.unwrap().key
        };
        let cancel = told(u, &mut kept, Action::Cancel);
        let forward = told(u, &mut kept, Action::Forward);
        u.click(Action::Forward);
        assert_eq!(u.w.page, Page::Confirm);
        // The next page's buttons are not the last one's, but for Cancel, which is one button on both.
        assert!(u.v.asked(&u.w, &u.clock, &mut kept, forward).is_none());
        let now = u.v.asked(&u.w, &u.clock, &mut kept, cancel).unwrap();
        assert_eq!(u.v.action(NodeId::of(now)), Some(Action::Cancel));
        assert_eq!(told(u, &mut kept, Action::Cancel), cancel);
    });
}
#[test]
fn ledger_notes_menu_opens_once_at_the_caret_or_pointer() {
    with_input(Flow::update(Facts::default(), false), |u| {
        u.w.shown(&u.clock);
        u.w.ask(&u.clock, Some("read me".into()));
        u.w.focus = Some(Action::Notes);
        u.v = u.layout.build(&u.w);
        let point = u.v.tree.rect(u.v.node(Action::Notes).unwrap()).centre();
        for (code, shift) in [(0x5d, false), (0x79, true)] {
            for down in [true, false] {
                let key = Key {
                    code,
                    down,
                    again: false,
                    held: Held {
                        shift,
                        ..Default::default()
                    },
                };
                assert_eq!(u.event(Event::Key(key)).menu, None);
            }
            assert_eq!(u.event(Event::Menu(None)).menu, Some(Action::Notes));
        }
        u.w.focus = Some(Action::Cancel);
        assert_eq!(u.event(Event::Menu(Some(point))).menu, Some(Action::Notes));
        assert_eq!(u.w.page, Page::Notes);
    });
}

#[test]
fn notes_enter_never_answers() {
    with_input(Flow::update(Facts::default(), false), |u| {
        u.w.shown(&u.clock);
        u.w.ask(&u.clock, Some("read me".into()));
        u.w.focus = Some(Action::Notes);
        u.v = u.layout.build(&u.w);
        assert!(u.v.node(Action::Notes).is_some());
        assert_eq!(u.key(13, false), Effect::None);
        assert_eq!(u.w.page, Page::Notes);
    });
}
#[test]
fn language_tab_commits_and_moves() {
    for (shift, next) in [(false, Action::Cancel), (true, Action::Guide)] {
        with_input(Flow::setup(Facts::default(), &[]), |u| {
            u.key(9, false);
            u.key(9, false);
            assert_eq!(u.w.focus, Some(Action::Language));
            u.key(115, false);
            u.key(40, false);
            u.key(9, shift);
            assert_ne!(u.w.words.0, "en");
            assert_eq!(u.w.focus, Some(next));
        });
    }
}
#[test]
fn forward_focus_tab_space_click_log_and_close() {
    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    for locale in ["en", "ar"] {
        let flow = Direction::of(locale);
        let t = typesetter(&drawing, locale, flow);
        let layout = Layout {
            measure: Measuring {
                measure: &t,
                scale: 1.5,
                text: TextSize::default(),
            },
            flow,
            theme: &theme,
            work_height: 0,
            commands: Default::default(),
        };
        let w = Window::new(Flow::setup(Facts::default(), &[]), Words::new(locale));
        let v = layout.build(&w);
        for (button, id) in [v.caption.minimise, v.caption.maximise, v.caption.close]
            .into_iter()
            .zip(v.commands)
        {
            assert_eq!(button.unwrap().at, v.tree.pixels(id))
        }
        assert!(!v.caption.maximise.unwrap().on);
        let mut user = Input {
            w,
            v,
            layout,
            router: Router::default(),
            clock: Clock::at_moment(Duration::ZERO),
        };
        assert_eq!(user.w.focus, Some(Action::Forward));
        user.click(Action::Language);
        let field = user.v.node(Action::Language).unwrap();
        let (nodes, focus) = user.v.read(&user.w, &user.clock);
        let rows = nodes
            .iter()
            .filter(|n| n.parent == Some(field.key()))
            .collect::<Vec<_>>();
        assert_eq!(rows.len(), car_words::l10n::OFFERED.len());
        assert!(
            rows.iter()
                .any(|n| Some(n.key) == focus && !n.said.name.is_empty())
        );
        user.key(27, false);
        assert!(
            !user
                .v
                .tree
                .get::<car_ui::combo::Combo>(field)
                .unwrap()
                .is_open()
        );
        user.key(115, false);
        user.key(40, false);
        user.key(27, false);
        assert_eq!(user.w.words.0, locale);
        user.key(9, true);
        assert_eq!(user.w.focus, Some(Action::Guide));
        assert_eq!(user.key(13, false), Effect::Guide);
        user.key(9, true);
        assert_eq!(user.w.focus, Some(Action::Forward));
        user.key(13, false);
        assert_eq!(user.w.page, Page::Options);
        user.key(9, false);
        assert_eq!(user.w.focus, Some(Action::SignIn));
        user.key(32, false);
        assert!(!user.w.flow.answers.sign_in);
        assert_eq!(user.click(Action::Forward), Effect::Start);
        assert_eq!(user.w.page, Page::Progress);
        let toggle = user.v.node(Action::Toggle).unwrap();
        let at = user.v.tree.pixels(toggle);
        user.click(Action::Toggle);
        assert!(user.v.node(Action::Log).is_none());
        assert_eq!(user.v.tree.pixels(user.v.node(Action::Toggle).unwrap()), at);
        user.key(13, false);
        assert!(user.v.node(Action::Log).is_some());
        assert_eq!(user.event(Event::Close).effect, Effect::None);
        assert!(user.w.warning);
        assert_eq!(user.event(Event::EndSession).effect, Effect::Closed);
    }
}

#[test]
fn tab_reaches_the_toggle_then_the_log_and_skips_a_hidden_log() {
    for f in [
        Flow::setup(Facts::default(), &[]),
        Flow::setup(Facts::default(), &["-Uninstall"]),
        Flow::update(Facts::default(), false),
        Flow::update(Facts::default(), true),
    ] {
        with_input(f, |u| {
            u.w.shown(&u.clock);
            for _ in 0..2 {
                if !u.w.running() {
                    u.click(Action::Forward);
                }
            }
            assert_eq!(u.w.page, Page::Progress);
            assert_eq!(u.w.focus, Some(Action::Toggle));
            for (shift, expected) in [(false, Action::Log), (true, Action::Toggle)] {
                u.key(9, shift);
                assert_eq!(u.w.focus, Some(expected));
                assert_eq!(u.v.focus(&u.w), u.v.node(expected));
            }
            u.key(13, false);
            assert!(u.v.node(Action::Log).is_none());
            u.key(9, false);
            assert_eq!(u.w.focus, Some(Action::Toggle));
            u.key(13, false);
            u.key(9, false);
            assert_eq!(u.w.focus, Some(Action::Log));
        });
    }
}
