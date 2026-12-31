use crate::{
    access,
    clock::{Clock, Motion, TRANSITION},
    controls::button::Weight,
    dialog::*,
    edit::{Editor, TextField},
    layout::{Flow, Measuring, Style},
    theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    tree::Tree,
};
use car_platform::ui::{
    Colour, Drawing,
    text::{Reading, Typesetter},
    window::{Held, Key},
};
use std::time::Duration;
fn key(code: u16) -> Key {
    Key {
        code,
        down: true,
        again: false,
        held: Held::default(),
    }
}
fn prompt(body: &str, answer: Answer<'static>) -> Dialog {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 1.,
    };
    Dialog::build(
        Prompt {
            title: "Example & Example",
            body,
            close: "Close",
            answer,
        },
        &setter,
        m,
        Flow::default(),
        &crate::paint::Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None)),
    )
    .unwrap()
}
fn question(weight: Weight) -> Answer<'static> {
    Answer::Question {
        accept: "Continue",
        cancel: "Cancel",
        weight,
        start_on_cancel: false,
    }
}
#[test]
fn local_keys() {
    // SoftFields.cs 100-108, 147-149, SoftChrome.cs 2217, DashboardActions.cs 63
    let mut d = prompt(
        "A & B",
        Answer::Question {
            accept: "계속(&Y)",
            cancel: "&취소 && 유지",
            weight: Weight::Primary,
            start_on_cancel: false,
        },
    );
    assert_eq!(d.mnemonic('y'), Some(Outcome::Accept));
    assert_eq!(d.mnemonic('취'), Some(Outcome::Cancel));
    assert_eq!(d.mnemonic('B'), None);
    let clock = Clock::new(Motion::All);
    let (nodes, _) = access::read(&d.tree, &clock, "", d.focus);
    assert!(nodes.iter().any(|node| node.said.name == "취소 & 유지"));
    assert_eq!(d.key(&clock, key(32)), None);
    assert_eq!(
        d.key(
            &clock,
            Key {
                down: false,
                ..key(32)
            }
        ),
        Some(Outcome::Accept)
    );
}
#[test]
fn questions_and_notices() {
    // DashboardActions.cs 114-146, 185-216. SoftChrome.cs 2169.
    let c = Clock::new(Motion::All);
    let mut d = prompt("Ready?", question(Weight::Primary));
    assert_eq!(d.room.width, 300 + 2 * 16 + 24);
    assert_eq!(d.focus, d.accept);
    assert_eq!(d.key(&c, key(13)), Some(Outcome::Accept));
    assert_eq!(d.key(&c, key(27)), Some(Outcome::Cancel));
    assert_eq!(
        d.key(
            &c,
            Key {
                again: true,
                ..key(13)
            }
        ),
        Some(Outcome::Accept)
    );
    d.key(&c, key(9));
    assert_eq!(d.focus, d.cancel);
    assert_eq!(d.key(&c, key(13)), Some(Outcome::Cancel));
    d.key(
        &c,
        Key {
            held: Held {
                shift: true,
                ..Held::default()
            },
            ..key(9)
        },
    );
    assert_eq!(d.focus, d.accept);
    // DashboardActions.cs 182-207. A safe default can keep the action's accent.
    for answer in [
        question(Weight::Danger),
        question(Weight::Plain),
        Answer::Question {
            accept: "Remove",
            cancel: "Cancel",
            weight: Weight::Primary,
            start_on_cancel: true,
        },
    ] {
        let mut careful = prompt("Remove?", answer);
        assert_eq!(careful.focus, careful.cancel);
        assert_eq!(careful.key(&c, key(13)), Some(Outcome::Cancel));
        careful.key(&c, key(9));
        assert_eq!(careful.key(&c, key(13)), Some(Outcome::Accept));
    }
    let mut note = prompt("A & B", Answer::Notice);
    assert!(note.stops().is_empty());
    assert_eq!(note.key(&c, key(13)), None);
    assert_eq!(note.key(&c, key(27)), Some(Outcome::Cancel));
    let (nodes, _) = access::read(&note.tree, &c, "", note.focus);
    assert_eq!(nodes[0].said.role, access::Role::Dialog);
    assert_eq!(nodes[0].said.name, "Example & Example");
    assert!(nodes.iter().any(|n| n.said.name == "A & B"));
    assert_eq!(nodes.iter().filter(|n| n.said.can_act()).count(), 1);
    let text = "Long text ".repeat(3600);
    let long = prompt(&text, question(Weight::Primary));
    assert_eq!(long.room.width, 420 + 2 * 16 + 24);
    assert_eq!(long.tree.pixels(long.body).h, 240);
    let log = long.tree.get::<Editor>(long.body).unwrap();
    assert!(!log.field().writable());
    assert_eq!(log.value(), text);
    assert_eq!(log.selection().range(), 0..0);
}
#[test]
fn a_queue_keeps_its_order_and_gives_the_focus_back() {
    let mut owner = Tree::new(Style::default(), None);
    let saved = owner.add(
        owner.root(),
        Style::default(),
        Some(Box::new(crate::chrome::Spoken(
            crate::controls::button::Button::new("Start", Weight::Plain),
        ))),
    );
    let mut queue = Queue::default();
    let a = queue.ask(prompt("One", Answer::Notice), saved).unwrap();
    let b = queue.ask(prompt("Two", Answer::Notice), None).unwrap();
    assert_eq!(queue.front().unwrap().0, a);
    queue.minimise(true);
    assert!(!queue.visible());
    assert!(queue.finish(a));
    assert_eq!(queue.front().unwrap().0, b);
    assert!(!queue.finish(a));
    assert_eq!(queue.restore(&owner), None);
    queue.minimise(false);
    assert!(queue.visible());
    assert!(queue.finish(b));
    assert_eq!(queue.restore(&owner), saved);
    assert_eq!(queue.restore(&owner), None);
    let t = queue.ask(prompt("Three", Answer::Notice), saved).unwrap();
    owner.remove(saved.unwrap());
    queue.finish(t);
    assert_eq!(queue.restore(&owner), None);
    let t = queue.ask(prompt("Four", Answer::Notice), saved).unwrap();
    queue.owner_closed();
    assert!(!queue.finish(t));
    assert!(queue.front().is_none());
    assert_eq!(queue.ask(prompt("Five", Answer::Notice), None), None);
}
#[test]
fn sized_pages_keep_their_title_and_owner_shape() {
    // DashboardActions.cs 1431 and SoftChrome.cs 651-678, 2242-45.
    use car_platform::ui::frame::{Button, Corner, Grip, Hit, hit};
    let mut d = prompt(
        "",
        Answer::Page {
            width: 640.,
            height: 420.,
            sizing: Sizing::Resizable { minimum: (0., 0.) },
            maximise: Some("Maximise"),
        },
    );
    assert_eq!((d.room.width, d.room.height), (640, 420 + 8 + 26 + 8));
    let disabled = d.caption().minimise.expect("disabled partner");
    assert!(!disabled.on);
    let pos = d.caption().maximise.unwrap().at;
    assert_eq!(disabled.at.w, pos.w);
    assert_eq!(disabled.at.h, 26);
    assert!(disabled.at.x + disabled.at.w <= pos.x);
    assert_eq!(
        hit((pos.x, pos.y), (640, 462), Grip::Fixed, &d.caption()),
        Hit::Button(Button::Maximise)
    );
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let check = |d: &Dialog| {
        let mut checks = super::Checks::new(1., Flow::default());
        checks.dialog(d, &setter, TextSize::default());
        checks.lines
    };
    assert!(check(&d).is_empty(), "{:?}", check(&d));
    d.maximise = Some(d.close);
    assert!(check(&d).iter().any(|s| s.contains("maximise")));
    // SoftChrome.cs 2961-66, 3018-32, 3053-62. Premultiplied BGRA.
    for design in Design::ALL {
        let theme = Theme::new(Appearance::Light, design, None);
        let ink = veil(&theme, 255).unwrap();
        for corner in [Corner::Squircle, Corner::Square, Corner::Round] {
            let mut bytes = vec![0; 4 * 120 * 80];
            shade(&mut bytes, (120, 80), 1., &theme, corner, ink);
            let a = |x: usize, y: usize| bytes[4 * (y * 120 + x) + 3];
            assert_eq!(a(60, 40), 51);
            assert_eq!(a(0, 0), a(119, 79));
            let pixels = bytes.as_chunks::<4>().0;
            if corner == Corner::Round
                || corner == Corner::Squircle && theme.radius(crate::theme::Corner::Card, 80.) > 0.
            {
                assert_eq!(a(0, 0), 0);
                assert!(pixels.iter().any(|p| p[3] > 0 && p[3] < 51));
            }
            assert!(pixels.iter().all(|p| p[..3].iter().all(|v| *v <= p[3])));
        }
    }
}

