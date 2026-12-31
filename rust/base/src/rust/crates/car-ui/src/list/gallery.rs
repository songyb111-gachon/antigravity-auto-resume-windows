//! In-memory drawing and provider checks, with no desktop window.
use super::providers::{Notice, Providers};
use super::*;
use crate::{
    callout::Callout,
    clock::Motion,
    combo::{Combo, DropList},
    layout::Style,
    menu::{Action, Item, Menu, Metrics},
    paint::Skin,
    theme::{Appearance, Design, Theme, tests::SYSTEM},
    tip::Tip,
    tree::{Room, Tree},
};
use car_platform::ui::{
    Colour, Drawing, Pixels,
    dpi::Dpi,
    painter::{Bitmap, Ground},
    screen::{Monitor, Screens},
    text::{Reading, Typesetter},
};
use std::time::Duration;

fn list(at: Where<'_>) -> List {
    let mut toggle = Column::new("Resume", 1, 64., 60.);
    toggle.switch = true;
    let mut first = Column::new("Title", 1, 54., 68.);
    first.descending = Some(true);
    let mut l = List::new(
        "History",
        vec![first, Column::new("State", 1, 64., 68.), toggle],
        20.,
        16.,
    );
    l.replace(
        at,
        (0..12)
            .map(|i| {
                let mut r = Row::new(format!("key{i}"), vec![format!("Item {i}"), "Ready".into()]);
                r.switch = Some(i % 2 == 0);
                r.chip = Some(Token::Active);
                r
            })
            .collect(),
    );
    l.handle(at, Input::KeyDown(Key::Home));
    l
}
fn menu(clock: &Clock) -> Menu {
    let mut item = Item::new("&Open", Some(Action::Command(1)));
    item.marked = true;
    item.shortcut = "Ctrl+O".into();
    let mut menu = Menu::new(
        "Menu",
        vec![item, Item::rule(), Item::new("Off", None)],
        Metrics {
            line: 16.,
            separator: 6.,
            check: 16.,
            arrow: 12.,
            shortcut: 60.,
        },
    );
    menu.show(clock, true);
    menu
}
fn screens(scale: f32) -> Screens {
    let work = Pixels::new(0, 0, 1200, 900);
    Screens(vec![Monitor {
        whole: work,
        work,
        dpi: Dpi::new((scale * 96.) as u32),
        first: true,
    }])
}
fn combo(at: Where<'_>) -> Combo {
    let mut c = Combo::new(
        "Choice",
        (0..100).map(|i| format!("Item {i}")).collect(),
        Some(99),
    );
    c.expand(at.clock, true);
    c.arrange(
        DropList::place(
            &screens(at.scale),
            Pixels::new(0, 0, 100, 35),
            at.flow,
            100,
            2,
            16.,
            80.,
        )
        .unwrap(),
    );
    c
}
#[test]
fn gallery_at_five_scales_in_both_directions() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    for lang in ["en", "ar", "he", "fa"] {
        let flow = Flow::of(lang);
        let setter = Typesetter::new(
            &drawing,
            lang,
            if flow == Flow::LeftToRight {
                Reading::LeftToRight
            } else {
                Reading::RightToLeft
            },
        );
        for scale in [1., 1.25, 1.5, 2., 2.5] {
            setter.set_scale(scale);
            let rect = Rect::new(0., 0., 300., 110.);
            let at = Where {
                clock: &clock,
                rect,
                flow,
                scale,
            };
            let list = list(at);
            let combo = combo(at);
            let menu = menu(&clock);
            let tip = Tip::new(
                "A long message with several words. ".repeat(6),
                Duration::from_secs(2),
            );
            let m = Measuring {
                measure: &setter,
                scale,
                text: Default::default(),
            };
            let work = Pixels::new(-500, 0, 500, 500);
            let placed = tip.place(&m, work, (-1, 499), flow);
            // Dashboard.cs:1263,1285-1286,1313. SoftMenu.cs:1007-1008.
            assert!(
                placed.w <= (436. * scale).ceil() as i32
                    && placed.x >= -500
                    && placed.x + placed.w <= (placed.w - work.w).max(0)
            );
            assert_eq!(placed.y + placed.h, 500.max(placed.h));
            assert_eq!(placed.w, (tip.widths(&m).ideal * scale).ceil() as i32);
            let callout = Callout::new("Information");
            let width = (500. * scale) as u32;
            let mut target = Bitmap::new(
                &drawing,
                width,
                (275. * scale).ceil() as u32,
                scale,
                Ground::Opaque,
            )
            .unwrap();
            for design in Design::ALL {
                for a in [
                    Appearance::Light,
                    Appearance::Dark,
                    Appearance::Contrast(SYSTEM),
                ] {
                    let skin = Skin::new(&drawing, Theme::new(a, design, None));
                    target
                        .draw(|p| {
                            let ground = skin.colour(Token::Canvas);
                            p.clear(ground);
                            let w = Paint {
                                painter: p,
                                skin: &skin,
                                setter: &setter,
                                clock: &clock,
                                flow,
                                text: m.text,
                                ground,
                            };
                            list.paint(&w, rect);
                            combo.paint(&w, Rect::new(10., 125., 200., 35.));
                            p.moved(Point::new(320., 15.), |_| combo.paint_list(&w));
                            menu.paint(&w, Rect::new(310., 135., 165., 68.));
                            callout.paint(&w, Rect::new(10., 175., 260., 44.));
                            p.clipped(Rect::new(0., 225., 290., 50.), |_| {
                                tip.paint(&w, Rect::new(0., 225., 290., 50.))
                            });
                            crate::skeleton::bar(
                                &w,
                                Rect::new(345., 240., 100., 10.),
                                rect,
                                ground,
                                1.,
                            );
                        })
                        .unwrap();
                    let bytes = target.pixels().unwrap();
                    let at = |x: f32, y: f32| {
                        let i = 4 * ((y * scale) as usize * width as usize + (x * scale) as usize);
                        Colour::rgb(bytes[i + 2], bytes[i + 1], bytes[i])
                    };
                    // Dashboard.cs:3665-3674. Far from words and the focus mark.
                    let x = if flow == Flow::LeftToRight { 8. } else { 292. };
                    assert_eq!(
                        at(x, 23.),
                        skin.colour(if skin.theme().is_contrast() {
                            Token::AccentSoft
                        } else {
                            Token::Inset
                        })
                    );
                    assert_eq!(at(x, 60.), skin.colour(Token::Card));
                    if skin.theme().is_contrast() {
                        assert_eq!(at(390., 245.), SYSTEM.grey_text);
                        assert_eq!(at(50., 182.), SYSTEM.window);
                    }
                }
            }
        }
    }
}
#[test]
fn a_reader_can_select_reveal_and_follow_a_key_through_refresh() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let flow = Flow::LeftToRight;
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 300., 110.),
        scale: 1.,
        flow,
    };
    let mut tree = Tree::new(Style::default(), Some(Box::new(list(at))));
    let root = tree.root();
    tree.arrange(
        Room {
            width: 300,
            height: 110,
            scale: 1.,
            flow,
        },
        Measuring {
            measure: &setter,
            scale: 1.,
            text: Default::default(),
        },
    );
    tree.settle(&clock);
    let mut access = Providers::default();
    // SoftList.cs:1093-1167,1964-1973. Explicit offscreen query in addition to the viewport.
    access.request_row(root.key(), "key11");
    let (nodes, focus) = access.read(&tree, &clock, "", Some(root), flow);
    assert!(nodes[0].scroll.is_some());
    assert_ne!(focus, Some(root.key()));
    let last = nodes
        .iter()
        .find(|n| n.said.name == "Item 11" && n.said.role == access::Role::Row)
        .unwrap();
    let key = last.key;
    assert_eq!(last.shown, Pixels::default());
    let (_, part) = access.target(key).unwrap();
    tree.change::<List>(root, |l| {
        assert_eq!(
            l.perform(at, Some(part), access::Act::Choose),
            Some(Event::Selected("key11".into()))
        );
        Some(Change::Look)
    });
    let (nodes, focus) = access.read(&tree, &clock, "", Some(root), flow);
    assert_eq!(focus, Some(key));
    assert!(nodes.iter().any(|n| n.parent == Some(key)
        && n.said.checked == Some(access::Checked::Off)
        && n.shown.h > 0));
    tree.change::<List>(root, |l| {
        let mut rows = l.rows().to_vec();
        rows.reverse();
        Some(l.replace(at, rows))
    });
    assert_eq!(
        access.read(&tree, &clock, "", Some(root), flow).1,
        Some(key)
    );
    let mut c = combo(at);
    let (nodes, focus) = access.choices(&c, &clock, (3, 3));
    assert_eq!(focus, Some(nodes.last().unwrap().key));
    assert!(nodes.last().unwrap().shown.h > 0);
    // SoftCombo.cs:1362-1372,1855. A page shows a new row and
    // preserves as much of the previous page as there is room for.
    assert_eq!(nodes[0].said.role, access::Role::Combo);
    assert_eq!(nodes[1].parent, Some(nodes[0].key));
    assert_eq!(nodes.last().unwrap().parent, Some(nodes[1].key));
    let drop = c.position().unwrap();
    let last = c.offset(&clock);
    c.pointer(
        &clock,
        flow,
        Input::Down(Point::new(drop.track.centre().x, drop.track.y + 1.)),
    );
    assert_eq!(c.offset(&clock), last - drop.pitch);
    c.perform(&clock, access::Act::Show, Some(0));
    assert_eq!(c.offset(&clock), 0);
    assert_eq!(c.highlight(), 99);
    // SoftCombo.cs:686-698,730-737,775-798. Taking selection walks, default action commits.
    assert!(access.target(key).is_some());
    assert_eq!(c.perform(&clock, access::Act::Choose, Some(0)), None);
    assert!(c.is_open());
    assert_eq!(c.selected(), Some(99));
    let (choices, active) = access.choices(&c, &clock, (3, 3));
    let active = active.unwrap();
    assert!(choices.iter().any(|n| n.key == active
        && n.said.chosen == Some(access::Chosen::Yes)
        && n.said.name == "Item 0"));
    access.read(&tree, &clock, "", Some(root), flow);
    assert!(access.target(active).is_some());
    assert!(c.perform(&clock, access::Act::Press, Some(0)).is_some());
    assert_eq!(c.selected(), Some(0));
    for (widget, open, close) in [
        (
            Box::new(menu(&clock)) as Box<dyn Widget>,
            Notice::MenuOpened as fn(access::Key) -> Notice,
            Notice::MenuClosed as fn(access::Key) -> Notice,
        ),
        (
            Box::new(Tip::new("Help", Duration::ZERO)),
            Notice::TipOpened,
            Notice::TipClosed,
        ),
    ] {
        let tree = Tree::new(Style::default(), Some(widget));
        let root = tree.root().key();
        let (nodes, _) = access.read(&tree, &clock, "", None, flow);
        assert_eq!(access.notices(&nodes), [open(root)]);
        assert!(access.notices(&nodes).is_empty());
        assert_eq!(access.notices(&[]), [close(root)])
    }
}

