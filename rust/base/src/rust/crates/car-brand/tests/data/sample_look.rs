use crate::data::D;
use crate::mark::{Sample, Samples};
pub use crate::shared::{
    CLASSIC_DARK, CLASSIC_LIGHT, DARK, EDITION_INK, ICON_ACCENT, ICON_BOTTOM, ICON_HEAD_PALETTE,
    ICON_MARK, ICON_SHAPE, ICON_SUPERSAMPLE, LIGHT, PLAIN_DARK, PLAIN_LIGHT, RAMP,
};

pub static BRAND: D = D::S("#9246AC");
pub static ICON_TOP: D = D::S("#601383");

pub(crate) fn sample(size: i64, options: &Samples<'_>) -> crate::Py<Vec<Vec<Sample>>> {
    crate::mark::uniform_samples(size, options)
}

pub(crate) fn head(_: Option<&str>, angle: Option<f64>) -> [i64; 3] {
    let end = ICON_SHAPE.at("arc_end").f();
    if angle.unwrap_or(end) < end {
        [10, 90, 80]
    } else {
        [90, 10, 80]
    }
}
