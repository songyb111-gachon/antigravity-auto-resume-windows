//! Letters as GDI draws them, drawn by Direct2D: what makes the words of the Rust windows those of the C# window
//! (`TextRenderer`) to the eye. Compared letter by letter with what the C# sources draw, in black and in colours, at
//! the display scales from 100 to 200 %:
//!
//! - GDI has a font in whole pixels only, no smaller than asked for ([`whole`]).
//! - It smooths a letter's edges up and down as well only where the face's own `gasp` table says so for that size
//!   ([`smooth`]): Segoe UI from 20 pixels, its semibold and Yu Gothic UI at every size a window uses. Direct2D's
//!   GDI-compatible mode never does; its symmetric mode always does. Each paragraph takes the one its face has at its
//!   size ([`Settings::of`]).
//! - The symmetric mode is given the contrast GDI itself uses, `SPI_GETFONTSMOOTHINGCONTRAST` in thousandths; the
//!   GDI-compatible one takes it from Windows whatever it is given.

use std::ffi::c_void;

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_PIXEL_GEOMETRY, DWRITE_PIXEL_GEOMETRY_RGB, DWRITE_RENDERING_MODE,
    DWRITE_RENDERING_MODE_GDI_CLASSIC, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, IDWriteFactory1,
    IDWriteFontFace, IDWriteRenderingParams,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETFONTSMOOTHINGCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, HSTRING};

use super::painter::TextSettings;
use super::{Drawn, Step};

/// What Windows is set to unless someone runs its ClearType tuner.
const CONTRAST: u32 = 1200;
/// `GASP_SYMMETRIC_SMOOTHING`: edges smoothed up and down as well.
const SYMMETRIC: u16 = 0x8;

/// `size` DIPs as GDI has a font of that size at `scale`: whole pixels, no fewer than asked for.
pub(super) fn whole(size: f32, scale: f32) -> f32 {
    let pixels = (f64::from(size) * f64::from(scale) - 1e-3).ceil();
    (pixels / f64::from(scale)) as f32
}

/// The two ways letters are drawn on one target.
pub(super) struct Settings {
    /// Smoothed along the line only.
    along: IDWriteRenderingParams,
    /// Smoothed both ways.
    both: IDWriteRenderingParams,
}

impl Settings {
    pub(super) fn new(dwrite: &IDWriteFactory1, settings: TextSettings) -> Drawn<Self> {
        let (contrast, level, geometry) = match settings {
            TextSettings::Fixed => (CONTRAST, 1.0, DWRITE_PIXEL_GEOMETRY_RGB),
            TextSettings::System => {
                // SAFETY: a call that takes nothing, and questions to what it answered.
                let (level, geometry) = unsafe {
                    let found = dwrite
                        .CreateRenderingParams()
                        .step("CreateRenderingParams")?;
                    (found.GetClearTypeLevel(), found.GetPixelGeometry())
                };
                (contrast(), level, geometry)
            }
        };
        let gamma = contrast as f32 / 1000.0;
        let made = |mode| params(dwrite, gamma, level, geometry, mode);
        Ok(Settings {
            along: made(DWRITE_RENDERING_MODE_GDI_CLASSIC)?,
            both: made(DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC)?,
        })
    }

    pub(super) fn of(&self, smooth: bool) -> &IDWriteRenderingParams {
        if smooth { &self.both } else { &self.along }
    }
}

fn params(
    dwrite: &IDWriteFactory1,
    gamma: f32,
    level: f32,
    geometry: DWRITE_PIXEL_GEOMETRY,
    mode: DWRITE_RENDERING_MODE,
) -> Drawn<IDWriteRenderingParams> {
    // SAFETY: values only.
    let made =
        unsafe { dwrite.CreateCustomRenderingParams(gamma, 0.0, 0.0, level, geometry, mode) };
    Ok(made.step("CreateCustomRenderingParams")?.into())
}

