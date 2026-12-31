//! Antigravity Auto Resume's own colour tokens and mark rasteriser (`brand/tokens.py`, `brand/mark.py`,
//! `ui/tray/motion.py`). Pure `std`, zero dependencies.

#![forbid(unsafe_code)]

pub mod mark;
mod math;
pub mod tokens;

pub use mark::{
    ICO_SIZES, ICON_ACCENT, ICON_BOTTOM, ICON_HEAD_PALETTE, ICON_MARK, ICON_RIM, ICON_RING_STOPS,
    ICON_SUPERSAMPLE, ICON_TOP, IconFrames, IconState, LOGO_RIM, LOGO_SIZE, Sample, Samples,
    TASKBAR_SIZES, TRAY_FINE, TRAY_SIZES, icon_head_box, icon_head_centre, icon_head_colour,
    icon_level_colour, icon_pixel, icon_position_angle, icon_render, icon_ring_arc,
    icon_ring_colour, icon_rounded_square, icon_samples, icon_tile_rim, tray_frame,
};
pub use tokens::{
    BRAND, CLASSIC_DARK, CLASSIC_DARK_DIFF, CLASSIC_LIGHT, CLASSIC_LIGHT_DIFF, DARK, DARK_DIFF,
    Design, EDITION_INK, LIGHT, LIGHT_DIFF, PLAIN_DARK, PLAIN_DARK_DIFF, PLAIN_LIGHT,
    PLAIN_LIGHT_DIFF, RAMP, Theme, diff, palette, rgb, token,
};
