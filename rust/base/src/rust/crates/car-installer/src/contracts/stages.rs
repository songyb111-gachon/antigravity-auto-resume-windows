use super::*;
use car_ui::{
    controls::step::Stage::{Done, Now, Todo},
    render_job::Json,
};

fn catalog(locale: &str) -> Json {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../../codex_auto_resume/locales/{locale}.json"));
    std::fs::read_to_string(path).unwrap().parse().unwrap()
}

#[test]
fn every_step_has_its_own_localized_name_and_spoken_status() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let clock = Clock::at_moment(Duration::ZERO);
    for &locale in car_words::l10n::OFFERED {
        let words = catalog(locale);
        for (flow, order) in work::routes().into_iter().zip([
            "unpack codex prepare files plugin setup check",
            "unpack codex prepare watcher dashboard files plugin setup check",
            "ask download verify prepare watcher dashboard files plugin setup check",
            "unpack dashboard unregister codex_wait remove_plugin remove_files finishing",
        ]) {
            let mut w = work::running(flow, &clock);
            w.words = Words::new(locale);
            let keys: Vec<_> = order.split_whitespace().collect();
            let labels: Vec<_> = keys
                .iter()
                .map(|key| {
                    let name = format!("installer.steps.{key}");
                    words[name.as_str()].as_str().unwrap()
                })
                .collect();
            assert_eq!(
                labels
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len(),
                keys.len(),
                "{locale}"
            );
            if w.flow.unpacks {
                w.unpack(&clock, 1.);
            }
            for &(line, _, key) in work::transcript(w.flow.mode) {
                let Some(active) = keys.iter().position(|&k| k == key) else {
                    continue;
                };
                w.hear(&clock, line);
                let rows = w.rows(Page::Progress);
                let steps: Vec<_> = rows
                    .iter()
                    .filter_map(|r| match &r.item {
                        Item::Step(stage, status) => {
                            Some((r.text.as_str(), *stage, status.as_str()))
                        }
                        _ => None,
                    })
                    .collect();
                assert_eq!(steps.len(), keys.len(), "{line} {locale}");
                for (i, &label) in labels.iter().enumerate() {
                    let (stage, status) = if i == active {
                        (Now, "installer.progress.now")
                    } else if i < active {
                        (Done, "installer.progress.done")
                    } else {
                        (Todo, "installer.progress.todo")
                    };
                    assert_eq!(
                        steps[i],
                        (label, stage, words[status].as_str().unwrap()),
                        "{locale} {line}"
                    );
                }
            }
        }
    }
}

#[test]
fn bypassed_steps_never_reappear_and_the_log_does_not_move_the_steps() {
    let c = Clock::at_moment(Duration::ZERO);
    for &locale in car_words::l10n::OFFERED {
        let words = catalog(locale);
        for scale in [1., 1.25, 1.5, 1.75, 2., 2.25] {
            sheets::measure(locale, scale, |layout, _| {
                for f in work::routes() {
                    let mut w = work::running(f, &c);
                    w.words = Words::new(locale);
                    assert!(w.log_shown);
                    let mut before = None;
                    let mut toggle = None;
                    for shown in [true, false, true] {
                        if shown != w.log_shown {
                            w.press(Action::Toggle, &c);
                        }
                        let view = layout.build(&w);
                        assert_eq!(view.node(Action::Log).is_some(), shown);
                        let link = view.tree.pixels(view.node(Action::Toggle).unwrap());
                        assert_eq!(*toggle.get_or_insert(link), link, "{locale} {scale}");
                        let bar = view.tree.pixels(view.bar.unwrap());
                        let mut rects = vec![];
                        view.tree.walk(|n| {
                            if let Some(widget) = n.widget
                                && !widget.name().is_empty()
                                && view.tree.pixels(n.id).y > bar.y
                                && view.tree.pixels(n.id).y < link.y
                            {
                                rects.push((widget.name().to_owned(), view.tree.pixels(n.id)));
                            }
                        });
                        assert!(!rects.is_empty());
                        assert_eq!(
                            before.get_or_insert_with(|| rects.clone()),
                            &rects,
                            "{locale} {scale}"
                        );
                    }
                    let lines = if w.flow.mode == Mode::Uninstall {
                        [
                            "Removing the watcher, autostart",
                            "Removing program files",
                            "Removed",
                        ]
                    } else {
                        [
                            "Copying the program files into place",
                            "Setting up the watcher",
                            "Checking the installation",
                        ]
                    };
                    for line in lines {
                        w.hear(&c, line);
                        let rows = w.rows(Page::Progress);
                        for skipped in ["installer.steps.dashboard", "installer.steps.watcher"] {
                            assert!(
                                rows.iter()
                                    .all(|r| r.text != words[skipped].as_str().unwrap())
                            );
                        }
                    }
                }
            })
        }
    }
}

#[test]
fn an_existing_installation_explains_what_is_kept_instead_of_listing_components() {
    for &locale in car_words::l10n::OFFERED {
        let words = catalog(locale);
        for (installed, edition, key) in [
            (
                Edition::Standard,
                Edition::Standard,
                "installer.options.kept",
            ),
            (
                Edition::Advanced,
                Edition::Standard,
                "installer.options.to_standard",
            ),
            (
                Edition::Standard,
                Edition::Advanced,
                "installer.options.to_advanced",
            ),
        ] {
            let facts = Facts {
                installed: Some(installed),
                edition,
                ..Default::default()
            };
            let w = Window::new(Flow::setup(facts, &[]), Words::new(locale));
            let rows = w.rows(Page::Options);
            assert_eq!(
                rows.iter()
                    .filter(|r| r.text.contains(words[key].as_str().unwrap()))
                    .count(),
                1
            );
            assert!(
                !rows
                    .iter()
                    .any(|r| matches!(r.item, Item::Pair(_) | Item::Rule))
            );
            for absent in ["installer.options.installed", "installer.options.no_admin"] {
                assert!(
                    !rows
                        .iter()
                        .any(|r| r.text == words[absent].as_str().unwrap())
                );
            }
        }
    }
}

