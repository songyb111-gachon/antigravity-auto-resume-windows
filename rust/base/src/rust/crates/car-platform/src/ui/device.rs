//! A window's surface: a D3D11 device, its flip-model swap chain and the Direct2D target on it, in one struct
//! ([`Held`]) that is dropped and made again when the graphics card, its driver or the session it ran in goes away
//! (WINDOW-DESIGN.md 3.4).
//!
//! [`Canvas::draw`] is the whole of it for a caller: it hands the areas that changed, `paint` is asked to draw each,
//! and the frame is shown. When the device is lost anywhere in between, everything on it is made again and `paint` is
//! asked for the whole surface in the same call. Our windows draw with WARP, Windows' software device ([`Driver::OURS`]).
//! On a card, three losses within a minute mean that it or its driver does not hold, and the canvas goes over to WARP
//! for the rest of its life ([`LossRule`]).
//!
//! The swap chain keeps two buffers and turns them over, so the one drawn on holds the frame before last: what changed
//! in the last frame is drawn again with what changes in this one. (Windows was seen to carry the rest over by itself,
//! with WARP on Windows 11; no card's driver is taken at that word.)
//!
//! A frame is handed over only once the one before it is on its way ([`place`]).
//!
//! The host process of the notification area makes no [`Canvas`]: it draws on [`super::painter::Bitmap`].

mod place;

use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::os::windows::io::{BorrowedHandle, FromRawHandle, OwnedHandle};
use std::rc::Rc;
use std::time::Duration;

use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, DXGI_STATUS_OCCLUDED, HWND, RECT};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_IGNORE, D2D1_PIXEL_FORMAT};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, ID2D1DeviceContext,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_IGNORE, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_PRESENT_PARAMETERS, DXGI_SCALING_NONE, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
    DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2,
    IDXGISurface, IDXGISwapChain1, IDXGISwapChain2,
};
use windows::core::Interface;

use self::place::Place;
use super::graphics::Graphics;
use super::painter::{Ground, Kit, Painter, TextSettings};
use super::{DrawError, Drawing, Drawn, Pixels, Rect, Step, to_dips};

/// What draws: the graphics card, or Windows' software device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Driver {
    Hardware,
    Warp,
}

impl Driver {
    /// What every window of ours draws with. A card's driver keeps tens of megabytes for each process that draws with it,
    /// more with every page looked at: the Dashboard stood at 58 to 72 MiB with its first page and at 100 to 146 after a
    /// hundred rounds of all its pages, with 3 of them ours; with WARP at 18 and at 39. A page still comes in within the
    /// time of a frame, on a window of 3840 by 2160 too, for some 1 to 5 hundredths more of one processor (2026-12-27).
    pub const OURS: Driver = Driver::Warp;

    fn other(self) -> Driver {
        match self {
            Driver::Hardware => Driver::Warp,
            Driver::Warp => Driver::Hardware,
        }
    }
}

/// Where the frames go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// A window of this thread, by its handle.
    Window(isize),
    /// Nowhere yet: a chain made for composition, which needs no window. What a surface is tested on.
    Composition,
}

/// Three losses within a minute.
#[derive(Clone, Debug, Default)]
pub struct LossRule {
    seen: VecDeque<Duration>,
}

impl LossRule {
    pub const COUNT: usize = 3;
    pub const WITHIN: Duration = Duration::from_secs(60);

    /// Notes a loss at `now` (time since any fixed moment); true when it is the third within a minute.
    pub fn lost(&mut self, now: Duration) -> bool {
        self.seen.push_back(now);
        if self.seen.len() > Self::COUNT {
            self.seen.pop_front();
        }
        self.seen.len() == Self::COUNT && now.saturating_sub(self.seen[0]) <= Self::WITHIN
    }
}

/// What became of a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// It is on its way to the screen.
    Yes,
    /// It was drawn, and nobody can see it now: nothing has to be drawn until the window is seen again.
    Covered,
}

/// Everything made on one device. Fields are dropped from the top: what draws, then what it draws on, then the device.
struct Held {
    kit: Kit,
    context: ID2D1DeviceContext,
    place: Place,
    chain: IDXGISwapChain2,
    graphics: Rc<Graphics>,
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: calls on interfaces this value owns, on their own thread. The target is let go and the device's
        // queue emptied, or DXGI would refuse the next chain on the same window while this one is still in line.
        unsafe {
            self.context.SetTarget(None);
            self.graphics.immediate.ClearState();
            self.graphics.immediate.Flush();
        }
    }
}

