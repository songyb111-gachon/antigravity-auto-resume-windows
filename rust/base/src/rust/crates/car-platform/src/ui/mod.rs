//! The drawing layer the Rust windows stand on (v0.6.29, WINDOW-DESIGN.md 3.4 and 3.5; seat winbase, step W0b).
//!
//! Direct2D draws, DirectWrite sets the words, and one painter does it for every surface: the Dashboard's swap chain,
//! and a bitmap in memory for pictures, tests and the layered windows of the notification area. Built from the working
//! parts of the prototype `window-d2d` (its `gfx.rs`, `visual.rs` and the DXGI half of `window.rs`).
//!
//! | here | what |
//! |---|---|
//! | [`Drawing`] | the factories: Direct2D, DirectWrite, WIC. They belong to no device and outlive every loss |
//! | [`text`] | the faces, a paragraph laid out, Korean words kept whole, clean text for everything but the screen |
//! | [`painter`] | the calls that draw, over any `ID2D1RenderTarget`, and [`painter::Bitmap`], the target in memory |
//! | [`access`] | what a screen reader is told: UI Automation providers over plain data the window hands in |
//! | [`png`] | picture files, for the render jobs and what compares them |
//! | [`thumb`] | a small picture of somebody else's picture file |
//! | [`device`] | the D3D11 device and its flip-model swap chain, in one struct that is dropped and rebuilt when lost |
//! | [`window`] [`loop`](r#loop) [`frame`] [`edge`] [`screen`] [`peer`] [`dpi`] | the frame every window stands in (W0a): start at [`window`] |
//! | [`taskbar`] | the icons a window gives the taskbar, and who owns which |
//!
//! No `windows` type leaves this module: what comes out is a number, a rectangle, bytes, or a type of ours that owns
//! its COM object and gives it back in `Drop`. Every type here stays on the thread that made it (COM's single-threaded
//! apartment; the interfaces are not `Send`, so the compiler holds that). Nothing here reads a setting, the theme, the
//! language or the clock: the caller hands them in. Lengths are DIPs (1/96 inch) unless the name says pixels.

pub mod access;
mod chords;
pub mod clipboard;
pub mod core_dll;
pub mod desktop;
pub mod device;
pub mod dpi;
pub mod edge;
pub mod edit_words;
#[cfg(feature = "repeat-probe")]
pub mod elsewhere;
pub mod frame;
mod graphics;
pub mod host_window;
pub mod ime;
pub mod installer;
mod letters;
pub mod r#loop;
pub mod painter;
pub mod peer;
pub mod png;
pub mod popup;
pub mod screen;
mod shown;
mod stamp;
pub mod taskbar;
pub mod text;
pub mod thumb;
pub mod tray;
pub mod window;

use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use windows::Win32::Foundation::D2DERR_RECREATE_TARGET;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_STROKE_STYLE_PROPERTIES1, D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
    D2D1_SWEEP_DIRECTION_CLOCKWISE, D2D1CreateFactory, ID2D1Factory1, ID2D1PathGeometry,
    ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory1,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
    DXGI_ERROR_DRIVER_INTERNAL_ERROR,
};
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoUninitialize,
};
use windows_numerics::Vector2;

/// What went wrong in a drawing call: which step, and Windows' number for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawError {
    pub step: &'static str,
    pub code: i32,
}

pub type Drawn<T> = Result<T, DrawError>;

impl fmt::Display for DrawError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}: 0x{:08X}", self.step, self.code as u32)
    }
}

impl std::error::Error for DrawError {}

impl DrawError {
    /// Whether the device under the target is gone, so that everything made on it has to be made again.
    pub fn is_loss(&self) -> bool {
        [
            D2DERR_RECREATE_TARGET.0,
            DXGI_ERROR_DEVICE_REMOVED.0,
            DXGI_ERROR_DEVICE_RESET.0,
            DXGI_ERROR_DEVICE_HUNG.0,
            DXGI_ERROR_DRIVER_INTERNAL_ERROR.0,
        ]
        .contains(&self.code)
    }
}

