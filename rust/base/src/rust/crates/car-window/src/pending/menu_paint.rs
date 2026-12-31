//! Pending and its Postpone submenu, drawn on transparent bitmaps without opening a window.
use super::*;
use crate::actions::tests::{data, map, matrix, mount, view};
use crate::page::Book;
use car_platform::ui::{
    Colour, Drawing,
    painter::{Bitmap, Ground},
};
use car_ui::theme::{Appearance, Design};

#[test]
fn pending_and_its_child_share_the_palette_insets_and_rounded_layer() {
    let drawing = Drawing::new().unwrap();
    let mut seen = [0; 3];
    matrix(true, |layout, setter, _| {
        let scale = layout.room.scale;
        if layout.locale != "en"
            || layout.theme.design() != Design::Soft
            || !matches!(scale, 1. | 2.)
        {
            return;
        }
        let skin = &car_ui::paint::Skin::new(&drawing, layout.theme.clone());
        let d = data("pending");
        let mut shell = mount(layout, &d, &mut Book::default());
        let v = view(&mut shell, &d, layout);
        let row = map(r#"{"interruption_id":"a","thread_id":"b","code":"scheduled"}"#);
        let popup = Popup::open(&v, &row, Point::new(10., 10.), true);
        let (parent, at) = &popup.levels[0];
        let (child, sub) = Popup::level(&v, parent.items()[0].children.clone(), *at, true, true);
        let (card, hot) = match layout.theme.appearance() {
            Appearance::Light => {
                seen[0] += 1;
                (0xf6f8fb, 0xfbfcfe)
            }
            Appearance::Dark => {
                seen[1] += 1;
                (0x1b212c, 0x212835)
            }
            Appearance::Contrast(_) => {
                seen[2] += 1;
                assert!(parent.uses_native(true) && child.uses_native(true));
                return;
            }
        };
        for (menu, bounds) in [(parent, *at), (&child, sub)] {
            assert!(!menu.uses_native(false));
            assert_eq!(menu.current(), Some(0));
            let r = Rect::new(32., 32., bounds.w, bounds.h);
            let rows: Vec<_> = menu.rows(r, scale).collect();
            assert!(rows.len() >= 4);
            for row in &rows {
                assert_eq!((row.x - r.x, r.end_x() - row.end_x()), (4., 4.));
                assert!(row.y >= r.y + 4. && row.end_y() <= r.end_y());
            }
            let width = ((r.w + 64.) * scale) as u32;
            let mut image = Bitmap::new(
                &drawing,
                width,
                ((r.h + 64.) * scale) as u32,
                scale,
                Ground::Clear,
            )
            .unwrap();
            image
                .draw(|painter| {
                    painter.clear(Colour::default());
                    menu.paint(
                        &Paint {
                            painter,
                            skin,
                            setter,
                            clock: layout.clock,
                            flow: layout.room.flow,
                            text: layout.measure.text,
                            ground: skin.colour(Token::Canvas),
                        },
                        r,
                    );
                })
                .unwrap();
            let pixels = image.pixels().unwrap();
            let colour = |x: f32, y: f32| {
                let i = 4 * ((y * scale) as usize * width as usize + (x * scale) as usize);
                u32::from_le_bytes(pixels[i..i + 4].try_into().unwrap())
            };
            assert!(colour(0., 0.) >> 24 < 255);
            assert!(colour(r.x, r.y) >> 24 < 255);
            assert_eq!(colour(r.x + 16., rows[0].centre().y), 0xff000000 | hot);
            assert_eq!(colour(r.x + 16., rows[1].centre().y), 0xff000000 | card);
        }
    });
    assert!(seen.into_iter().all(|count| count >= 2));
}
