use super::*;
use crate::{
    clock::{Clock, Motion},
    dialog::{Answer, Dialog, Prompt},
    layout::Side,
    theme::{Appearance, Design, TextSize, Theme},
};
use car_platform::ui::{
    Drawing, Pixels as P,
    dpi::Dpi,
    text::{Reading, Typesetter},
    window::{Held, Key as Stroke},
};

fn bad(expected: &str, plant: impl FnOnce(&mut Checks)) {
    let mut c = Checks::new(1., Flow::default());
    plant(&mut c);
    assert!(
        c.lines.iter().any(|s| s.contains(expected)),
        "{expected} missing from {:?}",
        c.lines
    );
}
#[test]
fn hero() {
    // WindowAudit.cs 838-860, 1037-1080
    let card = P::new(0, 0, 800, 76);
    let header = || crate::chrome::header(card, Dpi::PLAIN, Flow::default(), [20, 16]);
    type Plant = (&'static str, fn(&mut crate::chrome::Header));
    let faults: &[Plant] = &[
        ("two rows", |h| h.light.y += 2),
        ("column", |h| h.light.x += 3),
        ("glow", |h| h.light.w = 2),
        ("cover the light", |h| h.detail.x = 0),
        ("command missing", |h| h.caption.close = None),
        ("caption size", |h| {
            h.caption.close.as_mut().unwrap().at.h += 1
        }),
        ("caption top", |h| {
            h.caption.close.as_mut().unwrap().at.y += 1
        }),
        ("detail under", |h| h.detail.y -= 8),
        ("order", |h| h.caption.maximise.as_mut().unwrap().at.x += 2),
        ("end inset", |h| h.caption.close.as_mut().unwrap().at.x -= 2),
        ("headline too close", |h| h.headline.w += 1),
    ];
    let mut c = Checks::new(1., Flow::default());
    c.header(card, &header());
    assert!(c.lines.is_empty(), "{:?}", c.lines);
    for (name, change) in faults {
        bad(name, |c| {
            let mut h = header();
            change(&mut h);
            c.header(card, &h);
        });
    }
}
#[test]
fn tab_strip() {
    // WindowAudit.cs 870-966
    let first = P::new(4, 86, 100, 34);
    let v = Version {
        hero: P::new(0, 0, 800, 76),
        row: P::new(0, 86, 800, 34),
        tabs: &[first],
        next: Some(P::new(0, 130, 800, 100)),
        pill: Some(P::new(696, 92, 100, 22)),
        words: 100,
        text_room: 100,
        header_words: None,
    };
    let mut c = Checks::new(1., Flow::default());
    c.tabs(v);
    assert!(c.lines.is_empty());
    let fallback = Version {
        pill: Some(P::new(696, 0, 100, 22)),
        header_words: Some([first, first]),
        ..v
    };
    c.tabs(fallback);
    assert!(c.lines.is_empty());
    bad("covers header", |c| {
        c.tabs(Version {
            header_words: Some([fallback.pill.unwrap(), first]),
            ..fallback
        })
    });
    bad("outside header", |c| {
        c.tabs(Version {
            header_words: Some([first, first]),
            ..v
        })
    });
    bad("version cut", |c| c.tabs(Version { text_room: 99, ..v }));
    for (name, wrong) in [
        ("spacing", Version { next: None, ..v }),
        ("first tab", Version { tabs: &[], ..v }),
        (
            "order",
            Version {
                tabs: &[first, first],
                ..v
            },
        ),
        ("missing", Version { pill: None, ..v }),
        ("cut", Version { words: 101, ..v }),
        ("outside", Version { row: first, ..v }),
        ("end inset", Version { hero: first, ..v }),
        (
            "covers",
            Version {
                pill: Some(first),
                ..v
            },
        ),
        (
            "centre",
            Version {
                pill: Some(P::new(696, 86, 100, 22)),
                ..v
            },
        ),
    ] {
        bad(name, |c| c.tabs(wrong));
    }
}
#[test]
fn overview() {
    // WindowAudit.cs 536, 552, 566-634, 756. DashboardPages.cs 143.
    let card = |row, h| CardRow {
        row,
        face: P::new(0, 100 * row as i32, 100, h),
        need: 100,
    };
    let face = |h| P::new(0, 0, 200, h);
    let a = card(0, 100);
    let mut clean = Checks::new(1., Flow::default());
    clean.rows(face(40), &[], true, true);
    clean.overview(face(98), &[a], false);
    clean.pin(
        P::new(0, 0, 112, 100),
        P::new(0, 66, 112, 34),
        Side::End,
        12,
        &[P::new(0, 55, 12, 8)],
    );
    assert!(clean.lines.is_empty());
    bad("no grid", |c| c.overview(face(100), &[], true));
    for (name, h) in [
        ("too short", 99),
        ("floats", 128),
        ("padding", 104),
        ("unused", 96),
    ] {
        bad(name, |c| c.overview(face(100), &[card(0, h)], true));
    }
    bad("opening band", |c| {
        c.overview(face(164), &[card(0, 124)], true)
    });
    bad("unused", |c| c.overview(face(130), &[card(0, 124)], false));
    bad("unequal cards", |c| {
        c.overview(face(101), &[a, card(0, 101)], true)
    });
    bad("unequal rows", |c| {
        c.overview(face(102 + 100), &[a, card(1, 102)], true)
    });
    bad("shortest", |c| c.shortest(100, 100, 99));
    bad("state moved", |c| c.stable(face(100), face(101)));
}
#[test]
fn text_and_controls() {
    // WindowAudit.cs 1319, 1341, 1437, 1468, 1489, 1609, 1872, 2091.
    let card = P::new(0, 0, 240, 100);
    let b = P::new(0, 66, 112, 34);
    let caption = Column { at: b, heading: 98 };
    bad("corner", |c| c.pin(card, b, Side::End, 0, &[]));
    bad("covers words", |c| c.pin(card, b, Side::Start, 8, &[b]));
    bad("gap", |c| {
        c.pin(card, b, Side::Start, 8, &[P::new(118, 48, 12, 12)])
    });
    bad("off card", |c| c.list(b, None, &[caption]));
    bad("sideways", |c| c.list(b, Some(card), &[caption, caption]));
    bad("heading", |c| {
        c.list(
            b,
            Some(card),
            &[Column {
                heading: 99,
                ..caption
            }],
        )
    });
    bad("reading order", |c| {
        c.list(card, Some(card), &[caption, caption])
    });
    bad("height", |c| c.combo(b, 35, 112));
    bad("choice", |c| c.combo(b, 34, 113));
    bad("sideways", |c| c.page(card, (241, 100), true));
    bad("vertical", |c| c.page(card, (240, 101), false));
    bad("empty flow", |c| c.flow(100, 98));
    bad("line clipped", |c| c.single_line(b, (110, 35)));
    bad("not mirrored", |c| c.mirror(240, &[], &[]));
    bad("count", |c| c.mirror(240, &[("one", b)], &[]));
    bad("missing", |c| c.mirror(240, &[("one", b)], &[("two", b)]));
    bad("wrong mirror", |c| {
        c.mirror(240, &[("one", b)], &[("one", b)])
    });
    bad("first column", |c| {
        c.list(
            card,
            Some(card),
            &[Column {
                at: P::new(5, 0, 100, 30),
                heading: 60,
            }],
        )
    });
    bad("past edge", |c| {
        c.list(
            card,
            Some(card),
            &[
                caption,
                Column {
                    at: P::new(150, 0, 100, 30),
                    heading: 60,
                },
            ],
        )
    });
    bad("duplicate", |c| {
        c.mirror(240, &[("one", b), ("one", b)], &[("one", b), ("two", b)])
    });
    let mut c = Checks::new(1., Flow::RightToLeft);
    c.mirror(240, &[("one", b)], &[("one", P::new(128, 66, 112, 34))]);
    c.pin(card, b, Side::End, 0, &[]);
    assert!(c.lines.is_empty());
}

fn build<'a>(
    setter: &'a Typesetter,
    skin: &Skin,
    flow: Flow,
    scale: f32,
    lang: &str,
) -> (Dialog, Measuring<'a>) {
    let m = Measuring {
        measure: setter,
        scale,
        text: TextSize::default(),
    };
    let word = |key| car_words::l10n::text(key, lang, &[]).unwrap();
    let prompt = Prompt {
        title: &word("action.close"),
        body: &word("status.loading"),
        close: &word("action.close"),
        answer: Answer::Question {
            accept: &word("action.start"),
            cancel: &word("action.cancel"),
            weight: crate::controls::button::Weight::Primary,
            start_on_cancel: false,
        },
    };
    (Dialog::build(prompt, setter, m, flow, skin).unwrap(), m)
}
#[test]
fn catalogs() {
    let begin = std::time::Instant::now();
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::Nothing);
    let mut count = 0;
    for &lang in car_words::l10n::LOCALES {
        let flow = Flow::of(lang);
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, lang, reading);
        for scale in [1., 1.25, 1.5, 2., 2.5] {
            let (mut d, m) = build(&setter, &skin, flow, scale, lang);
            let mut checks = Checks::new(scale, flow);
            checks.lines = audit(lang, &d.tree, &skin, m, flow);
            checks.dialog(&d, &setter, m.text);
            for shift in [false, true] {
                let mut visited = vec![d.focus.unwrap()];
                for _ in 0..d.stops().len() {
                    d.key(
                        &clock,
                        Stroke {
                            code: 9,
                            down: true,
                            again: false,
                            held: Held {
                                shift,
                                ..Held::default()
                            },
                        },
                    );
                    visited.push(d.focus.unwrap());
                }
                checks.walk(&d.tree, &visited, shift);
            }
            assert!(
                checks.lines.is_empty(),
                "{lang} {scale} {:?} {}",
                checks.lines,
                record(lang, &d.tree)
            );
            count += 1;
        }
    }
    assert!(count >= 22 * 5);
    eprintln!(
        "{count} dialog builds, audits and keyboard walks in {:?}",
        begin.elapsed()
    );
}
#[test]
fn title_card_and_walk() {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let (mut d, m) = build(&setter, &skin, Flow::default(), 1., "en");
    bad("tab walk", |c| c.walk(&d.tree, &[d.focus.unwrap()], false));
    let ids = d.stops();
    // DashboardActions.cs 187-201. Deliberately reverse the button row.
    let row = d.tree.holder(ids[0]).unwrap();
    let original = *d.tree.style(row);
    d.tree.set_style(
        row,
        crate::layout::Style::of(Kind::Row {
            gap: 9.,
            place: crate::layout::Place::Centre,
        }),
    );
    d.tree.arrange(d.room, m);
    assert!(
        audit("buttons", &d.tree, &skin, m, Flow::default())
            .iter()
            .any(|line| line.contains("dismissal must precede"))
    );
    d.tree.set_style(row, original);
    d.tree.arrange(d.room, m);
    bad("tab return", |c| c.walk(&d.tree, &ids, false));
    bad("tab order", |c| {
        c.walk(&d.tree, &[ids[0], ids[0], ids[0]], false)
    });
    let close = d.tree.pixels(d.close);
    let strip = d.tree.pixels(d.strip);
    bad("close centre", |c| {
        c.close(
            strip,
            P::new(close.x, close.y + 1, close.w, close.h),
            8,
            26,
            (34, 26),
        )
    });
    // WindowAudit.cs 1177-1211. Raise the footer inside an unchanged card.
    let mut style = *d.tree.style(d.card);
    style.pad.bottom += 6.;
    d.tree.set_style(d.card, style);
    d.tree.arrange(d.room, m);
    bad("above foot", |c| c.dialog(&d, &setter, m.text));
    let mut limited = Checks::new(1., Flow::default());
    limited.track_limit(d.tree.pixels(d.tree.root()), (1, 1));
    limited.dialog(&d, &setter, m.text);
    assert!(limited.lines.is_empty(), "{:?}", limited.lines);
    d.maximise = Some(d.close);
    bad("unexpected maximise", |c| c.dialog(&d, &setter, m.text));
    bad("maximise outside", |c| c.dialog(&d, &setter, m.text));
    d.maximise = None;
    d.room.width += 5;
    bad("strip", |c| c.dialog(&d, &setter, m.text));
    d.room.width -= 5;
    std::mem::swap(&mut d.title, &mut d.close);
    for line in ["inset", "crowds", "size", "buried", "unbalanced"] {
        bad(line, |c| c.dialog(&d, &setter, m.text));
    }
    d.title = d.strip;
    bad("missing title", |c| c.dialog(&d, &setter, m.text));
    d.strip = d.card;
    d.card = d.body;
    for line in [
        "one card",
        "margins",
        "outside foot",
        "button outside card",
        "close outside strip",
    ] {
        bad(line, |c| c.dialog(&d, &setter, m.text));
    }
}

