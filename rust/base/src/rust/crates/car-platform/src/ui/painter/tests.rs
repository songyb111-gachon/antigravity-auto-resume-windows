//! What `ui::painter` is held to. Nothing here is on the screen.

use super::super::text::{Reading, Setting, Style, Typesetter, Weight};
use super::super::{Outline, Piece};
use super::*;

const WHITE: Colour = Colour::rgb(255, 255, 255);
const INK: Colour = Colour::rgb(20, 40, 60);

fn at(bitmap: &Bitmap, x: u32, y: u32) -> [u8; 4] {
    let start = ((y * bitmap.size.0 + x) * 4) as usize;
    bitmap.pixels().unwrap()[start..start + 4]
        .try_into()
        .unwrap()
}

#[test]
fn a_box_lies_on_whole_pixels_at_any_scale() {
    let drawing = Drawing::new().unwrap();
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let mut made = Bitmap::new(&drawing, 64, 64, scale, Ground::Opaque).unwrap();
        made.draw(|paint| {
            paint.clear(WHITE);
            paint.fill(Rect::new(3.3, 3.3, 11.1, 11.1), INK);
            paint.moved(Point::new(17.7, 0.4), |paint| {
                paint.fill(Rect::new(3.3, 3.3, 11.1, 11.1), INK);
            });
        })
        .unwrap();
        let pixels = made.pixels().unwrap();
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [255, 255, 255, 255] || *pixel == [60, 40, 20, 255]),
            "{scale}: a box has a soft edge"
        );
    }
}

#[test]
fn a_picture_may_outlive_what_it_was_made_with() {
    for _ in 0..20 {
        let mut made = {
            let drawing = Drawing::new().unwrap();
            Bitmap::new(&drawing, 9, 9, 1.0, Ground::Clear).unwrap()
        };
        made.draw(|paint| paint.clear(INK)).unwrap();
        assert_eq!(at(&made, 4, 4), [60, 40, 20, 255]);
    }
}

#[test]
fn a_clip_a_shape_and_an_opacity_hold_only_what_is_in_them() {
    let drawing = Drawing::new().unwrap();
    let mut made = Bitmap::new(&drawing, 40, 40, 1.0, Ground::Clear).unwrap();
    let corner = drawing
        .geometry(&Outline {
            start: Point::new(20.0, 20.0),
            pieces: vec![
                Piece::Line(Point::new(40.0, 20.0)),
                Piece::Line(Point::new(40.0, 40.0)),
                Piece::Line(Point::new(20.0, 40.0)),
            ],
            closed: true,
        })
        .unwrap();
    let all = Rect::new(0.0, 0.0, 40.0, 40.0);
    made.draw(|paint| {
        paint.clear(Colour::default());
        paint.clipped(Rect::new(0.0, 0.0, 10.0, 10.0), |paint| {
            paint.fill(all, INK)
        });
        paint.within(&corner, |paint| {
            paint.faded(0.5, |paint| paint.fill(all, WHITE));
        });
    })
    .unwrap();
    assert_eq!(at(&made, 5, 5), [60, 40, 20, 255]);
    assert_eq!(at(&made, 15, 15), [0; 4]);
    assert_eq!(at(&made, 30, 30), [128; 4]);
    made.draw(|paint| paint.fill(Rect::new(15.0, 15.0, 1.0, 1.0), INK))
        .unwrap();
    assert_eq!(
        at(&made, 15, 15),
        [60, 40, 20, 255],
        "something stayed pushed"
    );
}

