use super::work::{routes, running, transcript};
use super::*;
use crate::{
    log::Log,
    native::typesetter,
    sheet::Measures,
    view::{Layout, View},
};
use car_platform::ui::{Drawing, Pixels};
use car_ui::{
    access::Value,
    audit::audit,
    chrome::Spoken,
    combo::Combo,
    controls::{
        button::{Button, Weight},
        check::Check,
    },
    layout::{Flow as Direction, Measuring},
    paint::Skin,
    theme::{Appearance, Design, Role, TextSize, Theme, Token},
    tree::{Change, Label, NodeId, Widget},
};

pub(super) fn measure(locale: &str, scale: f32, run: impl FnOnce(Layout<'_>, &Skin)) {
    let d = Drawing::new().unwrap();
    let skin = Skin::new(&d, Theme::new(Appearance::Light, Design::Soft, None));
    let flow = Direction::of(locale);
    let setter = typesetter(&d, locale, flow);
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
    run(layout, &skin)
}

pub(super) fn header(w: &Window, expected: State) {
    measure(w.words.0, 1., |layout, _| {
        let view = layout.build(w);
        let lamp = view
            .tree
            .get::<Spoken<car_ui::light::Light>>(view.light)
            .unwrap();
        assert_eq!(lamp.0.state(), expected);
    })
}

fn named(v: &View, w: &Window, c: &Clock, name: &str) -> NodeId {
    let nodes = v.read(w, c).0;
    NodeId::of(
        nodes
            .iter()
            .find(|n| n.said.name == name)
            .unwrap_or_else(|| panic!("missing {name}"))
            .key,
    )
}

#[test]
fn counted_progress_speaks_the_same_whole_percent_as_the_range() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    measure("en", 1., |layout, _| {
        let c = Clock::at_moment(Duration::ZERO);
        let mut w = running(routes()[0].clone(), &c);
        w.hear(&c, "Copying the program files into place");
        let v = layout.build(&w);
        for (line, percent) in [
            ("progress: files 0/4", 50),
            ("progress: files 1/4", 52),
            ("progress: files 2/4", 55),
            ("progress: files 4/4", 60),
        ] {
            w.hear(&c, line);
            let nodes = v.read(&w, &c).0;
            let bar = nodes
                .iter()
                .find(|n| Some(NodeId::of(n.key)) == v.bar)
                .unwrap();
            assert_eq!(bar.said.help, format!("{percent}%"));
            assert!(matches!(bar.said.value,Value::Range{at,..} if at==f64::from(percent)));
        }
    })
}

#[test]
fn welcome_points_and_the_language_list_follow_the_preferred_language() {
    let c = Clock::at_moment(Duration::ZERO);
    for (languages, locale) in [
        (["zz-ZZ", "ar-SA"], "en"),
        (["ar-SA", "en-US"], "ar"),
        (["ko-KR", "en-US"], "ko"),
        (["en-US", "ar"], "en"),
    ]
    .into_iter()
    .chain(
        car_words::l10n::OFFERED
            .iter()
            .map(|&tag| ([tag, "en"], tag)),
    ) {
        let words = Words::resolve(None, &languages.map(str::to_owned));
        assert_eq!(words.0, locale);
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            measure(locale, scale, |layout, _| {
                let w = Window::new(Flow::setup(Facts::default(), &[]), words);
                let v = layout.build(&w);
                let picker = v.node(Action::Language).unwrap();
                let combo = v.tree.get::<Combo>(picker).unwrap();
                let names = car_words::l10n::offered_endonyms();
                assert_eq!(
                    combo.items(),
                    names.iter().map(|(_, s)| s.to_string()).collect::<Vec<_>>()
                );
                assert_eq!(
                    combo.selected(),
                    car_words::l10n::OFFERED.iter().position(|&l| l == locale)
                );
                let mut last = v.tree.pixels(v.node(Action::Guide).unwrap());
                for (i, key) in ["notices", "resumes", "message"].into_iter().enumerate() {
                    let title = words.say(&format!("installer.welcome.{key}"));
                    let id = named(&v, &w, &c, &title);
                    let r = v.tree.pixels(id);
                    assert!(r.y >= last.y + last.h);
                    let reference = Label::new(&title, Role::Name, Token::Ink);
                    assert_eq!(
                        v.tree
                            .get::<Label>(id)
                            .unwrap()
                            .widths(&layout.measure)
                            .ideal,
                        reference.widths(&layout.measure).ideal
                    );
                    last = v.tree.pixels(named(
                        &v,
                        &w,
                        &c,
                        &words.say(&format!("installer.welcome.{key}_help")),
                    ));
                    let disc = v.tree.pixels(named(&v, &w, &c, &(i + 1).to_string()));
                    assert_eq!((r.x, r.w), (last.x, last.w));
                    assert!((disc.y * 2 + disc.h - r.y - last.y - last.h).abs() <= 2);
                }
                assert!(last.y + last.h <= v.tree.pixels(picker).y);
            });
        }
    }
    for f in routes().into_iter().skip(2) {
        let w = make(f);
        for &page in w.flow.pages() {
            assert!(w.rows(page).iter().all(|r| {
                !matches!(r.item, Item::Point(..))
                    && ["heading", "what", "guide", "notices", "resumes", "message"]
                        .iter()
                        .all(|k| r.text != w.words.say(&format!("installer.welcome.{k}")))
            }));
        }
    }
}

