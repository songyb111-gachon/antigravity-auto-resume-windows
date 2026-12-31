//! Two pictures laid over each other (the maintainer's decision of 2026-12-23: what a person sees in a Rust window is
//! what the C# window shows). The C# window's render mode and a Rust page draw the same job; this says how much of the
//! two differs, by how much at the most, and where, so that a page is done when its table is empty or every line of it
//! has been looked at.

use std::fmt;

use car_platform::ui::png::Picture;

/// Differing pixels this near each other are one place: the side of the squares they are gathered in.
const NEAR: u32 = 6;
/// No more places than this are written; the rest are counted.
const LISTED: usize = 40;

/// One place where the pictures differ.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    /// How many pixels in it differ.
    pub pixels: usize,
    /// The largest difference of a colour's red, green or blue (or of its alpha), of 255.
    pub most: u8,
    /// The mean of each differing pixel's largest difference.
    pub mean: f64,
}

/// What two pictures of one size have to do with each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Compared {
    pub width: u32,
    pub height: u32,
    /// How many pixels differ by more than what was let pass.
    pub pixels: usize,
    pub most: u8,
    /// Where the largest difference is, and the two colours there: blue, green, red, alpha.
    pub worst: Option<(u32, u32, [u8; 4], [u8; 4])>,
    /// The places, the one with the most differing pixels first.
    pub places: Vec<Place>,
}

/// The pictures are not of one size, so nothing of them can be laid over each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtherSize {
    pub one: (u32, u32),
    pub other: (u32, u32),
}

impl fmt::Display for OtherSize {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ((w, h), (x, y)) = (self.one, self.other);
        write!(
            out,
            "one picture is {w} x {h} pixels and the other {x} x {y}"
        )
    }
}

/// How far two pixels are from each other; two that are clear are the same, whatever colour they would have had.
fn apart(one: [u8; 4], other: [u8; 4]) -> u8 {
    if one[3] == 0 && other[3] == 0 {
        return 0;
    }
    (0..4)
        .map(|at| one[at].abs_diff(other[at]))
        .max()
        .unwrap_or(0)
}

/// Lays `other` over `one`. A pixel counts when it differs by more than `pass` of 255.
pub fn compare(one: &Picture, other: &Picture, pass: u8) -> Result<Compared, OtherSize> {
    let size = |picture: &Picture| (picture.width, picture.height);
    if size(one) != size(other) {
        return Err(OtherSize {
            one: size(one),
            other: size(other),
        });
    }
    let (width, height) = size(one);
    let across = width.div_ceil(NEAR) as usize;
    let mut squares: Vec<Option<Sum>> = vec![None; across * height.div_ceil(NEAR) as usize];
    let mut found = Compared {
        width,
        height,
        pixels: 0,
        most: 0,
        worst: None,
        places: Vec::new(),
    };
    let pixels = one
        .bytes
        .as_chunks::<4>()
        .0
        .iter()
        .zip(other.bytes.as_chunks::<4>().0);
    for (at, (one, other)) in (0u32..).zip(pixels) {
        let by = apart(*one, *other);
        if by <= pass {
            continue;
        }
        let (x, y) = (at % width, at / width);
        found.pixels += 1;
        if by > found.most {
            found.most = by;
            found.worst = Some((x, y, *one, *other));
        }
        let square = &mut squares[(y / NEAR) as usize * across + (x / NEAR) as usize];
        let new = Sum::of(x, y, by);
        *square = Some(square.map_or(new, |sum| sum.with(new)));
    }
    found.places = gathered(squares, across);
    Ok(found)
}

/// What is known of some differing pixels: their box and how far they are apart.
#[derive(Clone, Copy)]
struct Sum {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
    pixels: usize,
    most: u8,
    all: u64,
}

impl Sum {
    fn of(x: u32, y: u32, by: u8) -> Sum {
        Sum {
            left: x,
            top: y,
            right: x + 1,
            bottom: y + 1,
            pixels: 1,
            most: by,
            all: u64::from(by),
        }
    }

    fn with(self, other: Sum) -> Sum {
        Sum {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
            pixels: self.pixels + other.pixels,
            most: self.most.max(other.most),
            all: self.all + other.all,
        }
    }
}

/// Squares that touch, at a side or a corner, are one place.
fn gathered(mut squares: Vec<Option<Sum>>, across: usize) -> Vec<Place> {
    let mut places = Vec::new();
    for start in 0..squares.len() {
        let Some(mut sum) = squares[start].take() else {
            continue;
        };
        let mut waiting = vec![start];
        while let Some(at) = waiting.pop() {
            let (column, row) = (at % across, at / across);
            for down in row.saturating_sub(1)..=row + 1 {
                for along in column.saturating_sub(1)..=(column + 1).min(across - 1) {
                    let beside = down * across + along;
                    if let Some(more) = squares.get_mut(beside).and_then(Option::take) {
                        sum = sum.with(more);
                        waiting.push(beside);
                    }
                }
            }
        }
        places.push(Place {
            x: sum.left,
            y: sum.top,
            w: sum.right - sum.left,
            h: sum.bottom - sum.top,
            pixels: sum.pixels,
            most: sum.most,
            mean: sum.all as f64 / sum.pixels as f64,
        });
    }
    places.sort_by_key(|place| (std::cmp::Reverse(place.pixels), place.y, place.x));
    places
}