#[test]
fn fade_and_veil() {
    // SoftChrome.cs 2448-58, 2814-21, 2839. SoftTheme.cs 1444.
    let c = Clock::new(Motion::All);
    let mut fade = Fade::default();
    assert_eq!(fade.step(&c), 0);
    // SoftChrome.cs 2343-57, 2448-51. The opening policy is sampled once.
    c.set_motion(Motion::Nothing);
    c.tick(Duration::from_secs(1));
    assert_eq!(fade.step(&c), Fade::alpha(Duration::from_millis(2 * 15)));
    for i in 1..=10 {
        c.tick(Duration::from_millis(1000 + 15 * i));
        let t = ((30 + 15 * i) as f64 / 160.).min(1.);
        assert_eq!(
            fade.step(&c),
            (255. * car_brand::motion::ease(t)).round_ties_even() as u8
        );
    }
    assert!(!fade.moving());
    assert_eq!(Fade::alpha(TRANSITION), 255);
    assert_eq!(Fade::default().step(&Clock::new(Motion::Nothing)), 255);
    let black = Colour::rgb(0, 0, 0);
    let white = Colour::rgb(255, 255, 255);
    let hc = Appearance::Contrast(SystemColours {
        window: black,
        window_text: white,
        control: black,
        window_frame: white,
        grey_text: white,
        highlight: white,
        highlight_text: black,
    });
    for design in Design::ALL {
        assert_eq!(veil(&Theme::new(hc, design, None), 255), None);
        for (a, full, t) in [
            (Appearance::Light, 51, Token::Ink),
            (Appearance::Dark, 82, Token::ShadowDark),
        ] {
            let theme = Theme::new(a, design, None);
            let ink = theme.colour(t);
            assert_eq!(veil(&theme, 255), Some([full, ink.r, ink.g, ink.b]));
            assert_eq!(veil(&theme, 0).unwrap()[0], 0);
            assert_eq!(
                veil(&theme, 127).unwrap()[0],
                (f64::from(full) * 127. / 255.).round() as u8
            );
        }
    }
}