#[test]
#[ignore = "creates hidden layered windows, run through gui_lock.sh"]
fn pop_out_windows_are_separate_and_never_shown() {
    use car_platform::ui::window::{Event, Id, Receiver};
    struct Sink;
    impl Receiver for Sink {
        fn event(&mut self, _: Id, _: Event) {}
    }
    let sink = std::rc::Rc::new(RefCell::new(Sink));
    let at = Pixels::new(0, 0, 180, 110);
    let first = crate::combo::layer(None, &sink, at, false).unwrap();
    let second = crate::combo::layer(Some(&first), &sink, at, true).unwrap();
    assert_ne!(first.number(), second.number());
    let drawing = Drawing::new().unwrap();
    let shadow = car_platform::ui::frame::Edges::default();
    let mut own = crate::combo::Layer::new(second, &drawing, at, shadow, 1.).unwrap();
    own.draw(|p| p.fill(Rect::new(0., 0., 10., 10.), Colour::rgb(1, 2, 3)))
        .unwrap();
    own.lay((128, 4)).unwrap();
    own.arrange(&drawing, Pixels::new(0, 0, 270, 165), shadow, 1.5)
        .unwrap();
    own.draw(|_| {}).unwrap();
    own.lay((255, 0)).unwrap();
    assert!(!first.seen() && !own.window.seen())
}