#[test]
fn page_states() {
    // WindowAudit.cs 647-52,1018-25,1037-80,1564-79,2229-44.
    let card = P::new(0, 0, 800, 76);
    let header = crate::chrome::header(card, Dpi::PLAIN, Flow::default(), [20, 16]);
    bad("caption absent", |c| c.painted(&header, 1, &[]));
    bad("wraps", |c| c.fact(card, (300, 20), 320));
    bad("first button", |c| c.answers(card, card));
    let mut t = Tree::new(Default::default(), None);
    let root = t.root();
    let a = t.add(root, Default::default(), None).unwrap();
    let b = t.add(root, Default::default(), None).unwrap();
    bad("watcher outside", |c| c.watcher(&t, b, a, b));
    bad("Pause beside", |c| c.watcher(&t, root, a, b));
    t.show(a, false);
    bad("Start absent", |c| c.watcher(&t, root, a, b));
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    bad("wrong list ground", |c| c.seated(&t, &skin, b, root, &[]));
    let slot = |x, w, k| ("id".into(), P::new(x, 0, w, 20), k);
    let mut c = Checks::new(1., Flow::RightToLeft);
    c.slots(
        200,
        &[slot(10, 40, Match::Words)],
        &[slot(140, 50, Match::Words)],
    );
    c.slots(
        200,
        &[slot(10, 40, Match::Caption(4))],
        &[slot(153, 40, Match::Caption(7))],
    );
    assert!(c.lines.is_empty(), "{:?}", c.lines);
    bad("kind changed", |c| {
        c.slots(
            200,
            &[slot(0, 40, Match::Rigid)],
            &[slot(160, 40, Match::Fixed)],
        )
    });
    let lines = drive(&[()], |_, flow, phase| Sample {
        width: if flow == Flow::RightToLeft { 220 } else { 200 },
        height: 100,
        extent: 70,
        needed: if phase == Phase::Reopen { 90 } else { 70 },
        slots: vec![],
        lines: vec![],
    });
    for expected in ["mirror holder", "reopening changed"] {
        assert!(lines.iter().any(|s| s.contains(expected)));
    }
}

