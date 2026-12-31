//! A tree as it is drawn at its clock's moment, for the tests that look at what a person sees.
use car_platform::ui::{
    Drawing, Rect,
    painter::{Bitmap, Ground},
    text::Typesetter,
};
use car_ui::{
    clock::Clock,
    paint::Skin,
    theme::{TextSize, Token},
    tree::{Paint, Room, Tree},
};

pub(crate) struct Drawn {
    wide: usize,
    pixels: Vec<u8>,
}
impl Drawn {
    pub fn of(
        tree: &mut Tree,
        skin: &Skin,
        setter: &Typesetter,
        clock: &Clock,
        room: Room,
    ) -> Self {
        let drawing = Drawing::new().unwrap();
        let (w, h, scale) = (room.width as u32, room.height as u32, room.scale);
        // A bitmap of another device than the skin's: what the skin keeps for its own is made again here.
        let skin = Skin::new(&drawing, skin.theme().clone());
        let mut bitmap = Bitmap::new(&drawing, w, h, scale, Ground::Opaque).unwrap();
        tree.settle(clock);
        tree.take_dirty();
        bitmap
            .draw(|painter| {
                let ground = skin.colour(Token::Canvas);
                painter.clear(ground);
                let with = Paint {
                    painter,
                    skin: &skin,
                    setter,
                    clock,
                    flow: room.flow,
                    text: TextSize::default(),
                    ground,
                };
                let whole = Rect::new(
                    0.,
                    0.,
                    room.width as f32 / scale,
                    room.height as f32 / scale,
                );
                tree.paint(&with, whole)
            })
            .unwrap();
        Self {
            wide: room.width as usize,
            pixels: bitmap.pixels().unwrap(),
        }
    }
    /// Blue, green, red.
    pub fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let i = (y as usize * self.wide + x as usize) * 4;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2]]
    }
    /// Every pixel that is another in `other`.
    pub fn changed(&self, other: &Self) -> Vec<(i32, i32)> {
        let pairs = self.pixels.chunks(4).zip(other.pixels.chunks(4));
        pairs
            .enumerate()
            .filter(|(_, (a, b))| a[..3] != b[..3])
            .map(|(i, _)| ((i % self.wide) as i32, (i / self.wide) as i32))
            .collect()
    }
}