#[test]
fn components_have_rules_and_align_on_either_side_or_stack() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    let mut seen = [false; 2];
    for &locale in car_words::l10n::OFFERED {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            measure(locale, scale, |layout, _| {
                for edition in [Edition::Standard, Edition::Advanced] {
                    let mut w = Window::new(
                        Flow::setup(
                            Facts {
                                edition,
                                ..Default::default()
                            },
                            &[],
                        ),
                        Words::new(locale),
                    );
                    w.press(Action::Forward, &c);
                    let v = layout.build(&w);
                    let rows = w.rows(w.page);
                    let say = |key: &str| w.words.say(&format!("installer.options.{key}"));
                    let mut index = rows
                        .iter()
                        .position(|r| r.text == say("installed"))
                        .unwrap()
                        + 1;
                    for key in ["watcher", "dashboard", "plugin_name", "advanced"] {
                        if key == "advanced" && edition == Edition::Standard {
                            break;
                        }
                        assert_eq!(rows[index].text, say(key));
                        let Item::Pair(help) = &rows[index].item else {
                            panic!()
                        };
                        let a = v.tree.pixels(named(&v, &w, &c, &say(key)));
                        let b = v.tree.pixels(named(&v, &w, &c, help));
                        let (left, right) = if matches!(locale, "ar" | "he" | "fa") {
                            (b, a)
                        } else {
                            (a, b)
                        };
                        assert_eq!(left.x, v.inner.x);
                        assert_eq!(right.x + right.w, v.inner.x + v.inner.w);
                        if a.y == b.y {
                            seen[0] = true;
                            assert!(left.x + left.w < right.x)
                        } else {
                            seen[1] = true;
                            assert!(b.y >= a.y + a.h);
                            assert_eq!(a.w, b.w)
                        }
                        assert!(matches!(rows[index + 1].item, Item::Rule));
                        index += 2;
                    }
                    assert_eq!(rows[index].text, say("no_admin"));
                }
            })
        }
    }
    assert_eq!(seen, [true, true]);
}

#[test]
fn notes_reach_the_editor_with_word_boundaries_intact() {
    measure("en", 1., |layout, _| {
        let c = Clock::at_moment(Duration::ZERO);
        let mut w = running(routes()[2].clone(), &c);
        w.ask(
            &c,
            Some("### Changes\n- **One** wrapped\n  [item](link) with `code`\n- *Next*".into()),
        );
        let expected = "Changes\r\n\r\n• One wrapped item with code\r\n• Next";
        assert!(
            w.rows(Page::Notes)
                .iter()
                .any(|r| matches!(r.item, Item::Area(Action::Notes)) && r.text == expected)
        );
        let v = layout.build(&w);
        let editor = v.tree.get::<Log>(v.node(Action::Notes).unwrap()).unwrap();
        assert_eq!(editor.display(), expected.replace("\r\n", "\n"));
    })
}

#[test]
fn the_options_audit_names_both_oversize_controls() {
    measure("en", 1., |layout, skin| {
        let c = Clock::at_moment(Duration::ZERO);
        let mut w = make(Flow::setup(
            Facts {
                installed: Some(Edition::Advanced),
                ..Default::default()
            },
            &[],
        ));
        w.press(Action::Forward, &c);
        let mut v = layout.build(&w);
        let check = v.node(Action::Change).unwrap();
        let button = v.node(Action::Forward).unwrap();
        v.tree.change::<Spoken<Check>>(check, |b| {
            b.0 = Check::new("C".repeat(300), false);
            Some(Change::Look)
        });
        v.tree.change::<Spoken<Button>>(button, |b| {
            b.0 = Button::new("B".repeat(300), Weight::Primary);
            Some(Change::Look)
        });
        v.tree.settle(&c);
        let errors = audit("Options", &v.tree, skin, layout.measure, layout.flow);
        for key in ["CCCCC", "BBBBB"] {
            assert!(
                errors
                    .iter()
                    .any(|e| e.starts_with("Options/") && e.contains(key) && e.contains("needs")),
                "{errors:?}"
            );
        }
    })
}