#[test]
fn ledger_audit_wrap_and_held_line() {
    use crate::{
        edit::{Editor, Field, Kind as FieldKind},
        layout::Style,
        tree::Room,
    };
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let (_, m) = build(&setter, &skin, Flow::default(), 1., "en");
    let mut tree = Tree::new(
        Style::of(Kind::Wrap {
            gap: 4.,
            line_gap: 5.,
        }),
        None,
    );
    tree.add(tree.root(), Style::default().least(20., 24.), None);
    let mut room = Room {
        width: 300,
        height: 25,
        scale: 1.,
        flow: Flow::default(),
    };
    for (h, bad) in [(25, false), (26, true)] {
        room.height = h;
        tree.arrange(room, m);
        assert_eq!(
            audit("wrap", &tree, &skin, m, room.flow)
                .iter()
                .any(|s| s.contains("empty flow band")),
            bad
        );
    }
    let mut tree = Tree::new(
        Style::default(),
        Some(Box::new(Editor::new(Field::new(FieldKind::Line, "")))),
    );
    room.height = 4;
    tree.arrange(room, m);
    for (max, cut) in [((301, 5), true), ((300, 5), false), ((301, 4), false)] {
        let mut checks = Checks::new(1., room.flow);
        checks.track_limit(tree.pixels(tree.root()), max);
        checks.tree("dialog", &tree, &skin, m, room.flow);
        assert_eq!(
            checks.lines.iter().any(|s| s.contains("text line cut")),
            cut,
            "{:?}",
            checks.lines
        );
        assert!(
            checks.lines.iter().any(|s| s.contains("name")),
            "{:?}",
            checks.lines
        );
    }
}

