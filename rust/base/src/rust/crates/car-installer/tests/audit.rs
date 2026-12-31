use car_installer::{
    native::typesetter,
    view::Layout,
    window::{Action, Window},
    *,
};
use car_platform::ui::{Colour, Drawing};
use car_ui::{
    audit::audit,
    clock::Clock,
    layout::{Flow as Direction, Measuring},
    paint::Skin,
    theme::{Appearance, Design, SystemColours, TextSize, Theme},
};
use std::time::Duration;

fn cases(locale: &str) -> Vec<Window> {
    let base = Facts {
        home: r"C:\Users\ExampleUser\.codex-auto-resume".into(),
        version: "0.6.29-beta.3".into(),
        from: "0.6.28".into(),
        accounts: true,
        shortcut: true,
        ..Default::default()
    };
    let fresh = Flow::setup(base.clone(), &[]);
    let advanced = Flow::setup(
        Facts {
            edition: Edition::Advanced,
            choices_left: true,
            ..base.clone()
        },
        &[],
    );
    let switch = Flow::setup(
        Facts {
            installed: Some(Edition::Advanced),
            inside: Some("Codex".into()),
            ..base.clone()
        },
        &[],
    );
    let upgrade = Flow {
        notes: Some("## v0.6.29".into()),
        ..Flow::setup(
            Facts {
                installed: Some(Edition::Standard),
                ..base.clone()
            },
            &[],
        )
    };
    let repair = Flow::setup(
        Facts {
            installed: Some(Edition::Standard),
            from: base.version.clone(),
            ..base.clone()
        },
        &[],
    );
    let remove = Flow::setup(base.clone(), &["-Uninstall"]);
    let update = Flow::update(base.clone(), false);
    let reverse = Flow::setup(
        Facts {
            installed: Some(Edition::Standard),
            edition: Edition::Advanced,
            ..base.clone()
        },
        &[],
    );
    let pick = Flow::update(base, true);
    let mut cases = Vec::new();
    let clock = Clock::at_moment(Duration::ZERO);
    for f in [
        fresh,
        advanced,
        switch,
        reverse,
        upgrade,
        repair,
        remove.clone(),
        update.clone(),
        pick,
    ] {
        for &page in f.pages() {
            let mut w = Window::new(f.clone(), Words::new(locale));
            if page == Page::Confirm && f.maintaining {
                w.flow.choose(true)
            }
            w.page = page;
            if page == Page::Progress {
                w.warning = f.another;
                w.log_shown = !f.repair();
            }
            if page == Page::Finish {
                w.ended(&clock, if f.edition_change() { 42 } else { 0 }, true);
                assert_eq!(w.page, page)
            }
            w.focus = w.tabs().first().copied();
            cases.push(w)
        }
    }
    for (line, code) in [
        ("The watcher was not running before this update", 0),
        ("The watcher had ended unexpectedly before this repair", 0),
        ("The watcher could not be confirmed running", 0),
        ("The previous version of the watcher was asked to stop", 0),
        (
            "[!]  Another shortcut with the same name is on the Desktop",
            0,
        ),
        ("[!]  The desktop shortcut could not be changed", 0),
        (
            "[x]  A security program on this PC stopped or removed codex-auto-resume.exe.",
            1,
        ),
        ("", 14),
        ("", -1),
        ("", -2),
    ] {
        let mut w = Window::new(update.clone(), Words::new(locale));
        w.hear(&clock, line);
        w.ended(&clock, code, false);
        assert_eq!(w.page, Page::Finish);
        cases.push(w);
    }
    for code in [0, -2] {
        let mut w = Window::new(remove.clone(), Words::new(locale));
        w.hear(&clock, "[!]  Codex did not answer within 5 minutes");
        w.ended(&clock, code, false);
        cases.push(w);
    }
    cases
}

