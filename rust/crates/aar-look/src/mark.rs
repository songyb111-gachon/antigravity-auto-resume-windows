//! Antigravity Auto Resume's mark: white rounded-square tile, slate rim, 7-stop open ring,
//! rasteriser and tray/taskbar motion frames (`brand/mark.py`, `ui/tray/motion.py`).

use super::{
    math,
    tokens::{Design, Theme, rgb, token},
};
use std::f64::consts::PI;

/// Tile gradient top colour.
pub const ICON_TOP: &str = "#FFFFFF";
/// Tile gradient bottom colour (also `ICON_DIM_TOWARD` for tray/taskbar breathing).
pub const ICON_BOTTOM: &str = "#EFF4FA";
/// Subtle slate rim keeping the white tile crisp on light taskbars.
pub const ICON_RIM: &str = "#CFD9E6";
/// Mark fallback blue.
pub const ICON_MARK: &str = "#2B78FF";
/// Resting head colour (leading end of the 7-stop ring).
pub const ICON_ACCENT: &str = "#2B78FF";

/// 7-stop 4-colour gradient along the 290-degree CCW open ring (Red -> Yellow -> Green -> Blue).
pub const ICON_RING_STOPS: [(f64, &str); 7] = [
    (0.00, "#FC413D"),
    (0.18, "#FF8A00"),
    (0.36, "#FFD400"),
    (0.54, "#2CD45B"),
    (0.72, "#00C268"),
    (0.86, "#00A8E8"),
    (1.00, "#2B78FF"),
];

const RING_STOP_RGB: [(f64, [i64; 3]); 7] = [
    (0.00, [0xFC, 0x41, 0x3D]),
    (0.18, [0xFF, 0x8A, 0x00]),
    (0.36, [0xFF, 0xD4, 0x00]),
    (0.54, [0x2C, 0xD4, 0x5B]),
    (0.72, [0x00, 0xC2, 0x68]),
    (0.86, [0x00, 0xA8, 0xE8]),
    (1.00, [0x2B, 0x78, 0xFF]),
];

pub const RING_INNER: f64 = 0.34;
pub const RING_OUTER: f64 = 0.53;
pub const ARC_START: f64 = 125.0;
pub const ARC_END: f64 = 55.0;
pub const HEAD_RADIUS: f64 = 0.155;
pub const CORNER_LARGE: f64 = 0.30;
pub const CORNER_SMALL: f64 = 0.24;
pub const CORNER_THRESHOLD: i64 = 32;
pub const ICON_SUPERSAMPLE: i64 = 4;

/// Static `.ico` sizes (`assets/make_icon.py` `SIZES`).
pub const ICO_SIZES: [i64; 9] = [16, 20, 24, 32, 40, 48, 64, 128, 256];
/// Plugin card logo size (`assets/make_icon.py` `LOGO_SIZE`).
pub const LOGO_SIZE: i64 = 512;
/// Dark logo rim width (`assets/make_icon.py` `LOGO_RIM`).
pub const LOGO_RIM: f64 = 0.012;
/// Notification-area icon frame sizes (`assets/make_icon.py` `FRAME_SIZES`).
pub const TRAY_SIZES: [i64; 4] = [16, 20, 24, 32];
/// Taskbar button icon frame sizes (`build/make_brand.py` `MARK_SIZES`).
pub const TASKBAR_SIZES: [i64; 4] = [32, 40, 48, 64];

/// Coarse head positions around the ring (`ui/tray/motion.py` `ICON_MOTION["positions"]`).
pub const POSITIONS: i64 = 24;
/// Sub-steps per coarse position for notification-area gliding (`ICON_MOTION["tray_fine"]`).
pub const TRAY_FINE: i64 = 4;
/// Breathing brightness steps (`ICON_MOTION["levels"]`).
pub const LEVELS: i64 = 24;
/// Maximum dim fraction toward `ICON_BOTTOM` (`ICON_MOTION["dim"]`).
pub const DIM: f64 = 0.6;

/// Which palette supplies the fixed semantic head colour on the white tile (`ui/tray/motion.py`).
pub const ICON_HEAD_PALETTE: [(&str, Theme); 3] = [
    ("idle", Theme::Dark),
    ("attention", Theme::Light),
    ("danger", Theme::Light),
];

/// Subtle slate rim width (in half-size units) keeping the white tile crisp on light taskbars.
pub fn icon_tile_rim(size: i64) -> f64 {
    if size >= 64 {
        0.015
    } else if size >= 32 {
        0.025
    } else {
        0.045
    }
}

