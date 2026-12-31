//! Shared backing store for drop lists, menus and tips. Never shows a
//! window itself. A host may reuse the picture for every frame of a fade.
use car_platform::ui::{
    Colour, Drawing, Drawn, Pixels, Point,
    edge::layer::Picture,
    frame::{Bounds, Edges, Sizes},
    painter::{Bitmap, Ground, Painter},
    window::{Kind, Plan, Receiver, Window},
};
use std::{cell::RefCell, rc::Rc};

/// Create hidden. Use through for a tip. The host supplies the owner and
/// keeps the receiver alive until the last frame.
pub fn layer<R: Receiver + 'static>(
    owner: Option<&Window>,
    receiver: &Rc<RefCell<R>>,
    at: Pixels,
    through: bool,
) -> Drawn<Window> {
    Window::new(
        Plan {
            kind: Kind::Picture { owner, through },
            at,
            title: "",
            sizes: Sizes::new((0., 0.), (0., 0.)),
            framed: None,
        },
        receiver,
    )
}
pub struct Layer {
    pub window: Window,
    hits: car_platform::ui::popup::Hits,
    closing: std::cell::Cell<bool>,
    card: Pixels,
    reach: Edges,
    scale: f32,
    image: Bitmap,
    picture: Picture,
}
impl Layer {
    pub fn new(
        window: Window,
        drawing: &Drawing,
        card: Pixels,
        reach: Edges,
        scale: f32,
    ) -> Drawn<Self> {
        let size = card.outside(reach);
        let picture = Picture::new((size.w, size.h))?;
        let image = Bitmap::new(drawing, size.w as u32, size.h as u32, scale, Ground::Clear)?;
        Ok(Self {
            hits: car_platform::ui::popup::Hits::attach(&window),
            closing: Default::default(),
            window,
            card,
            reach,
            scale,
            image,
            picture,
        })
    }
    /// The same window receives a new card and shadows on DPI change.
    pub fn arrange(
        &mut self,
        drawing: &Drawing,
        card: Pixels,
        reach: Edges,
        scale: f32,
    ) -> Drawn<()> {
        let size = card.outside(reach);
        if self.picture.size() != (size.w, size.h) || scale != self.scale {
            let picture = Picture::new((size.w, size.h))?;
            let image = Bitmap::new(drawing, size.w as u32, size.h as u32, scale, Ground::Clear)?;
            self.picture = picture;
            self.image = image;
        }
        (self.card, self.reach, self.scale) = (card, reach, scale);
        Ok(())
    }
    /// Draw in card coordinates, with the shadow outside the card.
    pub fn draw(&mut self, paint: impl FnOnce(&Painter<'_>)) -> Drawn<()> {
        let origin = Point::new(
            self.reach.left as f32 / self.scale,
            self.reach.top as f32 / self.scale,
        );
        self.image.draw(|p| {
            p.clear(Colour::default());
            p.moved(origin, paint)
        })?;
        self.picture.bytes().copy_from_slice(&self.image.pixels()?);
        Ok(())
    }
    /// Before the first exit frame, and again with false before reusing the layer.
    pub fn closing(&self, closing: bool) {
        self.closing.set(closing);
        if closing {
            self.hits.card(None)
        }
    }
    /// Call with Combo::frame, Menu::frame or (Tip::alpha, 0) before
    /// Show::Beside and on each beat, until the closing alpha reaches zero.
    pub fn lay(&self, (alpha, rise): (u8, i32)) -> Drawn<()> {
        self.hits.card((!self.closing.get()).then_some(Pixels {
            y: self.card.y + rise,
            ..self.card
        }));
        let outer = self.card.outside(self.reach);
        self.window
            .lay(&self.picture, (outer.x, outer.y + rise), alpha)
    }
}