/// Names the step a Windows call failed in.
trait Step<T> {
    fn step(self, step: &'static str) -> Drawn<T>;
}

impl<T> Step<T> for windows::core::Result<T> {
    fn step(self, step: &'static str) -> Drawn<T> {
        self.map_err(|error| DrawError {
            step,
            code: error.code().0,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Point {
        Point { x, y }
    }

    fn vector(self) -> Vector2 {
        Vector2 {
            X: self.x,
            Y: self.y,
        }
    }
}

/// A box in DIPs: where it starts and how large it is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    /// The far edge across: `x + w`.
    pub fn end_x(&self) -> f32 {
        self.x + self.w
    }

    /// The far edge down: `y + h`.
    pub fn end_y(&self) -> f32 {
        self.y + self.h
    }

    pub fn at(&self) -> Point {
        Point::new(self.x, self.y)
    }

    pub fn centre(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    pub fn moved(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }

    /// `by` larger on every side; smaller for a negative one, never less than nothing.
    pub fn grown(&self, by: f32) -> Rect {
        Rect::new(
            self.x - by,
            self.y - by,
            (self.w + 2.0 * by).max(0.0),
            (self.h + 2.0 * by).max(0.0),
        )
    }

    pub fn contains(&self, at: Point) -> bool {
        at.x >= self.x && at.x < self.end_x() && at.y >= self.y && at.y < self.end_y()
    }

    /// What the two have in common; empty where they do not meet.
    pub fn meet(&self, other: &Rect) -> Rect {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let w = self.end_x().min(other.end_x()) - x;
        let h = self.end_y().min(other.end_y()) - y;
        Rect::new(x, y, w.max(0.0), h.max(0.0))
    }

    /// The smallest box round both; an empty one adds nothing.
    pub fn join(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        Rect::new(
            x,
            y,
            self.end_x().max(other.end_x()) - x,
            self.end_y().max(other.end_y()) - y,
        )
    }
}

/// A box in whole device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pixels {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Pixels {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Pixels {
        Pixels { x, y, w, h }
    }
}

/// `length` DIPs in whole device pixels at `scale`, halves to the even one, as the C# window rounds (`Soft.Px`,
/// `Math.Round`): 3 at 150 % is 4, not 5.
pub fn to_pixels(length: f32, scale: f32) -> i32 {
    (f64::from(length) * f64::from(scale)).round_ties_even() as i32
}

/// `pixels` device pixels in DIPs at `scale`.
pub fn to_dips(pixels: i32, scale: f32) -> f32 {
    (f64::from(pixels) / f64::from(scale)) as f32
}

/// A colour with how opaque it is, not premultiplied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Colour {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Colour {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Colour {
        Colour { r, g, b, a: 255 }
    }

    /// The same colour at `opacity`, 0 to 1.
    pub fn at(self, opacity: f64) -> Colour {
        Colour {
            a: (255.0 * opacity.clamp(0.0, 1.0)).round() as u8,
            ..self
        }
    }

    fn d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: f32::from(self.r) / 255.0,
            g: f32::from(self.g) / 255.0,
            b: f32::from(self.b) / 255.0,
            a: f32::from(self.a) / 255.0,
        }
    }
}

/// One piece of an outline, from where the last one ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece {
    Line(Point),
    Bezier([Point; 3]),
    /// Clockwise on the screen, along a circle of `radius`, to `to`; `large` for more than half of it.
    Arc {
        to: Point,
        radius: f32,
        large: bool,
    },
}

/// An outline as data: what a shape is before Direct2D has seen it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outline {
    pub start: Point,
    pub pieces: Vec<Piece>,
    /// Whether it ends where it starts; an open one is a stroke only.
    pub closed: bool,
}

/// An outline Direct2D can fill and stroke. It belongs to the factory, not to a device, so a loss leaves it whole.
#[derive(Clone)]
pub struct Geometry(ID2D1PathGeometry);

/// This thread's COM apartment, given back when the last thing that needs it is dropped. Not `Send`: the thread that
/// entered leaves.
struct Apartment(PhantomData<*const ()>);

