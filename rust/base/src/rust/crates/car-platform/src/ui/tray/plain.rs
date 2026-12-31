//! The popup's opaque fallback after Windows refuses UpdateLayeredWindow.
//! Keep a copy for subsequent WM_PAINTs. The painter stays the same.
use super::*;
use crate::ui::{Colour, DrawError, edge, edge::layer::Picture};
use windows::Win32::Graphics::{
    Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND},
    Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
        PAINTSTRUCT, SetDIBitsToDevice,
    },
};

pub(super) struct Plain {
    bytes: Vec<u8>,
    size: (i32, i32),
    dark: bool,
    pub(super) copied: bool,
}
fn flatten(bytes: &mut [u8], canvas: Colour) {
    for [b, g, r, a] in bytes.as_chunks_mut::<4>().0 {
        if *a == 255 {
            continue;
        }
        let blend = |src: u8, c: u8| {
            src.saturating_add(((u16::from(c) * u16::from(255 - *a) + 127) / 255) as u8)
        };
        *b = blend(*b, canvas.b);
        *g = blend(*g, canvas.g);
        *r = blend(*r, canvas.r);
        *a = 255;
    }
}
impl Plain {
    pub(super) fn put(
        window: HWND,
        kept: &RefCell<Option<Self>>,
        picture: &mut Picture,
        at: (i32, i32),
        canvas: Colour,
        dark: bool,
    ) -> Drawn<()> {
        let first = kept.borrow().is_none();
        if first {
            // SAFETY: this thread's unique popup class and its live HWND.
            unsafe {
                let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
                SetWindowLongPtrW(window, GWL_EXSTYLE, style & !(WS_EX_LAYERED.0 as isize));
                if GetWindowLongPtrW(window, GWL_EXSTYLE) & (WS_EX_LAYERED.0 as isize) != 0 {
                    return Err(DrawError {
                        step: "SetWindowLongPtrW",
                        code: 0,
                    });
                }
                let class = GetClassLongPtrW(window, GCL_STYLE);
                SetClassLongPtrW(
                    window,
                    GCL_STYLE,
                    (class | CS_DROPSHADOW.0 as usize) as isize,
                );
            }
            edge::attribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
        }
        let size = picture.size();
        let mut next = kept.take().unwrap_or(Self {
            bytes: vec![],
            size,
            dark,
            copied: false,
        });
        let theme = first || dark != next.dark;
        next.dark = dark;
        next.copied = false;
        next.size = size;
        next.bytes.clear();
        next.bytes.extend_from_slice(picture.bytes());
        flatten(&mut next.bytes, canvas);
        kept.replace(Some(next));
        if theme {
            edge::attribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
        }
        // SAFETY: placement can dispatch messages. No bitmap borrow is held.
        unsafe {
            SetWindowPos(
                window,
                Some(HWND_TOPMOST),
                at.0,
                at.1,
                size.0,
                size.1,
                SWP_NOACTIVATE,
            )
            .step("SetWindowPos")?;
            InvalidateRect(Some(window), None, false)
                .ok()
                .step("InvalidateRect")
        }
    }
    pub(super) fn paint(window: HWND, kept: &RefCell<Option<Self>>) {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: paired paint calls on the HWND receiving WM_PAINT. The
        // top-down 32-bit data and dimensions came from the same DIB.
        unsafe {
            let dc = BeginPaint(window, &mut paint);
            if let Some(frame) = kept.borrow_mut().as_mut() {
                let (w, h) = frame.size;
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: w,
                        biHeight: -h,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let rows = SetDIBitsToDevice(
                    dc,
                    0,
                    0,
                    w as u32,
                    h as u32,
                    0,
                    0,
                    0,
                    h as u32,
                    frame.bytes.as_ptr().cast(),
                    &info,
                    DIB_RGB_COLORS,
                );
                frame.copied = rows == h && h > 0;
            }
            let _ = EndPaint(window, &paint);
        }
    }
}
#[test]
fn opaque_fallback_keeps_text_and_blends_the_shadow_against_the_canvas() {
    let mut bgra = [0, 0, 0, 0, 3, 5, 8, 255, 10, 20, 30, 128];
    flatten(&mut bgra, Colour::rgb(80, 100, 120));
    assert_eq!(bgra, [120, 100, 80, 255, 3, 5, 8, 255, 70, 70, 70, 255]);
}
