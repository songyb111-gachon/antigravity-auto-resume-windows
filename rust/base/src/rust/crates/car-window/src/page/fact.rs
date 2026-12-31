//! A label with a W1 placeholder. One Wait per group, one sweep across the page.
use super::{Label, Wait};
use car_platform::ui::{Colour, Rect};
use car_ui::{
    layout::{Flow, Measuring, Widths},
    paint::Skin,
    skeleton,
    tree::{Paint, Widget},
};
use std::{cell::RefCell, rc::Rc};
pub struct Fact {
    pub label: Label,
    pub wait: Rc<RefCell<Wait>>,
    pub width: f32,
}
impl Widget for Fact {
    fn name(&self) -> &str {
        self.label.name()
    }
    fn ink(&self, skin: &Skin) -> Option<Colour> {
        self.label.ink(skin)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        if self.wait.borrow().waiting() {
            Widths {
                least: 0.,
                ideal: self.width,
            }
        } else {
            self.label.widths(m)
        }
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.label.height(m, width)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        let w = self.wait.borrow();
        let strength = w.strength(p.clock);
        if !w.waiting() {
            self.label.paint(p, r)
        }
        if strength > 0. {
            let h = skeleton::height(r.h, p.painter.scale());
            let width = r.w.min(self.width);
            let x = if p.flow == Flow::RightToLeft {
                r.end_x() - width
            } else {
                r.x
            };
            skeleton::bar(
                p,
                Rect {
                    x,
                    y: r.y + (r.h - h) / 2.,
                    w: width,
                    h,
                },
                w.window.unwrap_or(r),
                p.skin.colour(car_ui::theme::Token::Canvas),
                strength,
            )
        }
    }
}

// tests/test_gui_skeleton.py: SkeletonProbeTests.
#[test]
fn a_value_is_as_wide_as_its_bar_while_it_waits_and_as_its_words_after() {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        clock::{Clock, Motion},
        theme::{Role, Token},
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        scale: 1.,
        text: Default::default(),
    };
    let clock = Clock::new(Motion::All);
    let words = || Label::new("On", Role::Body, Token::Ink);
    let fact = Fact {
        label: words(),
        wait: Default::default(),
        width: 120.,
    };
    fact.wait.borrow_mut().owner(&clock, true);
    fact.wait.borrow_mut().begin(&clock);
    let (waiting, height) = (fact.widths(&m), fact.height(&m, 120.));
    assert_eq!((waiting.least, waiting.ideal), (0., 120.));
    fact.wait.borrow_mut().end(&clock);
    let own = words().widths(&m);
    let after = fact.widths(&m);
    assert_eq!((after.least, after.ideal), (own.least, own.ideal));
    assert!(after.ideal < 120. && fact.height(&m, 120.) == height);
}