#[test]
fn the_switch_in_a_row_keeps_the_recorded_track_and_knob() {
    // Dashboard.cs:3703-3718. SoftTheme.cs:1001. Use the existing
    // SoftCheck record for the common drawing on a different ground.
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    setter.set_scale(1.5);
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 300., 110.),
        scale: 1.5,
        flow: Flow::LeftToRight,
    };
    let list = list(at);
    let view = list.view(at);
    let x = (view.heads[2].x * 1.5).round() as usize + 15 + 3;
    let y = (view.body.y * 1.5).round() as usize + (view.step as usize - 33) / 2 + 16;
    let mut target = Bitmap::new(&drawing, 450, 165, 1.5, Ground::Opaque).unwrap();
    let data = include_str!("../../tests/data/controls-of-the-c-sharp-window.txt");
    for (name, appearance) in [
        ("plain-light-150", Appearance::Light),
        ("plain-dark-150", Appearance::Dark),
    ] {
        let line = data
            .lines()
            .find(|l| l.starts_with(&format!("{name}\tswitch-on-rest\t")))
            .unwrap();
        let recorded: Vec<_> = line
            .split('\t')
            .nth(7)
            .unwrap()
            .split_whitespace()
            .flat_map(|run| {
                let (hex, n) = run.split_once('*').unwrap_or((run, "1"));
                std::iter::repeat_n(u32::from_str_radix(hex, 16).unwrap(), n.parse().unwrap())
            })
            .collect();
        let skin = Skin::new(&drawing, Theme::new(appearance, Design::Plain, None));
        target
            .draw(|painter| {
                list.paint(
                    &Paint {
                        painter,
                        skin: &skin,
                        setter: &setter,
                        clock: &clock,
                        flow: at.flow,
                        text: Default::default(),
                        ground: skin.colour(Token::Card),
                    },
                    at.rect,
                )
            })
            .unwrap();
        let pixels = target.pixels().unwrap();
        // The recorder starts 12 DIPs before the switch. Avoid antialiasing
        // on the two ends, compare the interiors of the track and the knob.
        for dx in [12, 18, 24, 39, 45, 48] {
            let index = (450 * y + x + dx) * 4;
            let rgb = u32::from_le_bytes(pixels[index..index + 4].try_into().unwrap()) & 0xffffff;
            assert_eq!(rgb, recorded[18 + dx], "{name} at {dx}")
        }
    }
}