#[test]
fn winforms_keys() {
    // DashboardActions.cs 187-209, SoftFields.cs 100-130, InstallerWindow.cs 1663.
    use crate::controls::{Ability, Control};
    use crate::dialog::AnswerButton;
    let c = Clock::new(Motion::Nothing);
    let mut d = prompt("Choose", question(Weight::Primary));
    let (a, b) = (d.accept.unwrap(), d.cancel.unwrap());
    assert_eq!(d.stops(), [a, b]);
    assert!(d.tree.pixels(a).x > d.tree.pixels(b).x);
    assert_ne!(
        d.tree
            .get::<AnswerButton>(a)
            .unwrap()
            .touch()
            .press()
            .focus(),
        crate::controls::Focus::Away
    );
    d.key(&c, key(32));
    d.activation(&c, false);
    d.activation(&c, true);
    assert_eq!(
        d.key(
            &c,
            Key {
                down: false,
                ..key(32)
            }
        ),
        None
    );
    d.tree
        .change::<AnswerButton>(a, |x| x.set_ability(&c, Ability::Off));
    assert_eq!(d.key(&c, key(13)), None);
    assert_eq!(d.focus, Some(b));
    // SoftChrome.cs 2167-74 only falls back to Close without a CancelButton.
    d.tree
        .change::<AnswerButton>(b, |x| x.set_ability(&c, Ability::Off));
    assert_eq!(d.key(&c, key(27)), None);
    d.tree.remove(b);
    assert_eq!(d.key(&c, key(27)), Some(Outcome::Cancel));
    let long = prompt(
        "Choose",
        Answer::Question {
            accept: "&Remove this item and all of its remaining contents",
            cancel: "&Keep everything",
            weight: Weight::Plain,
            start_on_cancel: false,
        },
    );
    assert!(long.tree.pixels(long.accept.unwrap()).y < long.tree.pixels(long.cancel.unwrap()).y);
    assert_eq!(long.character('k', false), Some(Outcome::Cancel));
    assert_eq!(long.character('r', true), Some(Outcome::Accept));
}