#[test]
fn all_sheets_fit_and_their_controls_have_names() {
    let drawing = Drawing::new().unwrap();
    let white = Colour::rgb(255, 255, 255);
    let black = Colour::rgb(0, 0, 0);
    let contrast = Appearance::Contrast(SystemColours {
        window: black,
        window_text: white,
        window_frame: white,
        control: black,
        grey_text: white,
        highlight: white,
        highlight_text: black,
    });
    let mut skins = Vec::new();
    for design in Design::ALL {
        for appearance in [Appearance::Light, Appearance::Dark, contrast] {
            skins.push(Skin::new(&drawing, Theme::new(appearance, design, None)));
        }
    }
    let clock = Clock::at_moment(Duration::ZERO);
    let mut count = 0;
    for &locale in car_words::l10n::OFFERED {
        let flow = Direction::of(locale);
        let setter = typesetter(&drawing, locale, flow);
        let windows = cases(locale);
        for display in [1., 1.25, 1.5, 1.75, 2.] {
            for factor in [1., 1.5, 2.25] {
                // As in the shell the room scale already includes fitted text.
                let measure = Measuring {
                    measure: &setter,
                    text: TextSize::default(),
                    scale: display * factor,
                };
                for w in &windows {
                    let place = format!(
                        "{locale} {display} x {factor} {:?} {:?}",
                        w.flow.mode, w.page
                    );
                    // Sheet geometry is independent of colour and depth.
                    let mut v = Layout {
                        measure,
                        flow,
                        theme: skins[0].theme(),
                        work_height: 0,
                        commands: ["Minimise", "Maximise", "Close"].map(str::to_owned),
                    }
                    .build(w);
                    v.tree.settle(&clock);
                    for skin in &skins {
                        let errors = audit(&place, &v.tree, skin, measure, flow);
                        assert!(errors.is_empty(), "{}", errors.join("\n"));
                        count += 1;
                    }
                    assert!(measure.measure.take_failed().is_none(), "{place}");
                    let (nodes, focused) = v.read(w, &clock);
                    assert!(focused.is_some(), "{place}");
                    for action in w.tabs() {
                        let id = v
                            .node(action)
                            .unwrap_or_else(|| panic!("{place} {action:?}"));
                        assert!(
                            nodes.iter().any(|n| car_ui::tree::NodeId::of(n.key) == id
                                && !n.said.name.trim().is_empty()),
                            "{place} {action:?}"
                        );
                    }
                    assert_eq!(v.bar.is_some(), w.page == Page::Progress);
                    assert_eq!(v.node(Action::Log).is_some(), w.enabled(Action::Log));
                }
            }
        }
    }
    assert_eq!(count, 2970 * cases("en").len())
}

#[test]
fn every_page_and_finish_mirrors_the_same_words_on_each_display() {
    let drawing = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let clock = Clock::at_moment(Duration::ZERO);
    for locale in ["ar", "he", "fa"] {
        let mut windows = cases(locale);
        for page in [
            Page::Welcome,
            Page::Options,
            Page::Maintain,
            Page::Confirm,
            Page::Progress,
            Page::Notes,
            Page::Finish,
        ] {
            assert!(windows.iter().any(|w| w.page == page), "{page:?}");
        }
        for w in cases(locale).into_iter().filter(|w| w.page == Page::Finish) {
            for code in [0, 9, STILL_RUNNING, NOT_STARTED] {
                let mut finish = Window::new(w.flow.clone(), Words::new(locale));
                finish.ended(&clock, code, false);
                assert_eq!(finish.page, Page::Finish);
                windows.push(finish);
            }
        }
        let setter = typesetter(&drawing, locale, Direction::of(locale));
        for display in [1., 1.25, 1.5, 1.75, 2.] {
            for text in [1., 1.5, 2.25] {
                let scale = display * text;
                let mut compared = 0;
                for w in &windows {
                    let boxes = |flow| {
                        let view = Layout {
                            measure: Measuring {
                                measure: &setter,
                                text: TextSize::default(),
                                scale,
                            },
                            flow,
                            theme: &theme,
                            work_height: 0,
                            commands: ["Minimise", "Maximise", "Close"].map(str::to_owned),
                        }
                        .build(w);
                        assert_eq!(view.room.width, (600. * scale).round_ties_even() as i32);
                        let mut all = Vec::new();
                        view.tree.walk(|node| {
                            if let Some(widget) = node.widget {
                                all.push((
                                    widget.said().name.to_string(),
                                    view.tree.pixels(node.id),
                                ));
                            }
                        });
                        (view.room, all)
                    };
                    let (room, left) = boxes(Direction::LeftToRight);
                    let (rtl, right) = boxes(Direction::RightToLeft);
                    assert_eq!(
                        (room.width, room.height, left.len()),
                        (rtl.width, rtl.height, right.len())
                    );
                    for ((name, a), (other, b)) in left.into_iter().zip(right) {
                        assert_eq!(name, other);
                        assert_eq!((a.y, a.w, a.h), (b.y, b.w, b.h));
                        assert!(
                            (room.width - a.x - a.w - b.x).abs() <= 1,
                            "{locale} {scale} {:?} {name} {a:?} {b:?}",
                            w.page
                        );
                        compared += 1;
                    }
                }
                assert!(compared > 300);
            }
        }
    }
}