impl Apartment {
    fn enter() -> Drawn<Apartment> {
        // SAFETY: no pointer is passed. A thread already in this kind of apartment is entered once more (S_FALSE), and
        // each success is paired with the one CoUninitialize of `Drop`.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
            .ok()
            .step("CoInitializeEx")?;
        Ok(Apartment(PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: pairs the successful CoInitializeEx of `enter`, on the same thread (the type is not Send).
        unsafe { CoUninitialize() };
    }
}

struct Factories {
    d2d: ID2D1Factory1,
    /// Lines whose ends and corners are round.
    round: ID2D1StrokeStyle,
    dwrite: IDWriteFactory1,
    wic: IWICImagingFactory,
    /// The graphics devices this thread's canvases draw with, as long as one of them does.
    graphics: graphics::Shared,
    // Last: the interfaces above go before the apartment they live in.
    _apartment: Apartment,
}

/// The drawing factories of this thread. Cheap to clone; the last clone lets them go.
#[derive(Clone)]
pub struct Drawing(Rc<Factories>);

impl Drawing {
    pub fn new() -> Drawn<Drawing> {
        Self::make(DWRITE_FACTORY_TYPE_SHARED)
    }

    /// Window picture jobs have no live display and must not share glyphs or
    /// rendering state with a previous job or another client of DirectWrite.
    pub fn for_job() -> Drawn<Drawing> {
        Self::make(windows::Win32::Graphics::DirectWrite::DWRITE_FACTORY_TYPE_ISOLATED)
    }

    fn make(kind: windows::Win32::Graphics::DirectWrite::DWRITE_FACTORY_TYPE) -> Drawn<Drawing> {
        let apartment = Apartment::enter()?;
        // SAFETY: a single-threaded factory asked for on the thread that will use it; no option block is passed.
        let d2d =
            unsafe { D2D1CreateFactory::<ID2D1Factory1>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                .step("D2D1CreateFactory")?;
        // SAFETY: one structure of this frame; no dashes are passed.
        let round = unsafe {
            d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                    transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
                },
                None,
            )
        }
        .step("CreateStrokeStyle")?;
        // SAFETY: a plain request for the selected DirectWrite factory.
        let dwrite =
            unsafe { DWriteCreateFactory::<IDWriteFactory1>(kind) }.step("DWriteCreateFactory")?;
        // SAFETY: COM is initialised on this thread (`apartment`); a class of Windows' own, in process.
        let wic = unsafe {
            CoCreateInstance::<_, IWICImagingFactory>(
                &CLSID_WICImagingFactory,
                None,
                CLSCTX_INPROC_SERVER,
            )
        }
        .step("CoCreateInstance(WICImagingFactory)")?;
        Ok(Drawing(Rc::new(Factories {
            d2d,
            round: round.into(),
            dwrite,
            wic,
            graphics: graphics::Shared::default(),
            _apartment: apartment,
        })))
    }

    /// `outline` as Direct2D keeps it.
    pub fn geometry(&self, outline: &Outline) -> Drawn<Geometry> {
        // SAFETY: calls on a geometry and a sink this frame made. The sink is closed once, after its one figure is
        // ended, before the geometry leaves; every segment is a value of this frame.
        unsafe {
            let geometry = self.0.d2d.CreatePathGeometry().step("CreatePathGeometry")?;
            let sink = geometry.Open().step("ID2D1PathGeometry.Open")?;
            sink.BeginFigure(outline.start.vector(), D2D1_FIGURE_BEGIN_FILLED);
            for piece in &outline.pieces {
                match *piece {
                    Piece::Line(to) => sink.AddLine(to.vector()),
                    Piece::Bezier([one, two, to]) => sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: one.vector(),
                        point2: two.vector(),
                        point3: to.vector(),
                    }),
                    Piece::Arc { to, radius, large } => sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: to.vector(),
                        size: D2D_SIZE_F {
                            width: radius,
                            height: radius,
                        },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if large {
                            D2D1_ARC_SIZE_LARGE
                        } else {
                            D2D1_ARC_SIZE_SMALL
                        },
                    }),
                }
            }
            sink.EndFigure(if outline.closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            sink.Close().step("ID2D1GeometrySink.Close")?;
            Ok(Geometry(geometry.into()))
        }
    }
}
