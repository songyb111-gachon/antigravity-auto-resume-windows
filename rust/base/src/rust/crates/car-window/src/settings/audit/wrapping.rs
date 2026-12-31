//! The same DirectWrite paragraphs that the Settings tree measures and draws.
use super::*;
use car_platform::ui::text::{Setting, Shown};
use car_ui::{theme::TextSize, tree::Widget};

fn anywhere(c: char) -> bool {
    matches!(c as u32, 0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef)
}

fn check(setter: &Typesetter, text: &str, room: f32, scale: f32) -> usize {
    let style = Role::Body.style(TextSize::default());
    let width = |s: &str| {
        setter
            .paragraph(s, &Setting::line(style))
            .unwrap()
            .extent()
            .width
    };
    let paragraph = setter
        .paragraph(text, &Setting::words(style, room))
        .unwrap();
    assert!(!paragraph.is_cut(), "{text}");
    let lines = paragraph.lines();
    let mut height = 0.;
    for line in &lines {
        height += line.height;
        let here = paragraph.slice(line.range.clone());
        assert!(width(here) <= room + 0.02, "{scale} {room} {here}");
        if line.wrapped {
            let rest = paragraph.slice(line.range.end..usize::MAX);
            if anywhere(here.chars().next_back().unwrap()) || anywhere(rest.chars().next().unwrap())
            {
                continue;
            }
            if !rest.starts_with(char::is_whitespace) && !here.ends_with(char::is_whitespace) {
                // DirectWrite gives us the physical lines too. Only an overlong
                // word on its own may have an emergency break.
                assert_eq!(here.split_whitespace().count(), 1, "{here}");
                let next = rest.split_whitespace().next().unwrap();
                assert!(
                    width(&format!("{here}{next}")) > room,
                    "{scale} {room} {here}|{rest}"
                );
            } else if let Some(next) = rest.split_whitespace().next() {
                let gap = &rest[..rest.len() - rest.trim_start().len()];
                let longer = format!("{here}{gap}{next}");
                assert!(width(&longer) > room, "{scale} {room} {longer}");
            }
        }
    }
    assert!((paragraph.extent().height - height).abs() < 0.1);
    lines.len()
}

#[test]
fn long_korean_lines_hold_every_word_that_fits() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "ko", Reading::LeftToRight);
    let ko = l10n::catalog("ko");
    let mut total = 0;
    for scale in [1., 1.5, 2.] {
        setter.set_scale(scale);
        for text in ko.values() {
            if text.chars().count() < 40
                || text.contains('\n')
                || !text.chars().any(
                    |c| matches!(c as u32, 0xac00..=0xd7af | 0x1100..=0x11ff | 0x3130..=0x318f),
                )
            {
                continue;
            }
            for room in [160., 240., 360., 520.] {
                total += check(&setter, text, room, scale) - 1;
            }
        }
    }
    assert!(total > 100);
    for locale in ["en", "de", "ja", "zh-CN", "th", "hu"] {
        let words = l10n::catalog(locale);
        for key in [
            "help.notification_card",
            "help.reduce_motion",
            "explain.none_selected",
        ] {
            let text = &words[key];
            assert_eq!(
                Shown::of(text).units(),
                text.encode_utf16().collect::<Vec<_>>()
            );
        }
    }
}

#[test]
fn notification_help_is_a_whole_wrapped_label_at_double_scale() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "ko", Reading::LeftToRight);
    setter.set_scale(2.);
    let room = Room {
        width: 2000,
        height: 1236,
        scale: 2.,
        flow: Flow::LeftToRight,
    };
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let clock = Clock::new(Motion::Nothing);
    let a = Audit {
        locale: "ko",
        setter: &setter,
        skin: &skin,
        clock: &clock,
        room,
    };
    let d = data(0);
    let s = a
        .layout(false)
        .build(&d, &Hero::read("ko", &d, d.now), &NoPlug);
    let expected = crate::hero::word("ko", "help.notification_card");
    let mut found = 0;
    let m = measure(&setter, room);
    s.tree.walk(|n| {
        if let Some(label) = s.tree.get::<Label>(n.id)
            && label.name() == expected
        {
            found += 1;
            assert!(check(&setter, &expected, n.rect.w, 2.) > 1);
            assert_eq!(s.tree.pixels(n.id).h, m.up(label.height(&m, n.rect.w)));
        }
    });
    assert_eq!(found, 1);
}
