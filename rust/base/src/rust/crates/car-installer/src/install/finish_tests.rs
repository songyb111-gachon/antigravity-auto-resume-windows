use super::change_with;
use crate::{
    Facts, Flow, Page, Words,
    folder::Folder,
    pages::Item,
    window::{Action, Effect, Window},
};
use car_ui::clock::Clock;
use std::{fs, path::Path, time::Duration};

fn boxes(w: &Window, page: Page) -> Vec<(String, bool)> {
    w.rows(page)
        .into_iter()
        .filter_map(|row| match row.item {
            Item::Check(Action::Shortcut, on) => Some((row.text, on)),
            _ => None,
        })
        .collect()
}

#[test]
fn only_a_successful_finish_can_offer_a_desktop_change() {
    let clock = Clock::at_moment(Duration::ZERO);
    let repair = Facts {
        installed: Some(crate::Edition::Standard),
        version: "2".into(),
        from: "2".into(),
        ..Default::default()
    };
    for (f, offer) in [
        (Flow::setup(Facts::default(), &[]), true),
        (Flow::setup(repair, &[]), true),
        (Flow::update(Facts::default(), false), true),
        (Flow::setup(Facts::default(), &["-Uninstall"]), false),
        (Flow::update(Facts::default(), true), false),
    ] {
        for code in [-2, -1, 0, 1, 14, 43] {
            for there in [false, true] {
                let mut w = Window::new(f.clone(), Words::new("en"));
                for &page in f.pages() {
                    assert!(boxes(&w, page).is_empty());
                    assert!(!w.enabled(Action::Shortcut));
                }
                w.ended(&clock, code, there);
                assert_eq!(w.page, Page::Finish);
                for &page in f.pages() {
                    let expected = if page == Page::Finish && offer && code == 0 {
                        vec![(
                            if there {
                                "Keep the shortcut on the desktop"
                            } else {
                                "Add a shortcut to the desktop"
                            }
                            .to_owned(),
                            there,
                        )]
                    } else {
                        vec![]
                    };
                    assert_eq!(boxes(&w, page), expected);
                }
                assert_eq!(w.enabled(Action::Shortcut), offer && code == 0);
                assert_eq!(w.press(Action::Forward, &clock), Effect::Closed);
            }
        }
    }
}

#[test]
fn finish_asks_the_installed_program_once_and_handles_refusal() {
    let c = Clock::at_moment(Duration::ZERO);
    for update in [false, true] {
        for (there, action, code, notice) in [
            (false, "make", 0, ""),
            (true, "remove", 0, ""),
            (
                false,
                "make",
                3,
                "Another shortcut with the same name is on the desktop. It was left as it is, and none was made.",
            ),
            (
                false,
                "make",
                1,
                "The desktop shortcut could not be changed. Everything else went on as usual; the log says more.",
            ),
        ] {
            let folder = Folder::fresh(
                &std::env::temp_dir(),
                &format!("car-finish-{}", car_platform::random::token_hex(8).unwrap()),
            )
            .unwrap();
            let home = &folder.path;
            let engine = home.join("app/bin/codex-auto-resume.exe");
            let link = home.join("stand-in.txt");
            let target = home.join("CodexAutoResumeSettings.exe");
            if code != 1 {
                fs::create_dir_all(engine.parent().unwrap()).unwrap();
                fs::write(&engine, b"stand-in").unwrap();
            }
            if there {
                fs::write(&link, target.to_str().unwrap()).unwrap();
            }
            if code == 3 {
                fs::write(&link, b"foreign").unwrap();
            }
            let f = if update {
                Flow::update(Facts::default(), false)
            } else {
                Flow::setup(Facts::default(), &[])
            };
            let mut w = Window::new(f, Words::new("en"));
            w.ended(&c, 0, there);
            assert_eq!(w.press(Action::Shortcut, &c), Effect::None);
            let Effect::Shortcut(change) = w.press(Action::Forward, &c) else {
                panic!("missing request")
            };
            assert_eq!(w.press(Action::Forward, &c), Effect::None);
            let mut starts = 0;
            let (result, output) = change_with(home, change, &mut |spawn, _, _| {
                starts += 1;
                assert_eq!(Path::new(&spawn.argv()[0]), engine);
                assert_eq!(spawn.argv()[1..], ["desktop-shortcut", action]);
                assert_ne!(spawn.flags() & 0x08000000, 0);
                if code == 0 {
                    if action == "make" {
                        fs::write(&link, target.to_str().unwrap()).unwrap();
                    } else {
                        fs::remove_file(&link).unwrap();
                    }
                }
                Ok(code)
            });
            assert_eq!(starts, usize::from(code != 1));
            assert_eq!(result, code);
            let end = w.changed(&c, result, &output);
            if code == 0 {
                assert_eq!(end, Effect::Closed);
                if there {
                    assert!(!link.exists())
                } else {
                    assert_eq!(
                        fs::read(&link).unwrap(),
                        target.to_str().unwrap().as_bytes()
                    )
                }
            } else {
                assert_eq!(end, Effect::None);
                assert!(!w.closed);
                let messages: Vec<_> = w
                    .rows(Page::Finish)
                    .into_iter()
                    .filter(|r| matches!(r.item, Item::Callout))
                    .map(|r| r.text)
                    .collect();
                assert_eq!(messages, [notice]);
                if code == 3 {
                    assert_eq!(fs::read(&link).unwrap(), b"foreign");
                }
                assert_eq!(w.press(Action::Forward, &c), Effect::Closed);
            }
            assert!(w.closed);
        }
    }
}
