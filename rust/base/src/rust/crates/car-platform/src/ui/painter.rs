//! The calls that draw, the same over every Direct2D target (WINDOW-DESIGN.md 3.4): the swap chain of [`super::device`]
//! and [`Bitmap`], a picture in memory.
//!
//! A [`Painter`] exists only between a frame's beginning and its end ([`Bitmap::draw`], `Canvas::draw`), and what it
//! pushes - a clip, a shape to stay within, an opacity, an offset - is a closure, so nothing is left pushed. A call
//! that fails is kept, the first of them, and answered at the end of the frame, as Direct2D itself answers its own:
//! the code that draws holds no error handling.
//!
//! [`Kit`] is everything Direct2D made for one target (its brush, the shadows it was handed); it dies with the target.
//! The shadows themselves are bytes on our side ([`Stamp`]), so a new target is given them again.
//!
//! A [`Bitmap`] is drawn by Direct2D's software rasteriser with fixed text settings, so that two runs of one drawing
//! are the same bytes, whatever the graphics card.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
    D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE, D2D1_TEXT_ANTIALIAS_MODE_DEFAULT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1Bitmap, ID2D1Geometry, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    GUID_WICPixelFormat32bppBGR, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, WICBitmapCacheOnLoad,
};
use windows_numerics::Matrix3x2;

use super::letters::Settings;
pub use super::stamp::{Stamp, Stroke};
use super::text::Paragraph;
use super::{
    Colour, DrawError, Drawing, Drawn, Geometry, Pixels, Point, Rect, Step, to_dips, to_pixels,
};

/// How many shadows a target keeps; past it the ones not used for the longest go.
pub const STAMPS: usize = 128;

/// Does what it holds when it is dropped: what was begun or pushed is ended, whether the drawing returned or panicked.
struct Finally<F: FnMut()>(F);

impl<F: FnMut()> Drop for Finally<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}

/// What is under everything drawn, which decides how letters may be smoothed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// Every pixel is painted over in full: letters may be ClearType.
    Opaque,
    /// Something behind it shows through: letters in greys.
    Clear,
}

/// Whose text settings are drawn with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextSettings {
    /// Always the same ones: pictures and tests.
    Fixed,
    /// Those of this Windows (the ClearType tuner): what is on the screen.
    System,
}

struct Stamped {
    bitmap: ID2D1Bitmap,
    used: u64,
}

#[derive(Default)]
struct Stamps {
    made: HashMap<u64, Stamped>,
    asked: u64,
}

/// A target and all Direct2D made for it.
pub(super) struct Kit {
    brush: ID2D1SolidColorBrush,
    letters: Settings,
    stamps: RefCell<Stamps>,
    target: ID2D1RenderTarget,
    drawing: Drawing,
    scale: f32,
}

impl Kit {
    pub(super) fn new(
        drawing: &Drawing,
        target: ID2D1RenderTarget,
        scale: f32,
        ground: Ground,
        settings: TextSettings,
    ) -> Drawn<Kit> {
        let letters = Settings::new(&drawing.0.dwrite, settings)?;
        // SAFETY: calls on a target the caller made on this thread; the values passed are this frame's.
        let brush = unsafe {
            target.SetDpi(96.0 * scale, 96.0 * scale);
            target.SetTextAntialiasMode(match (ground, settings) {
                (Ground::Clear, _) => D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                (Ground::Opaque, TextSettings::Fixed) => D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE,
                // Who turned ClearType off, or all smoothing, has it off here too.
                (Ground::Opaque, TextSettings::System) => D2D1_TEXT_ANTIALIAS_MODE_DEFAULT,
            });
            target
                .CreateSolidColorBrush(&Colour::default().d2d(), None)
                .step("CreateSolidColorBrush")?
        };
        Ok(Kit {
            brush,
            letters,
            stamps: RefCell::default(),
            target,
            drawing: drawing.clone(),
            scale,
        })
    }

