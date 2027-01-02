//! Independent pixel and frame oracle used only by the Python and core comparisons.
use super::mark::*;
use super::tokens::rgb;

/// Pixels `[left, top, right, bottom]` a head at `angle` can touch in a `size` icon.
pub fn icon_head_box(size: i64, angle: Option<f64>) -> [i64; 4] {
    let (x, y) = icon_head_centre(angle);
    let size_f = size as f64;
    [
        0.max(((x - HEAD_RADIUS + 1.0) / 2.0 * size_f).floor() as i64),
        0.max(((1.0 - (y + HEAD_RADIUS)) / 2.0 * size_f).floor() as i64),
        size.min(((x + HEAD_RADIUS + 1.0) / 2.0 * size_f).ceil() as i64),
        size.min(((1.0 - (y - HEAD_RADIUS)) / 2.0 * size_f).ceil() as i64),
    ]
}

/// One `[r, g, b, a]` pixel from [`icon_samples`] with the head in `head` (`brand/mark.py` `icon_pixel`).
pub fn icon_pixel(sample: &Sample, head: [u8; 3]) -> [u8; 4] {
    let [covered, heads, red, green, blue] = *sample;
    if covered <= 0 {
        return [0, 0, 0, 0];
    }
    let whole = ICON_SUPERSAMPLE * ICON_SUPERSAMPLE;
    [
        floor_div(red + heads * i64::from(head[0]), covered).clamp(0, 255) as u8,
        floor_div(green + heads * i64::from(head[1]), covered).clamp(0, 255) as u8,
        floor_div(blue + heads * i64::from(head[2]), covered).clamp(0, 255) as u8,
        floor_div(covered * 255, whole).clamp(0, 255) as u8,
    ]
}

/// Raw RGBA bytes for one square icon (`brand/mark.py` `icon_render`).
///
/// Pass `rim = 0.0` for `.ico` / `icon.png` / light `logo.png` (uses [`icon_tile_rim`]), or
/// `rim = LOGO_RIM` (`0.012`) for `logo-dark.png`.
pub fn icon_render(size: i64, rim: f64) -> Option<Vec<u8>> {
    let head = rgb(ICON_ACCENT)?;
    let rows = icon_samples(
        size,
        &Samples {
            rim,
            ..Samples::default()
        },
    )?;
    let mut out = Vec::with_capacity((size as usize).checked_mul(size as usize)?.checked_mul(4)?);
    for row in &rows {
        for sample in row {
            out.extend_from_slice(&icon_pixel(sample, head));
        }
    }
    Some(out)
}

/// Head angle in degrees clockwise round the ring for `position` at `fine` granularity
/// (`ui/tray/motion.py` `icon_position_angle`).
pub fn icon_position_angle(position: i64, fine: i64) -> Option<f64> {
    if fine < 1 {
        return None;
    }
    let positions = POSITIONS.checked_mul(fine)?;
    let pos = position.rem_euclid(positions);
    Some(ARC_END - 360.0 * pos as f64 / positions as f64)
}

/// The head's colour at breathing `level` in `0..LEVELS` (`ui/tray/motion.py` `icon_level_colour`).
pub fn icon_level_colour(colour: [u8; 3], level: i64) -> [u8; 3] {
    let top = LEVELS - 1;
    let clamped = level.clamp(0, top);
    let amount = DIM * (top - clamped) as f64 / top as f64;
    let target = rgb(ICON_BOTTOM).unwrap_or([0xEF, 0xF4, 0xFA]);
    let blend = |one: u8, other: u8| -> u8 {
        (f64::from(one) + (f64::from(other) - f64::from(one)) * amount + 0.5)
            .floor()
            .clamp(0.0, 255.0) as u8
    };
    [
        blend(colour[0], target[0]),
        blend(colour[1], target[1]),
        blend(colour[2], target[2]),
    ]
}

