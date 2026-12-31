//! Same room as the shell audit, real DirectWrite measures, no HWND.
use crate::{
    data::Data,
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
    clock::{Clock, Motion},
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Design, SystemColours, Theme},
    tree::Room,
};
pub(crate) fn matrix(mut check: impl FnMut(&Layout<'_>, &Skin, &Typesetter)) {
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
    for &locale in car_words::l10n::LOCALES {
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
                            locale,
                            room,
                            measure: measure(&setter, room),
                            theme: skin.theme(),
                            clock: &clock,
                            commands: ["min", "max", "close"].map(String::from),
                            dirty: false,
                            note: false,
                        };
                        check(&layout, &skin, &setter);
                    }
                }
            }
        }
    }
}
/// One room of [`matrix`], for what does not depend on how it looks.
pub(crate) fn matrix_one(locale: &str, check: impl FnOnce(&Layout<'_>, &Skin, &Typesetter)) {
    let drawing = Drawing::new().unwrap();
    let clock = Clock::new(Motion::Nothing);
    let flow = Flow::of(locale);
    let setter = Typesetter::new(&drawing, locale, Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow,
    };
    let layout = Layout {
        locale,
        room,
        measure: measure(&setter, room),
        theme: skin.theme(),
        clock: &clock,
        commands: ["min", "max", "close"].map(String::from),
        dirty: false,
        note: false,
    };
    check(&layout, &skin, &setter)
}
pub(crate) fn mount(layout: &Layout<'_>, d: &Data) -> (Shell, Book) {
    let mut b = Book::default();
    let shell = layout.mount(d, &Hero::read(layout.locale, d, d.now), &NoPlug, &mut b);
    (shell, b)
}
pub(crate) fn view<'a>(s: &'a mut Shell, l: &'a Layout<'_>, d: &'a Data) -> View<'a> {
    View {
        tree: &mut s.tree,
        nodes: &mut s.nodes,
        host: s.page,
        data: d,
        locale: l.locale,
        theme: l.theme,
        clock: l.clock,
        room: l.room,
        measure: l.measure,
        plug: &NoPlug,
    }
}
pub(crate) fn update(s: &mut Shell, b: &mut Book, l: &Layout<'_>, d: &Data) {
    b.update(&mut view(s, l, d));
    s.tree.arrange_slots(l.room, l.measure, &s.slots);
}
pub(crate) fn check(s: &Shell, l: &Layout<'_>, skin: &Skin) {
    let failures = s.audit(skin, l.measure);
    assert!(
        failures.is_empty(),
        "{} {:?} {failures:?}",
        l.locale,
        l.room
    );
}
