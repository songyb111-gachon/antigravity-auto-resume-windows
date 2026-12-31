use super::*;
use crate::{
    data::{Read, tests::golden},
    header::{Layout, Shell},
    hero::Hero,
    page::{Book, View, measure},
    plug::NoPlug,
};
use car_platform::ui::{
    Colour, Drawing,
    text::{Reading, Typesetter},
};
use car_ui::{
    audit::{Checks, Column},
    clock::{Clock, Motion},
    layout::{Flow, Measuring},
    list::{
        List,
        providers::{Part as Target, Providers},
    },
    paint::Skin,
    theme::{Appearance, Design, SystemColours, Theme},
    tree::{NodeId, Room, Tree, Widget},
};
pub(crate) fn data(page: &str) -> Data {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    d.page = page.into();
    d.complete(Read::Dashboard, golden("dashboard"), 0);
    d.drain();
    d
}
pub(crate) fn map(s: &str) -> Map {
    car_machine::json::from_str(s)
        .unwrap()
        .into_object()
        .unwrap()
}
pub(crate) fn mount(layout: &Layout<'_>, d: &Data, b: &mut Book) -> Shell {
    layout.mount(d, &Hero::read(layout.locale, d, d.now), &NoPlug, b)
}
pub(crate) fn view<'a>(s: &'a mut Shell, d: &'a Data, layout: &'a Layout<'a>) -> View<'a> {
    View {
        tree: &mut s.tree,
        host: s.page,
        nodes: &mut s.nodes,
        data: d,
        locale: layout.locale,
        theme: layout.theme,
        clock: layout.clock,
        room: s.room,
        measure: layout.measure,
        plug: &NoPlug,
    }
}
pub(crate) fn matrix(all: bool, mut run: impl FnMut(&Layout<'_>, &Typesetter, &Skin)) {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let contrast = Appearance::Contrast(SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    });
    for &locale in if all {
        car_words::l10n::LOCALES
    } else {
        &["en"]
    } {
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
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark, contrast] {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                for dpi in [1f32, 1.25, 1.5, 1.75, 2.] {
                    for text in [1., 1.5] {
                        let scale = dpi * text;
                        let room = Room {
                            width: (1000. * scale).round_ties_even() as i32,
                            height: (618. * scale).round_ties_even() as i32,
                            scale,
                            flow,
                        };
                        let layout = Layout {
                            room,
                            locale,
                            clock: &clock,
                            theme: skin.theme(),
                            measure: measure(&setter, room),
                            commands: ["min", "max", "close"].map(String::from),
                            dirty: false,
                            note: false,
                        };
                        run(&layout, &setter, &skin);
                        if !all {
                            return;
                        }
                    }
                }
            }
        }
    }
}
pub(crate) fn seated(
    tree: &Tree,
    id: NodeId,
    card: NodeId,
    layout: &Layout<'_>,
    skin: &Skin,
) -> Vec<String> {
    let mut providers = Providers::default();
    let (nodes, _) = providers.read(tree, layout.clock, "", None, layout.room.flow);
    let s = layout.room.scale;
    let cols = nodes
        .iter()
        .filter_map(|n| {
            let (owner, Target::Heading(_)) = providers.target(n.key)? else {
                return None;
            };
            if owner != id.key() {
                return None;
            }
            let heading = crate::page::Label::new(
                &*n.said.name,
                car_ui::theme::Role::Body,
                car_ui::theme::Token::Secondary,
            )
            .one_line()
            .widths(&layout.measure)
            .ideal;
            Some(Column {
                at: n.at,
                heading: (heading * s).round_ties_even() as i32,
            })
        })
        .collect::<Vec<_>>();
    let mut checks = Checks::new(s, layout.room.flow);
    checks.seated(tree, skin, id, card, &cols);
    if !checks.lines.is_empty() {
        eprintln!(
            "list {:?} columns {:?}",
            tree.pixels(id),
            cols.iter().map(|c| (c.heading, c.at.w)).collect::<Vec<_>>()
        )
    }
    checks.lines
}
pub(crate) fn audit(shell: &Shell, layout: &Layout<'_>, skin: &Skin) {
    let id = shell.nodes.id(table::LIST).unwrap();
    let card = shell.nodes.id("records.card").unwrap();
    let mut issues = shell.audit(skin, layout.measure);
    issues.extend(seated(&shell.tree, id, card, layout, skin));
    assert!(
        issues.is_empty(),
        "{} {:?} {} {issues:?}",
        layout.locale,
        layout.room.flow,
        layout.room.scale
    )
}
pub(crate) fn check_dialog(d: &Dialog, setter: &Typesetter, skin: &Skin, m: Measuring<'_>) {
    let mut c = Checks::new(m.scale, d.room.flow);
    c.dialog(d, setter, m.text);
    c.lines.extend(car_ui::audit::audit(
        "dialog",
        &d.tree,
        skin,
        m,
        d.room.flow,
    ));
    assert!(c.lines.is_empty(), "{} {} {:?}", d.name(), m.scale, c.lines)
}
pub(crate) fn list(s: &Shell) -> &List {
    s.tree
        .get::<List>(s.nodes.id(table::LIST).unwrap())
        .unwrap()
}