/// The contrast this Windows smooths letters with, within the range it documents.
fn contrast() -> u32 {
    let mut found = 0u32;
    // SAFETY: the action writes one DWORD, which outlives the call.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETFONTSMOOTHINGCONTRAST,
            0,
            Some((&raw mut found).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    match asked {
        Ok(()) if (1000..=2200).contains(&found) => found,
        _ => CONTRAST,
    }
}

/// Font.Height uses the family's design line spacing and the unrounded em, even for a hinted font.
pub(super) fn height(
    dwrite: &IDWriteFactory1,
    family: &str,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    scale: f32,
) -> Option<f32> {
    let face = face(dwrite, family, weight)?;
    let mut metrics = windows::Win32::Graphics::DirectWrite::DWRITE_FONT_METRICS::default();
    // SAFETY: the face writes one structure of this frame.
    unsafe { face.GetMetrics(&mut metrics) };
    let spacing =
        f32::from(metrics.ascent) + f32::from(metrics.descent) + f32::from(metrics.lineGap);
    Some((size * scale * spacing / f32::from(metrics.designUnitsPerEm)).ceil() / scale)
}

/// Whether GDI smooths the letters of `family` both ways at `pixels` to the em. A face this Windows does not have, or
/// one that does not say, is smoothed along the line only.
pub(super) fn smooth(
    dwrite: &IDWriteFactory1,
    family: &str,
    weight: DWRITE_FONT_WEIGHT,
    pixels: u16,
) -> bool {
    face(dwrite, family, weight).is_some_and(|face| {
        table(&face, b"gasp", |gasp| {
            behaviour(gasp, pixels) & SYMMETRIC != 0
        })
        .unwrap_or(false)
    })
}

fn face(
    dwrite: &IDWriteFactory1,
    family: &str,
    weight: DWRITE_FONT_WEIGHT,
) -> Option<IDWriteFontFace> {
    let mut fonts = None;
    let (mut index, mut exists) = (0, BOOL::default());
    // SAFETY: each call writes values of this frame and uses what the one before it made.
    unsafe {
        dwrite.GetSystemFontCollection(&mut fonts, false).ok()?;
        let fonts = fonts?;
        fonts
            .FindFamilyName(&HSTRING::from(family), &mut index, &mut exists)
            .ok()?;
        if !exists.as_bool() {
            return None;
        }
        let family = fonts.GetFontFamily(index).ok()?;
        family
            .GetFirstMatchingFont(weight, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)
            .ok()?
            .CreateFontFace()
            .ok()
    }
}

/// `read` of the face's table `tag`, or nothing where it has none.
fn table<T>(face: &IDWriteFontFace, tag: &[u8; 4], read: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let mut data: *mut c_void = std::ptr::null_mut();
    let (mut size, mut context) = (0u32, std::ptr::null_mut());
    let mut exists = BOOL::default();
    // SAFETY: the call writes values of this frame.
    unsafe {
        face.TryGetFontTable(
            u32::from_le_bytes(*tag),
            &mut data,
            &mut size,
            &mut context,
            &mut exists,
        )
    }
    .ok()?;
    if !exists.as_bool() || data.is_null() {
        return None;
    }
    // SAFETY: DirectWrite answered `size` bytes at `data`, which stay until the table is released below.
    let answer = read(unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size as usize) });
    // SAFETY: the table taken above, once; nothing read from it is used any more.
    unsafe { face.ReleaseFontTable(context) };
    Some(answer)
}

/// What a `gasp` table asks for at `pixels` to the em: the first range that reaches that far.
fn behaviour(gasp: &[u8], pixels: u16) -> u16 {
    let word = |at: usize| Some(u16::from_be_bytes(gasp.get(at..at + 2)?.try_into().ok()?));
    let ranges = usize::from(word(2).unwrap_or(0));
    (0..ranges)
        .map_while(|each| Some((word(4 + 4 * each)?, word(6 + 4 * each)?)))
        .find(|&(most, _)| pixels <= most)
        .map_or(0, |(_, asked)| asked)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_is_whole_pixels_no_smaller_than_asked_for() {
        assert_eq!(whole(12.0, 1.0), 12.0);
        assert_eq!(whole(14.0, 1.25) * 1.25, 18.0);
        assert_eq!(whole(12.0, 1.5) * 1.5, 18.0);
        assert_eq!(whole(14.0, 1.75) * 1.75, 25.0);
    }

    #[test]
    fn the_first_range_that_reaches_a_size_is_what_is_asked_for() {
        // Segoe UI has these: smoothed up and down as well above 19 pixels.
        let gasp = [0, 1, 0, 3, 0, 8, 0, 10, 0, 19, 0, 7, 0xff, 0xff, 0, 15];
        assert_eq!(behaviour(&gasp, 8), 10);
        assert_eq!(behaviour(&gasp, 9), 7);
        assert_eq!(behaviour(&gasp, 19), 7);
        assert_eq!(behaviour(&gasp, 20), 15);
        // One that ends early asks for nothing it does not say.
        assert_eq!(behaviour(&gasp[..14], 20), 0);
        assert_eq!(behaviour(&[], 20), 0);
    }
}
