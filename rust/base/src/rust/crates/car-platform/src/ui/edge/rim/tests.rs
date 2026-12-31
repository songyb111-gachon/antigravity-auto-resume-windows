use car_brand::shape::{ORDER, Segment, distance, outline};

use super::*;

/// The brand's shape at a design's smoothing, as car-ui hands it over.
pub(in crate::ui) struct Brand(pub f64);

impl Shape for Brand {
    fn outline(&self, rect: Rect, radius: f32) -> Outline {
        let far = [rect.x, rect.y, rect.end_x(), rect.end_y()].map(f64::from);
        let point = |(x, y): (f64, f64)| Point::new(x as f32, y as f32);
        let on = |(x, y): (f64, f64), radius: f64, degrees: f64| {
            let angle = degrees.to_radians();
            (x + radius * angle.cos(), y + radius * angle.sin())
        };
        let mut pieces = Vec::new();
        for segment in outline(far, f64::from(radius), self.0, &ORDER) {
            let from = match segment {
                Segment::Point(point) => point,
                Segment::Bezier([from, ..]) => from,
                Segment::Arc(centre, radius, from, _) => on(centre, radius, from),
            };
            pieces.push(Piece::Line(point(from)));
            pieces.extend(match segment {
                Segment::Point(_) => None,
                Segment::Bezier([_, one, two, to]) => {
                    Some(Piece::Bezier([one, two, to].map(point)))
                }
                Segment::Arc(centre, radius, from, sweep) => Some(Piece::Arc {
                    to: point(on(centre, radius, from + sweep)),
                    radius: radius as f32,
                    large: false,
                }),
            });
        }
        let Some(Piece::Line(start)) = pieces.first().copied() else {
            panic!("an outline begins somewhere")
        };
        Outline {
            start,
            pieces,
            closed: true,
        }
    }

    fn distance(&self, at: (f64, f64), half: (f64, f64), radius: f64) -> f64 {
        distance(at.0, at.1, half.0, half.1, radius, self.0).unwrap()
    }
}

/// The window's edge in the Soft design and the light theme.
/// A round corner whose distance costs nothing: for a test that makes many windows and looks at none.
struct Quick;

impl Shape for Quick {
    fn outline(&self, rect: Rect, radius: f32) -> Outline {
        Brand(0.0).outline(rect, radius)
    }

    fn distance(&self, at: (f64, f64), half: (f64, f64), radius: f64) -> f64 {
        let (x, y) = (at.0.abs() - half.0 + radius, at.1.abs() - half.1 + radius);
        x.max(y).min(0.0) + x.max(0.0).hypot(y.max(0.0)) - radius
    }
}

pub(in crate::ui) fn quick() -> Look {
    Look {
        shape: Rc::new(Quick),
        radius: 8.0,
        ..soft()
    }
}

pub(in crate::ui) fn soft() -> Look {
    Look {
        shape: Rc::new(Brand(0.6)),
        radius: 16.0,
        ground: Colour::rgb(0xf2, 0xf4, 0xf7),
        line: Colour::rgb(0xc9, 0xcf, 0xd8),
        shade: Colour::rgb(0, 0, 0),
    }
}

fn look(smoothing: f64, radius: f32) -> Look {
    Look {
        shape: Rc::new(Brand(smoothing)),
        radius,
        ..soft()
    }
}

/// A window of 96 by 84 DIPs, large enough for four corners at any scale.
fn size(scale: f32) -> (i32, i32) {
    (whole(96.0, scale.into()), whole(84.0, scale.into()))
}

fn rim(look: &Look, scale: f32) -> Rim {
    let rim = Corners::default().rim(look, size(scale), scale);
    assert!(rim.fits());
    rim
}

fn composed(rim: &Rim, look: &Look, cover: Cover) -> Vec<u8> {
    let (w, h) = rim.companion();
    let mut bytes = vec![7; (w * h * 4) as usize];
    rim.compose(look, cover, &mut bytes);
    bytes
}

/// The C# window's own picture of its edge (`WindowShape.Compose`, 2026-12-23), as the hash of its bytes, for each design
/// and scale; and how many boxes its region has.
#[test]
fn the_edge_is_todays_windows() {
    let hash = |bytes: &[u8]| {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        })
    };
    for (smoothing, radius, today) in TODAY {
        for (scale, boxes, picture) in today {
            let look = look(smoothing, radius);
            let rim = rim(&look, scale);
            assert_eq!(rim.region().len(), boxes, "{radius} at {scale}");
            let ours = hash(&composed(&rim, &look, Cover::Edge));
            assert_eq!(ours, picture, "{radius} at {scale}");
        }
    }
}

