//! GateList. A column has a single spoken description, no selection or tab stop.
use super::model::Part;
use car_platform::ui::{Colour, Rect};
use car_ui::{
    access::{self, Said},
    controls::chip::Chip,
    layout::Measuring,
    paint::Skin,
    theme::{Corner, Role, Token},
    tree::{Change, Label, Paint, Widget},
};

pub(super) struct Gates {
    title: String,
    rows: Vec<Part>,
    description: String,
}
impl Gates {
    pub fn new(title: String) -> Self {
        Self {
            title,
            rows: vec![],
            description: String::new(),
        }
    }
    pub fn write(&mut self, rows: &[Part]) -> Option<Change> {
        if self.rows == rows {
            return None;
        }
        self.description = rows
            .iter()
            .map(|r| format!("{}: {}", r.label, r.word))
            .collect::<Vec<_>>()
            .join(", ");
        self.rows = rows.to_vec();
        Some(Change::Size)
    }
}
fn pitch(m: &Measuring<'_>) -> f32 {
    m.measure.font_height(Role::Body.style(m.text)) + (12. * m.scale).round_ties_even() / m.scale
}
impl Widget for Gates {
    fn name(&self) -> &str {
        &self.title
    }
    fn said(&self) -> Said<'_> {
        let mut a = Said::new(access::Role::List, &self.title);
        a.help = self.description.as_str().into();
        a
    }
    fn ink(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Ink))
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        self.rows.len() as f32 * pitch(m)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        let scale = p.painter.scale();
        let px = |x: f32| (x * scale).round_ties_even() / scale;
        let m = Measuring {
            measure: p.setter,
            scale,
            text: p.text,
        };
        let pitch = pitch(&m);
        let centre = |h: f32| (((pitch - h) * scale).round() / 2.).floor() / scale;
        for (i, row) in self.rows.iter().enumerate() {
            let y = r.y + i as f32 * pitch;
            if i > 0 {
                p.skin.fill(
                    p.painter,
                    Rect::new(r.x, y, r.w, 1. / scale),
                    Corner::Square,
                    p.skin.colour(Token::Line),
                )
            }
            let label = Label::new(&row.label, Role::Body, Token::Ink).one_line();
            let chip = Chip::new(&row.word, row.tone);
            let width = px(chip.widths(&m).ideal).min(r.w);
            let h = chip.height(&m, width);
            let at = |x, w, h| {
                p.flow
                    .place(Rect::new(x, centre(h), w, h), r.w)
                    .moved(r.x, y)
            };
            let face = at(r.w - width, width, h);
            chip.paint(p, face);
            let left = (r.w - width - px(8.)).max(0.);
            if left > 0. {
                label.paint(p, at(0., left, label.height(&m, left)))
            }
        }
    }
}