const CHAIN_FLAGS: windows::Win32::Graphics::Dxgi::DXGI_SWAP_CHAIN_FLAG =
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT;

impl Held {
    fn new(
        drawing: &Drawing,
        driver: Driver,
        host: Host,
        size: (u32, u32),
        scale: f32,
    ) -> Drawn<Held> {
        let graphics = Graphics::of(drawing, driver)?;
        let device = &graphics.device;
        let dxgi: IDXGIDevice = device.cast().step("IDXGIDevice")?;
        let desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: size.0,
            Height: size.1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            // A window being resized shows its last frame at its own size, not stretched.
            Scaling: match host {
                Host::Window(_) => DXGI_SCALING_NONE,
                Host::Composition => DXGI_SCALING_STRETCH,
            },
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_IGNORE,
            Flags: CHAIN_FLAGS.0 as u32,
            ..Default::default()
        };
        // SAFETY: calls on interfaces made here, with structures of this frame. A window handle that is no window of
        // this process makes the call fail.
        let chain: IDXGISwapChain1 = unsafe {
            let factory: IDXGIFactory2 = dxgi
                .GetAdapter()
                .and_then(|adapter| adapter.GetParent())
                .step("IDXGIFactory2")?;
            match host {
                Host::Window(handle) => factory.CreateSwapChainForHwnd(
                    device,
                    HWND(handle as *mut _),
                    &desc,
                    None,
                    None,
                ),
                Host::Composition => factory.CreateSwapChainForComposition(device, &desc, None),
            }
        }
        .step("CreateSwapChain")?;
        let chain: IDXGISwapChain2 = chain.cast().step("IDXGISwapChain2")?;
        // SAFETY: the chain was made with the waitable flag, so it answers a handle that is ours to close; it is
        // owned at once.
        let ready = unsafe {
            chain
                .SetMaximumFrameLatency(1)
                .step("SetMaximumFrameLatency")?;
            let handle = chain.GetFrameLatencyWaitableObject();
            if handle.is_invalid() {
                return Err(DrawError {
                    step: "GetFrameLatencyWaitableObject",
                    code: 0,
                });
            }
            OwnedHandle::from_raw_handle(handle.0)
        };
        // SAFETY: a call on a device this thread holds; no pointer of ours is kept.
        let context = unsafe {
            graphics
                .d2d
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
        }
        .step("CreateDeviceContext")?;
        let kit = Kit::new(
            drawing,
            context.cast().step("ID2D1RenderTarget")?,
            scale,
            Ground::Opaque,
            TextSettings::System,
        )?;
        let held = Held {
            kit,
            context,
            place: Place::new(ready),
            chain,
            graphics,
        };
        held.aim(scale)?;
        Ok(held)
    }

    /// Points Direct2D at the chain's back buffer. The one bitmap stays right for every frame: a flip-model chain
    /// turns its buffers under it.
    fn aim(&self, scale: f32) -> Drawn<()> {
        // SAFETY: the buffer is the chain's own; the bitmap keeps a reference to it until `resize` or `Drop` lets it
        // go. No colour context is passed.
        unsafe {
            let surface: IDXGISurface = self.chain.GetBuffer(0).step("GetBuffer")?;
            let bitmap = self
                .context
                .CreateBitmapFromDxgiSurface(
                    &surface,
                    Some(&D2D1_BITMAP_PROPERTIES1 {
                        pixelFormat: D2D1_PIXEL_FORMAT {
                            format: DXGI_FORMAT_B8G8R8A8_UNORM,
                            alphaMode: D2D1_ALPHA_MODE_IGNORE,
                        },
                        dpiX: 96.0 * scale,
                        dpiY: 96.0 * scale,
                        bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                        colorContext: ManuallyDrop::new(None),
                    }),
                )
                .step("CreateBitmapFromDxgiSurface")?;
            self.context.SetTarget(&bitmap);
        }
        Ok(())
    }

    fn resize(&self, size: (u32, u32), scale: f32) -> Drawn<()> {
        // SAFETY: Direct2D lets go of the only reference to the back buffer first, as ResizeBuffers requires.
        unsafe {
            self.context.SetTarget(None);
            self.graphics.immediate.ClearState();
            self.chain
                .ResizeBuffers(0, size.0, size.1, DXGI_FORMAT_UNKNOWN, CHAIN_FLAGS)
        }
        .step("ResizeBuffers")?;
        self.aim(scale)
    }

    /// Draws and shows one frame. The first thing in it that could not be drawn is answered beside it.
    fn frame(
        &self,
        areas: &[Pixels],
        whole: bool,
        scale: f32,
        paint: &mut dyn FnMut(&Painter<'_>, Rect),
    ) -> Drawn<(Shown, Option<DrawError>)> {
        let ((), failed) = self.kit.frame(|painter| {
            for area in areas {
                let area = Rect::new(
                    to_dips(area.x, scale),
                    to_dips(area.y, scale),
                    to_dips(area.w, scale),
                    to_dips(area.h, scale),
                );
                painter.clipped(area, |painter| paint(painter, area));
            }
        })?;
        let mut dirty: Vec<RECT> = areas
            .iter()
            .map(|area| RECT {
                left: area.x,
                top: area.y,
                right: area.x + area.w,
                bottom: area.y + area.h,
            })
            .collect();
        let parameters = if whole {
            DXGI_PRESENT_PARAMETERS::default()
        } else {
            DXGI_PRESENT_PARAMETERS {
                DirtyRectsCount: dirty.len() as u32,
                pDirtyRects: dirty.as_mut_ptr(),
                ..Default::default()
            }
        };
        // SAFETY: the rectangles outlive the call and lie inside the buffers (`Canvas::draw` cuts them to the size).
        let answer = unsafe { self.chain.Present1(1, DXGI_PRESENT(0), &parameters) };
        answer.ok().step("Present1")?;
        // A desktop nobody looks at has nothing on a screen; a test that stands on one is drawn as if it were looked at.
        #[cfg(feature = "repeat-probe")]
        let looked_at = super::elsewhere::here();
        #[cfg(feature = "repeat-probe")]
        self.place.shown();
        #[cfg(not(feature = "repeat-probe"))]
        let looked_at = false;
        let shown = if answer == DXGI_STATUS_OCCLUDED && !looked_at {
            Shown::Covered
        } else {
            Shown::Yes
        };
        Ok((shown, failed))
    }

    /// The bytes of the frame shown last: with two buffers turned over, the one that is not drawn on next.
    fn pixels(&self) -> Drawn<Vec<u8>> {
        // SAFETY: the shown buffer is only read, into a texture of this frame of the same size and format; it is
        // mapped, read row by row within the pitch Windows answers, and unmapped before it is dropped.
        unsafe {
            let shown: ID3D11Texture2D = self.chain.GetBuffer(1).step("GetBuffer")?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            shown.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            let mut copy = None;
            self.graphics
                .device
                .CreateTexture2D(&desc, None, Some(&mut copy))
                .step("CreateTexture2D")?;
            let copy: ID3D11Texture2D = copy.ok_or(DrawError {
                step: "CreateTexture2D answered no texture",
                code: 0,
            })?;
            self.graphics.immediate.CopyResource(&copy, &shown);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.graphics
                .immediate
                .Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .step("Map")?;
            let row = desc.Width as usize * 4;
            let mut bytes = Vec::with_capacity(row * desc.Height as usize);
            for y in 0..desc.Height as usize {
                let start = mapped.pData.cast::<u8>().add(y * mapped.RowPitch as usize);
                bytes.extend_from_slice(std::slice::from_raw_parts(start, row));
            }
            self.graphics.immediate.Unmap(&copy, 0);
            bytes
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|pixel| pixel[3] = 255);
            Ok(bytes)
        }
    }
}