type Today = [(f32, usize, u64); 7];

const TODAY: [(f64, f32, Today); 2] = [
    (
        0.6,
        16.0,
        [
            (1.0, 21, 0xed2f_cdcf_dcc9_efe1),
            (1.25, 25, 0x6c37_65ef_9bdf_8039),
            (1.5, 29, 0x6479_67d8_5141_9ecd),
            (1.75, 35, 0xdd16_04cb_b44d_2bbd),
            (2.0, 39, 0xe200_aa18_e0af_a289),
            (2.5, 49, 0xb3f7_6f47_5a5a_3a49),
            (3.0, 59, 0x3bda_f7ca_471f_1d1d),
        ],
    ),
    (
        0.0,
        8.0,
        [
            (1.0, 11, 0x8b50_cad2_0d97_4d61),
            (1.25, 13, 0x8112_e310_43e0_eac9),
            (1.5, 15, 0xff72_727f_6b3e_f3c9),
            (1.75, 19, 0xd82a_c50d_6687_8579),
            (2.0, 21, 0x6a1a_3f15_5ae1_2621),
            (2.5, 25, 0xdde9_0ab4_aab0_a031),
            (3.0, 29, 0x6fa3_3b79_be5c_94a5),
        ],
    ),
];

#[test]
fn a_picture_made_of_its_corners_is_the_one_made_pixel_by_pixel() {
    for scale in [1.0, 1.5] {
        for cover in [Cover::Edge, Cover::Shade] {
            let look = soft();
            let rim = rim(&look, scale);
            let (w, margin) = (rim.companion().0, rim.margin());
            for (at, pixel) in composed(&rim, &look, cover)
                .as_chunks::<4>()
                .0
                .iter()
                .enumerate()
            {
                let (x, y) = (at as i32 % w - margin, at as i32 / w - margin);
                assert_eq!(*pixel, rim.pixel(x, y, &look, cover), "{x}, {y} at {scale}");
            }
        }
    }
}

#[test]
fn the_shadow_and_the_hairline_have_todays_numbers() {
    assert_eq!((REACH, DROP, PEAK), (14.0, 6.0, 0.17));
    let hairs = [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0].map(hairline);
    assert_eq!(hairs, [1, 1, 1, 1, 2, 2, 3]);
    assert_eq!([1.0, 1.25, 1.5, 2.0].map(margin), [20, 26, 30, 40]);
}

/// Half of every pixel's covering, counted on the brand's outline as a polygon: another way than [`Curve`]'s.
fn counted(size: (i32, i32), inset: i32, radius: f64, smoothing: f64) -> impl Fn(i32, i32) -> f64 {
    let far = [inset, inset, size.0 - inset, size.1 - inset].map(f64::from);
    let edge = car_brand::shape::flatten(
        &outline(far, radius - f64::from(inset), smoothing, &ORDER),
        48,
    );
    move |x, y| {
        let mut inside = 0;
        for part in 0..SAMPLES * SAMPLES {
            let at =
                |part: usize, from: i32| f64::from(from) + (part as f64 + 0.5) / SAMPLES as f64;
            let (px, py) = (at(part % SAMPLES, x), at(part / SAMPLES, y));
            let mut before = edge[edge.len() - 1];
            let mut within = false;
            for &now in &edge {
                if (now.1 > py) != (before.1 > py)
                    && px < before.0 + (now.0 - before.0) * (py - before.1) / (now.1 - before.1)
                {
                    within = !within;
                }
                before = now;
            }
            inside += usize::from(within);
        }
        inside as f64 / (SAMPLES * SAMPLES) as f64
    }
}