#[test]
fn hidden_messages_are_at_the_caret_when_the_log_returns() {
    let c = Clock::at_moment(Duration::ZERO);
    for &locale in car_words::l10n::OFFERED {
        sheets::measure(locale, 1., |layout, _| {
            for f in work::routes() {
                let mut w = work::running(f, &c);
                w.words = Words::new(locale);
                w.press(Action::Toggle, &c);
                assert!(layout.build(&w).node(Action::Log).is_none());
                for _ in 0..80 {
                    w.hear(&c, "line");
                }
                w.hear(&c, "last");
                w.press(Action::Toggle, &c);
                let view = layout.build(&w);
                let log = view
                    .tree
                    .get::<crate::log::Log>(view.node(Action::Log).unwrap())
                    .unwrap();
                assert_eq!(log.display(), format!("{}last\n", "line\n".repeat(80)));
                assert_eq!(log.selection().caret, 405);
            }
        });
    }
}

#[test]
fn the_saved_edition_record_reaches_the_options_page() {
    let folder = crate::folder::Folder::fresh(
        &std::env::temp_dir(),
        &format!(
            "car-choices-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap();
    let root = &folder.path;
    std::fs::create_dir_all(root.join("config/advanced")).unwrap();
    for (record, help) in [
        (
            "advanced\r\n",
            "A Dashboard page and a skill; each feature comes back as you left it",
        ),
        (
            "Advanced",
            "A Dashboard page and a skill; each feature starts off",
        ),
        (
            "standard",
            "A Dashboard page and a skill; each feature starts off",
        ),
    ] {
        std::fs::write(root.join("config/edition-left.txt"), record).unwrap();
        let mut w = make(Flow::setup(
            look::facts(root, Edition::Advanced, "2".into()),
            &[],
        ));
        w.press(Action::Forward, &Clock::at_moment(Duration::ZERO));
        assert_eq!(w.page, Page::Options);
        assert!(
            w.rows(w.page)
                .iter()
                .any(|r| matches!(&r.item,Item::Pair(text) if text==help))
        );
    }
}

#[test]
fn only_a_visible_live_bar_animates() {
    use car_ui::clock::Motion;
    for captured in [true, false] {
        for visible in [true, false] {
            for reduced in [true, false] {
                let c = if captured {
                    Clock::at_moment(Duration::ZERO)
                } else {
                    Clock::new(Motion::All)
                };
                if reduced {
                    c.set_motion(Motion::Nothing);
                }
                let mut w = work::running(Flow::setup(Facts::default(), &[]), &c);
                w.visibility(visible);
                w.unpack(&c, 1.);
                if !visible || captured || reduced {
                    assert_eq!(w.bar.shown(&c), 0.25, "{captured} {visible} {reduced}");
                    assert!(!w.bar.is_moving(&c));
                } else {
                    assert!(w.bar.shown(&c) < 0.25);
                }
            }
        }
    }
}

/// Collect the literals from the consumers. Expand their variable keys from
/// the independent transcripts and the visible sets of controls.
#[test]
fn the_installer_vocabulary_exists_in_each_raw_catalog_without_fallback() {
    let mut keys = std::collections::BTreeSet::new();
    for source in [
        include_str!("../pages.rs"),
        include_str!("../flow.rs"),
        include_str!("../words.rs"),
        include_str!("../sheet.rs"),
    ] {
        for key in source.split('"').skip(1).step_by(2) {
            if key.starts_with("installer.") && !key.contains('{') {
                keys.insert(key.to_string());
            }
        }
    }
    assert!(keys.len() > 50);
    for (prefix, list) in [
        (
            "welcome",
            "notices notices_help resumes resumes_help message message_help",
        ),
        (
            "done",
            "unconfirmed left_stopped started_again previous_running desktop_failed desktop_taken read_log open desktop_shortcut_keep desktop_shortcut",
        ),
        (
            "options",
            "watcher watcher_help dashboard dashboard_help plugin_name plugin_help advanced advanced_help advanced_help_kept",
        ),
        ("progress", "now done todo"),
    ] {
        for word in list.split_whitespace() {
            keys.insert(format!("installer.{prefix}.{word}"));
        }
    }
    for step in "unpack codex prepare watcher dashboard files plugin setup check ask download verify unregister codex_wait remove_plugin remove_files finishing".split_whitespace(){
        keys.insert(format!("installer.step.{step}"));
        keys.insert(format!("installer.steps.{step}"));
    }
    for &locale in car_words::l10n::OFFERED {
        let reference = catalog(locale);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../car-words/locales/{locale}.json"));
        let own: Json = std::fs::read_to_string(path).unwrap().parse().unwrap();
        for key in &keys {
            let expected = reference[key.as_str()]
                .as_str()
                .unwrap_or_else(|| panic!("{locale} {key}"));
            assert!(!expected.trim().is_empty());
            assert_eq!(own[key.as_str()].as_str(), Some(expected), "{locale} {key}");
        }
    }
}