/// RGB triple along the 4-colour ring at `angle_deg` degrees (CCW from `ARC_START` to `ARC_END`).
pub fn icon_ring_colour(angle_deg: f64) -> [u8; 3] {
    if !angle_deg.is_finite() {
        return [0x2B, 0x78, 0xFF];
    }
    let total = math::rem(ARC_END - ARC_START, 360.0);
    let sweep = math::rem(angle_deg - ARC_START, 360.0);
    let t = if sweep <= total {
        sweep / total
    } else {
        let gap = 360.0 - total;
        if (sweep - total) >= gap / 2.0 {
            0.0
        } else {
            1.0
        }
    };
    for (i, pair) in RING_STOP_RGB.windows(2).enumerate() {
        let [(t0, c0), (t1, c1)] = *pair else {
            continue;
        };
        if t <= t1 || i + 2 == RING_STOP_RGB.len() {
            let local = if t1 <= t0 {
                0.0
            } else {
                ((t - t0) / (t1 - t0)).clamp(0.0, 1.0)
            };
            return [
                math::round_int(c0[0] as f64 + (c1[0] - c0[0]) as f64 * local).clamp(0, 255) as u8,
                math::round_int(c0[1] as f64 + (c1[1] - c0[1]) as f64 * local).clamp(0, 255) as u8,
                math::round_int(c0[2] as f64 + (c1[2] - c0[2]) as f64 * local).clamp(0, 255) as u8,
            ];
        }
    }
    [0x2B, 0x78, 0xFF]
}

/// Signed distance to a rounded square centred on `(0, 0)` with half-size 1; negative inside.
pub fn icon_rounded_square(x: f64, y: f64, radius: f64) -> f64 {
    let half = 1.0 - radius;
    let dx = math::max(x.abs() - half, 0.0);
    let dy = math::max(y.abs() - half, 0.0);
    if x.abs() > 1.0 || y.abs() > 1.0 {
        return 1.0;
    }
    math::hypot(dx, dy) - radius
}

/// True inside an annulus sector, angles in radians measured counter-clockwise.
pub fn icon_ring_arc(x: f64, y: f64, inner: f64, outer: f64, start: f64, end: f64) -> bool {
    let distance = math::hypot(x, y);
    if !(inner <= distance && distance <= outer) {
        return false;
    }
    let turn = 2.0 * PI;
    let angle = math::rem(math::atan2(y, x), turn);
    let start = math::rem(start, turn);
    let end = math::rem(end, turn);
    if start <= end {
        start <= angle && angle <= end
    } else {
        angle >= start || angle <= end
    }
}

/// The head's centre on the stroke's centre line, at `angle` degrees (`ARC_END` by default).
pub fn icon_head_centre(angle: Option<f64>) -> (f64, f64) {
    let middle = (RING_INNER + RING_OUTER) / 2.0;
    let radians = angle.unwrap_or(ARC_END).to_radians();
    (middle * radians.cos(), middle * radians.sin())
}

/// One pixel's supersamples: `[covered, heads, red_sum, green_sum, blue_sum]`.
pub type Sample = [i64; 5];

/// Options for [`icon_samples`].
#[derive(Clone, Debug, Default)]
pub struct Samples<'a> {
    pub rim: f64,
    pub head_angle: Option<f64>,
    pub no_head: bool,
    pub bounds: Option<[i64; 4]>,
    pub body: Option<(&'a str, &'a str)>,
}