/// Defect B: a line between the hairline and the window at 150 %. Over any ground, what is seen is the corner itself.
#[test]
fn over_every_ground_it_is_the_corner_and_nothing_between() {
    for scale in [1.0, 1.5, 2.0] {
        let look = soft();
        let rim = rim(&look, scale);
        let radius = f64::from(look.radius) * f64::from(scale);
        let outer = counted(rim.size, 0, radius, 0.6);
        let inner = counted(rim.size, rim.corner.hair, radius, 0.6);
        let (tile, margin) = (rim.corner.tile, rim.margin());
        for (top, rows) in [(true, -margin..tile), (false, -tile..margin)] {
            for y in rows.map(|y| if top { y } else { y + rim.size.1 }) {
                for x in -margin..tile {
                    let near = (-2..tile).contains(&x);
                    let (outer, inner) = if near {
                        (outer(x, y), inner(x, y))
                    } else {
                        (0.0, 0.0)
                    };
                    for ground in [
                        0.0,
                        255.0,
                        128.0,
                        if (x + y) & 8 == 0 { 40.0 } else { 220.0 },
                    ] {
                        let shadow = rim.shadow(x, y, &look);
                        let ideal = f64::from(look.ground.b) * inner
                            + f64::from(look.line.b) * (outer - inner)
                            + (1.0 - outer)
                                * (f64::from(look.shade.b) * shadow + ground * (1.0 - shadow));
                        // Route B: the window hard and square inside its region; route A: smooth by its own alpha.
                        let hard = if rim.own(x, y) {
                            look.ground.b.into()
                        } else {
                            ground
                        };
                        let smooth = f64::from(look.ground.b) * inner
                            + f64::from(look.line.b) * (outer - inner)
                            + ground * (1.0 - outer);
                        for (cover, under) in [(Cover::Edge, hard), (Cover::Shade, smooth)] {
                            let [over, .., alpha] = rim.pixel(x, y, &look, cover);
                            let seen = f64::from(over) + under * (1.0 - f64::from(alpha) / 255.0);
                            assert!(
                                (seen - ideal).abs() <= 2.0,
                                "{cover:?} at {scale}, {x}, {y} over {ground}: {seen}, not {ideal}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn every_pixel_has_one_painter() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0] {
        for look in [soft(), look(0.0, 8.0)] {
            let rim = rim(&look, scale);
            for y in 0..rim.corner.tile {
                for x in 0..rim.corner.tile {
                    let [.., alpha] = rim.pixel(x, y, &look, Cover::Edge);
                    let hair = x.min(y) < rim.corner.hair || rim.inner(x, y) < 1.0;
                    if rim.own(x, y) {
                        assert!(alpha == if hair { 255 } else { 0 }, "{x}, {y} at {scale}");
                    } else if rim.outer(x, y) > 1.0 / 255.0 {
                        assert!(alpha > 0, "{x}, {y} at {scale}: nobody's");
                    }
                }
            }
        }
    }
}

/// A picture of the window has the corner and the hairline, and no shadow.
#[test]
fn a_still_is_cut_as_the_screen_shows_the_window() {
    let look = soft();
    let rim = rim(&look, 1.5);
    let ground = [look.ground.b, look.ground.g, look.ground.r, 0];
    let mut bytes = ground.repeat((rim.size.0 * rim.size.1) as usize);
    rim.cut_still(&look, &mut bytes);
    for (at, [b, _, _, alpha]) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (at as i32 % rim.size.0, at as i32 / rim.size.0);
        let (outer, inner) = (rim.outer(x, y), rim.inner(x, y));
        assert!((f64::from(*alpha) - outer * 255.0).abs() <= 0.5);
        let seen = f64::from(*b) * outer;
        let ideal = f64::from(look.ground.b) * inner + f64::from(look.line.b) * (outer - inner);
        assert!(*alpha == 0 || (seen - ideal).abs() <= 1.0, "{x}, {y}");
    }
    assert_eq!(bytes[..4], [0; 4]);
}

#[test]
fn a_corner_is_kept_from_one_size_to_the_next_and_cut_again_for_another_scale() {
    let look = soft();
    let mut corners = Corners::default();
    let first = corners.rim(&look, (300, 200), 1.0);
    let larger = corners.rim(&look, (900, 700), 1.0);
    assert!(Rc::ptr_eq(&first.corner, &larger.corner));
    let scaled = corners.rim(&look, (900, 700), 1.5);
    assert!(!Rc::ptr_eq(&first.corner, &scaled.corner));
    let small = corners.rim(&look, (40, 300), 1.0);
    assert!(!small.fits());
}

/// The time for the companion of a window of 1500 by 1000 at 150 %, said and not judged: 4 ms is what it may take on a
/// PC that does nothing else, in a build that is made to be fast.
#[test]
fn a_large_window_costs_its_corners() {
    let look = soft();
    let mut corners = Corners::default();
    corners.rim(&look, (1500, 1000), 1.5);
    let rim = corners.rim(&look, (1500, 1000), 1.5);
    let (w, h) = rim.companion();
    let mut bytes = vec![0; (w * h * 4) as usize];
    let began = std::time::Instant::now();
    rim.compose(&look, Cover::Edge, &mut bytes);
    println!("{:?} for {w} by {h}", began.elapsed());
    // Between its corners a side is one pixel said again.
    let middle = (h / 2 * w * 4) as usize;
    let row = &bytes[middle..middle + (w * 4) as usize];
    assert_eq!(row, &bytes[middle + row.len()..middle + 2 * row.len()]);
}
