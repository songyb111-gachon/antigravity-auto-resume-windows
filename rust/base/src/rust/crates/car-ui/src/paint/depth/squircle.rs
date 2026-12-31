//! Raw shadow before the opaque body lets the painter omit interior pixels.
//! test_squircle_shadows compares every corner with an independent convolution.
use super::*;
use car_brand::{elevation, shape};

fn samples(line: &str) -> Vec<f64> {
    let fields: Vec<_> = line.split_whitespace().collect();
    let n = |i: usize| fields[i].parse::<f64>().unwrap();
    let size = |i| {
        let v = n(i);
        assert!((0.0..=512.0).contains(&v));
        v as usize
    };
    match fields[0] {
        "cover" => {
            let mask = Mask::new(size(5), size(6), n(7), n(8));
            let mut grid = Vec::new();
            for y in 0..size(2) {
                for x in 0..size(1) {
                    grid.push(
                        mask.coverage(x as isize - n(3) as isize, y as isize - n(4) as isize),
                    );
                }
            }
            grid
        }
        "stamp" => {
            let design = Some(fields[2]);
            // Apply the same recipe to the classic circle for the negative control.
            let shadows = elevation::shadows(fields[3], Some(fields[1]), Some("soft")).unwrap();
            let shadow = &shadows[size(4)];
            let (scale, margin, w, h) = (n(5), size(6), size(7), size(8));
            let mask = Mask::new(w, h, n(9), shape::design_smoothing(design).unwrap());
            blurred(
                &mask,
                (w, h),
                shadow.blur.f() * scale / 2.0,
                (shadow.dx.f() * scale, shadow.dy.f() * scale),
                -(margin as isize),
                (w + 2 * margin, h + 2 * margin),
            )
            .into_iter()
            .map(|v| f64::from(pixel(Colour::default(), v * shadow.alpha.f())[3]))
            .collect()
        }
        _ => panic!("unknown mask job"),
    }
}

#[test]
fn window_shadow_samples() {
    let grid = samples("cover 120 90 0 0 120 90 32 0.6");
    assert_eq!(grid.len(), 10800);
    assert_eq!(grid[0], 0.);
    assert_eq!(grid[5400 + 60], 1.);
    assert!(grid.iter().any(|&v| v > 0. && v < 1.));
    if let Ok(lines) = std::env::var("CAR_TEST_SHADOW_LINES") {
        for line in lines.lines() {
            println!("MASK {:?}", samples(line));
        }
    }
}