/// What the next frame has to draw besides what its caller names.
#[derive(Clone, Debug, PartialEq)]
enum Stale {
    /// All of it: the buffers are new.
    Whole,
    /// The buffer that comes next is one frame behind in these areas.
    Areas(Vec<Pixels>),
}

/// One window's surface.
pub struct Canvas {
    drawing: Drawing,
    host: Host,
    size: (u32, u32),
    scale: f32,
    driver: Driver,
    losses: LossRule,
    rebuilt: u32,
    stale: Stale,
    lose_next: bool,
    /// The device was found lost by a [`Canvas::resize`], which has no moment to count it at: the next frame does.
    lost: bool,
    held: Option<Held>,
}

impl Canvas {
    /// A surface of `width` by `height` device pixels, each `1 / scale` DIPs. Nothing is made until the first frame.
    pub fn new(
        drawing: &Drawing,
        host: Host,
        driver: Driver,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Canvas {
        Canvas {
            drawing: drawing.clone(),
            host,
            size: (width.max(1), height.max(1)),
            scale,
            driver,
            losses: LossRule::default(),
            rebuilt: 0,
            stale: Stale::Whole,
            lose_next: false,
            lost: false,
            held: None,
        }
    }

    pub fn driver(&self) -> Driver {
        self.driver
    }

    /// How often its device was lost and made again.
    pub fn rebuilt(&self) -> u32 {
        self.rebuilt
    }

    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Whether a device is held now.
    pub fn is_live(&self) -> bool {
        self.held.is_some()
    }

    /// The window's new size, or the scale of the screen it moved to.
    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        let size = (width.max(1), height.max(1));
        if size == self.size && scale == self.scale {
            return;
        }
        let rescaled = scale != self.scale;
        (self.size, self.scale, self.stale) = (size, scale, Stale::Whole);
        // A new scale is new text settings, brushes and shadows; a buffer that cannot be resized is a lost one. Both
        // are made again by the next frame.
        let Some(held) = self.held.take() else {
            return;
        };
        let answer = if std::mem::take(&mut self.lose_next) {
            Err(asked_for())
        } else if rescaled {
            held.graphics.there()
        } else {
            held.resize(size, scale)
        };
        match answer {
            Ok(()) if !rescaled => self.held = Some(held),
            Err(error) if error.is_loss() => {
                Graphics::lose(&self.drawing, self.driver, &held.graphics);
                self.lost = true;
            }
            _ => {}
        }
    }

