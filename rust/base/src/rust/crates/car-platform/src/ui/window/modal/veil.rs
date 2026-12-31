use super::*;
use windows::Win32::UI::WindowsAndMessaging::{
    HTTRANSPARENT, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT,
};
use windows::Win32::{Foundation::COLORREF, Graphics::Gdi::*};

fn plain_alpha(full: u8, alpha: u8) -> u8 {
    (f64::from(full) * f64::from(alpha) / 255.).round_ties_even() as u8
}
impl Veil {
    pub fn flat<R: Receiver + 'static>(
        owner: &Window,
        receiver: &Rc<RefCell<R>>,
        at: Pixels,
        [full, r, g, b]: [u8; 4],
        round: bool,
    ) -> Drawn<Option<Self>> {
        // SoftChrome.cs 3035-42. Windows owns the copied region after SetWindowRgn succeeds.
        // SAFETY: temporary region, copied from the live owner on this thread.
        let region = unsafe {
            let region = CreateRectRgn(0, 0, 0, 0);
            let kind = GetWindowRgn(owner.handle(), region);
            if kind == RGN_ERROR || kind == NULLREGION {
                let _ = DeleteObject(region.into());
                None
            } else {
                Some(region)
            }
        };
        if region.is_none() && round {
            return Ok(None);
        }
        let bounds = if region.is_some() { owner.place() } else { at };
        let made = Self::layer(owner, receiver, bounds);
        if let Some(region) = region {
            // SAFETY: the region has not been transferred yet.
            unsafe {
                if !made
                    .as_ref()
                    .is_ok_and(|window| SetWindowRgn(window.handle(), Some(region), false) != 0)
                {
                    let _ = DeleteObject(region.into());
                }
            }
        }
        let window = made?;
        let hwnd = window.handle();
        window.answer_with(Box::new(move |msg, w, _| {
            let colour = COLORREF(u32::from_le_bytes([r, g, b, 0]));
            // SAFETY: the callback is installed on this HWND. WM_ERASEBKGND supplies
            // the borrowed DC, BeginPaint/EndPaint delimit our DC for WM_PAINT.
            unsafe {
                let fill = |dc| {
                    let brush = CreateSolidBrush(colour);
                    let rect = RECT {
                        left: 0,
                        top: 0,
                        right: bounds.w,
                        bottom: bounds.h,
                    };
                    FillRect(dc, &rect, brush);
                    let _ = DeleteObject(brush.into());
                };
                match msg {
                    WM_NCHITTEST => Some(HTTRANSPARENT as isize),
                    WM_ERASEBKGND if w.0 != 0 => {
                        fill(HDC(w.0 as *mut _));
                        Some(1)
                    }
                    WM_PAINT => {
                        let mut ps = PAINTSTRUCT::default();
                        let dc = BeginPaint(hwnd, &mut ps);
                        fill(dc);
                        let _ = EndPaint(hwnd, &ps);
                        Some(0)
                    }
                    _ => None,
                }
            }
        }));
        Ok(Some(Self {
            window,
            picture: None,
            full,
            at: (bounds.x, bounds.y),
        }))
    }
    pub(super) fn draw(&self, alpha: u8) -> Drawn<()> {
        if let Some(pic) = &self.picture {
            return self.window.lay(pic, self.at, alpha);
        }
        // SAFETY: the flat veil is always layered.
        unsafe {
            SetLayeredWindowAttributes(
                self.window.handle(),
                Default::default(),
                plain_alpha(self.full, alpha),
                LWA_ALPHA,
            )
        }
        .step("flat veil")
    }
}
impl Window {
    pub fn cloaked(&self) -> bool {
        self.inner.veiled.get()
    }
    pub fn flush_frame(&self, first: bool, last: bool) {
        let mut flags = RDW_UPDATENOW | RDW_ALLCHILDREN;
        if first || last {
            flags |= RDW_INVALIDATE | RDW_ERASE;
        }
        if last {
            flags |= RDW_FRAME;
        }
        // SAFETY: synchronously redraw the live dialog, no borrowed region.
        unsafe {
            let _ = RedrawWindow(Some(self.handle()), None, None, flags);
            if first {
                let _ = DwmFlush();
            }
        }
    }
}
#[test]
fn constant_alpha() {
    // SoftChrome.cs 2974-81. Constant and per-pixel share the same final strength.
    for full in [51, 82] {
        for alpha in 0..=255 {
            assert_eq!(
                plain_alpha(full, alpha),
                ((u32::from(full) * u32::from(alpha) + 127) / 255) as u8
            );
        }
    }
}