// Measured device advances in a 144 DPI window. Font.Height (GateList)
// and the native text line (SoftList.Pinned) differ by one device pixel.
struct Lines;
impl car_ui::measure::Measure for Lines {
    fn extent(
        &self,
        text: &str,
        q: &car_platform::ui::text::Setting,
    ) -> car_platform::ui::text::Extent {
        use car_ui::theme::{Role, TextSize};
        let is = |role: Role| q.style == role.style(TextSize::default());
        let h = if is(Role::Display) {
            31.
        } else if is(Role::Title) {
            30.
        } else {
            25.
        };
        let w = match text {
            "2000-12-28 – 2000-12-29" => 209.,
            "waiting" => 156.,
            "ready" => 36.00001,
            _ => 36.,
        };
        car_platform::ui::text::Extent {
            width: w / 1.5,
            height: h / 1.5,
            lines: 1,
        }
    }
    fn narrowest(&self, _: &str, _: car_platform::ui::text::Style) -> f32 {
        12.
    }
    fn font_height(&self, _: car_platform::ui::text::Style) -> f32 {
        16.
    }
}

pub(crate) fn measured(mut run: impl FnMut(&Layout<'_>)) {
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let clock = Clock::new(Motion::Nothing);
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        run(&Layout {
            room: Room {
                width: 1500,
                height: 927,
                scale: 1.5,
                flow,
            },
            locale: "ko",
            clock: &clock,
            theme: &theme,
            measure: Measuring {
                measure: &Lines,
                text: Default::default(),
                scale: 1.5,
            },
            commands: Default::default(),
            dirty: false,
            note: false,
        });
    }
}

#[test]
fn measured_cells_and_history_filters_follow_the_device_edges() {
    use car_platform::ui::{Pixels, Rect};
    use car_ui::{controls::chip::Chip, list::Row, theme::Token};
    measured(|layout| {
        let m = layout.measure;
        let rtl = layout.room.flow == Flow::RightToLeft;
        let d = data("history");
        let shell = mount(layout, &d, &mut Book::default());
        let at = |name| {
            let mut p = shell.tree.pixels(shell.nodes.id(name).unwrap());
            if rtl {
                p.x = 1500 - p.x - p.w;
            }
            p
        };
        assert_eq!(at("history.date"), Pixels::new(846, 209, 296, 52));
        assert_eq!(at("history.filters_clear").x, 1156);
        assert_eq!(at(table::LIST).y, 300);
        assert_eq!(m.up(list(&shell).header), 31);
        let mut l = table::list(String::new(), "ko", &[("ready", 140), ("waiting", 190)], m);
        let mut r = Row::new("1", vec!["ready".into(), "waiting".into()]);
        r.chip = Some(Token::Waiting);
        table::sample(&mut l, &[r], m);
        assert_eq!(m.up(l.columns[0].heading), 72);
        assert_eq!(m.up(l.columns[0].widest), 69);
        assert_eq!(m.up(l.columns[1].widest), 216);
        let cell = Rect::new(256. / 1.5, 168., 249. / 1.5, 52. / 1.5);
        let chip = Chip::new("waiting", Token::Waiting);
        let pill = chip.in_cell(&m, cell, layout.room.flow);
        let px = |x: f32| (x * m.scale).round() as i32;
        assert_eq!(px(pill.x), if rtl { 310 } else { 256 });
        assert_eq!((px(pill.y), px(pill.w), px(pill.h)), (261, 195, 34));
    });
}

