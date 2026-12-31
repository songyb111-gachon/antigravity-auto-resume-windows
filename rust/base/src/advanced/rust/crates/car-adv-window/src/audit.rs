//! AdvancedLayoutAudit, on the actual retained page tree without an HWND.
//! audit.json is the fixture data in pagecase.audit_data, fullest_analytics
//! and report_states with a fixed clock and a synthetic conversation id.
use crate::{Advanced, model::*, page::Features, tests::map};
use car_machine::json::{Map, Value};
use car_platform::ui::{
    Colour, Drawing,
    text::{Reading, Typesetter},
};
use car_ui::{
    audit::{self, Checks},
    clock::{Clock, Motion},
    layout::{Flow, Style},
    paint::Skin,
    theme::{Appearance, Design, SystemColours, Theme},
    tree::{Room, Tree},
};
use car_window::{
    data::Data,
    display::{object, text},
    page::{Ask, Effect, Nodes, Page, View, measure},
    plug::WindowPlug,
};
use car_words::l10n;
use std::path::Path;

const REPORT: &str = "compat_report";
const WEB: &str = "report.web";
mod states;
use states::state;

fn check(f: Features, locale: &str, room: Room, skin: &Skin, setter: &Typesetter) {
    let lines = findings(f, locale, room, skin, setter, false);
    assert!(
        lines.is_empty(),
        "{locale} {} {:?} {lines:?}",
        room.scale,
        skin.theme().design()
    );
}
fn arranged(
    f: &mut Features,
    locale: &str,
    room: Room,
    skin: &Skin,
    setter: &Typesetter,
) -> (Tree, Nodes) {
    let mut data = Data::default();
    data.now = 1800000000.;
    let plug = Advanced::default();
    let clock = Clock::new(Motion::Nothing);
    let mut tree = Tree::new(Style::default(), None);
    let mut nodes = Nodes::default();
    let m = measure(setter, room);
    let host = tree.root();
    let mut view = View {
        tree: &mut tree,
        host,
        nodes: &mut nodes,
        data: &data,
        locale,
        theme: skin.theme(),
        clock: &clock,
        room,
        measure: m,
        plug: &plug,
    };
    f.build(&mut view);
    f.update(&mut view);
    tree.arrange(room, m);
    crate::frame::fit(&mut tree, &nodes, room, m);
    (tree, nodes)
}

mod geometry;

