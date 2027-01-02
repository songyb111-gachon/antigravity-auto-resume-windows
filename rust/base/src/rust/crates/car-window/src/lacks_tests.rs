//! What the product of this build lacks is not shown, and what it has is. The same test for every product.
use crate::{
    data::{Data, Read, tests::golden},
    page::Key,
    pages::statistics::audit::{matrix_one, mount, update},
};
use car_brand::names::lacks;

fn loaded(page: &str, section: Option<&str>) -> Data {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    d.load(page, "general", 0, 0);
    for read in [
        Read::Describe,
        Read::Settings,
        Read::Power,
        Read::Status,
        Read::Dashboard,
        Read::Statistics,
        Read::Compatibility,
    ] {
        d.complete(read, golden(read.command()), 0);
    }
    d.editors_ready();
    if let Some(section) = section {
        d.select_section(section);
    }
    d.drain();
    d
}

fn shown(page: &str, section: Option<&str>, keys: &[(Key, &str)]) {
    let d = loaded(page, section);
    matrix_one("en", |layout, _, _| {
        let (mut shell, mut book) = mount(layout, &d);
        update(&mut shell, &mut book, layout, &d);
        for (key, part) in keys {
            let tall = shell.nodes.id(key).map_or(0, |id| shell.tree.pixels(id).h);
            assert_eq!(tall > 0, !lacks(part), "{page} {key}");
        }
    });
}

#[test]
fn antigravity_pages_only_speak_of_parts_it_has() {
    if car_brand::names::THIS.id != "antigravity" {
        return;
    }
    let mut leaks = std::collections::BTreeSet::new();
    for locale in ["en", "ko"] {
        matrix_one(locale, |layout, _, _| {
            for page in crate::reopen::PAGES {
                let sections = if page == "settings" {
                    &crate::reopen::SECTIONS[..]
                } else {
                    &["general"][..]
                };
                for &section in sections {
                    let d = loaded(page, Some(section));
                    let (mut shell, mut book) = mount(layout, &d);
                    update(&mut shell, &mut book, layout, &d);
                    shell.tree.walk(|seen| {
                        let Some(widget) = seen.widget else { return };
                        let spoken = widget.said();
                        for text in [widget.name(), spoken.name.as_ref()] {
                            let name = text.to_lowercase();
                            for (part, words) in [
                                ("", &["codex", "코덱스"][..]),
                                ("engine", &["engine", "엔진"]),
                                ("compatibility", &["compatib", "호환"]),
                                (
                                    "homes",
                                    &["homes", "another home", "extra home", "다른 홈", "추가 홈"],
                                ),
                                ("cloud", &["cloud task", "클라우드 작업"]),
                            ] {
                                let card = part == "compatibility" && crate::compat::available();
                                if (part.is_empty() || lacks(part) && !card)
                                    && words.iter().any(|word| name.contains(word))
                                {
                                    leaks.insert(format!("{locale} {page}/{section}: {name}"));
                                }
                            }
                        }
                    });
                    for id in &shell.nodes.stops {
                        assert!(
                            shell.tree.pixels(*id).h > 0,
                            "{locale} {page}/{section} {:?}",
                            shell.nodes.key(*id)
                        );
                    }
                }
            }
        });
    }
    assert!(leaks.is_empty(), "{leaks:#?}");
}

#[test]
fn hidden_cards_do_not_request_data() {
    for (part, page, read) in [
        ("compatibility", "diagnostics", Read::Compatibility),
        ("homes", "settings", Read::Homes),
    ] {
        let mut d = Data::new();
        d.load(page, "advanced", 0, 0);
        d.editors_ready();
        d.select_section("advanced");
        assert_eq!(
            d.drain().into_iter().any(|(r, _)| r == read),
            !lacks(part) || (part == "compatibility" && crate::compat::available()),
            "{part}"
        );
    }
}

#[test]
fn a_part_the_product_lacks_has_no_place() {
    let relay = crate::display::Words::keeps_relay();
    let card = if crate::compat::available() {
        ""
    } else {
        "compatibility"
    };
    shown(
        "overview",
        None,
        &[
            if relay {
                ("overview.relay", "")
            } else {
                ("overview.engine", "engine")
            },
            ("overview.recovery", ""),
        ],
    );
    shown(
        "diagnostics",
        None,
        &[
            if relay {
                ("diag.relay", "")
            } else {
                ("diag.engine", "engine")
            },
            ("compat.title", card),
            (
                "action.own_report",
                if car_brand::names::own_report() {
                    ""
                } else if lacks("engine") {
                    "engine"
                } else {
                    "compatibility"
                },
            ),
            (
                "diag.compat_refresh",
                if car_brand::names::card_refresh() {
                    ""
                } else {
                    "compatibility"
                },
            ),
            ("diag.watcher", ""),
        ],
    );
    shown("settings", Some("advanced"), &[("homes.title", "homes")]);
}
