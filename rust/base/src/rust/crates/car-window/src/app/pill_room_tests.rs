//! The sixth, seventh and eighth tabs share the row with the version when there is room.
use super::*;

struct Extra(usize, [&'static str; 2]);
impl WindowPlug for Extra {
    fn pages(&self) -> &[crate::pages::PageSpec] {
        &Eight.pages()[..self.0]
    }
    fn tab_text(&self, key: &str) -> Option<String> {
        match key {
            "advanced" => Some(self.1[0].into()),
            "chat" => Some(self.1[1].into()),
            _ => None,
        }
    }
}

#[test]
fn the_pill_returns_to_its_slot_after_a_narrow_window_in_both_directions() {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let mut headers = 0;
    for (locale, names) in [
        ("en", ["Advanced features", "Chat"]),
        ("de", ["Erweiterte Funktionen", "Chat"]),
        ("ru", ["Расширенные функции", "Чат"]),
        ("ar", ["الميزات المتقدمة", "الدردشة"]),
    ] {
        let rtl = locale == "ar";
        let setter = Typesetter::new(
            &drawing,
            locale,
            if rtl {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        for (dpi, text) in [
            (1., 1.),
            (1.5, 1.),
            (2., 1.),
            (1., 2.25),
            (1.5, 2.25),
            (2., 1.75),
        ] {
            let _fonts = TextSize::new(text).dashboard();
            let scale = dpi * TextSize::new(text).factor();
            let px = |n: f32| (n * scale).round_ties_even() as i32;
            setter.set_scale(scale);
            let mut d = answered("0.6.24", "advanced");
            let hero = Hero::read(locale, &d, 0.);
            let mut opening = None;
            for (count, chosen, width) in [
                (6, false, 1000.),
                (7, false, 1000.),
                (8, false, 1000.),
                (8, true, 1000.),
                (8, true, 800.),
                (8, true, 1000.),
            ] {
                d.page = if chosen { "chat" } else { "overview" }.into();
                let room = Room {
                    width: px(width),
                    height: px(618.),
                    scale,
                    flow: Flow::of(locale),
                };
                let measure = crate::page::measure(&setter, room);
                let layout = Layout {
                    locale,
                    room,
                    measure,
                    theme: skin.theme(),
                    clock: &clock,
                    commands: ["min", "max", "close"].map(String::from),
                    dirty: false,
                    note: false,
                };
                let shell = layout.build(&d, &hero, &Extra(count - 6, names));
                let why = format!("{locale} {count} {chosen} {width} {dpi} {text}");
                assert_eq!(shell.tabs.len(), count, "{why}");
                let all = boxes(&shell);
                let pill = all[count];
                assert!(
                    pill.w > 0 && pill.x >= 0 && pill.right() <= room.width,
                    "{why}"
                );
                assert!(said(&shell).unwrap().starts_with("0.6.24"));
                if width == 1000. && count == 8 {
                    assert_eq!(opening.get_or_insert_with(|| all.clone()), &all, "{why}");
                    if locale == "en" {
                        assert!(!shell.pill_in_header, "{why}");
                    }
                }
                for pair in all[..count].windows(2) {
                    let (a, b) = (pair[0], pair[1]);
                    if a.y == b.y {
                        assert_eq!(
                            if rtl {
                                a.x - b.right()
                            } else {
                                b.x - a.right()
                            },
                            px(2.),
                            "{why}"
                        );
                    }
                }
                for &id in &shell.tabs {
                    let tab = shell.tree.get::<Spoken<Tab>>(id).unwrap();
                    let actual = shell.tree.pixels(id);
                    assert!(actual.x >= 0 && actual.right() <= room.width, "{why}");
                    assert_eq!(actual.w, measure.up(tab.widths(&measure).ideal), "{why}");
                }
                if shell.pill_in_header {
                    headers += 1;
                    let line = shell.tree.pixels(shell.labels[1]);
                    let close = shell.tree.pixels(shell.captions[2]);
                    assert!(pill.y >= close.bottom() - 1, "{why}");
                    assert!(
                        if rtl {
                            pill.right() < line.x
                        } else {
                            line.right() < pill.x
                        },
                        "{why}"
                    );
                    assert_eq!(
                        if rtl {
                            pill.x - shell.hero.x
                        } else {
                            shell.hero.right() - pill.right()
                        },
                        px(4.),
                        "{why}"
                    );
                    assert!(
                        (line.y..=line.bottom()).contains(&(pill.y + pill.h / 2)),
                        "{why}"
                    );
                } else {
                    let last = all[count - 1];
                    assert!(
                        if rtl {
                            pill.right() < last.x
                        } else {
                            last.right() < pill.x
                        },
                        "{why}"
                    );
                }
            }
        }
    }
    assert!(headers > 0);
}