fn findings(
    mut f: Features,
    locale: &str,
    room: Room,
    skin: &Skin,
    setter: &Typesetter,
    canary: bool,
) -> Vec<String> {
    let (mut tree, nodes) = arranged(&mut f, locale, room, skin, setter);
    let m = measure(setter, room);
    let scroll = nodes.scroll.unwrap();
    let clip = tree.pixels(scroll);
    let list_id = nodes.id(crate::frame::LIST).unwrap();
    let list = tree.get::<car_ui::list::List>(list_id).unwrap();
    let bounds = tree.pixels(list_id);
    assert_eq!(list.rows().len(), f.c.rows().count());
    assert_eq!(
        list.selected().map(|r| r.key.as_str()),
        f.c.row().map(|m| get(m, "id"))
    );
    let cols = car_ui::list::fit(&list.columns, bounds.w, room.scale);
    assert!(cols.iter().sum::<i32>() <= bounds.w);
    assert!(bounds.x + bounds.w <= clip.x || clip.x + clip.w <= bounds.x);
    let top = tree.pixels(nodes.id("turn_on").unwrap()).y;
    assert!(
        clip.h > 0 && clip.y + clip.h <= top && bounds.y + bounds.h <= top && top < room.height,
        "{locale} {} {clip:?} {top}",
        f.c.open
    );
    let dims = tree.page(scroll).unwrap().extents();
    if dims.overflows() {
        let mut full = room;
        full.height += dims.extent - dims.viewport;
        tree.arrange(full, m);
        crate::frame::fit(&mut tree, &nodes, full, m)
    }
    for &id in &nodes.stops {
        assert!(nodes.key(id).is_some(), "{locale} {} {id:?}", f.c.open);
    }
    if canary {
        // Freeze the real page's layout first. Changing the catalog itself
        // would widen the list column as well as the open card's heading.
        let mut edits = Vec::new();
        let labels = [
            (f.c.w("limits"), "W"),
            (f.c.name("early_reset"), "N"),
            (f.c.w("nav"), "T"),
        ];
        tree.walk(|node| {
            if let Some(widget) = node.widget {
                for (original, letter) in &labels {
                    if widget.said().name == original.as_str() {
                        edits.push((node.id, letter.repeat(400)));
                    }
                }
            }
        });
        for (id, text) in edits {
            if tree.get::<car_ui::tree::Label>(id).is_some() {
                tree.change::<car_ui::tree::Label>(id, |label| label.set_text(&text));
            }
        }
    }
    let mut lines = audit::audit(&f.c.open, &tree, skin, m, room.flow);
    for (_, o) in f.c.choices() {
        if let Some(dialog) = crate::usage::Custom::new(&f.c, o) {
            let Effect::Ask(tag, Ask::Dialog(make)) = dialog.ask(&f.c) else {
                panic!()
            };
            let d = make(setter, m, room, skin).unwrap();
            let mut checks = Checks::new(room.scale, room.flow);
            checks.dialog(&d, setter, m.text);
            lines.extend(checks.lines);
            lines.extend(audit::audit(tag, &d.tree, skin, m, room.flow));
        }
    }
    lines
}
fn words(locale: &str) -> Map {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../../src/codex_auto_resume_advanced/locales/{locale}.json"
    ));
    map(&std::fs::read_to_string(path).unwrap())
}
fn high_contrast() -> Appearance {
    Appearance::Contrast(SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    })
}
fn matrix(all_states: bool) {
    let drawing = Drawing::new().unwrap();
    let contrast = high_contrast();
    let mut total = 0;
    for &locale in l10n::LOCALES {
        let w = words(locale);
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        let ids: Vec<_> = w
            .keys()
            .filter_map(|k| k.as_str()?.strip_prefix("name."))
            .chain([WEB, ""])
            .collect();
        // Cycle each state's colour and design across the ten DPI/text pairs.
        // The baseline also sees all states together in the same skin.
        let mut visits = vec![[false; 10]; ids.len()];
        for (i, design) in Design::ALL.into_iter().enumerate() {
            for (j, appearance) in [Appearance::Light, Appearance::Dark, contrast]
                .into_iter()
                .enumerate()
            {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                let look = 3 * i + j;
                for (x, dpi) in [1f32, 1.25, 1.5, 1.75, 2.].into_iter().enumerate() {
                    for (y, text) in [1., 1.5].into_iter().enumerate() {
                        let pair = x * 2 + y;
                        let scale = dpi * text;
                        let room = Room {
                            width: (960. * scale).round_ties_even() as i32,
                            height: (484. * scale).round_ties_even() as i32,
                            scale,
                            flow,
                        };
                        setter.set_scale(scale);
                        if all_states {
                            for variant in 0..6 {
                                if look == (variant + pair) % 9 {
                                    chat_layout(&w, locale, room, &skin, &setter, variant);
                                }
                            }
                            for (n, id) in ids.iter().enumerate() {
                                if look == (n + pair) % 9 || look == 0 && pair == 0 {
                                    check(state(&w, id), locale, room, &skin, &setter);
                                    visits[n][pair] = true;
                                }
                            }
                        } else {
                            check(
                                state(&w, ids[total % ids.len()]),
                                locale,
                                room,
                                &skin,
                                &setter,
                            );
                            chat_layout(&w, locale, room, &skin, &setter, pair);
                            total += 1;
                        }
                    }
                }
            }
        }
        if all_states {
            assert!(visits.iter().flatten().all(|v| *v))
        }
    }
    if !all_states {
        assert_eq!(total, l10n::LOCALES.len() * 90)
    }
}
#[test]
fn each_card_and_unread_in_both_directions() {
    matrix(true)
}
#[test]
fn every_language_design_light_scale_text() {
    matrix(false)
}

