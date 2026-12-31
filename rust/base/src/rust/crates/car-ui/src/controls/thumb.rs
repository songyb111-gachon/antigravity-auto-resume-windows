//! A small picture in the well every value stands in (AdvancedEditor.cs `SoftThumb`): in its middle, cut to the well's
//! corners. Without one - not made yet, or none Windows can draw - it is the well alone. Nothing is pressed here: what
//! takes the picture away is a button beside it, which says the same name.

use std::rc::Rc;

use car_platform::ui::painter::Stamp;
use car_platform::ui::{Pixels, Rect, to_pixels};

use super::exact;
use crate::access::{Role, Said};
use crate::layout::{Measuring, Widths};
use crate::theme::Corner;
use crate::tree::{Change, Paint, Widget};

/// How wide and high it is.
pub const SIDE: f32 = 64.0;

pub struct Thumb {
    name: String,
    picture: Option<Rc<Stamp>>,
}

impl Thumb {
    pub fn new(name: impl Into<String>) -> Thumb {
        Thumb {
            name: name.into(),
            picture: None,
        }
    }

    /// How many pixels square its picture may be.
    pub fn pixels(scale: f32) -> u32 {
        to_pixels(SIDE, scale).max(1) as u32
    }

    pub fn show(&mut self, picture: Option<&Rc<Stamp>>) -> Option<Change> {
        let same = match (&self.picture, picture) {
            (Some(old), Some(new)) => Rc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        };
        if same {
            return None;
        }
        self.picture = picture.cloned();
        Some(Change::Look)
    }

    pub fn has_picture(&self) -> bool {
        self.picture.is_some()
    }
}

impl Widget for Thumb {
    fn name(&self) -> &str {
        &self.name
    }

    fn said(&self) -> Said<'_> {
        Said::new(Role::Image, &self.name)
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let side = exact(SIDE, with.scale);
        Widths {
            least: side,
            ideal: side,
        }
    }

    fn height(&self, with: &Measuring<'_>, _: f32) -> f32 {
        exact(SIDE, with.scale)
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.skin.well(with.painter, rect, Corner::Control, false);
        let Some(picture) = &self.picture else { return };
        let room = with.painter.pixels(rect);
        let (wide, high) = picture.size();
        let (wide, high) = (wide as i32, high as i32);
        with.skin
            .in_well(with.painter, rect, Corner::Control, |painter| {
                let at = Pixels::new((room.w - wide) / 2, (room.h - high) / 2, wide, high);
                painter.stamp(picture, at);
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        clock::{Clock, Motion},
        layout::Flow,
        paint::Skin,
        theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    };
    use car_platform::ui::{
        Colour, Drawing,
        painter::{Bitmap, Ground},
        text::{Reading, Typesetter},
    };

    /// In every look: the picture in the middle, the well round it, and none of it past the well's corners.
    #[test]
    fn a_picture_stands_in_its_well() {
        let drawing = Drawing::new().unwrap();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let clock = Clock::new(Motion::Nothing);
        let white = Colour::rgb(255, 255, 255);
        let black = Colour::rgb(0, 0, 0);
        let contrast = Appearance::Contrast(SystemColours {
            window: black,
            window_text: white,
            window_frame: white,
            control: black,
            grey_text: white,
            highlight: white,
            highlight_text: black,
        });
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark, contrast] {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                for scale in [1f32, 1.25, 1.5, 1.75, 2., 3.] {
                    let side = Thumb::pixels(scale);
                    let pixel = [1u8, 200, 2, 255];
                    let made = |wide: u32, high: u32| {
                        let bytes = pixel.repeat((wide * high) as usize);
                        Some(Rc::new(
                            Stamp::new(wide, high, bytes, (0, 0), (0, 0)).unwrap(),
                        ))
                    };
                    let draw = |picture: Option<Rc<Stamp>>, flow| {
                        let mut thumb = Thumb::new("Picture 1");
                        assert_eq!(thumb.show(picture.as_ref()).is_some(), picture.is_some());
                        assert_eq!(thumb.show(picture.as_ref()), None);
                        let mut to =
                            Bitmap::new(&drawing, side, side, scale, Ground::Opaque).unwrap();
                        to.draw(|painter| {
                            let ground = skin.colour(Token::Card);
                            painter.clear(ground);
                            let paint = Paint {
                                painter,
                                skin: &skin,
                                setter: &setter,
                                clock: &clock,
                                flow,
                                text: TextSize::default(),
                                ground,
                            };
                            let length = side as f32 / scale;
                            thumb.paint(&paint, Rect::new(0., 0., length, length));
                        })
                        .unwrap();
                        to.pixels().unwrap()
                    };
                    let at = |bytes: &[u8], x: u32, y: u32| {
                        let start = ((y * side + x) * 4) as usize;
                        <[u8; 4]>::try_from(&bytes[start..start + 4]).unwrap()
                    };
                    let bare = draw(None, Flow::LeftToRight);
                    let full = draw(made(side, side), Flow::LeftToRight);
                    let middle = side / 2;
                    assert_eq!(at(&full, middle, middle), pixel);
                    assert_ne!(at(&bare, middle, middle), pixel);
                    // The line round it is the well's own, all the way.
                    for (x, y) in [(0, 0), (0, middle), (middle, 0), (side - 1, middle)] {
                        assert_eq!(at(&full, x, y), at(&bare, x, y), "{scale} {x} {y}");
                    }
                    let wide = draw(made(side, side / 4), Flow::LeftToRight);
                    assert_eq!(at(&wide, middle, middle), pixel);
                    assert_eq!(at(&wide, middle, side / 8), at(&bare, middle, side / 8));
                    assert_eq!(wide, draw(made(side, side / 4), Flow::RightToLeft));
                }
            }
        }
    }
}