#[test]
fn scaled_title() {
    // SettingsApp.cs 898-903, 1632,1650-55. SoftChrome.cs 1929,1969-73,2220-36.
    let drawing = Drawing::new().unwrap();
    let skin = crate::paint::Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        text: TextSize::new(1.5),
        scale: 1.,
    };
    let flow = Flow::default();
    let mut d = Dialog::build(
        Prompt {
            title: "Alpha",
            body: "Sure?",
            close: "Close",
            answer: question(Weight::Primary),
        },
        &setter,
        m,
        flow,
        &skin,
    )
    .unwrap();
    let close = d.tree.pixels(d.close);
    assert_eq!((close.w, close.h, close.y), (51, 39, 12));
    let h = crate::chrome::header_at(
        car_platform::ui::Pixels::new(0, 0, 1200, 114),
        car_platform::ui::dpi::Dpi::PLAIN,
        flow,
        [30, 24],
        m.text,
    );
    assert_eq!(h.light.w, 42);
    assert_eq!(h.headline.y + h.headline.h, h.detail.y - 3);
    assert_eq!(h.headline.h, 30);
    let mut room = d.room;
    room.width += 120;
    for title in [
        "",
        "Wide heading",
        "Long heading repeated ".repeat(50).as_str(),
    ] {
        d.arrange(&setter, m, room, title).unwrap();
        assert_eq!(d.name(), title);
        let mut checks = super::Checks::new(1., flow);
        checks.dialog(&d, &setter, m.text);
        assert!(checks.lines.is_empty(), "{:?}", checks.lines);
    }
}

#[test]
fn optional_check() {
    // DashboardActions.cs 113-26,155-76. Both wordings reserve their space.
    let drawing = Drawing::new().unwrap();
    let skin = crate::paint::Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 1.,
    };
    let c = Clock::new(Motion::Nothing);
    let other = "Different words ".repeat(500);
    let mut d = Dialog::with_choice(
        Prompt {
            title: "Question",
            body: "First",
            close: "Close",
            answer: question(Weight::Primary),
        },
        Some(Choice {
            label: "Include",
            checked: false,
            when_checked: &other,
        }),
        &setter,
        m,
        Flow::default(),
        &skin,
    )
    .unwrap();
    let at = d.tree.pixels(d.body);
    assert_eq!(at.h, 240);
    let check = d.choice.unwrap();
    d.focus(&c, check, crate::controls::By::Keyboard);
    d.key(&c, key(32));
    d.key(
        &c,
        Key {
            down: false,
            ..key(32)
        },
    );
    assert_eq!(d.checked(), Some(true));
    assert_eq!(d.tree.get::<Editor>(d.body).unwrap().value(), other);
    assert_eq!(d.tree.pixels(d.body), at);
}

/// test_gui_v0626_window_fixes: minimising the window under a dialog and bringing it back leaves the dialog open, with what
/// was typed in it.
#[test]
#[ignore = "under gui_lock, both windows stay hidden"]
fn what_was_typed_outlives_a_minimised_owner() {
    use car_platform::ui::{
        Pixels,
        frame::Sizes,
        window::{
            Event, Id, Kind, Plan, Receiver, Window,
            modal::{Observer, Signal},
        },
    };
    use std::{cell::RefCell, rc::Rc};
    struct Sink;
    impl Receiver for Sink {
        fn event(&mut self, _: Id, _: Event) {}
    }
    let sink = Rc::new(RefCell::new(Sink));
    let work = Pixels::new(-12000, -12000, 800, 600);
    let plan = Plan {
        kind: Kind::Main,
        title: "Example",
        at: work,
        sizes: Sizes::new((800., 600.), (0., 0.)),
        framed: None,
    };
    let owner = Rc::new(Window::new(plan, &sink).unwrap());
    let mut d = prompt(
        "",
        Answer::Page {
            width: 400.,
            height: 200.,
            sizing: Sizing::Fixed,
            maximise: None,
        },
    );
    let field = Editor::new(crate::edit::Field::new(crate::edit::Kind::Multi, "Words"));
    let id = d.tree.add(d.body, Style::default(), Some(Box::new(field)));
    let id = id.unwrap();
    let clock = Rc::new(Clock::new(Motion::Nothing));
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let s = Session::ask(&owner, &sink, d, work, &theme, clock, None).unwrap();
    s.with_dialog(|d| {
        d.tree.change::<Editor>(id, |e| {
            e.load("typed");
            None
        })
    });
    let number = s.with_window(Window::number);
    for signal in [
        Signal::Minimise,
        Signal::Restore,
        Signal::Minimise,
        Signal::Restore,
    ] {
        s.notify(true, signal);
        assert_eq!(s.take(s.ticket), None);
        assert_eq!(s.with_window(Window::number), number);
        assert!(!owner.enabled());
        let words = s.with_dialog(|d| d.tree.get::<Editor>(id).unwrap().value().to_owned());
        assert_eq!(words.as_deref(), Some("typed"));
    }
    s.notify(false, Signal::Close);
    assert_eq!(s.take(s.ticket), Some(Outcome::Cancel));
    assert!(owner.enabled() && !owner.visible());
}

