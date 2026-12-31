//! Gate: a page read from the right is the exact mirror image of the same page read from the left.

mod common;

use car_platform::ui::Drawing;
use car_ui::layout::{Flow, Measuring};
use car_ui::theme::TextSize;
use car_ui::tree::Room;

#[test]
fn a_page_read_from_the_right_is_the_exact_mirror() {
    let drawing = Drawing::new().unwrap();
    // The same words measured the same way: what differs is the flow and nothing else.
    let setter = common::setter(&drawing, "en");
    let words: Vec<String> = (1..30)
        .map(|at| "a word or two ".repeat(at % 7 + 1))
        .collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let mut seen = 0;
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        for width in [612, 817, 1023, 1500] {
            let place = |flow| {
                let (mut tree, scroll) = common::page(&words);
                let room = Room {
                    width,
                    height: 700,
                    scale,
                    flow,
                };
                let measuring = Measuring {
                    measure: &setter,
                    text: TextSize::default(),
                    scale,
                };
                tree.arrange(room, measuring);
                let mut all = Vec::new();
                tree.walk(|seen| all.push(seen.id));
                let mut all: Vec<_> = all.into_iter().map(|id| tree.pixels(id)).collect();
                let track = tree.track(scroll).expect("a page this long has a bar");
                let edges = [track.x, track.end_x()].map(|x| (x * scale).round() as i32);
                all.push(car_platform::ui::Pixels::new(
                    edges[0],
                    0,
                    edges[1] - edges[0],
                    0,
                ));
                all
            };
            let (left, right) = (place(Flow::LeftToRight), place(Flow::RightToLeft));
            assert_eq!(left.len(), right.len());
            for (one, other) in left.iter().zip(&right) {
                assert_eq!(other.x, width - one.x - one.w, "{one:?} {other:?}");
                assert_eq!((one.y, one.w, one.h), (other.y, other.w, other.h));
                seen += usize::from(one.x != other.x);
            }
        }
    }
    assert!(seen > 1000, "hardly anything moved: this proves nothing");
}
