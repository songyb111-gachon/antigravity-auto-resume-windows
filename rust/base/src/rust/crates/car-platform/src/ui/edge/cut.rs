//! The two ways a window can be cut to its own corner (WINDOW-DESIGN.md 3.6), behind one trait: which of them a window
//! has is chosen once, as it is made, and nothing outside this file asks.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice2, IDCompositionDesktopDevice, IDCompositionTarget,
    IDCompositionVisual2,
};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMNCRP_USEWINDOWSTYLE, DWMWA_NCRENDERING_POLICY,
};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, ExtCreateRegion, GetWindowRgnBox, HRGN, RDH_RECTANGLES, RGN_ERROR, RGNDATA,
    RGNDATAHEADER, SetWindowRgn,
};
use windows::Win32::UI::WindowsAndMessaging::{WINDOW_EX_STYLE, WS_EX_NOREDIRECTIONBITMAP};
use windows::core::IUnknown;

use super::rim::{Cover, Rim};
use super::{Route, attribute};
use crate::ui::device::Host;
use crate::ui::screen::to_rect;
use crate::ui::{DrawError, Drawn, Step};

/// What a composed window shows: a swap chain made for composition, by its COM object.
pub struct Content(pub(in crate::ui) IUnknown);

pub(super) trait Cut {
    /// What the companion has to paint round the window.
    fn cover(&self) -> Cover;
    /// Cuts the window to `rim`.
    fn cut(&mut self, rim: &Rim) -> Drawn<()>;
    /// Gives it its rectangle back.
    fn whole(&mut self);
    /// Whether it still has the shape `cut` gave it.
    fn holds(&self) -> bool;
    /// Takes what the window shows, where that does not go to the window itself.
    fn show(&mut self, content: Option<&Content>) -> Drawn<()>;
}

impl Route {
    /// What a window of this route has to be made with.
    pub(in crate::ui) fn style(self) -> WINDOW_EX_STYLE {
        match self {
            Route::Composed => WS_EX_NOREDIRECTIONBITMAP,
            Route::Region => WINDOW_EX_STYLE(0),
        }
    }

    pub(in crate::ui) fn host(self, window: HWND) -> Host {
        match self {
            Route::Composed => Host::Composition,
            Route::Region => Host::Window(window.0 as isize),
        }
    }

    pub(super) fn cut(self, window: HWND) -> Drawn<Box<dyn Cut>> {
        Ok(match self {
            Route::Composed => Box::new(Composed::new(window)?),
            Route::Region => Box::new(Region { window }),
        })
    }
}

/// Route B, the C# window's: a region with hard edges, and the companion paints the smooth edge over it.
struct Region {
    window: HWND,
}

impl Region {
    fn set(&self, region: Option<HRGN>) -> bool {
        // SAFETY: a region made here or none; Windows owns it once the call succeeds.
        unsafe { SetWindowRgn(self.window, region, true) != 0 }
    }
}

/// A region of `rim`'s own pixels, exactly, not yet anybody's.
pub(super) fn region_of(rim: &Rim) -> Drawn<HRGN> {
    let boxes: Vec<RECT> = rim.region().into_iter().map(to_rect).collect();
    let bound = boxes.iter().fold(RECT::default(), |bound, row| RECT {
        left: 0,
        top: 0,
        right: bound.right.max(row.right),
        bottom: bound.bottom.max(row.bottom),
    });
    let header = RGNDATAHEADER {
        dwSize: size_of::<RGNDATAHEADER>() as u32,
        iType: RDH_RECTANGLES,
        nCount: boxes.len() as u32,
        nRgnSize: size_of_val(&boxes[..]) as u32,
        rcBound: bound,
    };
    // A header with its boxes behind it, in whole RECTs so that it is aligned as both are.
    const HEAD: usize = size_of::<RGNDATAHEADER>() / size_of::<RECT>();
    let mut data = vec![RECT::default(); HEAD];
    data.extend(boxes);
    // SAFETY: the header is `HEAD` RECTs long exactly, plain numbers both; the call reads the bytes it is told of.
    let region = unsafe {
        data.as_mut_ptr().cast::<RGNDATAHEADER>().write(header);
        ExtCreateRegion(
            None,
            size_of_val(&data[..]) as u32,
            data.as_ptr().cast::<RGNDATA>(),
        )
    };
    if region.is_invalid() {
        return Err(DrawError {
            step: "ExtCreateRegion",
            code: 0,
        });
    }
    Ok(region)
}

impl Cut for Region {
    fn cover(&self) -> Cover {
        Cover::Edge
    }

    fn cut(&mut self, rim: &Rim) -> Drawn<()> {
        let region = region_of(rim)?;
        if self.set(Some(region)) {
            return Ok(());
        }
        // SAFETY: Windows did not take it, so it is still ours.
        let _ = unsafe { DeleteObject(region.into()) };
        Err(DrawError {
            step: "SetWindowRgn",
            code: 0,
        })
    }

    fn whole(&mut self) {
        self.set(None);
    }

    /// A region set while the window is being made is not kept.
    fn holds(&self) -> bool {
        let mut bound = RECT::default();
        // SAFETY: one rectangle of this frame is written.
        let kind = unsafe { GetWindowRgnBox(self.window, &mut bound) };
        kind != RGN_ERROR && bound.right > bound.left
    }

    fn show(&mut self, _: Option<&Content>) -> Drawn<()> {
        Ok(())
    }
}

/// Route A: the window has no surface of Windows' own; its swap chain carries an alpha, and Windows composes it as it
/// is. The window's painter draws the hairline and the smooth edge, and nothing outside.
struct Composed {
    window: HWND,
    // In the order they are let go: what is shown, where, and what made both.
    visual: IDCompositionVisual2,
    _target: IDCompositionTarget,
    device: IDCompositionDesktopDevice,
}

impl Composed {
    fn new(window: HWND) -> Drawn<Composed> {
        // SAFETY: calls on interfaces made here; the window is this thread's. No rendering device is needed: a swap
        // chain is all that is ever shown.
        unsafe {
            let device: IDCompositionDesktopDevice =
                DCompositionCreateDevice2(None::<&IUnknown>).step("DCompositionCreateDevice2")?;
            let target = device
                .CreateTargetForHwnd(window, true)
                .step("CreateTargetForHwnd")?;
            let visual = device.CreateVisual().step("CreateVisual")?;
            target.SetRoot(&visual).step("SetRoot")?;
            Ok(Composed {
                window,
                visual,
                _target: target,
                device,
            })
        }
    }
}

impl Cut for Composed {
    fn cover(&self) -> Cover {
        Cover::Shade
    }

    /// Windows' own frame, shadow and border would show outside the corner.
    fn cut(&mut self, _: &Rim) -> Drawn<()> {
        attribute(self.window, DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0);
        Ok(())
    }

    fn whole(&mut self) {
        attribute(
            self.window,
            DWMWA_NCRENDERING_POLICY,
            DWMNCRP_USEWINDOWSTYLE.0,
        );
    }

    fn holds(&self) -> bool {
        true
    }

    fn show(&mut self, content: Option<&Content>) -> Drawn<()> {
        // SAFETY: calls on interfaces this value owns; the visual keeps its own reference to the chain.
        unsafe {
            self.visual
                .SetContent(content.map(|content| &content.0))
                .step("SetContent")?;
            self.device.Commit().step("Commit")
        }
    }
}