/// Precomputed tray/taskbar mark frames for one square size (`ui/tray/motion.py` `IconFrames`).
///
/// Pixels are top-down BGRA with straight alpha, matching Windows icon bitmaps and Python's
/// `tray.IconFrames` byte for byte.
#[derive(Clone, Debug)]
pub struct IconFrames {
    pub size: i64,
    pub fine: i64,
    pub ground: Vec<u8>,
    pub heads: Vec<([i64; 4], Vec<Vec<Sample>>)>,
}

impl IconFrames {
    /// Build frames for `size` and `fine` (`body = None` for the ordinary white tile with slate rim,
    /// or `Some((top, bottom))` for a special-day body override).
    pub fn new(size: i64, fine: i64, body: Option<(&str, &str)>) -> Option<Self> {
        if size <= 0 || fine < 1 {
            return None;
        }
        let positions = POSITIONS.checked_mul(fine)?;
        let pixel_bytes = (size as usize).checked_mul(size as usize)?.checked_mul(4)?;
        let mut ground = vec![0u8; pixel_bytes];
        let rows = icon_samples(
            size,
            &Samples {
                no_head: true,
                body,
                ..Samples::default()
            },
        )?;
        for (y, row) in rows.iter().enumerate() {
            for (x, sample) in row.iter().enumerate() {
                let [r, g, b, a] = icon_pixel(sample, [0, 0, 0]);
                let index = y
                    .checked_mul(size as usize)?
                    .checked_add(x)?
                    .checked_mul(4)?;
                let slice = ground.get_mut(index..index + 4)?;
                slice.copy_from_slice(&[b, g, r, a]);
            }
        }
        let mut heads = Vec::with_capacity(positions as usize);
        for position in 0..positions {
            let angle = ARC_END - 360.0 * position as f64 / positions as f64;
            let bounds = icon_head_box(size, Some(angle));
            let samples = icon_samples(
                size,
                &Samples {
                    head_angle: Some(angle),
                    bounds: Some(bounds),
                    body,
                    ..Samples::default()
                },
            )?;
            heads.push((bounds, samples));
        }
        Some(Self {
            size,
            fine,
            ground,
            heads,
        })
    }

    /// Compose one top-down BGRA frame with the head at `position` in RGB `head`.
    pub fn compose(&self, position: i64, head: [u8; 3]) -> Option<Vec<u8>> {
        if self.heads.is_empty() {
            return None;
        }
        let slot = position.rem_euclid(self.heads.len() as i64) as usize;
        let (bounds, rows) = self.heads.get(slot)?;
        let [left, top, _, _] = *bounds;
        let mut pixels = self.ground.clone();
        for (y, row) in rows.iter().enumerate() {
            for (x, sample) in row.iter().enumerate() {
                let [r, g, b, a] = icon_pixel(sample, head);
                let px = left.checked_add(i64::try_from(x).ok()?)?;
                let py = top.checked_add(i64::try_from(y).ok()?)?;
                if px < 0 || py < 0 || px >= self.size || py >= self.size {
                    return None;
                }
                let index =
                    usize::try_from(py.checked_mul(self.size)?.checked_add(px)?.checked_mul(4)?)
                        .ok()?;
                let slice = pixels.get_mut(index..index + 4)?;
                slice.copy_from_slice(&[b, g, r, a]);
            }
        }
        Some(pixels)
    }
}

/// Compose one tray/taskbar BGRA frame for `(state, position, level)`.
pub fn tray_frame(
    frames: &IconFrames,
    state: IconState,
    position: i64,
    level: i64,
) -> Option<Vec<u8>> {
    let angle = icon_position_angle(position, frames.fine)?;
    let head = icon_level_colour(icon_head_colour(state, Some(angle)), level);
    frames.compose(position, head)
}

/// Python integer floor division `a // b` for positive `b`.
pub(crate) fn floor_div(a: i64, b: i64) -> i64 {
    a.div_euclid(b) - if b < 0 && a.rem_euclid(b) != 0 { 1 } else { 0 }
}
