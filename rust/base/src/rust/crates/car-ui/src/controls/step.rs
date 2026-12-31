//! The mark before a step (InstallerWindow.cs `StepMark`): a number in a disc, or how far the step has come.

use car_brand::checkbox::LAYOUT;
use car_brand::scale::SPACING;
use car_platform::ui::painter::Stroke;
use car_platform::ui::text::Align;
use car_platform::ui::{Outline, Piece, Point, Rect};

use super::{
    Access, Kind, Value,
    check::tick,
    curve, exact,
    words::{Margin, Words},
};
use crate::layout::{Measuring, Widths};
use crate::theme::{Role, Token};
use crate::tree::{Change, Paint, Widget};

/// How large the dot of the step that runs is, of the mark.
const DOT: f32 = 0.22;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// Its number, before anything runs.
    Number,
    Done,
    Now,
    Todo,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    name: String,
    number: Words,
    stage: Stage,
}

fn size(key: &str) -> f32 {
    LAYOUT.at(key).f() as f32
}

impl Step {
    /// `name` says the step and how far it has come, for someone who does not see the mark.
    pub fn new(name: impl Into<String>, number: impl Into<String>, stage: Stage) -> Step {
        Step {
            name: name.into(),
            number: Words::new(number, Role::Body, Align::Centre, Margin::None),
            stage,
        }
    }

    pub fn set(&mut self, name: &str, stage: Stage) -> Option<Change> {
        if self.stage == stage && self.name == name {
            return None;
        }
        name.clone_into(&mut self.name);
        // A number's disc has another size than the marks.
        let grows = (self.stage == Stage::Number) != (stage == Stage::Number);
        self.stage = stage;
        Some(if grows { Change::Size } else { Change::Look })
    }

    pub fn access(&self) -> Access<'_> {
        Access::shown(Kind::Text, &self.name, Value::None)
    }

    fn side(&self, with: &Measuring<'_>) -> f32 {
        if self.stage != Stage::Number {
            return exact(size("check_size"), with.scale);
        }
        let space = |key| exact(SPACING.at(key).f() as f32, with.scale);
        let line = self.number.extent(with, f32::INFINITY).height;
        let line = (line * with.scale - 1e-3).ceil() / with.scale;
        space("xl").max(line + space("s"))
    }
}

impl Widget for Step {
    fn name(&self) -> &str {
        &self.name
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let side = self.side(with);
        Widths {
            least: side,
            ideal: side,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        self.side(with)
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let painter = with.painter;
        let colour = |token| with.skin.colour(token);
        let side = rect.w.min(rect.h);
        let centre = rect.centre();
        let stroke = size("check_stroke");
        let disc = |token| painter.fill_circle(centre, side / 2.0, colour(token));
        let ring = |token| {
            painter.stroke_circle(centre, (side - stroke) / 2.0, colour(token), stroke);
        };
        match self.stage {
            Stage::Number => {
                disc(Token::AccentSoft);
                self.number.draw(with, rect, colour(Token::Accent));
            }
            Stage::Done => {
                disc(Token::Accent);
                let whole = side / size("check_size");
                let corner = Point::new(centre.x - side / 2.0, centre.y - side / 2.0);
                let line: Vec<Point> = tick(Point::new(0.0, 0.0), 1.0)
                    .iter()
                    .map(|at| Point::new(corner.x + at.x * whole, corner.y + at.y * whole))
                    .collect();
                let outline = Outline {
                    start: line[0],
                    pieces: line[1..].iter().map(|to| Piece::Line(*to)).collect(),
                    closed: false,
                };
                if let Some(shape) = curve(with, &outline) {
                    painter.stroke_shape(&shape, colour(Token::OnAccent), Stroke::plain(stroke));
                }
            }
            Stage::Now => {
                ring(Token::Accent);
                painter.fill_circle(centre, side * DOT, colour(Token::Accent));
            }
            Stage::Todo => ring(Token::Line),
        }
    }
}
