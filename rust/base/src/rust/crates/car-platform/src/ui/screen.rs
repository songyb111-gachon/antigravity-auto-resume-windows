//! The monitors, and where a window goes on them (SettingsApp.cs `OpeningPlace`, WindowReopen.cs `PlaceOnScreen`,
//! SoftChrome.cs `CentreOn` and `LeaveForAppBars`; WINDOW-DESIGN.md 3.9; seat W0a).
//!
//! What Windows says is read once into [`Screens`]; where a window goes is worked out from that alone. Pixels of the
//! whole desktop: a monitor left of or above the first has negative ones.

use std::panic::{AssertUnwindSafe, catch_unwind};

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABM_GETSTATE, ABS_AUTOHIDE,
    APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::BOOL;

use super::Pixels;
use super::dpi::Dpi;
use super::frame::{Bounds, Edges};

/// One monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub whole: Pixels,
    /// What the taskbar and other bars leave of it.
    pub work: Pixels,
    pub dpi: Dpi,
    pub first: bool,
}

/// Every monitor there is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screens(pub Vec<Monitor>);

impl Screens {
    /// As Windows has them now. The process or the thread has to be Per-Monitor aware ([`super::dpi::PerMonitor`]), or
    /// it is told of them in the pixels of the first.
    pub fn now() -> Screens {
        let mut found = Screens::default();
        // SAFETY: `each` writes to `found`, which outlives the call; no device context or clip is passed.
        let _ =
            unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize)) };
        found
    }

    /// The monitor most of `rect` is on, or the one nearest to it.
    pub fn of(&self, rect: Pixels) -> Option<&Monitor> {
        let area = |monitor: &Monitor| {
            let common = monitor.whole.common(rect);
            i64::from(common.w) * i64::from(common.h)
        };
        let gap = |monitor: &Monitor| {
            let whole = monitor.whole;
            let across = (whole.x - rect.right()).max(rect.x - whole.right()).max(0);
            let down = (whole.y - rect.bottom())
                .max(rect.y - whole.bottom())
                .max(0);
            i64::from(across).pow(2) + i64::from(down).pow(2)
        };
        self.0
            .iter()
            .max_by_key(|monitor| (area(monitor), -gap(monitor), monitor.first))
    }

    /// Where a window goes whose monitor went away or changed: None where a person can still take hold of it by
    /// `handle`, the strip along its top that drags it.
    pub fn rescued(&self, window: Pixels, handle: i32, frame: Edges) -> Option<Pixels> {
        let seen = window.inside(frame);
        let strip = Pixels::new(seen.x, seen.y, seen.w, handle);
        let held = self.0.iter().any(|monitor| {
            let common = monitor.work.common(strip);
            common.w >= seen.w.min(2 * handle) && common.h >= handle / 2
        });
        if held {
            return None;
        }
        let monitor = self.of(window)?;
        let placed = placed(window, (0, 0), frame, monitor.work);
        (placed != window).then_some(placed)
    }
}

/// `wanted` inside `work`, by what is seen of it: `frame` is how far the window reaches past that. Never smaller than
/// `least` while there is room for it, never larger than the room.
pub fn placed(wanted: Pixels, least: (i32, i32), frame: Edges, work: Pixels) -> Pixels {
    let seen = wanted.inside(frame);
    let w = seen.w.max(least.0 - frame.left - frame.right).min(work.w);
    let h = seen.h.max(least.1 - frame.top - frame.bottom).min(work.h);
    let x = seen.x.min(work.right() - w).max(work.x);
    let y = seen.y.min(work.bottom() - h).max(work.y);
    Pixels::new(x, y, w, h).outside(frame)
}

/// The top left of a window of `size` centred on `owner`, held inside `work`; its top left stays inside where it is
/// larger. Both are what is seen of the windows.
pub fn centred(owner: Pixels, size: (i32, i32), work: Pixels) -> (i32, i32) {
    let x = owner.x + (owner.w - size.0) / 2;
    let y = owner.y + (owner.h - size.1) / 2;
    (
        x.min(work.right() - size.0).max(work.x),
        y.min(work.bottom() - size.1).max(work.y),
    )
}

/// The edges of a monitor where a bar waits that hides itself: 1 left, 2 top, 4 right, 8 bottom.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bars(pub u8);

impl Bars {
    /// How much a maximised window leaves of such an edge, so that the pointer reaches the bar and the bar comes out over
    /// the window. Two, for one is lost to rounding at some scales.
    pub const ROOM: i32 = 2;

    /// Asked of Windows only while a window is maximised.
    pub fn of(monitor: Pixels) -> Bars {
        let mut state = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            ..Default::default()
        };
        // SAFETY: a structure of this frame with its size said; both questions only read.
        let ask = |message, data: &mut APPBARDATA| unsafe { SHAppBarMessage(message, data) };
        if ask(ABM_GETSTATE, &mut state) & ABS_AUTOHIDE as usize == 0 {
            return Bars::default();
        }
        let waits = |edge: u32| {
            let mut bar = APPBARDATA {
                uEdge: edge,
                rc: to_rect(monitor),
                ..state
            };
            ask(ABM_GETAUTOHIDEBAREX, &mut bar) != 0
        };
        Bars(
            [ABE_LEFT, ABE_TOP, ABE_RIGHT, ABE_BOTTOM]
                .into_iter()
                .filter(|edge| waits(*edge))
                .fold(0, |bars, edge| bars | 1 << edge),
        )
    }

    /// `client`, a maximised window's, short of each such edge of `monitor` that it reaches.
    pub fn left_free(self, client: Pixels, monitor: Pixels) -> Pixels {
        let waits = |edge: u8| self.0 & edge != 0;
        let near = |waits: bool, own: i32, edge: i32| {
            if waits && own <= edge {
                edge + Bars::ROOM
            } else {
                own
            }
        };
        let far = |waits: bool, own: i32, edge: i32| {
            if waits && own >= edge {
                edge - Bars::ROOM
            } else {
                own
            }
        };
        Pixels::from_edges(
            near(waits(1), client.x, monitor.x),
            near(waits(2), client.y, monitor.y),
            far(waits(4), client.right(), monitor.right()),
            far(waits(8), client.bottom(), monitor.bottom()),
        )
    }
}

pub(super) fn to_rect(pixels: Pixels) -> RECT {
    RECT {
        left: pixels.x,
        top: pixels.y,
        right: pixels.right(),
        bottom: pixels.bottom(),
    }
}

pub(super) fn from_rect(rect: &RECT) -> Pixels {
    Pixels::from_edges(rect.left, rect.top, rect.right, rect.bottom)
}

unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
    // A callback Windows makes: no panic goes back into it (D15); a monitor that cannot be read is left out.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `now` passed its own `Screens`, alive and otherwise untouched for the whole enumeration.
        let found = unsafe { &mut *(found.0 as *mut Screens) };
        found.0.extend(read(monitor));
    }));
    BOOL(1)
}

fn read(monitor: HMONITOR) -> Option<Monitor> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut across, mut down) = (0, 0);
    // SAFETY: structures of this frame, the first with its size said; a monitor that is gone makes the calls fail.
    unsafe {
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
    }
    Some(Monitor {
        whole: from_rect(&info.rcMonitor),
        work: from_rect(&info.rcWork),
        dpi: Dpi::new(across),
        first: info.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

/// The monitor a window is on, or the one nearest to it.
pub(super) fn of_window(window: HWND) -> Option<Monitor> {
    // SAFETY: a plain question; the answer is a monitor whatever the handle is.
    read(unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) })
}

#[cfg(test)]
mod tests;