#[test]
fn ledger_title_scan_only_when_ink_can_move() {
    let before = Dialog::title_scans();
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let (mut d, mut m) = build(&setter, &skin, Flow::default(), 1., "en");
    let mut room = d.room;
    let title = d.name().to_owned();
    for _ in 0..5 {
        room.width += 30;
        d.arrange(&setter, m, room, &title).unwrap();
    }
    assert_eq!(Dialog::title_scans() - before, 1);
    let long = "Words ".repeat(100);
    d.arrange(&setter, m, room, &long).unwrap();
    room.width += 15;
    d.arrange(&setter, m, room, &long).unwrap();
    room.flow = Flow::RightToLeft;
    d.arrange(&setter, m, room, &long).unwrap();
    m.text = TextSize::new(1.2);
    d.arrange(&setter, m, room, &long).unwrap();
    assert_eq!(Dialog::title_scans() - before, 5);
    // For an ellipsised title even a pixel of rounding in the spacer
    // changes the key. Check a DPI transition with spare room instead.
    d.arrange(&setter, m, room, &title).unwrap();
    room.scale = 1.5;
    m.scale = 1.5;
    d.arrange(&setter, m, room, &title).unwrap();
    d.arrange(&setter, m, room, &title).unwrap();
    assert_eq!(Dialog::title_scans() - before, 7);
}