#[test]
fn every_page_uses_the_tallest_measured_sheet() {
    for &locale in car_words::l10n::OFFERED {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            measure(locale, scale, |layout, _| {
                let same = Facts {
                    installed: Some(Edition::Standard),
                    version: "2".into(),
                    from: "2".into(),
                    ..Default::default()
                };
                for f in routes().into_iter().chain([
                    Flow::setup(same.clone(), &[]),
                    Flow::setup(
                        Facts {
                            edition: Edition::Advanced,
                            ..same
                        },
                        &[],
                    ),
                ]) {
                    let mut w = Window::new(f, Words::new(locale));
                    for &page in w.flow.pages() {
                        w.page = page;
                        let v = layout.build(&w);
                        let px = |n: i32| (n as f32 * scale).round_ties_even() as i32;
                        let m = Measures {
                            m: layout.measure,
                            flow: layout.flow,
                            width: px(600) - 4 * px(16),
                        };
                        let tallest = w
                            .flow
                            .pages()
                            .iter()
                            .map(|&p| m.sheet(&w, p).least())
                            .max()
                            .unwrap();
                        let header =
                            px(28).max(m.line(Role::Display) + m.line(Role::Body) + px(2)) + px(32);
                        let buttons =
                            px(car_brand::checkbox::LAYOUT.at("button_height").f() as i32);
                        let need = 4 * px(16) + header + px(32) + tallest + buttons;
                        assert_eq!((v.room.width, v.room.height), (px(600), need.max(px(600))));
                        // The released square-client cases are 100, 150 and 200 percent.
                        if matches!(locale, "en" | "ko") && matches!(scale, 1.0 | 1.5 | 2.0) {
                            assert_eq!(
                                v.room.height,
                                px(600),
                                "{locale} {scale} {page:?} {:?}",
                                w.flow.mode
                            )
                        }
                    }
                }
            })
        }
    }
}

fn steps(v: &View, w: &Window, c: &Clock) -> Vec<Pixels> {
    w.progress
        .listed(&w.flow)
        .into_iter()
        .map(|(key, _)| {
            v.tree.pixels(named(
                v,
                w,
                c,
                &w.words.say(&format!("installer.steps.{key}")),
            ))
        })
        .collect()
}

#[test]
fn the_log_takes_the_remaining_room_and_steps_tighten_only_as_needed() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    for &locale in car_words::l10n::OFFERED {
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            measure(locale, scale, |layout, _| {
                let mut pitches = vec![];
                for f in routes() {
                    let mut w = running(f, &c);
                    w.words = Words::new(locale);
                    let v = layout.build(&w);
                    let log = v.tree.pixels(v.node(Action::Log).unwrap());
                    let link = v.tree.pixels(v.node(Action::Toggle).unwrap());
                    assert_eq!(
                        named(&v, &w, &c, &w.words.say("installer.log.hide")),
                        v.node(Action::Toggle).unwrap()
                    );
                    let m = Measures {
                        m: layout.measure,
                        flow: layout.flow,
                        width: v.inner.w,
                    };
                    assert_eq!(
                        (log.x, log.w, log.y + log.h),
                        (v.inner.x, v.inner.w, v.inner.y + v.inner.h)
                    );
                    assert!(log.h >= 4 * m.line(Role::Body) + 2 * m.px(12));
                    let rows = steps(&v, &w, &c);
                    let pitch = rows[1].y - rows[0].y;

                    pitches.push(pitch);
                    for pair in rows.windows(2) {
                        assert_eq!(pair[1].y - pair[0].y, pitch);
                        assert!(pair[0].h >= m.px(17), "{pair:?}");
                    }
                    let last = rows.last().unwrap();
                    assert!(link.y - last.y - last.h >= m.px(6));
                    let bar = v.tree.pixels(v.bar.unwrap());
                    assert!(rows[0].y - bar.y - bar.h >= m.px(6));
                }
                if locale == "en" && scale == 1. {
                    assert_eq!(pitches, [23, 21, 19, 23])
                }
            })
        }
    }
}
#[test]
fn real_steps_and_log_toggles_pass_the_sheet_audit() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let c = Clock::at_moment(Duration::ZERO);
    measure("en", 1., |layout, skin| {
        for f in routes() {
            let mut w = running(f, &c);
            w.unpack(&c, 1.);
            for &(line, _, key) in transcript(w.flow.mode) {
                if !w.progress.listed(&w.flow).iter().any(|r| r.0 == key) {
                    continue;
                }
                w.hear(&c, line);
                for shown in [true, false, true] {
                    if w.log_shown != shown {
                        w.press(Action::Toggle, &c);
                    }
                    let mut v = layout.build(&w);
                    assert_eq!(v.node(Action::Log).is_some(), shown);
                    v.tree.settle(&c);
                    let errors = audit("Progress", &v.tree, skin, layout.measure, layout.flow);
                    assert!(errors.is_empty(), "{line}: {errors:?}");
                    let mut bold = vec![];
                    for (step, _) in w.progress.listed(&w.flow) {
                        let text = w.words.say(&format!("installer.steps.{step}"));
                        let id = named(&v, &w, &c, &text);
                        let label = v.tree.get::<Label>(id).unwrap();
                        let expected = Label::new(
                            text,
                            if step == key { Role::Name } else { Role::Body },
                            Token::Ink,
                        );
                        assert_eq!(
                            label.widths(&layout.measure).ideal,
                            expected.widths(&layout.measure).ideal
                        );
                        if label.ink(skin) == Some(skin.colour(Token::Ink)) {
                            bold.push(step)
                        }
                    }
                    assert_eq!(bold, [key]);
                }
            }
        }
    })
}