#[test]
fn recorded_commands_have_the_recorded_arguments_and_one_reread() {
    let mut d = data("pending");
    let w = Words {
        data: &d,
        locale: "en",
    };
    for (a, name) in [
        (Retry, "retry-now"),
        (Cancel, "cancel"),
        (All, "cancel-all"),
        (Rescan, "rescan"),
        (Switch, "interruption-recovery"),
        (Thread, "cancel-thread"),
        (Release, "release-hold"),
        (Tier(Some("ask_first")), "thread-tier"),
        (Project(false), "project-rule"),
        (Postpone("1_hour"), "postpone"),
        (Unpostpone, "unpostpone"),
        (Timeline, "timeline"),
        (Reset, "reset-budget"),
        (Clear, "clear-history"),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../tests/golden/bridge")
            .join(format!("{name}.json"));
        let file: Json = std::fs::read_to_string(path).unwrap().parse().unwrap();
        let arg = &file["cases"][0]["argument"];
        let row = if arg.is_null() {
            Map::new()
        } else {
            map(&arg.to_string())
        };
        let c = a.call(&row);
        assert_eq!(c.command, name);
        if arg.is_null() {
            assert!(c.argument.is_empty())
        } else {
            assert_eq!(c.argument.parse::<Json>().unwrap(), *arg)
        }
        let mut effects = vec![];
        let mut actions = Actions::default();
        actions.submit(Request { action: a, row }, &mut effects);
        for _ in 0..2 {
            actions.receive(
                crate::page::Message::Reply("record", golden(name)),
                &w,
                &mut effects,
            )
        }
        assert_eq!(effects.len(), if a == Reset { 3 } else { 2 }, "{a:?}");
        if a == Reset {
            assert!(matches!(effects[1], Effect::Ask("restored", _)))
        }
        assert!(
            matches!(effects.first(),Some(Effect::Call("record",call,Work::Action)) if *call==c)
        );
        assert_eq!(
            matches!(effects.last(), Some(Effect::AfterChange)),
            a != Timeline
        );
    }
    d.drain();
}
#[test]
fn retry_hold_switch_and_usage_boundaries() {
    let d = data("pending");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let mut row = map(
        r#"{"code":"waiting_reset","interruption_id":"a","thread_id":"b","reset_at":1800000010}"#,
    );
    assert!(!retry(&row, d.now));
    row.insert("category".into(), "usage_limit".into());
    assert!(retry(&row, d.now));
    for reason in ["held", "paused", "thread_disabled"] {
        row.insert("overlays".into(), Value::Array(vec![reason.into()]));
        assert!(!retry(&row, d.now));
        assert!(waiting(&row));
    }
    row.shift_remove("overlays");
    row.insert("not_before".into(), Value::Float(d.now + 1.));
    assert!(!retry(&row, d.now));
    assert!(retry(&row, d.now + 1.));
    let mut a = Actions::default();
    let mut out = vec![];
    a.start(Switch, Some(&row), true, &w, &mut out);
    assert_eq!(a.awaiting(), Some("a"));
    a.receive(
        crate::page::Message::Reply("record", Err(crate::bridge::Error::Closed)),
        &w,
        &mut out,
    );
    assert_eq!(a.awaiting(), None);
    assert!(matches!(
        &out[..],
        [
            Effect::Call(..),
            Effect::Ask("report", _),
            Effect::AfterChange
        ]
    ));
    for (read, key) in [
        ("available", "retry.checked_available_waiting"),
        ("still_limited", "retry.checked_limited"),
        ("unknown", "retry.checked_unknown"),
    ] {
        let c = map(&format!(r#"{{"read":"{read}","at":1800000000}}"#));
        assert_eq!(
            usage_check(&w, &c).unwrap(),
            w.field(key, "time", w.clock_time(d.now))
        )
    }
    let r = map(
        r#"{"retired":2,"rechecked":3,"unresolved":4,"changed":5,"usage_check":"asked","usage_asked":1}"#,
    );
    a.note_reply(Rescan, &row, &r, &w);
    let words = a.note(&w, None, &[]);
    assert!(a.usage_asked && ["2", "3", "4", "5", "1"].iter().all(|n| words.contains(n)));
    a.selected();
    assert!(a.note(&w, None, &[]).is_empty());
}

#[test]
fn the_lists_share_their_width_in_the_narrowest_window_too() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    for &locale in car_words::l10n::LOCALES {
        let flow = Flow::of(locale);
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, locale, reading);
        for scale in [1f32, 2.] {
            let room = Room {
                width: (800. * scale) as i32,
                height: (618. * scale) as i32,
                scale,
                flow,
            };
            let layout = Layout {
                room,
                locale,
                clock: &clock,
                theme: skin.theme(),
                measure: measure(&setter, room),
                commands: ["min", "max", "close"].map(String::from),
                dirty: false,
                note: false,
            };
            for page in ["pending", "history"] {
                let shell = mount(&layout, &data(page), &mut Book::default());
                assert!(!list(&shell).rows().is_empty());
                let id = shell.nodes.id(table::LIST).unwrap();
                let card = shell.nodes.id("records.card").unwrap();
                let mut found = shell.audit(&skin, layout.measure);
                found.extend(seated(&shell.tree, id, card, &layout, &skin));
                // The widest headings give way here, ending in an ellipsis (ColumnFloors); nothing else does.
                found.retain(|line| line != "column heading cut");
                assert_eq!(found, Vec::<String>::new(), "{locale} {scale} {page}");
            }
        }
    }
}
#[test]
fn row_variants_and_explicit_removal_match_the_bridge() {
    let row = map(
        r#"{"interruption_id":"7777777777777777777777777777777777777777777777777777777777777777","thread_id":"11111111-1111-7111-8111-111111111111","thread_enabled":false,"once_words":true}"#,
    );
    for a in [Remove, Thread] {
        let call = a.call(&row);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../tests/golden/bridge")
            .join(format!("{}.json", call.command));
        let file: Json = std::fs::read_to_string(path).unwrap().parse().unwrap();
        let arg = call.argument.parse::<Json>().unwrap();
        if a == Remove {
            assert_eq!(arg["text"], Json::Null);
            assert!(arg.get("text").is_some())
        } else {
            assert_eq!(arg["enabled"], true)
        }
        assert!(
            file["cases"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["argument"] == arg),
            "{arg}"
        );
    }
    assert_eq!(
        Switch.call(&row).argument.parse::<Json>().unwrap()["enabled"],
        true
    );
    assert!(Tier(None).call(&row).argument.contains("\"tier\":null"));
}
#[test]
fn hunt_partial_cancel_names_the_failure() {
    let d = data("pending");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let mut a = Actions::default();
    a.note_reply(
        All,
        &Map::new(),
        &map(r#"{"requested":3,"cancelled":2,"failed":1}"#),
        &w,
    );
    let note = a.note(&w, None, &[]);
    assert!(
        note.contains("Cancelled: 2") && note.contains("Failed: 1"),
        "{note}"
    );
}

#[test]
fn hunt_another_rescan_waits_for_another_read() {
    let mut d = data("pending");
    d.now = 1800000000.;
    let set = |d: &mut Data, at: i64| {
        let m = map(&format!(
            r#"{{"usage_check":{{"source":"rescan","read":"available","at":{at}}}}}"#
        ));
        d.snapshot.as_mut().unwrap().pending = Part::Got(vec![
            car_surface::wire::PendingRow::read(Value::Object(m)).unwrap(),
        ]);
    };
    set(&mut d, 1799999999);
    let mut a = Actions::default();
    let w = Words {
        locale: "en",
        data: &d,
    };
    a.note_reply(
        Rescan,
        &Map::new(),
        &map(r#"{"usage_check":"asked","usage_asked":57}"#),
        &w,
    );
    assert!(a.note(&w, None, &[]).contains("57"));
    set(&mut d, 1800000001);
    assert!(
        !a.note(
            &Words {
                locale: "en",
                data: &d
            },
            None,
            &[]
        )
        .contains("57")
    );
}

#[test]
fn rescan_and_usage_acknowledgements_are_scoped_and_expire() {
    let d = data("pending");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let mut bulk = Actions::default();
    let result = map(r#"{"retired":2,"rechecked":3,"unresolved":1,"changed":4}"#);
    bulk.note_reply(Rescan, &Map::new(), &result, &w);
    assert_eq!(
        bulk.note(&w, None, &[]),
        "Retired: 2 · Rechecked: 3 · Unresolved: 1 · Changed meanwhile: 4"
    );
    let row = map(r#"{"interruption_id":"one","reset_at":1800000800}"#);
    let rows = [car_ui::list::Row::new("one", vec![])];
    let mut a = Actions::default();
    let r = map(
        r#"{"usage_check":"asked","retired":13,"rechecked":24,"unresolved":35,"changed":46,"usage_asked":57}"#,
    );
    a.note_reply(Rescan, &row, &r, &w);
    let note = a.note(&w, None, &rows);
    for n in ["13", "24", "35", "46", "57"] {
        assert!(note.contains(n), "{note}")
    }
    assert!(a.usage_asked);
    a.selected();
    assert!(a.note(&w, None, &rows).is_empty());
    for (result, k) in [
        (r#"{"eligible_at":1800000210}"#, "retry.later"),
        (r#"{"eligible_at":1800000900}"#, "retry.postponed"),
        (r#"{"usage_check":"not_running"}"#, "retry.not_running"),
        (r#"{"usage_check":"offline"}"#, "retry.not_checked.offline"),
        (r#"{"woke":true}"#, "retry.checking"),
    ] {
        a.note_reply(Retry, &row, &map(result), &w);
        assert!(a.note(&w, None, &rows).is_empty());
        assert!(!w.s(k).is_empty());
        let mut expected = w.s(k);
        if k != "retry.checking" {
            expected.push(' ');
            expected.push_str(&w.s("retry.next_poll"));
        }
        assert_eq!(a.note(&w, Some("one"), &rows), expected);
        assert!(a.note(&w, Some("one"), &[]).is_empty());
    }
    let r = map(r#"{"at":1799999900,"read":"available","lifted":true,"continued":true}"#);
    assert_eq!(
        usage_check(&w, &r),
        Some(w.field("retry.checked_available", "time", w.clock_time(1799999900.)))
    );
}

#[test]
fn questions_for_every_row_action_and_no_automatic_consent() {
    let d = data("pending");
    let mut row = map(
        r#"{"interruption_id":"one","thread_id":"thread","title":"Example","tier":"ask_first"}"#,
    );
    let choices = [
        (All, true),
        (Rescan, false),
        (Thread, true),
        (Reset, false),
        (Project(true), false),
        (Tier(Some("automatic")), false),
        (Release, false),
        (Switch, false),
    ];
    matrix(true, |layout, setter, skin| {
        let w = Words {
            locale: layout.locale,
            data: &d,
        };
        for (a, careful) in choices {
            row.insert("thread_enabled".into(), Value::Bool(a != Switch));
            let Some(Effect::Ask("question", Ask::Dialog(make))) = a.question(&w, &row) else {
                panic!("{a:?}")
            };
            let q = make(setter, layout.measure, layout.room, skin).unwrap();
            assert_eq!(q.default, if careful { q.cancel } else { q.accept });
            assert!(
                !q.tree
                    .get::<car_ui::dialog::AnswerButton>(q.accept.unwrap())
                    .unwrap()
                    .name()
                    .is_empty()
            );
            check_dialog(&q, setter, skin, layout.measure);
        }
    });
    let w = Words {
        locale: "en",
        data: &d,
    };
    for answer in [
        ResultOf::Unavailable,
        ResultOf::Dialog(Outcome::Cancel, None),
    ] {
        let mut actions = Actions::default();
        let mut out = vec![];
        actions.start(All, None, true, &w, &mut out);
        actions.start(All, None, true, &w, &mut out);
        assert_eq!(out.len(), 1);
        out.clear();
        actions.receive(
            crate::page::Message::Answered("question", answer),
            &w,
            &mut out,
        );
        actions.receive(
            crate::page::Message::Answered("question", ResultOf::Dialog(Outcome::Accept, None)),
            &w,
            &mut out,
        );
        assert!(out.is_empty());
    }
}

#[test]
fn repeated_snapshot_and_idle_tick_do_not_dirty_or_relay_out_either_page() {
    matrix(false, |layout, _, _| {
        for page in ["pending", "history"] {
            let mut d = data(page);
            let mut book = Book::default();
            let mut shell = mount(layout, &d, &mut book);
            book.update(&mut view(&mut shell, &d, layout));
            shell
                .tree
                .arrange_slots(shell.room, layout.measure, &shell.slots);
            shell.tree.take_dirty();
            for _ in 0..3 {
                d.snapshot_revision += 1;
                book.send(crate::page::Message::Tick, &d);
                book.update(&mut view(&mut shell, &d, layout));
                assert!(!shell.tree.is_stale(shell.room), "{page}");
                assert!(!shell.tree.dirty(), "{page} {:?}", shell.tree.take_dirty());
            }
            assert!(d.drain().is_empty());
        }
    })
}
