//! How many pixels a DIP is, by monitor (WINDOW-DESIGN.md 3.9; seat W0a).
//!
//! The window programs are Per-Monitor V2 by manifest. The notification area's host is aware of nothing and asks only
//! where a surface is placed and drawn: [`PerMonitor`] is that scope, given back when it is dropped.

use std::marker::PhantomData;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    GetDpiForWindow, GetSystemMetricsForDpi, SetThreadDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SM_CXPADDEDBORDER, SM_CYSIZEFRAME, WINDOW_EX_STYLE, WINDOW_STYLE,
};

use super::frame::Edges;
use super::to_dips;

/// Dots per inch, as Windows counts a monitor's scale: 96 is 100 %.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dpi(u32);

impl Dpi {
    pub const PLAIN: Dpi = Dpi(96);

    /// `dots` as Windows answered them; nought, which it answers for a window it does not know, is 100 %.
    pub fn new(dots: u32) -> Dpi {
        if dots == 0 { Dpi::PLAIN } else { Dpi(dots) }
    }

    pub fn dots(self) -> u32 {
        self.0
    }

    pub fn scale(self) -> f32 {
        self.0 as f32 / 96.0
    }

    /// Whole pixels, a half to the even number as the C# window rounds (`Soft.Px`), so that nothing is a pixel larger
    /// than today at 125 %.
    pub fn pixels(self, dips: f32) -> i32 {
        (f64::from(dips) * f64::from(self.0) / 96.0).round_ties_even() as i32
    }

    pub fn dips(self, pixels: i32) -> f32 {
        to_dips(pixels, self.scale())
    }
}

/// While it lives this thread places and measures in every monitor's own pixels, whatever the process was made as.
pub struct PerMonitor(DPI_AWARENESS_CONTEXT, PhantomData<*const ()>);

impl PerMonitor {
    pub fn enter() -> PerMonitor {
        // SAFETY: a constant context; what comes back is the thread's own from before, given back in `Drop`. Where
        // Windows has no such context the answer is null, and nothing changed.
        let before =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        PerMonitor(before, PhantomData)
    }
}

impl Drop for PerMonitor {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            // SAFETY: the context this same thread had (the type is not Send).
            unsafe { SetThreadDpiAwarenessContext(self.0) };
        }
    }
}

pub(super) fn of_window(window: HWND) -> Dpi {
    // SAFETY: a plain question; a handle that is no window answers nought.
    Dpi::new(unsafe { GetDpiForWindow(window) })
}

/// How deep the band is that resizes a window at its edge: Windows' sizing frame with its padding.
pub fn band(dpi: Dpi) -> i32 {
    // SAFETY: reads two numbers.
    unsafe {
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi.0)
            + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi.0)
    }
}

/// The frame Windows keeps round the client area of a window of this style once its caption is ours: left, right and
/// bottom, and nothing at the top.
pub(super) fn frame(style: WINDOW_STYLE, extended: WINDOW_EX_STYLE, dpi: Dpi) -> Edges {
    let mut rect = RECT::default();
    // SAFETY: one rectangle of this frame is written.
    let asked = unsafe { AdjustWindowRectExForDpi(&mut rect, style, false, extended, dpi.0) };
    if asked.is_err() {
        return Edges::default();
    }
    Edges {
        left: (-rect.left).max(0),
        top: 0,
        right: rect.right.max(0),
        bottom: rect.bottom.max(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WS_OVERLAPPEDWINDOW, WS_POPUP};

    #[test]
    fn a_length_is_whole_pixels_of_its_monitor_and_comes_back() {
        assert_eq!(Dpi::new(0), Dpi::PLAIN);
        for (dots, pixels) in [
            (96, 1000),
            (120, 1250),
            (144, 1500),
            (168, 1750),
            (192, 2000),
        ] {
            let dpi = Dpi::new(dots);
            assert_eq!(dpi.pixels(1000.0), pixels);
            assert_eq!(dpi.dips(pixels), 1000.0);
        }
    }

    #[test]
    fn a_frame_without_its_caption_has_three_sides_and_grows_with_the_monitor() {
        let plain = frame(WS_OVERLAPPEDWINDOW, WINDOW_EX_STYLE(0), Dpi::PLAIN);
        assert_eq!(plain.top, 0);
        assert!(plain.left > 0 && plain.left == plain.right && plain.right == plain.bottom);
        assert_eq!(plain.left, band(Dpi::PLAIN));
        assert!(frame(WS_OVERLAPPEDWINDOW, WINDOW_EX_STYLE(0), Dpi::new(192)).left > plain.left);
        assert_eq!(
            frame(WS_POPUP, WINDOW_EX_STYLE(0), Dpi::PLAIN),
            Edges::default()
        );
    }

    #[test]
    fn a_per_monitor_scope_gives_the_thread_back_as_it_was() {
        // Compared by what a nested change answers: the context in force before it.
        let now = || {
            // SAFETY: null asks for no change and answers nothing; the context is read, not kept.
            unsafe { windows::Win32::UI::HiDpi::GetThreadDpiAwarenessContext() }
        };
        let same = |a, b| {
            // SAFETY: compares two contexts Windows answered.
            unsafe { windows::Win32::UI::HiDpi::AreDpiAwarenessContextsEqual(a, b) }.as_bool()
        };
        let before = now();
        {
            let _scope = PerMonitor::enter();
            assert!(same(now(), DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
        }
        assert!(same(now(), before));
    }
}