#[test]
fn a_reader_builds_only_visible_and_requested_rows() {
    // SoftList.cs:1093-1167,1964-1973. Native children are queried on demand.
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let flow = Flow::LeftToRight;
    let at = Where {
        clock: &clock,
        flow,
        scale: 1.,
        rect: Rect::new(0., 0., 300., 160.),
    };
    let mut l = List::new("History", vec![Column::new("Name", 1, 60., 80.)], 20., 16.);
    l.replace(
        at,
        (0..10000)
            .map(|i| Row::new(i.to_string(), vec![i.to_string()]))
            .collect(),
    );
    let mut tree = Tree::new(Style::default(), Some(Box::new(l)));
    let root = tree.root();
    tree.arrange(
        Room {
            width: 300,
            height: 160,
            scale: 1.,
            flow,
        },
        Measuring {
            measure: &setter,
            scale: 1.,
            text: Default::default(),
        },
    );
    tree.settle(&clock);
    let mut p = Providers::default();
    let (nodes, _) = p.read(&tree, &clock, "", Some(root), flow);
    assert_eq!(nodes.len(), 2 + 4 * 2);
    p.request_row(root.key(), "9999");
    let (nodes, _) = p.read(&tree, &clock, "", Some(root), flow);
    assert_eq!(nodes.len(), 2 + 5 * 2);
    assert_eq!(nodes.last().unwrap().said.name, "9999");
}

