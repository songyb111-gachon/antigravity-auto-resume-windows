//! The window whole: at Windows' largest text size, in the dark, and Save beside real edits.
use super::*;
use crate::{
    data::{Read, tests::golden},
    header::Shell,
    page::{Book, Message},
};
use car_platform::ui::{
    Colour,
    painter::{Bitmap, Ground},
};
use car_ui::{
    chrome::Spoken,
    controls::button::{Button, Weight},
    theme::Token,
    tree::Paint,
};
use std::collections::HashSet;

const PAGES_AND_SECTIONS: [(&str, &str); 10] = [
    ("overview", ""),
    ("pending", ""),
    ("history", ""),
    ("statistics", ""),
    ("diagnostics", ""),
    ("settings", "general"),
    ("settings", "recovery"),
    ("settings", "continuation"),
    ("settings", "appearance"),
    ("settings", "advanced"),
];

fn filled(page: &str, section: &str) -> Data {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.still_shift = Some(0.);
    d.load(
        page,
        if section.is_empty() {
            "general"
        } else {
            section
        },
        0,
        0,
    );
    for read in [
        Read::Describe,
        Read::Settings,
        Read::Dashboard,
        Read::Power,
        Read::Status,
    ] {
        d.complete(read, golden(read.command()), 0);
    }
    d.editors_ready();
    d
}

fn built(layout: &Layout<'_>, page: &str, section: &str) -> Shell {
    let d = filled(page, section);
    let hero = Hero {
        version: "0.6.29".into(),
        edition: Some(word(layout.locale, "edition.advanced_not_loaded")),
        ..Hero::read(layout.locale, &d, d.now)
    };
    layout.mount(&d, &hero, &NoPlug, &mut Book::default())
}

/// The whole of a page that scrolls, with what stands under it moved down: the audit's order of the keyboard is of what
/// is read down the page.
fn unfold(shell: &mut Shell, measure: Measuring<'_>) {
    let Some(page) = shell.nodes.scroll else {
        return;
    };
    let extents = shell.tree.page(page).unwrap().extents();
    let Some(footer) = shell.footer.filter(|_| extents.overflows()) else {
        return;
    };
    let extra = extents.extent - extents.viewport;
    let top = shell.tree.pixels(shell.tree.holder(footer[0]).unwrap()).y;
    for (id, at) in &mut shell.slots {
        if *id == shell.page {
            at.h += extra
        } else if at.y >= top {
            at.y += extra
        }
    }
    shell.room.height += extra;
    shell.tree.arrange_slots(shell.room, measure, &shell.slots);
}

/// TextSizeAuditShare: Windows' largest text size, on a plain screen and on a dense one.
#[test]
fn nothing_is_cut_off_at_windows_largest_text_size_in_any_language() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let mut found = vec![];
    for &locale in l10n::LOCALES {
        let flow = Flow::of(locale);
        let reading = if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        let setter = Typesetter::new(&drawing, locale, reading);
        for (dpi, factor) in [(1f32, 2.25), (1.25, 1.5), (2., 2.25)] {
            let _fonts = TextSize::new(factor).dashboard();
            let scale = dpi * TextSize::new(factor).factor();
            let mut spoken = 0;
            let room = Room {
                width: (1000. * scale).round_ties_even() as i32,
                height: (618. * scale).round_ties_even() as i32,
                scale,
                flow,
            };
            let measure = crate::page::measure(&setter, room);
            let layout = Layout {
                locale,
                room,
                measure,
                theme: skin.theme(),
                clock: &clock,
                commands: ["min", "max", "close"].map(String::from),
                dirty: true,
                note: false,
            };
            for (page, section) in PAGES_AND_SECTIONS {
                let mut shell = built(&layout, page, section);
                unfold(&mut shell, measure);
                shell.tree.walk(|node| {
                    if let Some(widget) = node.widget {
                        let said = widget.said();
                        if said.can_act() {
                            assert!(!said.name.trim().is_empty(), "{locale} {page}/{section}");
                            spoken += 1;
                        }
                    }
                });
                for line in shell.audit(&skin, measure) {
                    found.push(format!("{locale} {dpi} {page}/{section} {line}"));
                }
            }
            assert!(spoken > 150, "{locale} {dpi} {factor}: {spoken}");
        }
    }
    assert!(
        found.is_empty(),
        "{} {:#?}",
        found.len(),
        &found[..found.len().min(20)]
    );
}

