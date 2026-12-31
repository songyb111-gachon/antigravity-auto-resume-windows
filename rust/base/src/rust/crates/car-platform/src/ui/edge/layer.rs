//! A picture Windows lays over the desktop by its alpha: the memory it is in, and handing it to a layered window
//! (SoftWindowShape.cs `Reshape`, SurfaceLayers.cs; WINDOW-DESIGN.md 3.4).

use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush,
    HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::ui::{DrawError, Drawn, Step};

/// Pixels in memory Windows can take from: blue, green, red, alpha, premultiplied, rows from the top. Clear when made.
pub struct Picture {
    dc: HDC,
    bitmap: HBITMAP,
    /// What the context held before, put back before either is freed.
    before: HGDIOBJ,
    bits: *mut u8,
    size: (i32, i32),
}

impl Picture {
    pub fn new(size: (i32, i32)) -> Drawn<Picture> {
        let refused = |step| DrawError { step, code: 0 };
        if size.0 <= 0 || size.1 <= 0 {
            return Err(refused("a picture of no size"));
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size.0,
                biHeight: -size.1,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: structures of this frame. What is made is freed here where a later step fails, and by `Drop` once it
        // is whole; the bitmap is in the context from here until then.
        unsafe {
            let dc = CreateCompatibleDC(None);
            if dc.is_invalid() {
                return Err(refused("CreateCompatibleDC"));
            }
            let made = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .step("CreateDIBSection");
            let bitmap = match made {
                Ok(bitmap) if !bits.is_null() => bitmap,
                answer => {
                    let _ = DeleteDC(dc);
                    return Err(answer.err().unwrap_or(refused("CreateDIBSection")));
                }
            };
            Ok(Picture {
                dc,
                bitmap,
                before: SelectObject(dc, bitmap.into()),
                bits: bits.cast(),
                size,
            })
        }
    }

    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        let length = self.size.0 as usize * self.size.1 as usize * 4;
        // SAFETY: the section is exactly this large (32 bits a pixel leave no gap between rows), is ours alone while
        // `self` is borrowed, and Windows has finished with it once its queue is flushed.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, length)
        }
    }

    /// Lays the picture on the screen as the layered `window`, its top left at `at`, `alpha` of 255 as strong. It is
    /// Windows' copy from then on. A window that is not shown keeps it for when it is.
    pub(in crate::ui) fn lay(&self, window: HWND, at: (i32, i32), alpha: u8) -> Drawn<()> {
        let to = POINT { x: at.0, y: at.1 };
        let size = SIZE {
            cx: self.size.0,
            cy: self.size.1,
        };
        let from = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: values of this frame and a context that holds the picture; nothing is kept.
        unsafe {
            UpdateLayeredWindow(
                window,
                None,
                Some(&to),
                Some(&size),
                Some(self.dc),
                Some(&from),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
        .step("UpdateLayeredWindow")
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        // SAFETY: both were made by `new` and are freed once, the bitmap out of the context first.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Moves a layered window, its picture as it is.
pub(in crate::ui) fn slide(window: HWND, at: (i32, i32)) -> Drawn<()> {
    let to = POINT { x: at.0, y: at.1 };
    // SAFETY: one value of this frame.
    unsafe {
        UpdateLayeredWindow(
            window,
            None,
            Some(&to),
            None,
            None,
            None,
            COLORREF(0),
            None,
            Default::default(),
        )
    }
    .step("UpdateLayeredWindow, moved")
}
