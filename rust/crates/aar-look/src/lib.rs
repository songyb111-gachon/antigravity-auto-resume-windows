//! The palette, tile samples and head colours used by product/look.rs.
//! The shared compositor renders them. Only the golden tests need a second renderer.

#![forbid(unsafe_code)]

pub mod mark;
mod math;
pub mod tokens;

pub use mark::{
    ICO_SIZES, ICON_ACCENT, ICON_BOTTOM, ICON_HEAD_PALETTE, ICON_MARK, ICON_RIM, ICON_RING_STOPS,
    ICON_SUPERSAMPLE, ICON_TOP, IconState, LOGO_RIM, LOGO_SIZE, Sample, Samples, TASKBAR_SIZES,
    TRAY_FINE, TRAY_SIZES, icon_head_centre, icon_head_colour, icon_ring_arc, icon_ring_colour,
    icon_rounded_square, icon_samples, icon_tile_rim,
};
pub use tokens::{
    BRAND, CLASSIC_DARK, CLASSIC_LIGHT, DARK, Design, EDITION_INK, LIGHT, PLAIN_DARK, PLAIN_LIGHT,
    RAMP, Theme, palette, rgb, token,
};