#[test]
fn the_field_owns_the_list_even_when_it_is_closed() {
    // SoftCombo.cs:686-727,730-737,770-798. GetChild on a collapsed list
    // can still return an offscreen, unselected item.
    let clock = Clock::new(Motion::Nothing);
    let flow = Flow::LeftToRight;
    let at = Where {
        clock: &clock,
        flow,
        scale: 1.,
        rect: Rect::new(0., 0., 300., 35.),
    };
    let mut c = combo(at);
    c.perform(&clock, access::Act::Choose, Some(4));
    let mut tree = Tree::new(Style::default(), Some(Box::new(c)));
    let root = tree.root();
    let mut p = Providers::default();
    let (open, focus) = p.read(&tree, &clock, "", Some(root), flow);
    let list = open[1].key;
    assert_eq!(open[1].parent, Some(root.key()));
    let chosen = open.iter().find(|n| Some(n.key) == focus).unwrap();
    assert_eq!(chosen.parent, Some(list));
    assert_eq!(chosen.said.name, "Item 4");
    assert_eq!(chosen.said.chosen, Some(access::Chosen::Yes));
    assert_eq!(
        open[0].said.value,
        access::Value::Text("Item 99".into(), access::Edit::ReadOnly)
    );
    tree.change::<Combo>(root, |c| {
        c.close(&clock, false);
        Some(Change::Look)
    });
    p.request_choice(root.key(), 4);
    let (closed, focus) = p.read(&tree, &clock, "", Some(root), flow);
    assert_eq!(focus, Some(root.key()));
    assert_eq!(closed.len(), 3);
    assert_eq!(closed[1].key, list);
    assert_eq!(closed[2].parent, Some(list));
    assert_eq!(closed[2].said.name, "Item 4");
    assert_eq!(closed[2].shown, Pixels::default());
    assert_eq!(closed[2].said.chosen, Some(access::Chosen::No));
    assert_eq!(p.read(&tree, &clock, "", Some(root), flow).0.len(), 2);
}

/// SoftList.cs OnDrawItem: a row's hairline is one line across the row, whatever cell it is under and whichever way the
/// row reads. Windows' own answer for a mirrored cell left gaps in it.
#[test]
fn a_rows_hairline_crosses_the_whole_row_in_both_directions() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    for lang in ["en", "ar", "he", "fa"] {
        let flow = Flow::of(lang);
        assert_eq!(flow == Flow::RightToLeft, lang != "en");
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, lang, reading);
        for scale in [1., 1.5, 2.] {
            setter.set_scale(scale);
            let rect = Rect::new(0., 0., 300., 160.);
            let at = Where {
                clock: &clock,
                rect,
                flow,
                scale,
            };
            let list = list(at);
            let v = list.view(at);
            let width = (300. * scale) as u32;
            let mut target = Bitmap::new(
                &drawing,
                width,
                (160. * scale) as u32,
                scale,
                Ground::Opaque,
            )
            .unwrap();
            target
                .draw(|p| {
                    let ground = skin.colour(Token::Canvas);
                    p.clear(ground);
                    list.paint(
                        &Paint {
                            painter: p,
                            skin: &skin,
                            setter: &setter,
                            clock: &clock,
                            flow,
                            text: Default::default(),
                            ground,
                        },
                        rect,
                    );
                })
                .unwrap();
            let bytes = target.pixels().unwrap();
            let px = |v: f32| (v * scale).round_ties_even() as usize;
            let line = skin.colour(Token::Line);
            // The chosen row and the two below it.
            assert!(v.body.w > 200.);
            for row in 0..3 {
                let area = v.cell(row, v.body);
                assert_eq!((area.x, area.w), (v.body.x, v.body.w));
                let y = px(area.end_y()) - 1;
                for x in px(area.x)..px(area.end_x()) {
                    let i = 4 * (y * width as usize + x);
                    assert_eq!(
                        Colour::rgb(bytes[i + 2], bytes[i + 1], bytes[i]),
                        line,
                        "{lang} {scale} row {row} at {x}, {y}"
                    );
                }
            }
        }
    }
}