    /// One frame, drawn by `paint`; the first thing in it that could not be drawn is answered beside it.
    pub(super) fn frame<R>(
        &self,
        paint: impl FnOnce(&Painter<'_>) -> R,
    ) -> Drawn<(R, Option<DrawError>)> {
        let painter = Painter {
            kit: self,
            failed: Cell::new(None),
            offset: Cell::new(Point::default()),
        };
        // SAFETY: a frame begun here is ended below, once: by `unfinished` where `paint` panics, else by us.
        unsafe {
            self.target.BeginDraw();
            self.target.SetTransform(&Matrix3x2::identity());
        }
        // SAFETY: ends the frame begun above; what was pushed in it is popped by then (`Finally`).
        let unfinished = Finally(|| unsafe {
            let _ = self.target.EndDraw(None, None);
        });
        let answer = paint(&painter);
        std::mem::forget(unfinished);
        // SAFETY: ends the frame begun above.
        unsafe { self.target.EndDraw(None, None) }.step("EndDraw")?;
        Ok((answer, painter.failed.take()))
    }

    pub(super) fn forget(&self) {
        *self.stamps.borrow_mut() = Stamps::default();
    }

    pub(super) fn stamps(&self) -> usize {
        self.stamps.borrow().made.len()
    }

    fn bitmap(&self, stamp: &Stamp) -> Drawn<ID2D1Bitmap> {
        let stamps = &mut *self.stamps.borrow_mut();
        stamps.asked += 1;
        if let Some(found) = stamps.made.get_mut(&stamp.id) {
            found.used = stamps.asked;
            return Ok(found.bitmap.clone());
        }
        // SAFETY: `Stamp::new` holds the bytes to width * height * 4, which is what the pitch says is read.
        let bitmap = unsafe {
            self.target.CreateBitmap(
                D2D_SIZE_U {
                    width: stamp.width,
                    height: stamp.height,
                },
                Some(stamp.pixels.as_ptr().cast()),
                stamp.width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )
        }
        .step("CreateBitmap")?;
        if stamps.made.len() >= STAMPS {
            let mut used: Vec<u64> = stamps.made.values().map(|each| each.used).collect();
            used.sort_unstable();
            let middle = used[used.len() / 2];
            stamps.made.retain(|_, each| each.used > middle);
        }
        stamps.made.insert(
            stamp.id,
            Stamped {
                bitmap: bitmap.clone(),
                used: stamps.asked,
            },
        );
        Ok(bitmap)
    }
}

/// Draws one frame.
pub struct Painter<'a> {
    kit: &'a Kit,
    failed: Cell<Option<DrawError>>,
    offset: Cell<Point>,
}