#[test]
fn a_stamp_keeps_its_corners_and_stretches_its_sides() {
    let drawing = Drawing::new().unwrap();
    let mut made = Bitmap::new(&drawing, 30, 24, 1.5, Ground::Clear).unwrap();
    // Five by five, every pixel its own value; corners of two.
    let bytes = (0..25u8)
        .flat_map(|n| [n, n, n, if n == 12 { 0 } else { 255 }])
        .collect();
    let stamp = Stamp::new(5, 5, bytes, (2, 2), (2, 2)).unwrap();
    made.draw(|paint| {
        paint.clear(Colour::default());
        paint.stamp(&stamp, Pixels::new(3, 2, 20, 12));
    })
    .unwrap();
    assert_eq!(at(&made, 3, 2)[0], 0);
    assert_eq!(at(&made, 4, 3)[0], 6);
    assert_eq!(at(&made, 22, 13)[0], 24);
    for x in 5..21 {
        assert_eq!(at(&made, x, 2)[0], 2, "{x}");
        assert_eq!(at(&made, x, 13)[0], 22, "{x}");
    }
    assert_eq!(at(&made, 10, 7), [0; 4], "an empty centre is not drawn");
    assert_eq!(at(&made, 23, 7), [0; 4]);
    assert!(Stamp::new(4, 4, vec![0; 64], (2, 2), (1, 1)).is_none());
    assert!(Stamp::new(4, 4, vec![0; 63], (1, 1), (1, 1)).is_none());
}

#[test]
fn the_shadows_kept_are_bounded() {
    let drawing = Drawing::new().unwrap();
    let mut made = Bitmap::new(&drawing, 8, 8, 1.0, Ground::Clear).unwrap();
    made.draw(|paint| {
        for _ in 0..STAMPS * 2 {
            let stamp = Stamp::new(3, 3, vec![9; 36], (1, 1), (1, 1)).unwrap();
            paint.stamp(&stamp, Pixels::new(0, 0, 8, 8));
        }
    })
    .unwrap();
    assert!((1..=STAMPS).contains(&made.stamps()));
    made.forget();
    assert_eq!(made.stamps(), 0);
}

#[test]
fn letters_are_grey_on_a_clear_ground_and_coloured_on_an_opaque_one() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let word = setter
        .paragraph(
            "Willow",
            &Setting::line(Style {
                size: 20.0,
                weight: Weight::Strong,
            }),
        )
        .unwrap();
    let colours = |ground| {
        let mut made = Bitmap::new(&drawing, 90, 30, 1.0, ground).unwrap();
        made.draw(|paint| {
            paint.clear(WHITE);
            paint.text(&word, Point::new(2.0, 1.0), Colour::rgb(0, 0, 0));
        })
        .unwrap();
        let pixels = made.pixels().unwrap();
        assert!(
            pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[0] < 60),
            "nothing drawn"
        );
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[0] != pixel[1] || pixel[1] != pixel[2])
    };
    assert!(!colours(Ground::Clear));
    assert!(colours(Ground::Opaque));
}

#[test]
fn a_picture_is_drawn_on_after_a_panic_in_the_middle_of_one() {
    let drawing = Drawing::new().unwrap();
    let mut made = Bitmap::new(&drawing, 24, 24, 1.0, Ground::Clear).unwrap();
    let shape = drawing
        .geometry(&Outline {
            start: Point::new(0.0, 0.0),
            pieces: vec![
                Piece::Line(Point::new(9.0, 0.0)),
                Piece::Line(Point::new(0.0, 9.0)),
            ],
            closed: true,
        })
        .unwrap();
    for _ in 0..2 {
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = made.draw(|paint| {
                paint.clipped(Rect::new(0.0, 0.0, 5.0, 5.0), |paint| {
                    paint.within(&shape, |paint| {
                        paint.moved(Point::new(3.0, 3.0), |_| panic!("a paint that panics"));
                    });
                });
            });
        }));
        assert!(caught.is_err());
        made.draw(|paint| paint.clear(INK)).unwrap();
        assert_eq!(at(&made, 20, 20), [60, 40, 20, 255], "a clip was left");
    }
}

#[test]
fn a_shadow_of_a_size_that_cannot_be_is_refused() {
    let half = 1 << 31;
    for (width, height, across, down) in [
        (half, half, (0, 0), (0, 0)),
        (1, 1, (u32::MAX, 1), (0, 0)),
        (1, 1, (0, 0), (u32::MAX, 1)),
        (u32::MAX, 1, (0, 0), (0, 0)),
    ] {
        let bytes = if width == 1 { vec![0; 4] } else { Vec::new() };
        assert!(Stamp::new(width, height, bytes, across, down).is_none());
    }
}