impl Compared {
    pub fn is_same(&self) -> bool {
        self.pixels == 0
    }

    /// The part of the picture that differs, 0 to 1.
    pub fn share(&self) -> f64 {
        let all = f64::from(self.width) * f64::from(self.height);
        if all > 0.0 {
            self.pixels as f64 / all
        } else {
            0.0
        }
    }
}

fn colour([b, g, r, a]: [u8; 4]) -> String {
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X} at {a} of 255")
    }
}

/// The table a person reads.
impl fmt::Display for Compared {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Compared { width, height, .. } = self;
        let Some((x, y, one, other)) = self.worst else {
            return writeln!(out, "{width} x {height} pixels: the same");
        };
        writeln!(
            out,
            "{width} x {height} pixels: {} differ ({:.3} %), in {} places",
            self.pixels,
            self.share() * 100.0,
            self.places.len()
        )?;
        writeln!(
            out,
            "the largest difference is {} of 255, at {x}, {y}: {} is {}",
            self.most,
            colour(one),
            colour(other)
        )?;
        writeln!(
            out,
            "{:>7} {:>6} {:>6} {:>6} {:>8} {:>8} {:>6}",
            "left", "top", "wide", "high", "pixels", "largest", "mean"
        )?;
        for place in self.places.iter().take(LISTED) {
            writeln!(
                out,
                "{:>7} {:>6} {:>6} {:>6} {:>8} {:>8} {:>6.1}",
                place.x, place.y, place.w, place.h, place.pixels, place.most, place.mean
            )?;
        }
        match self.places.len().saturating_sub(LISTED) {
            0 => Ok(()),
            more => writeln!(out, "and {more} smaller places"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 4] = [255; 4];

    fn with_box(at: (u32, u32), pixel: [u8; 4]) -> Picture {
        let mut picture = Picture::of(60, 40, WHITE);
        for y in at.1..at.1 + 10 {
            for x in at.0..at.0 + 10 {
                let from = (y as usize * 60 + x as usize) * 4;
                picture.bytes[from..from + 4].copy_from_slice(&pixel);
            }
        }
        picture
    }

    #[test]
    fn the_same_picture_has_an_empty_table() {
        let one = with_box((10, 10), [0, 0, 0, 255]);
        let same = compare(&one, &one, 0).unwrap();
        assert!(same.is_same());
        assert_eq!(same.places, []);
        assert_eq!(same.to_string(), "60 x 40 pixels: the same\n");
    }

    #[test]
    fn a_box_of_another_colour_is_found_where_it_is() {
        let one = Picture::of(60, 40, WHITE);
        let other = with_box((20, 5), [255, 255, 215, 255]);
        let found = compare(&one, &other, 0).unwrap();
        assert_eq!((found.pixels, found.most), (100, 40));
        assert!((found.share() - 100.0 / 2400.0).abs() < 1e-12);
        let [place] = found.places[..] else {
            panic!("one place: {found}");
        };
        assert_eq!((place.x, place.y, place.w, place.h), (20, 5, 10, 10));
        assert_eq!(
            found.to_string(),
            "60 x 40 pixels: 100 differ (4.167 %), in 1 places\n\
             the largest difference is 40 of 255, at 20, 5: #FFFFFF is #D7FFFF\n   \
             left    top   wide   high   pixels  largest   mean\n     \
             20      5     10     10      100       40   40.0\n"
        );
        // What is let pass is not counted, and one more than it is.
        assert!(compare(&one, &other, 40).unwrap().is_same());
        assert_eq!(compare(&one, &other, 39).unwrap().pixels, 100);
    }

    #[test]
    fn places_apart_are_two_and_the_larger_comes_first() {
        let mut other = with_box((40, 20), [0, 0, 0, 255]);
        other.bytes[..4].copy_from_slice(&[0, 0, 0, 255]);
        let found = compare(&Picture::of(60, 40, WHITE), &other, 0).unwrap();
        let sizes: Vec<_> = found.places.iter().map(|each| each.pixels).collect();
        assert_eq!(sizes, [100, 1]);
    }

    #[test]
    fn what_is_clear_in_both_is_the_same_and_another_size_is_said() {
        let clear = |blue| Picture::of(4, 4, [blue, 0, 0, 0]);
        assert!(compare(&clear(0), &clear(9), 0).unwrap().is_same());
        assert!(
            !compare(&clear(0), &Picture::of(4, 4, [0, 0, 0, 255]), 0)
                .unwrap()
                .is_same()
        );
        let error = compare(&clear(0), &Picture::of(4, 5, WHITE), 0).unwrap_err();
        assert_eq!(
            error.to_string(),
            "one picture is 4 x 4 pixels and the other 4 x 5"
        );
    }
}
