//! The shared compositor owns pixels, motion and day motifs. Only the tile samples and ink vary.
use crate::Py;
use crate::data::{D, Num};
use crate::mark::{Sample, Samples};

#[allow(dead_code)]
#[path = "../crates/aar-look/src/mark.rs"]
mod mark;
#[path = "../crates/aar-look/src/math.rs"]
mod math;
#[allow(dead_code)]
#[path = "../crates/aar-look/src/tokens.rs"]
mod tokens;

type Rows = Vec<Vec<Sample>>;
// Preserve the existing ordered dictionary interface, including CSS iteration order.
const fn pairs<const N: usize>(src: [(&'static str, &'static str); N]) -> [(&'static str, D); N] {
    let mut out = [const { ("", D::Null) }; N];
    let mut i = 0;
    while i < N {
        out[i] = (src[i].0, D::S(src[i].1));
        i += 1;
    }
    out
}

const fn ramp<const N: usize>(src: [&'static str; N]) -> [D; N] {
    let mut out = [const { D::Null }; N];
    let mut i = 0;
    while i < N {
        out[i] = D::S(src[i]);
        i += 1;
    }
    out
}

const fn number(v: f64) -> D {
    D::N(Num::F(v))
}

pub static BRAND: D = D::S(tokens::BRAND);
pub static RAMP: D = D::L(&ramp(tokens::RAMP));
pub static LIGHT: D = D::M(&pairs(tokens::LIGHT));
pub static DARK: D = D::M(&pairs(tokens::DARK));
pub static CLASSIC_LIGHT: D = D::M(&pairs(tokens::CLASSIC_LIGHT));
pub static CLASSIC_DARK: D = D::M(&pairs(tokens::CLASSIC_DARK));
pub static PLAIN_LIGHT: D = D::M(&pairs(tokens::PLAIN_LIGHT));
pub static PLAIN_DARK: D = D::M(&pairs(tokens::PLAIN_DARK));
pub static EDITION_INK: D = D::M(&pairs(tokens::EDITION_INK));
pub static ICON_TOP: D = D::S(mark::ICON_TOP);
pub static ICON_BOTTOM: D = D::S(mark::ICON_BOTTOM);
pub static ICON_ACCENT: D = D::S(mark::ICON_ACCENT);
pub static ICON_MARK: D = D::S(mark::ICON_MARK);
pub static ICON_SHAPE: D = D::M(&[
    ("ring_inner", number(mark::RING_INNER)),
    ("ring_outer", number(mark::RING_OUTER)),
    ("arc_start", number(mark::ARC_START)),
    ("arc_end", number(mark::ARC_END)),
    ("head_radius", number(mark::HEAD_RADIUS)),
    ("corner_large", number(mark::CORNER_LARGE)),
    ("corner_small", number(mark::CORNER_SMALL)),
    ("corner_threshold", D::N(Num::I(mark::CORNER_THRESHOLD))),
]);
pub static ICON_SUPERSAMPLE: D = D::N(Num::I(mark::ICON_SUPERSAMPLE));
const fn head_ink((state, theme): (&'static str, tokens::Theme)) -> (&'static str, D) {
    (state, D::S(theme.as_str()))
}
pub static ICON_HEAD_PALETTE: D = {
    let [idle, attention, danger] = mark::ICON_HEAD_PALETTE;
    D::M(&[head_ink(idle), head_ink(attention), head_ink(danger)])
};
pub(crate) fn head(state: Option<&str>, angle: Option<f64>) -> [i64; 3] {
    let state = mark::IconState::ALL
        .into_iter()
        .find(|s| Some(s.as_str()) == state)
        .unwrap_or(mark::IconState::Idle);
    mark::icon_head_colour(state, angle).map(i64::from)
}

pub(crate) fn sample(size: i64, options: &Samples<'_>) -> Py<Rows> {
    mark::icon_samples(
        size,
        &mark::Samples {
            rim: options.rim,
            head_angle: options.head_angle,
            no_head: options.no_head,
            bounds: options.bounds,
            body: options.body,
        },
    )
    .ok_or("ValueError")
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