/// WindowThemeTests.test_nothing_in_the_dark_window_keeps_a_light_colour, on what is asked of the widgets and on what
/// they paint.
#[test]
fn nothing_in_the_dark_window_keeps_a_light_colour() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let measure = crate::page::measure(&setter, room);
    for design in Design::ALL {
        let [light, dark] = [Appearance::Light, Appearance::Dark]
            .map(|a| Skin::new(&drawing, Theme::new(a, design, None)));
        let all = |skin: &Skin| Token::ALL.map(|t| skin.colour(t)).into_iter().collect();
        let (bright, own): (HashSet<Colour>, HashSet<Colour>) = (all(&light), all(&dark));
        let layout = Layout {
            locale: "en",
            room,
            measure,
            theme: dark.theme(),
            clock: &clock,
            commands: ["min", "max", "close"].map(String::from),
            dirty: true,
            note: false,
        };
        // What stands under things in the light window. A surface is wide, and white letters are not.
        let grounds =
            [Token::Canvas, Token::Card, Token::Inset, Token::Raised].map(|t| light.colour(t));
        for (page, section) in PAGES_AND_SECTIONS {
            let mut shell = built(&layout, page, section);
            shell.tree.walk(|n| {
                let Some(w) = n.widget else { return };
                for colour in [w.ink(&dark), w.ground(&dark)].into_iter().flatten() {
                    assert!(
                        own.contains(&colour) || !bright.contains(&colour),
                        "{page}/{section} {:?} {colour:?}",
                        w.name()
                    );
                }
            });
            let mut to = Bitmap::new(&drawing, 1000, 618, 1., Ground::Opaque).unwrap();
            let ground = dark.colour(Token::Canvas);
            let whole = shell.tree.rect(shell.tree.root());
            to.draw(|painter| {
                painter.clear(ground);
                let paint = Paint {
                    painter,
                    skin: &dark,
                    setter: &setter,
                    clock: &clock,
                    flow: room.flow,
                    text: TextSize::default(),
                    ground,
                };
                shell.tree.paint(&paint, whole);
            })
            .unwrap();
            let bytes = to.pixels().unwrap();
            let stray = bytes
                .as_chunks::<4>()
                .0
                .windows(24)
                .filter(|run| {
                    let colour = |p: &[u8; 4]| Colour::rgb(p[2], p[1], p[0]);
                    grounds.contains(&colour(&run[0])) && run.iter().all(|p| p == &run[0])
                })
                .count();
            assert_eq!(stray, 0, "{page}/{section} {design:?}");
        }
    }
}

/// ThemeSourceRuleTests.test_the_theme_is_adopted_before_the_first_control_is_made. A window cannot be opened here, so
/// this holds the order open() does it in, as the C# rule held Main's.
#[test]
fn the_stored_look_is_read_before_the_first_thing_that_is_drawn() {
    let source = include_str!("../app.rs");
    let open = &source[source.find("fn open(").unwrap()..];
    let mut last = 0;
    for step in [
        "Preferences::read(root, &request, monitor",
        "let mut quiet = motion(&prefs)",
        "Clock::new(Motion::of(quiet))",
        "framed: Some(chrome::framed(&prefs.theme))",
        "Window::new(plan, &mail)",
        "window.set_dark(prefs.theme.appearance() == Appearance::Dark)",
        "skin: Skin::new(&drawing, prefs.theme)",
        "surface.build(&data, &clock, &hero)",
        "show(&window, &request",
    ] {
        let at = open.find(step).unwrap_or_else(|| panic!("no {step}"));
        assert!(at > last, "{step} comes too early");
        last = at;
    }
    let read = open.find("Preferences::read(").unwrap();
    assert!(!open[..read].contains("Skin::new(") && !open[..read].contains("Window::new("));
}

/// tests/test_gui_save_rests.py on the Settings page itself.
#[test]
fn save_has_the_accent_only_for_an_edit_whatever_moves_what_it_is_measured_from() {
    with_settings_scene(|surface, s, d| {
        let theme = surface.skin.theme().clone();
        let resting = |surface: &super::super::Surface<'_>, s: &super::super::Scene| {
            let id = s.shell.footer.unwrap()[1];
            let paints = s
                .shell
                .tree
                .get::<Spoken<Button>>(id)
                .unwrap()
                .0
                .paints(&theme);
            let of = |weight| Button::new("", weight).paints(&theme);
            let plain = paints == of(Weight::Plain);
            assert_eq!(!plain, paints == of(Weight::Primary));
            assert_eq!(plain, !surface.book.dirty(), "it follows the edits");
            plain
        };
        surface.contents(s, d);
        assert!(resting(surface, s), "before anything was read");
        ready(surface, s, d);
        assert!(resting(surface, s), "the settings came");
        for on in ["true", "false"] {
            let status = format!(r#"{{"ok":true,"status":{{"startup_enabled":{on}}}}}"#);
            let answer = car_machine::json::from_str(&status).unwrap();
            let answer = car_surface::wire::Reply::read(answer).unwrap();
            d.complete(Read::Status, Ok(answer), 1);
            surface.contents(s, d);
            assert!(resting(surface, s), "Windows says {on}");
        }
        let mut seen = d.settings.clone().unwrap();
        seen.insert("panel_theme".into(), "dark".into());
        d.observed = Some(seen);
        surface.contents(s, d);
        assert!(resting(surface, s), "another writer's change is no edit");
        // An edit gives it, and taking the edit back takes it away.
        for plain in [false, true, false] {
            surface.book.send(Message::Press("setting.__startup"), d);
            surface.contents(s, d);
            assert_eq!(resting(surface, s), plain);
        }
        // Saved: what was written is what an edit is measured from now.
        surface.book.send(Message::Press("save"), d);
        surface.book.flush(d, 0);
        let mut turn = 0;
        while surface.book.dirty() {
            turn += 1;
            assert!(turn < 6, "the save never ended");
            for (read, call) in d.drain() {
                if let Read::Page(id) = read {
                    surface.book.reply(id, golden(&call.command), d);
                }
            }
            surface.book.flush(d, 0);
        }
        surface.contents(s, d);
        assert!(resting(surface, s), "and at rest again");
    })
}

#[path = "layout_matrix.rs"]
mod layout_matrix;