impl Painter<'_> {
    pub fn scale(&self) -> f32 {
        self.kit.scale
    }

    /// Keeps the first thing that failed; the frame answers it at its end.
    fn keep<T>(&self, answer: Drawn<T>) -> Option<T> {
        match answer {
            Ok(value) => Some(value),
            Err(error) => {
                self.fail(error);
                None
            }
        }
    }

    /// Something that had to be drawn could not be: the frame answers it at its end, unless something failed before.
    pub fn fail(&self, error: DrawError) {
        if self.failed.get().is_none() {
            self.failed.set(Some(error));
        }
    }

    fn brush(&self, colour: Colour) -> &ID2D1SolidColorBrush {
        // SAFETY: sets the colour of this target's own brush.
        unsafe { self.kit.brush.SetColor(&colour.d2d()) };
        &self.kit.brush
    }

    /// `at` moved to the nearest whole pixel each way.
    pub fn snap(&self, at: Point) -> Point {
        let scale = self.kit.scale;
        Point::new(
            to_dips(to_pixels(at.x, scale), scale),
            to_dips(to_pixels(at.y, scale), scale),
        )
    }

    /// The whole pixels each edge of `rect` is nearest to.
    pub fn pixels(&self, rect: Rect) -> Pixels {
        let scale = self.kit.scale;
        let (x, y) = (to_pixels(rect.x, scale), to_pixels(rect.y, scale));
        Pixels::new(
            x,
            y,
            to_pixels(rect.end_x(), scale) - x,
            to_pixels(rect.end_y(), scale) - y,
        )
    }

    fn boxed(&self, pixels: Pixels) -> D2D_RECT_F {
        let scale = self.kit.scale;
        D2D_RECT_F {
            left: to_dips(pixels.x, scale),
            top: to_dips(pixels.y, scale),
            right: to_dips(pixels.x + pixels.w, scale),
            bottom: to_dips(pixels.y + pixels.h, scale),
        }
    }

    /// Everything, or the clip there is, in one colour. On a clear ground `Colour::default()` empties it.
    pub fn clear(&self, colour: Colour) {
        // SAFETY: one value of this frame.
        unsafe { self.kit.target.Clear(Some(&colour.d2d())) };
    }

    /// `rect` filled, its edges on whole pixels.
    pub fn fill(&self, rect: Rect, colour: Colour) {
        let rect = self.boxed(self.pixels(rect));
        // SAFETY: a rectangle of this frame and this target's brush.
        unsafe { self.kit.target.FillRectangle(&rect, self.brush(colour)) };
    }

    pub fn fill_shape(&self, shape: &Geometry, colour: Colour) {
        // SAFETY: a geometry of this drawing's factory and this target's brush.
        unsafe {
            self.kit
                .target
                .FillGeometry(&shape.0, self.brush(colour), None)
        };
    }

    pub fn stroke_shape(&self, shape: &Geometry, colour: Colour, stroke: Stroke) {
        let style = stroke.round.then_some(&self.kit.drawing.0.round);
        // SAFETY: as in `fill_shape`; the stroke style is the factory's too.
        unsafe {
            self.kit
                .target
                .DrawGeometry(&shape.0, self.brush(colour), stroke.width, style)
        };
    }

    pub fn fill_circle(&self, centre: Point, radius: f32, colour: Colour) {
        // SAFETY: an ellipse of this frame and this target's brush.
        unsafe {
            self.kit
                .target
                .FillEllipse(&ellipse(centre, radius), self.brush(colour))
        };
    }

    pub fn stroke_circle(&self, centre: Point, radius: f32, colour: Colour, width: f32) {
        // SAFETY: as in `fill_circle`.
        unsafe {
            self.kit
                .target
                .DrawEllipse(&ellipse(centre, radius), self.brush(colour), width, None)
        };
    }

    pub fn line(&self, from: Point, to: Point, colour: Colour, stroke: Stroke) {
        let style = stroke.round.then_some(&self.kit.drawing.0.round);
        // SAFETY: two points of this frame, this target's brush, this factory's style.
        unsafe {
            self.kit.target.DrawLine(
                from.vector(),
                to.vector(),
                self.brush(colour),
                stroke.width,
                style,
            )
        };
    }

    /// `rect` filled from `top` at its top to `bottom` at its bottom.
    pub fn fade(&self, rect: Rect, top: Colour, bottom: Colour) {
        let bounds = self.boxed(self.pixels(rect));
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: top.d2d(),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: bottom.d2d(),
            },
        ];
        // SAFETY: the stops and points are this frame's and are copied; the brush is this target's.
        let brush = unsafe {
            self.kit
                .target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|stops| {
                    self.kit.target.CreateLinearGradientBrush(
                        &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                            startPoint: Point::new(bounds.left, bounds.top).vector(),
                            endPoint: Point::new(bounds.left, bounds.bottom).vector(),
                        },
                        None,
                        &stops,
                    )
                })
        };
        if let Some(brush) = self.keep(brush.step("CreateLinearGradientBrush")) {
            // SAFETY: as in `fill`.
            unsafe { self.kit.target.FillRectangle(&bounds, &brush) };
        }
    }

    /// A light around `centre`: `stops` from its middle (0) to `radius` (1), each a place and its colour. One blend for
    /// the whole of it: circles laid over each other round the little each adds, and the light changes its colour.
    pub fn light(&self, centre: Point, radius: f32, stops: &[(f32, Colour)]) {
        let stops: Vec<_> = stops
            .iter()
            .map(|(position, colour)| D2D1_GRADIENT_STOP {
                position: *position,
                color: colour.d2d(),
            })
            .collect();
        // SAFETY: as in `fade`: what is passed is this frame's and is copied, the brush is this target's.
        let brush = unsafe {
            self.kit
                .target
                .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .and_then(|stops| {
                    self.kit.target.CreateRadialGradientBrush(
                        &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                            center: centre.vector(),
                            gradientOriginOffset: Point::new(0., 0.).vector(),
                            radiusX: radius,
                            radiusY: radius,
                        },
                        None,
                        &stops,
                    )
                })
        };
        if let Some(brush) = self.keep(brush.step("CreateRadialGradientBrush")) {
            // SAFETY: as in `fill_circle`.
            unsafe {
                self.kit
                    .target
                    .FillEllipse(&ellipse(centre, radius), &brush)
            };
        }
    }

    /// `paragraph` with the top of its room at `at`.
    pub fn text(&self, paragraph: &Paragraph, at: Point, colour: Colour) {
        let at = self.snap(at);
        // SAFETY: a layout its paragraph owns and this target's brush.
        unsafe {
            let target = &self.kit.target;
            target.SetTextRenderingParams(self.kit.letters.of(paragraph.smooth()));
            target.DrawTextLayout(
                at.vector(),
                paragraph.layout(),
                self.brush(colour),
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            )
        };
    }

    /// `stamp` over the box `bounds` of whole pixels, its outer edge on the box's. Along a side as long as the stamp's
    /// own it is drawn as it is; a side too short for its corners is not drawn at all: whoever makes the stamp makes
    /// one that short for it.
    pub fn stamp(&self, stamp: &Stamp, bounds: Pixels) {
        let (left, right) = (stamp.across.0 as i32, stamp.across.1 as i32);
        let (top, bottom) = (stamp.down.0 as i32, stamp.down.1 as i32);
        let fits = |room: i32, own: u32, corners: i32| room == own as i32 || room >= corners;
        if !fits(bounds.w, stamp.width, left + right) || !fits(bounds.h, stamp.height, top + bottom)
        {
            return;
        }
        let Some(bitmap) = self.keep(self.kit.bitmap(stamp)) else {
            return;
        };
        let target = &self.kit.target;
        // SAFETY: rectangles of this frame and a bitmap of this target; the smoothing is put back before leaving.
        unsafe {
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            let (wide, high) = (stamp.width as i32, stamp.height as i32);
            let xs = [0, left, wide - right, wide];
            let ys = [0, top, high - bottom, high];
            let to_x = [0, left, bounds.w - right, bounds.w].map(|x| x + bounds.x);
            let to_y = [0, top, bounds.h - bottom, bounds.h].map(|y| y + bounds.y);
            for row in 0..3 {
                for column in 0..3 {
                    let to = Pixels::new(
                        to_x[column],
                        to_y[row],
                        to_x[column + 1] - to_x[column],
                        to_y[row + 1] - to_y[row],
                    );
                    if (stamp.hollow && (row, column) == (1, 1)) || to.w <= 0 || to.h <= 0 {
                        continue;
                    }
                    target.DrawBitmap(
                        &bitmap,
                        Some(&self.boxed(to)),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                        Some(&D2D_RECT_F {
                            left: xs[column] as f32,
                            top: ys[row] as f32,
                            right: xs[column + 1] as f32,
                            bottom: ys[row + 1] as f32,
                        }),
                    );
                }
            }
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    /// What `paint` draws, only inside `rect`, its edges on whole pixels.
    pub fn clipped<R>(&self, rect: Rect, paint: impl FnOnce(&Self) -> R) -> R {
        let bounds = self.boxed(self.pixels(rect));
        // SAFETY: popped below, after everything pushed inside it.
        unsafe {
            self.kit
                .target
                .PushAxisAlignedClip(&bounds, D2D1_ANTIALIAS_MODE_ALIASED)
        };
        // SAFETY: pops the clip pushed above.
        let _pop = Finally(|| unsafe { self.kit.target.PopAxisAlignedClip() });
        paint(self)
    }

    /// What `paint` draws, only inside `shape`, its edge smooth.
    pub fn within<R>(&self, shape: &Geometry, paint: impl FnOnce(&Self) -> R) -> R {
        self.layered(Some(shape), 1.0, paint)
    }

    /// What `paint` draws, all of it together at `opacity`.
    pub fn faded<R>(&self, opacity: f32, paint: impl FnOnce(&Self) -> R) -> R {
        self.layered(None, opacity, paint)
    }

    fn layered<R>(
        &self,
        shape: Option<&Geometry>,
        opacity: f32,
        paint: impl FnOnce(&Self) -> R,
    ) -> R {
        let mask: Option<ID2D1Geometry> = shape.map(|shape| shape.0.clone().into());
        let mut layer = D2D1_LAYER_PARAMETERS {
            contentBounds: D2D_RECT_F {
                left: f32::MIN,
                top: f32::MIN,
                right: f32::MAX,
                bottom: f32::MAX,
            },
            geometricMask: ManuallyDrop::new(mask),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity,
            opacityBrush: ManuallyDrop::new(None),
            layerOptions: D2D1_LAYER_OPTIONS_NONE,
        };
        // SAFETY: the structure is this frame's and is read during the call; Direct2D takes its own reference to the
        // mask, and ours is let go once, right after. The layer is popped below.
        unsafe {
            self.kit.target.PushLayer(&layer, None);
            ManuallyDrop::drop(&mut layer.geometricMask);
        }
        // SAFETY: pops the layer pushed above.
        let _pop = Finally(|| unsafe { self.kit.target.PopLayer() });
        paint(self)
    }

    /// What `paint` draws, moved by `by`, to the nearest whole pixel: what is on whole pixels stays there.
    pub fn moved<R>(&self, by: Point, paint: impl FnOnce(&Self) -> R) -> R {
        self.shifted(self.snap(by), paint)
    }

    /// What `paint` draws, moved by exactly `by`, which may be a part of a pixel: something on its way so slowly that whole
    /// pixels would be seen as steps.
    pub fn shifted<R>(&self, by: Point, paint: impl FnOnce(&Self) -> R) -> R {
        let before = self.offset.get();
        self.set_offset(Point::new(before.x + by.x, before.y + by.y));
        let _back = Finally(|| self.set_offset(before));
        paint(self)
    }

    fn set_offset(&self, offset: Point) {
        self.offset.set(offset);
        let matrix = Matrix3x2::translation(offset.x, offset.y);
        // SAFETY: one matrix of this frame.
        unsafe { self.kit.target.SetTransform(&matrix) };
    }
}

fn ellipse(centre: Point, radius: f32) -> D2D1_ELLIPSE {
    D2D1_ELLIPSE {
        point: centre.vector(),
        radiusX: radius,
        radiusY: radius,
    }
}

/// A picture in memory: what the pictures, the tests and the layered windows of the notification area draw on. No
/// graphics device is opened for it.
pub struct Bitmap {
    // First: it goes before `kit`, which may hold the last of the COM apartment it was made in.
    bitmap: IWICBitmap,
    kit: Kit,
    size: (u32, u32),
    ground: Ground,
}

impl Bitmap {
    /// A layered card is transparent around its edges, but its labels
    /// always stand on opaque pixels (SurfaceDrawn.OpaqueWords).
    pub fn opaque_labels(&mut self) {
        // SAFETY: this bitmap owns the target and no draw is in progress.
        unsafe {
            self.kit
                .target
                .SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE)
        }
    }

    /// `width` by `height` device pixels, each `1 / scale` DIPs.
    pub fn new(
        drawing: &Drawing,
        width: u32,
        height: u32,
        scale: f32,
        ground: Ground,
    ) -> Drawn<Bitmap> {
        let factories = &drawing.0;
        let (format, alpha) = match ground {
            Ground::Opaque => (&GUID_WICPixelFormat32bppBGR, D2D1_ALPHA_MODE_IGNORE),
            Ground::Clear => (
                &GUID_WICPixelFormat32bppPBGRA,
                D2D1_ALPHA_MODE_PREMULTIPLIED,
            ),
        };
        // SAFETY: a format GUID of Windows' own; the bitmap allocates its own memory.
        let bitmap = unsafe {
            factories
                .wic
                .CreateBitmap(width, height, format, WICBitmapCacheOnLoad)
        }
        .step("IWICImagingFactory.CreateBitmap")?;
        // SAFETY: the bitmap was just made in a format Direct2D draws to; the target keeps its own reference to it.
        let target = unsafe {
            factories.d2d.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: alpha,
                    },
                    dpiX: 96.0 * scale,
                    dpiY: 96.0 * scale,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                },
            )
        }
        .step("CreateWicBitmapRenderTarget")?;
        Ok(Bitmap {
            kit: Kit::new(drawing, target, scale, ground, TextSettings::Fixed)?,
            bitmap,
            size: (width, height),
            ground,
        })
    }

    pub fn draw<R>(&mut self, paint: impl FnOnce(&Painter<'_>) -> R) -> Drawn<R> {
        match self.kit.frame(paint)? {
            (_, Some(error)) => Err(error),
            (answer, None) => Ok(answer),
        }
    }

    /// Its size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// Its bytes: blue, green, red, alpha, premultiplied, rows from the top. An opaque ground's alpha is 255.
    pub fn pixels(&self) -> Drawn<Vec<u8>> {
        let (width, height) = self.size;
        let mut bytes = vec![0u8; width as usize * height as usize * 4];
        // SAFETY: the whole bitmap (a null rectangle) into a buffer of exactly its rows.
        unsafe {
            self.bitmap
                .CopyPixels(std::ptr::null(), width * 4, &mut bytes)
        }
        .step("CopyPixels")?;
        if self.ground == Ground::Opaque {
            bytes
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|pixel| pixel[3] = 255);
        }
        Ok(bytes)
    }

    /// Drops the shadows it keeps.
    pub fn forget(&self) {
        self.kit.forget();
    }

    /// How many shadows it keeps.
    pub fn stamps(&self) -> usize {
        self.kit.stamps()
    }
}

#[cfg(test)]
mod tests;
