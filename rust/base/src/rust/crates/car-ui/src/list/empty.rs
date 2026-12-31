//! DashboardPages.cs:450-460,654-663. Pending and History have a line on
//! the page above the list card. It must not announce an empty result while
//! the first snapshot is still outstanding.
use super::*;
use crate::{
    controls::{
        middle,
        words::{Margin, Words},
    },
    skeleton,
    theme::Role,
};
use car_platform::ui::text::Align;

pub struct Empty {
    words: Words,
    wait: skeleton::Wait,
    font: f32,
}
impl List {
    pub fn empty(&self, message: &str, loading: &str) -> Option<Empty> {
        let waiting = self.wait.waiting();
        (waiting || self.rows.is_empty()).then(|| Empty {
            words: Words::new(
                if waiting { loading } else { message },
                Role::Body,
                Align::Start,
                Margin::Kept,
            ),
            wait: self.wait.clone(),
            font: self.font_height,
        })
    }
}
impl Empty {
    fn bar(&self, r: Rect, flow: Flow, s: f32) -> Rect {
        let pad = exact(8., s);
        let width = exact(176., s).min((r.w - pad).max(0.));
        let line = (r.h - exact(10., s))
            .min((self.font * s).ceil() / s)
            .max(0.);
        let h = skeleton::height(self.font, s).min(line);
        flow.place(Rect::new(pad, middle(line, h, s), width, h), r.w)
            .moved(r.x, r.y)
    }
}
impl Widget for Empty {
    fn name(&self) -> &str {
        self.words.text()
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        let pad = exact(8., m.scale);
        let w = self.words.widths(m);
        Widths {
            least: w.least + pad,
            ideal: w.ideal + pad,
        }
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.words
            .extent(m, (width - exact(8., m.scale)).max(0.))
            .height
            + exact(10., m.scale)
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        let s = w.painter.scale();
        let pad = exact(8., s);
        if !self.wait.waiting() {
            let text = w
                .flow
                .place(Rect::new(pad, 0., (r.w - pad).max(0.), r.h), r.w)
                .moved(r.x, r.y);
            self.words
                .draw_down(w, text, w.skin.colour(Token::Secondary))
        }
        skeleton::bar(
            w,
            self.bar(r, w.flow, s),
            self.wait.window.unwrap_or(r),
            w.skin.colour(Token::Canvas),
            self.wait.strength(w.clock),
        );
    }
}
#[test]
fn empty_is_a_separate_line_on_the_canvas_and_never_promised_before_the_answer() {
    // Dashboard.cs:1191-1212, DashboardPages.cs:453,459.
    let clock = Clock::new(crate::clock::Motion::All);
    let mut l = List::new("Pending", vec![], 20., 16.);
    l.wait.begin(&clock);
    let line = l.empty("Empty", "Loading").unwrap();
    assert_eq!(line.name(), "Loading");
    let r = Rect::new(0., 0., 300., 26.);
    assert_eq!(
        line.bar(r, Flow::LeftToRight, 1.),
        Rect::new(8., 3., 176., 10.)
    );
    assert_eq!(line.bar(r, Flow::RightToLeft, 1.).x, 300. - 8. - 176.);
    l.wait.end(&clock);
    assert_eq!(l.empty("Empty", "Loading").unwrap().name(), "Empty");
    l.replace(
        Where {
            clock: &clock,
            flow: Flow::LeftToRight,
            scale: 1.,
            rect: r,
        },
        vec![Row::new("one", vec![])],
    );
    assert!(l.empty("Empty", "Loading").is_none());
}