#[test]
fn example_pairs_and_work_dialogs() {
    let drawing = Drawing::new().unwrap();
    for (language, &locale) in l10n::LOCALES
        .iter()
        .chain(["en", "ar", "ko"].iter())
        .enumerate()
    {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        let words = words(locale);
        let mut c = Catalog {
            words: words.clone(),
            locale: locale.into(),
            ..Default::default()
        };
        c.adopt(map(r#"{"done":true,"capabilities":[{"id":"prompt_queue","state":"armed"},{"id":"steer_send","state":"armed"}]}"#));
        let mut data = Data::default();
        data.now = 1800000000.;
        let reference = language >= l10n::LOCALES.len();
        for pair in 0..if reference { 1 } else { 10 } {
            let mut effects = vec![];
            for id in words
                .keys()
                .filter_map(|k| k.as_str()?.strip_prefix("name."))
            {
                c.open = id.into();
                if let Some(e) = crate::examples::Examples::default().ask(&c, &data) {
                    effects.push(e)
                }
            }
            assert_eq!(effects.len(), 50);
            let prompts = map(r#"{"done":true,"after_turn_unproven":true}"#);
            effects.push(
                crate::find::Sheet::find(
                    &c,
                    &map(r#"{"done":true,"conversations":[{"thread_id":"one","name":"A"}]}"#),
                )
                .ask(&c, "find"),
            );
            effects.push(
                c.follow(
                    &data,
                    &map(r#"{"done":true,"link":"exact","end":"recovered"}"#),
                    "A",
                )
                .ask(&c, "follow"),
            );
            for trigger in ["steer", "after_turn", "day", "week", "at_time"] {
                let ed = crate::editor::Editor::open(
                    &c,
                    &prompts,
                    vec![("one".into(), "A".into())],
                    None,
                    &mut effects,
                )
                .unwrap();
                let mut draft = ed.draft.borrow_mut();
                draft.trigger = trigger.into();
                if trigger == "steer" {
                    draft.error = draft.image_word(&c, "refused.image_too_large");
                }
            }
            effects.push(crate::find::Sheet::find(&c, &Map::new()).ask(&c, "find"));
            effects.push(c.follow(&data, &Map::new(), "A").ask(&c, "follow"));
            // As many pictures as a message takes, so that they stand in more than one line.
            let mut row = map(
                r#"{"prompt_id":1,"state":"waiting","thread_id":"one","words":"Example","trigger":"at_time","images":[{"id":"one"}]}"#,
            );
            if let Some(Value::Array(images)) = row.get_mut("images") {
                *images = vec![images[0].clone(); 10];
            }
            crate::editor::Editor::open(&c, &prompts, vec![], Some(&row), &mut effects).unwrap();
            assert_eq!(effects.len(), 60);
            for (index, effect) in effects.into_iter().enumerate() {
                let Effect::Ask(key, Ask::Dialog(make)) = effect else {
                    panic!()
                };
                // Keep the three original reference cases, then rotate the full
                // catalog through the same design, light, DPI and text pairs.
                let n = if reference {
                    0
                } else {
                    10 * ((language + index + pair) % 9) + pair
                };
                let scale: f32 = [1., 1.25, 1.5, 1.75, 2.][n / 2 % 5] * [1., 1.5][n % 2];
                setter.set_scale(scale);
                let design = Design::ALL[n / 30];
                let appearance = [Appearance::Light, Appearance::Dark, high_contrast()][n / 10 % 3];
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                let room = Room {
                    width: ((if locale == "ar" { 640. } else { 960. }) * scale).round_ties_even()
                        as i32,
                    height: (780. * scale).round_ties_even() as i32,
                    scale,
                    flow,
                };
                let m = measure(&setter, room);
                let mut d = make(&setter, m, room, &skin).unwrap();
                assert!(
                    d.room.height > 0 && d.room.width > 0 && !d.name().is_empty(),
                    "{key}"
                );
                assert!(d.tree.holds(d.body) && d.tree.holds(d.card));
                // Inspect both the actual viewport and the full content, including
                // controls which initially stand below the fold.
                let ground = d.tree.holder(d.card).unwrap();
                let at = d.tree.pixels(ground);
                assert!(at.y + at.h <= d.room.height && at.h > 0);
                if let Some(page) = d.tree.page(ground) {
                    let extents = page.extents();
                    assert_eq!(extents.viewport, at.h);
                    if extents.overflows() {
                        let mut full = d.room;
                        full.height += extents.extent - extents.viewport;
                        let title = d.name().to_string();
                        d.arrange(&setter, m, full, &title).unwrap();
                        assert!(!d.tree.page(ground).unwrap().extents().overflows());
                    }
                }
                let mut checks = Checks::new(room.scale, flow);
                checks.dialog(&d, &setter, m.text);
                checks
                    .lines
                    .extend(audit::audit(key, &d.tree, &skin, m, flow));
                assert!(
                    checks.lines.is_empty(),
                    "{locale} {index} {key} {n} {:?}",
                    checks.lines
                );
                if key == "compose" {
                    assert!(d.accept.is_some());
                    if index == 59 {
                        assert_eq!(d.default, d.accept)
                    } else {
                        assert!(d.default.is_none())
                    }
                }
            }
        }
    }
}

fn chat_layout(
    words: &Map,
    locale: &str,
    room: Room,
    skin: &Skin,
    setter: &Typesetter,
    variant: usize,
) {
    let plug = Advanced::default();
    plug.adopt_catalog(locale, words);
    let mut data = Data::default();
    data.page = "chat".into();
    let mut chat = crate::chat::Chat::default();
    let list = if variant == 0 {
        "{}"
    } else if variant == 1 {
        r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"off"}]}"#
    } else {
        r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"armed"}]}"#
    };
    plug.lists
        .shared
        .borrow_mut()
        .adopt("advanced-list", &map(list), &data);
    if variant > 2 {
        chat.thread = Some("example-thread".into())
    }
    if variant > 3 {
        let mut r = map(
            r#"{"done":true,"words_limit":200,"turns":[{"status":"inProgress","messages":[{"from":"you","words":"Example"},{"from":"codex","words":"Example"}],"counts":{"commands":2,"files":1}}],"messages":[{"state":"waiting"},{"state":"in_flight"},{"reason":"not_taken"}]}"#,
        );
        if variant.is_multiple_of(2) {
            r.insert("limit".into(), map(r#"{"full":true}"#).into());
        }
        chat.view = Some(r)
    }
    let clock = Clock::new(Motion::Nothing);
    let mut tree = Tree::new(Style::default(), None);
    let host = tree.root();
    let mut nodes = Nodes::default();
    let m = measure(setter, room);
    let mut v = View {
        tree: &mut tree,
        host,
        nodes: &mut nodes,
        data: &data,
        locale,
        theme: skin.theme(),
        clock: &clock,
        room,
        measure: m,
        plug: &plug,
    };
    chat.build(&mut v);
    chat.update(&mut v);
    tree.arrange(room, m);
    let page = nodes.scroll.unwrap();
    let dims = tree.page(page).unwrap().extents();
    if dims.overflows() {
        tree.arrange(
            Room {
                height: room.height + dims.extent - dims.viewport,
                ..room
            },
            m,
        )
    }
    for &id in &nodes.stops {
        assert!(nodes.key(id).is_some())
    }
    assert_eq!(nodes.id("chat.send").is_some(), variant > 3);
    let lines = audit::audit("chat", &tree, skin, m, room.flow);
    assert!(lines.is_empty(), "{locale} {variant} {lines:?}");
}

#[test]
fn timeline_fallback_and_row_overlays_in_every_catalog() {
    use car_surface::wire::PendingRow;
    use car_window::plug::ListKind;
    let plug = Advanced::default();
    let row = PendingRow::read(
        map(r#"{"interruption_id":"x","code":"withdraw","reason":"channel_not_taken"}"#).into(),
    )
    .unwrap();
    let other = PendingRow::read(map(r#"{"code":"withdraw","reason":"other"}"#).into()).unwrap();
    let neighbours = [
        r#"{"code":"withdraw","reason":"cancel"}"#,
        r#"{"code":"withdraw","reason":null}"#,
        r#"{"code":"release_claim","reason":"channel_not_taken"}"#,
        r#"{"code":"withdraw","reason":"channel_not_taken_"}"#,
        r#"{"code":"withdraw","reason":"Channel_Not_Taken"}"#,
    ]
    .map(|s| PendingRow::read(map(s).into()).unwrap());
    let unchanged = || {
        for event in &neighbours {
            let mut cell = String::from("original state");
            plug.timeline_line(event, &mut cell);
            assert_eq!(cell, "original state");
        }
    };
    unchanged();
    let mut detail = String::new();
    plug.timeline_line(&row, &mut detail);
    assert_eq!(detail, get(&words("en"), "page.timeline.channel_not_taken"));
    plug.lists.shared.borrow_mut().status = map(
        r#"{"kinds":{"x":"agent_host"},"agent_host_held":["x"],"vscode_required":["x"],"compacting":["x"],"model_not_restored":["x"],"silent":["x"]}"#,
    );
    for &locale in l10n::LOCALES {
        let catalog = words(locale);
        plug.adopt_catalog(locale, &catalog);
        unchanged();
        detail.clear();
        plug.timeline_line(&row, &mut detail);
        plug.timeline_line(&other, &mut detail);
        assert_eq!(detail, get(&catalog, "page.timeline.channel_not_taken"));
        let w = |k: &str| {
            let s = get(&catalog, &format!("page.{k}"));
            assert!(!s.is_empty(), "{locale} {k}");
            s.to_owned()
        };
        for (list, first, last) in [
            (
                ListKind::Pending,
                w("row.agent_host_held"),
                vec![w("row.compact"), w("row.model_not_restored")],
            ),
            (
                ListKind::History,
                "B".into(),
                vec![w("row.model_not_restored"), w("row.silent")],
            ),
        ] {
            let mut cells = vec!["A".into(), "B".into(), "C".into()];
            plug.list_ext(list).unwrap().cells(&row, &mut cells);
            assert_eq!(
                cells,
                [
                    format!("A · {}", w("row.kind.agent_host")),
                    format!("{first} · {}", last.join(" · ")),
                    "C".into()
                ]
            );
        }
        for key in [
            "refused.not_on",
            "chat.you",
            "chat.codex",
            "chat.sending",
            "chat.sent",
            "chat.limit",
            "chat.not_taken",
            "confirm.chat",
            "chat.send",
            "chat.cancel",
        ] {
            w(key);
        }
    }
}

// pagecase.LayoutCase splits the 110 locale/DPI pairs across five CI jobs.
// This runs on the retained tree, with the same data and checks as matrix().
// The two full matrices above always run independently of these shares.
#[test]
fn dealt_layouts() {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(
        &drawing,
        Theme::new(Appearance::Light, Design::ALL[0], None),
    );
    let requested = std::env::var("CAR_LAYOUT_PAIRS").unwrap_or_else(|_| "en:100 canary".into());
    assert!(!requested.trim().is_empty());
    for spec in requested.split_whitespace() {
        let (locale, percent) = if spec == "canary" {
            ("en", "100")
        } else {
            spec.split_once(':').unwrap()
        };
        assert!(l10n::LOCALES.contains(&locale));
        let percent = percent.parse::<u32>().unwrap();
        assert!([100, 125, 150, 175, 200].contains(&percent));
        let scale = percent as f32 / 100.;
        let room = Room {
            width: (960. * scale).round_ties_even() as i32,
            height: (484. * scale).round_ties_even() as i32,
            scale,
            flow: Flow::of(locale),
        };
        let setter = Typesetter::new(
            &drawing,
            locale,
            if room.flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        setter.set_scale(scale);
        let w = words(locale);
        if spec == "canary" {
            let mut report = findings(state(&w, "early_reset"), locale, room, &skin, &setter, true);
            report.extend(findings(state(&w, ""), locale, room, &skin, &setter, true));
            for needle in ["WWWW", "NNNN", "TTTT"] {
                assert!(
                    report
                        .iter()
                        .any(|s| s.contains(needle) && s.contains(" :: needs ")),
                    "{needle}: {report:?}"
                );
            }
            println!("audited {spec} WWWW NNNN TTTT");
        } else {
            let ids = w
                .keys()
                .filter_map(|k| k.as_str()?.strip_prefix("name."))
                .chain([WEB, ""]);
            let mut count = 0;
            for id in ids {
                check(state(&w, id), locale, room, &skin, &setter);
                count += 1;
            }
            println!("audited {spec} {count}");
        }
    }
}