/// Rasterise supersamples pixel by pixel (`brand/mark.py` `icon_samples`).
pub fn icon_samples(size: i64, asked: &Samples<'_>) -> Option<Vec<Vec<Sample>>> {
    if size <= 0 || !asked.rim.is_finite() || asked.rim < 0.0 {
        return None;
    }
    let steps = ICON_SUPERSAMPLE;
    let scale = (size.checked_mul(steps)?) as f64;
    let radius = if size >= CORNER_THRESHOLD {
        CORNER_LARGE
    } else {
        CORNER_SMALL
    };
    let (top_rgb, bottom_rgb, effective_rim) = match asked.body {
        Some((top, bottom)) => (rgb(top)?, rgb(bottom)?, 0.0),
        None => (
            rgb(ICON_TOP)?,
            rgb(ICON_BOTTOM)?,
            if asked.rim > 0.0 {
                asked.rim
            } else {
                icon_tile_rim(size)
            },
        ),
    };
    let top_colour = top_rgb.map(i64::from);
    let bottom_colour = bottom_rgb.map(i64::from);
    let rim_colour = rgb(ICON_RIM)?.map(i64::from);
    let (start, end) = (ARC_START.to_radians(), ARC_END.to_radians());
    let (head_x, head_y) = icon_head_centre(asked.head_angle);
    let [left, top, right, bottom] = asked.bounds.unwrap_or([0, 0, size, size]);
    if left < 0 || top < 0 || right < left || bottom < top || right > size || bottom > size {
        return None;
    }
    let mut rows = Vec::new();
    rows.try_reserve_exact(usize::try_from(bottom - top).ok()?)
        .ok()?;
    for py in top..bottom {
        let mut row = Vec::new();
        row.try_reserve_exact(usize::try_from(right - left).ok()?)
            .ok()?;
        for px in left..right {
            let (mut covered, mut heads, mut red, mut green, mut blue) =
                (0i64, 0i64, 0i64, 0i64, 0i64);
            for sy in 0..steps {
                let fy = ((py * steps + sy) as f64 + 0.5) / scale * 2.0 - 1.0;
                for sx in 0..steps {
                    let fx = ((px * steps + sx) as f64 + 0.5) / scale * 2.0 - 1.0;
                    let distance = icon_rounded_square(fx, fy, radius);
                    if distance > 0.0 {
                        continue;
                    }
                    covered += 1;
                    if !asked.no_head && math::hypot(fx - head_x, -fy - head_y) <= HEAD_RADIUS {
                        heads += 1;
                        continue;
                    }
                    let colour = if icon_ring_arc(fx, -fy, RING_INNER, RING_OUTER, start, end) {
                        let deg = math::rem(math::atan2(-fy, fx).to_degrees(), 360.0);
                        icon_ring_colour(deg).map(i64::from)
                    } else if effective_rim != 0.0 && distance >= -effective_rim {
                        rim_colour
                    } else {
                        let pos = (fy + 1.0) / 2.0;
                        [
                            math::round_int(
                                top_colour[0] as f64
                                    + (bottom_colour[0] - top_colour[0]) as f64 * pos,
                            ),
                            math::round_int(
                                top_colour[1] as f64
                                    + (bottom_colour[1] - top_colour[1]) as f64 * pos,
                            ),
                            math::round_int(
                                top_colour[2] as f64
                                    + (bottom_colour[2] - top_colour[2]) as f64 * pos,
                            ),
                        ]
                    };
                    red += colour[0];
                    green += colour[1];
                    blue += colour[2];
                }
            }
            row.push([covered, heads, red, green, blue]);
        }
        rows.push(row);
    }
    Some(rows)
}

/// The notification-area and taskbar icon's five states (`ui/tray/motion.py` `ICON_STATES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IconState {
    Watching,
    Recovering,
    Idle,
    Attention,
    Failed,
}

impl IconState {
    pub const ALL: [IconState; 5] = [
        IconState::Watching,
        IconState::Recovering,
        IconState::Idle,
        IconState::Attention,
        IconState::Failed,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            IconState::Watching => "watching",
            IconState::Recovering => "recovering",
            IconState::Idle => "idle",
            IconState::Attention => "attention",
            IconState::Failed => "failed",
        }
    }
}

/// The head's full RGB colour in `state` at `angle` (`ui/tray/motion.py` `icon_head_colour`).
///
/// Running states follow the 7-stop ring gradient at `angle` (`ARC_END` at rest); non-running
/// states use `ICON_HEAD_PALETTE` against Antigravity's Soft tokens.
pub fn icon_head_colour(state: IconState, angle: Option<f64>) -> [u8; 3] {
    match state {
        IconState::Watching | IconState::Recovering => icon_ring_colour(angle.unwrap_or(ARC_END)),
        IconState::Idle => token(Theme::Dark, Design::Soft, "idle")
            .and_then(rgb)
            .unwrap_or([0x5F, 0x6E, 0x80]),
        IconState::Attention => token(Theme::Light, Design::Soft, "attention")
            .and_then(rgb)
            .unwrap_or([0xB4, 0x53, 0x09]),
        IconState::Failed => token(Theme::Light, Design::Soft, "danger")
            .and_then(rgb)
            .unwrap_or([0xBD, 0x04, 0x15]),
    }
}