#[test]
#[ignore = "under gui_lock, all three windows stay hidden"]
fn hidden_sessions() {
    // SoftChrome.cs 2185-96, 2284-2317. DashboardActions.cs 179-218.
    use car_platform::ui::{
        Pixels,
        frame::Sizes,
        window::{Event, Id, Kind, Plan, Receiver, Window},
    };
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };
    struct Sink;
    impl Receiver for Sink {
        fn event(&mut self, _: Id, _: Event) {}
    }
    let sink = Rc::new(RefCell::new(Sink));
    let work = Pixels::new(-12000, -12000, 800, 600);
    let owner = Rc::new(
        Window::new(
            Plan {
                kind: Kind::Main,
                title: "Example",
                at: work,
                sizes: Sizes::new((800., 600.), (0., 0.)),
                framed: None,
            },
            &sink,
        )
        .unwrap(),
    );
    let light = Theme::new(Appearance::Light, Design::Soft, None);
    let dark = Theme::new(Appearance::Dark, Design::Soft, None);
    let c = Rc::new(Clock::new(Motion::Nothing));
    let drawn = Cell::new(&light);
    let ask = |answer| {
        Session::ask(
            &owner,
            &sink,
            prompt("Example", answer),
            work,
            drawn.get(),
            c.clone(),
            None,
        )
        .unwrap()
    };
    let parent = ask(question(Weight::Primary));
    let child = parent
        .nested(&sink, prompt("Note", Answer::Notice), work, &dark)
        .unwrap()
        .unwrap();
    assert_eq!(parent.with_window(Window::enabled), Some(false));
    // SoftTheme.cs DialogBar: Windows' frame round each is as dark as what is in it.
    assert_eq!(parent.with_window(Window::is_dark), Some(false));
    assert_eq!(child.with_window(Window::is_dark), Some(true));
    assert_eq!(child.take(child.ticket), None);
    child.key(key(27));
    child.key(key(27));
    assert_eq!(child.take(parent.ticket), None);
    assert_eq!(child.take(child.ticket), Some(Outcome::Cancel));
    assert_eq!(child.take(child.ticket), None);
    assert_eq!(parent.with_window(Window::enabled), Some(true));
    parent.key(key(13));
    parent.key(key(27));
    assert_eq!(parent.take(parent.ticket), Some(Outcome::Accept));
    assert_eq!(parent.take(parent.ticket), None);
    assert!(owner.enabled());
    drawn.set(&dark);
    let lost = ask(Answer::Notice);
    assert_eq!(lost.with_window(Window::is_dark), Some(true));
    drop(sink);
    lost.with_window(|w| w.set_title("Closed"));
    assert_eq!(lost.take(lost.ticket), Some(Outcome::Cancel));
    assert!(owner.enabled());
}

#[test]
fn every_dialog_child_changes_sides_with_its_title() {
    use car_platform::ui::frame::Bounds;
    let drawing = Drawing::new().unwrap();
    let skin = crate::paint::Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    for locale in ["ar", "fa", "he"] {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            for page in 0..4 {
                let positions = |flow| {
                    let setter = Typesetter::new(
                        &drawing,
                        locale,
                        if flow == Flow::RightToLeft {
                            Reading::RightToLeft
                        } else {
                            Reading::LeftToRight
                        },
                    );
                    let m = Measuring {
                        measure: &setter,
                        text: TextSize::default(),
                        scale,
                    };
                    let answer = match page {
                        0 => Answer::Notice,
                        1 => question(Weight::Plain),
                        _ => Answer::Page {
                            width: 640.,
                            height: 400.,
                            sizing: Sizing::Fixed,
                            maximise: (page == 3).then_some("Maximize"),
                        },
                    };
                    let d = Dialog::build(
                        Prompt {
                            // Isolate geometry from the glyph-dependent optical inset.
                            title: "",
                            body: "Body",
                            close: "Close",
                            answer,
                        },
                        &setter,
                        m,
                        flow,
                        &skin,
                    )
                    .unwrap();
                    let mut rects = vec![];
                    d.tree.walk(|node| rects.push(d.tree.pixels(node.id)));
                    (d.room.width, rects)
                };
                let (width, left) = positions(Flow::LeftToRight);
                let (other, right) = positions(Flow::RightToLeft);
                assert_eq!(width, other);
                assert_eq!(left.len(), right.len());
                for (a, b) in left.into_iter().zip(right) {
                    assert!(
                        (a.w - b.w).abs() <= 1 && a.y == b.y && a.h == b.h,
                        "{locale} {scale} {page} {a:?} {b:?}"
                    );
                    if a.w > 0 {
                        assert!(
                            (a.x + b.right() - width).abs() <= 1,
                            "{locale} {scale} {a:?} {b:?}"
                        );
                    }
                }
            }
        }
    }
}