    /// Lets the device and everything on it go: the window is hidden. The next frame makes it again and is asked for
    /// whole.
    pub fn release(&mut self) {
        self.held = None;
        self.stale = Stale::Whole;
    }

    /// Makes the next frame lose its device, as a driver update does: what is drawn is drawn in vain, and all of it
    /// is made again. A [`Canvas::resize`] that comes first finds it lost instead. For the tests of what stands on it.
    pub fn force_loss(&mut self) {
        self.lose_next = true;
    }

    /// Signalled when the chain takes another frame: what the loop waits on before it draws, so that the input it
    /// draws is the newest. A wait that this ended says so with [`Canvas::take`]. None before the first frame, and
    /// while the place is taken.
    pub fn ready(&self) -> Option<BorrowedHandle<'_>> {
        self.held.as_ref().and_then(|held| held.place.free())
    }

    /// The place [`Canvas::ready`] was signalled for is this canvas's: that wait used it up.
    pub fn take(&self) {
        if let Some(held) = &self.held {
            held.place.is_taken();
        }
    }

    /// Takes the place for the next frame if there is one, without waiting: false while the last frame is still on its
    /// way. A chain that gives none back for a tenth of a second is drawn on all the same.
    pub fn is_free(&self) -> bool {
        self.held.as_ref().is_none_or(|held| held.place.is_free())
    }

    /// Waits up to `millis` for a place for the next frame, and takes it; false when the time ran out.
    pub fn wait(&self, millis: u32) -> bool {
        self.held
            .as_ref()
            .is_none_or(|held| held.place.take(millis))
    }

    /// Draws the areas in `changed` (DIPs) and shows the frame. `paint` is called once for each area that has to be
    /// drawn, clipped to it, and draws everything that touches it from the ground up. `now` is the time since any
    /// fixed moment; only losses are timed with it. Where no place was taken for it, it waits for one: a tenth of a second at most.
    ///
    /// Where something in it could not be drawn, or laid out, the rest is shown all the same, the error is answered and
    /// the next frame is asked for whole.
    pub fn draw(
        &mut self,
        now: Duration,
        changed: &[Rect],
        paint: &mut dyn FnMut(&Painter<'_>, Rect),
    ) -> Drawn<Shown> {
        if std::mem::take(&mut self.lost) {
            self.count_loss(now);
        }
        let changed = self.areas(changed);
        // Three losses reach WARP, and WARP is given one more.
        for _ in 0..=LossRule::COUNT {
            match self.try_draw(&changed, paint) {
                Err(error) if error.is_loss() => self.count_loss(now),
                answer => return answer,
            }
        }
        Err(DrawError {
            step: "the device was lost each time it was made again",
            code: D2DERR_RECREATE_TARGET.0,
        })
    }

    fn count_loss(&mut self, now: Duration) {
        self.rebuilt += 1;
        self.release();
        if self.losses.lost(now) {
            self.driver = Driver::Warp;
        }
    }

    fn try_draw(
        &mut self,
        changed: &[Pixels],
        paint: &mut dyn FnMut(&Painter<'_>, Rect),
    ) -> Drawn<Shown> {
        // Taken out while it is drawn on: whatever ends the frame early, a panic of `paint` included, leaves no
        // half-drawn target behind.
        let held = match self.held.take() {
            Some(held) => held,
            // New buffers hold nothing, whatever was stale in the ones before them.
            None => {
                self.stale = Stale::Whole;
                self.make()?
            }
        };
        let whole = Pixels::new(0, 0, self.size.0 as i32, self.size.1 as i32);
        let areas = match &self.stale {
            Stale::Whole => vec![whole],
            Stale::Areas(before) => merged(before.iter().chain(changed).copied()),
        };
        if areas.is_empty() {
            self.held = Some(held);
            return Ok(Shown::Yes);
        }
        let all = areas == [whole];
        held.place.use_up();
        let mut answer = held.frame(&areas, all, self.scale, paint);
        #[cfg(feature = "repeat-probe")]
        {
            self.lose_next |= super::elsewhere::loses();
        }
        if std::mem::take(&mut self.lose_next) {
            answer = Err(asked_for());
        }
        let (shown, failed) = answer.inspect_err(|error| {
            if error.is_loss() {
                Graphics::lose(&self.drawing, self.driver, &held.graphics);
            }
        })?;
        self.held = Some(held);
        if let Some(error) = failed {
            self.stale = Stale::Whole;
            return Err(error);
        }
        self.stale = Stale::Areas(if self.stale == Stale::Whole {
            vec![whole]
        } else {
            changed.to_vec()
        });
        Ok(shown)
    }

    fn make(&mut self) -> Drawn<Held> {
        let made = |driver| Held::new(&self.drawing, driver, self.host, self.size, self.scale);
        match made(self.driver) {
            // No card that Direct2D can draw with (a virtual machine, a remote session), or a Windows without its own
            // device: the other one, where there is that.
            Err(error) if !error.is_loss() => {
                let held = made(self.driver.other()).map_err(|_| error)?;
                self.driver = self.driver.other();
                Ok(held)
            }
            made => made,
        }
    }

    /// DIP areas as whole pixels: outward, so that a soft edge is inside, and never past the surface.
    fn areas(&self, changed: &[Rect]) -> Vec<Pixels> {
        let (wide, high) = (self.size.0 as f64, self.size.1 as f64);
        let scale = f64::from(self.scale);
        let cut = |value: f64, end: f64| value.clamp(0.0, end) as i32;
        merged(changed.iter().filter(|area| !area.is_empty()).map(|area| {
            let x = cut((f64::from(area.x) * scale).floor(), wide);
            let y = cut((f64::from(area.y) * scale).floor(), high);
            let right = cut((f64::from(area.end_x()) * scale).ceil(), wide);
            let bottom = cut((f64::from(area.end_y()) * scale).ceil(), high);
            Pixels::new(x, y, right - x, bottom - y)
        }))
    }

    /// The bytes of the frame shown last, as [`super::painter::Bitmap::pixels`] gives them.
    pub fn pixels(&self) -> Drawn<Vec<u8>> {
        match &self.held {
            Some(held) => held.pixels(),
            None => Err(DrawError {
                step: "nothing has been drawn",
                code: 0,
            }),
        }
    }

    /// How many shadows its target keeps.
    pub fn stamps(&self) -> usize {
        self.held.as_ref().map_or(0, |held| held.kit.stamps())
    }
}

/// What [`Canvas::force_loss`] makes of the next thing asked of the device.
fn asked_for() -> DrawError {
    DrawError {
        step: "a loss asked for",
        code: D2DERR_RECREATE_TARGET.0,
    }
}

/// The areas, those that meet made one: what is drawn twice in one frame would be drawn over itself.
fn merged(areas: impl Iterator<Item = Pixels>) -> Vec<Pixels> {
    let mut kept: Vec<Pixels> = Vec::new();
    for mut area in areas.filter(|area| area.w > 0 && area.h > 0) {
        while let Some(at) = kept.iter().position(|other| meet(&area, other)) {
            let other = kept.swap_remove(at);
            let (x, y) = (area.x.min(other.x), area.y.min(other.y));
            area = Pixels::new(
                x,
                y,
                (area.x + area.w).max(other.x + other.w) - x,
                (area.y + area.h).max(other.y + other.h) - y,
            );
        }
        kept.push(area);
    }
    kept
}

fn meet(a: &Pixels, b: &Pixels) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[cfg(test)]
mod tests;
