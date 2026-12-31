//! SurfaceFonts.cs. Keep the message font and its glyph check separate from
//! the settings window's font policy. All measurements are device pixels.
use crate::{
    typeface::{self, SCRIPT_FACES, SEGOE},
    ui::{
        DrawError, Drawing, Drawn,
        text::{Style, Weight},
    },
};
use std::cell::RefCell;
use windows::Win32::{Foundation::RECT, Graphics::Gdi::*};

#[derive(Debug, PartialEq)]
struct Face(String, i32);
fn choose(
    locale: &str,
    system: &str,
    letters: &str,
    lacks: &dyn Fn(&str, &str) -> String,
    installed: &dyn Fn(&str) -> bool,
) -> [Face; 2] {
    let script = SCRIPT_FACES.iter().find(|(l, _)| *l == locale);
    let mut faces = vec![];
    if let Some((_, own)) = script {
        faces.push(*own)
    } else if typeface::face_for(system, letters, lacks) == system {
        for name in [system, "Segoe UI Variable Text"] {
            if name.trim().is_empty() {
                continue;
            }
            if name.eq_ignore_ascii_case(SEGOE) {
                break;
            }
            if !faces.iter().any(|f| f.eq_ignore_ascii_case(name)) {
                faces.push(name)
            }
        }
    }
    let regular = faces
        .iter()
        .copied()
        .find(|name| installed(name))
        .unwrap_or(SEGOE);
    let mut bold = vec![];
    if locale == "ja" {
        bold.push(Face("Yu Gothic UI Semibold".into(), 400));
        bold.push(Face("Yu Gothic UI".into(), 600))
    } else {
        for name in faces {
            let lower = name.to_lowercase();
            if lower.starts_with("segoe ui") && !lower.ends_with("semibold") {
                bold.push(Face(format!("{name} Semibold"), 400))
            } else {
                bold.push(Face(name.into(), 700))
            }
        }
    }
    bold.push(Face("Segoe UI Semibold".into(), 400));
    [
        Face(regular.into(), 400),
        bold.into_iter()
            .find(|f| installed(&f.0))
            .unwrap_or(Face(SEGOE.into(), 600)),
    ]
}
impl Face {
    fn logical(&self, height: i32) -> LOGFONTW {
        let mut info = LOGFONTW {
            lfHeight: -height,
            lfWeight: self.1,
            lfCharSet: DEFAULT_CHARSET,
            lfQuality: FONT_QUALITY(5),
            ..Default::default()
        };
        for (unit, c) in info
            .lfFaceName
            .iter_mut()
            .zip(self.0.encode_utf16().take(31))
        {
            *unit = c
        }
        info
    }
    // Semibold is often a GDI family, but a weight of the parent family in
    // DirectWrite. Ask Windows also for localized or variable family names.
    fn direct(&self, drawing: &Drawing) -> Option<(String, i32)> {
        // SAFETY: borrowed factory and LOGFONT, family names copied into an
        // owned UTF-16 buffer including space for the terminating NUL.
        unsafe {
            let interop = drawing.0.dwrite.GetGdiInterop().ok()?;
            let font = interop.CreateFontFromLOGFONT(&self.logical(12)).ok()?;
            let names = font.GetFontFamily().ok()?.GetFamilyNames().ok()?;
            let mut buf = vec![0; names.GetStringLength(0).ok()? as usize + 1];
            names.GetString(0, &mut buf).ok()?;
            Some((crate::paths::from_wide(&buf), font.GetWeight().0))
        }
    }
}
struct Font(HFONT);
impl Drop for Font {
    fn drop(&mut self) {
        // SAFETY: the private DC never retains a selected font between calls.
        unsafe {
            let _ = DeleteObject(self.0.into());
        }
    }
}
struct Selected(HDC, HGDIOBJ);
impl Drop for Selected {
    fn drop(&mut self) {
        // SAFETY: the old object belongs to this DC and is restored first.
        unsafe {
            SelectObject(self.0, self.1);
        }
    }
}
pub struct Fonts {
    dc: HDC,
    faces: [Face; 2],
    kept: RefCell<Vec<((i32, usize), Font)>>,
    pub(in crate::ui) direct: [(String, i32); 2],
}
impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: private memory DC from CreateCompatibleDC.
        unsafe {
            let _ = DeleteDC(self.dc);
        }
    }
}
impl Fonts {
    pub fn new(
        drawing: &Drawing,
        locale: &str,
        letters: &str,
        pinned: Option<&str>,
    ) -> Drawn<Self> {
        let system = pinned
            .map(String::from)
            .or_else(typeface::ui_face)
            .unwrap_or_default();
        let faces = choose(
            locale,
            &system,
            letters,
            &typeface::lacks,
            &typeface::installed,
        );
        let direct = faces.each_ref().map(|f| {
            f.direct(drawing)
                .unwrap_or_else(|| match f.0.strip_suffix(" Semibold") {
                    Some(family) => (family.into(), 600),
                    None => (f.0.clone(), f.1),
                })
        });
        // SAFETY: a memory DC, never acquired from a window.
        let dc = unsafe { CreateCompatibleDC(None) };
        if dc.is_invalid() {
            return Err(DrawError {
                step: "CreateCompatibleDC",
                code: 0,
            });
        }
        Ok(Self {
            dc,
            faces,
            kept: RefCell::default(),
            direct,
        })
    }
    fn select(&self, style: Style, height: i32) -> Drawn<Selected> {
        let i = usize::from(style.weight == Weight::Strong);
        let key = (height, i);
        let mut kept = self.kept.borrow_mut();
        let font = if let Some((_, f)) = kept.iter().find(|(k, _)| k == &key) {
            f.0
        } else {
            // SAFETY: initialized LOGFONTW with a terminated family name.
            let handle = unsafe { CreateFontIndirectW(&self.faces[i].logical(height)) };
            if handle.is_invalid() {
                return Err(DrawError {
                    step: "CreateFontW",
                    code: 0,
                });
            }
            if kept.len() >= 32 {
                kept.clear()
            }
            kept.push((key, Font(handle)));
            handle
        };
        // SAFETY: both handles belong to this object. Restored by Selected.
        let old = unsafe { SelectObject(self.dc, font.into()) };
        if old.is_invalid() {
            return Err(DrawError {
                step: "SelectObject",
                code: 0,
            });
        }
        Ok(Selected(self.dc, old))
    }
    pub fn measure(
        &self,
        style: Style,
        height: i32,
        text: &str,
        width: i32,
        wrap: bool,
    ) -> Drawn<(i32, i32)> {
        let _font = self.select(style, height)?;
        let mut rect = RECT {
            right: width.max(1),
            ..Default::default()
        };
        let mut chars: Vec<_> = if text.is_empty() { " " } else { text }
            .encode_utf16()
            .take_while(|c| *c != 0)
            .collect();
        // SAFETY: the slice and rectangle outlive this measurement. CALCRECT
        // does not draw and MODIFYSTRING is never requested.
        unsafe {
            DrawTextW(self.dc, &mut chars, &mut rect, flags(wrap));
        }
        Ok((rect.right, rect.bottom))
    }
    fn glyph(&self, c: char) -> Option<GLYPHMETRICS> {
        let one = FIXED { value: 1, fract: 0 };
        let matrix = MAT2 {
            eM11: one,
            eM22: one,
            ..Default::default()
        };
        let mut g = GLYPHMETRICS::default();
        // SAFETY: metrics only, local output and identity transform.
        let answer =
            unsafe { GetGlyphOutlineW(self.dc, c as u32, GGO_METRICS, &mut g, 0, None, &matrix) };
        (answer != u32::MAX).then_some(g)
    }
    pub fn metrics(&self, style: Style, height: i32) -> Drawn<(f64, f64)> {
        let _font = self.select(style, height)?;
        let mut tm = TEXTMETRICW::default();
        // SAFETY: selected font and an output structure on this stack.
        if !unsafe { GetTextMetricsW(self.dc, &mut tm) }.as_bool() {
            return Err(DrawError {
                step: "GetTextMetricsW",
                code: 0,
            });
        }
        let ascent = f64::from(tm.tmAscent);
        let x = self
            .glyph('x')
            .map(|g| g.gmptGlyphOrigin.y)
            .filter(|v| *v > 0);
        Ok((ascent, x.map_or(ascent * 0.5, f64::from)))
    }
    pub fn ink(&self, style: Style, height: i32, text: &str) -> Drawn<(i32, i32)> {
        let _font = self.select(style, height)?;
        let text = car_machine::pytext::strip(text);
        let bearings = |c: Option<char>| {
            c.and_then(|c| self.glyph(c))
                .filter(|g| g.gmBlackBoxX != 0)
                .map_or((0, 0), |g| {
                    let left = g.gmptGlyphOrigin.x;
                    (left, i32::from(g.gmCellIncX) - left - g.gmBlackBoxX as i32)
                })
        };
        Ok((
            bearings(text.chars().next()).0,
            bearings(text.chars().next_back()).1,
        ))
    }
}
/// Flags in the recorded table are the same ones passed to GDI.
pub fn measure_flags(wrap: bool) -> u32 {
    flags(wrap).0
}
fn flags(wrap: bool) -> DRAW_TEXT_FORMAT {
    DT_CALCRECT
        | DT_NOPREFIX
        | if wrap {
            DT_WORDBREAK | DT_EDITCONTROL
        } else {
            DT_SINGLELINE
        }
}
#[test]
fn recorded_measurement_flags() {
    assert_eq!(flags(false).0, 3104);
    assert_eq!(flags(true).0, 11280);
}
#[test]
fn scripts_system_glyphs_and_installed_weights_choose_independently() {
    let pick = |locale, system, have: &[&str], missing: &[&str]| {
        choose(
            locale,
            system,
            "A",
            &|f, s| {
                if missing.contains(&f) {
                    s.into()
                } else {
                    String::new()
                }
            },
            &|f| have.contains(&f),
        )
    };
    let pair = |r: &str, b: &str, w| [Face(r.into(), 400), Face(b.into(), w)];
    let mg = "Malgun Gothic";
    for lang in ["en", "ar", "de"] {
        assert_eq!(pick(lang, mg, &[mg], &[]), pair(mg, mg, 700));
        assert_eq!(pick(lang, mg, &[mg], &[mg, SEGOE]), pair(mg, mg, 700));
        assert_eq!(
            pick(lang, mg, &[mg, "Segoe UI Variable Text"], &[mg]),
            pair(SEGOE, SEGOE, 600)
        );
    }
    for (code, face) in SCRIPT_FACES {
        assert_eq!(
            pick(code, "Other", &[face], &[face]),
            pair(face, face, if code == "ja" { 600 } else { 700 })
        );
        assert_eq!(
            pick(code, "Other", &["Other"], &[]),
            pair(SEGOE, SEGOE, 600)
        )
    }
    assert_eq!(
        pick("ja", "", &["Yu Gothic UI", "Yu Gothic UI Semibold"], &[]),
        pair("Yu Gothic UI", "Yu Gothic UI Semibold", 400)
    );
    let var = "Segoe UI Variable Text";
    assert_eq!(
        pick("en", "", &[var, "Segoe UI Variable Text Semibold"], &[]),
        pair(var, "Segoe UI Variable Text Semibold", 400)
    );
    assert_eq!(
        pick("en", "segoe ui", &[var, "Segoe UI Semibold"], &[]),
        pair(SEGOE, "Segoe UI Semibold", 400)
    );
}
