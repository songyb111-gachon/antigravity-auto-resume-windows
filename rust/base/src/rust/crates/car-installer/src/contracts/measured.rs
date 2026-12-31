//! Exercise the accessible tree against the actual typesetter, without an HWND.
use super::*;
use crate::{native::typesetter, view::Layout};
use car_platform::ui::Drawing;
use car_ui::{
    access::{Role, Value},
    audit::audit,
    layout::{Flow as Direction, Measuring},
    paint::Skin,
    theme::{Appearance, Design, TextSize, Theme},
    tree::NodeId,
};

#[test]
fn progress_keeps_its_steps_and_speaks_the_count_and_links() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::at_moment(Duration::ZERO);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    for &locale in car_words::l10n::OFFERED {
        let flow = Direction::of(locale);
        let setter = typesetter(&drawing, locale, flow);
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            let facts = Facts {
                version: "0.6.29".into(),
                home: r"C:\Users\ExampleUser\.codex-auto-resume".into(),
                ..Facts::default()
            };
            let mut w = Window::new(Flow::setup(facts, &[]), Words::new(locale));
            let layout = Layout {
                measure: Measuring {
                    measure: &setter,
                    text: TextSize::default(),
                    scale,
                },
                flow,
                theme: skin.theme(),
                work_height: 0,
                commands: ["Minimise", "Maximise", "Close"].map(str::to_owned),
            };
            let welcome = layout.build(&w);
            let width = (600. * scale).round() as i32;
            assert_eq!(welcome.room.width, width);
            assert!(welcome.room.height >= width);
            if matches!(locale, "en" | "ko") && scale <= 2. {
                assert_eq!(welcome.room.height, width)
            }
            let guide = welcome.node(Action::Guide).unwrap();
            let (read, _) = welcome.read(&w, &clock);
            assert!(read.iter().any(|n| NodeId::of(n.key) == guide
                && n.said.role == Role::Link
                && n.said.press.is_some()));
            w.press(Action::Forward, &clock);
            w.press(Action::Forward, &clock);
            w.unpack(&clock, 0.5);
            assert!(w.progress.at > 0.);
            let mut before = None;
            for log in [true, false, true] {
                let v = layout.build(&w);
                assert_eq!(v.room.height, welcome.room.height);
                assert_eq!(v.node(Action::Log).is_some(), log);
                let (nodes, _) = v.read(&w, &clock);
                let id = v.bar.unwrap();
                let bar = nodes.iter().find(|n| NodeId::of(n.key) == id).unwrap();
                let Value::Range {
                    at, least, most, ..
                } = bar.said.value
                else {
                    panic!("no range")
                };
                assert_eq!((least, most), (0., 100.));
                assert_eq!(at, (w.bar.shown(&clock) * 100.).round_ties_even());
                assert!(at > 0.);
                assert_eq!(bar.said.help, format!("{at}%"));
                let steps = nodes
                    .iter()
                    .filter(|n| n.said.role == Role::Image && NodeId::of(n.key) != v.light)
                    .map(|n| v.tree.pixels(NodeId::of(n.key)))
                    .collect::<Vec<_>>();
                assert_eq!(steps.len(), w.progress.listed(&w.flow).len());
                assert_eq!(before.get_or_insert_with(|| steps.clone()), &steps);
                w.press(Action::Toggle, &clock);
            }
        }
    }
}

#[test]
fn either_watcher_notice_fits_at_both_ends_of_the_scale() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::at_moment(Duration::ZERO);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    for &locale in car_words::l10n::OFFERED {
        let flow = Direction::of(locale);
        let setter = typesetter(&drawing, locale, flow);
        for scale in [1., 2., 2.25] {
            for said in [
                "The watcher was not running before this update",
                "The watcher had ended unexpectedly before this repair",
            ] {
                let mut w = Window::new(
                    Flow::update(
                        Facts {
                            version: "0.6.29".into(),
                            ..Facts::default()
                        },
                        false,
                    ),
                    Words::new(locale),
                );
                w.shown(&clock);
                w.hear(&clock, said);
                w.ended(&clock, 0, true);
                assert_eq!(w.page, Page::Finish);
                let measure = Measuring {
                    measure: &setter,
                    text: TextSize::default(),
                    scale,
                };
                let mut v = Layout {
                    measure,
                    flow,
                    theme: skin.theme(),
                    work_height: 0,
                    commands: ["Minimise", "Maximise", "Close"].map(str::to_owned),
                }
                .build(&w);
                v.tree.settle(&clock);
                let errors = audit(locale, &v.tree, &skin, measure, flow);
                assert!(errors.is_empty(), "{}", errors.join("\n"));
            }
        }
    }
}

#[test]
fn each_welcome_disc_centres_on_the_whole_block_at_the_leading_edge() {
    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let mut wrapped = [false; 2];
    for &locale in car_words::l10n::OFFERED {
        let flow = Direction::of(locale);
        let rtl = flow == Direction::RightToLeft;
        let setter = typesetter(&drawing, locale, flow);
        let w = Window::new(Flow::setup(Facts::default(), &[]), Words::new(locale));
        for display in [1., 1.25, 1.5, 1.75, 2.] {
            for text in [1., 1.5, 2.25] {
                let scale = display * text;
                let measure = Measuring {
                    measure: &setter,
                    text: TextSize::default(),
                    scale,
                };
                let v = Layout {
                    measure,
                    flow,
                    theme: &theme,
                    work_height: 0,
                    commands: Default::default(),
                }
                .build(&w);
                let (nodes, _) = v.read(&w, &Clock::at_moment(Duration::ZERO));
                let find = |name: &str| {
                    let n = nodes
                        .iter()
                        .find(|n| n.said.name == name)
                        .unwrap_or_else(|| panic!("{locale} {name}"));
                    v.tree.pixels(NodeId::of(n.key))
                };
                let line = measure.up(measure
                    .measure
                    .font_height(car_ui::theme::Role::Body.style(measure.text)));
                for (i, key) in ["notices", "resumes", "message"].into_iter().enumerate() {
                    let disc = find(&(i + 1).to_string());
                    let title = find(&w.words.say(&format!("installer.welcome.{key}")));
                    let help = find(&w.words.say(&format!("installer.welcome.{key}_help")));
                    assert_eq!((title.x, title.w), (help.x, help.w));
                    assert!(help.y >= title.y + title.h);
                    assert!(
                        (2 * disc.y + disc.h - title.y - help.y - help.h).abs() <= 2,
                        "{locale} {scale} {key}"
                    );
                    let edge = 2 * (16. * scale).round_ties_even() as i32;
                    if rtl {
                        assert_eq!(disc.x + disc.w, v.room.width - edge);
                        assert!(title.x + title.w < disc.x);
                    } else {
                        assert_eq!(disc.x, edge);
                        assert!(title.x > disc.x + disc.w);
                    }
                    wrapped[usize::from(rtl)] |= 2 * help.h > 3 * line;
                }
            }
        }
    }
    assert_eq!(wrapped, [true, true]);
}
