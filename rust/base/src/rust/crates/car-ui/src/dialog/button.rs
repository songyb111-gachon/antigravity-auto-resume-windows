use super::*;
use crate::layout::Widths;
use car_brand::checkbox::LAYOUT;
use car_platform::ui::Point;
use controls::{Ability, Access, Control, Input, Paints, Reply, Touch, Where};

/// SoftFields.cs 138-149. The surface and input are W1b's, with a single
/// ellipsised line and the optional keyboard cue in the whole face.
pub struct AnswerButton {
    face: Button,
    words: Words,
    cue: Option<std::ops::Range<usize>>,
    pub(super) show: bool,
    pub(crate) affirmative: bool,
}
impl AnswerButton {
    pub(super) fn new(raw: &str, weight: Weight, affirmative: bool) -> (Self, Option<char>) {
        let (name, key) = car_platform::ui::window::modal::button_word(raw);
        let mut it = raw.chars();
        let mut pos = 0;
        let mut cue = None;
        while let Some(c) = it.next() {
            if c == '&' {
                let Some(next) = it.next() else { break };
                if next != '&' {
                    cue = Some(pos..pos + next.len_utf16());
                    break;
                }
            }
            pos += c.len_utf16();
        }
        (
            Self {
                face: Button::new("", weight),
                words: Words::new(name, Role::Button, Align::Centre, Margin::Kept),
                cue,
                show: false,
                affirmative,
            },
            key,
        )
    }
}
impl Widget for AnswerButton {
    fn name(&self) -> &str {
        self.words.text()
    }
    fn said(&self) -> Said<'_> {
        let mut s = Said::new(Aria::Button, self.name());
        s.press = Some(access::Press);
        if self.touch().is_ready() {
            s.focus = access::Focus::Can
        } else {
            s.ready = access::Ready::No
        }
        s
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        let px = |v| controls::exact(v * m.text.factor(), m.scale);
        let across =
            2. * px(LAYOUT.at("button_pad").list()[1].f() as f32) + controls::OWN / m.scale;
        let least = px(controls::button::LEAST_WIDTH);
        Widths {
            least,
            ideal: least.max(self.words.line(m, Role::Button).width + across),
        }
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        controls::exact(
            LAYOUT.at("button_height").f() as f32 * m.text.factor(),
            m.scale,
        )
        .max(self.words.line(m, Role::Button).height)
    }
    fn overhang(&self) -> f32 {
        self.face.overhang()
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.face.paint(p, r);
        let colour = Paints::between(
            self.face.paints(p.skin.theme()),
            self.touch().looks(p.clock),
        )
        .ink;
        self.words.draw_line(p, r, Role::Button, colour);
        if !self.show {
            return;
        }
        let Some(range) = self.cue.clone() else {
            return;
        };
        let style = Role::Button.style(p.text);
        let Ok(line) = p.setter.paragraph(self.name(), &Setting::line(style)) else {
            return;
        };
        let scale = p.painter.scale();
        let (a, b) = self.words.margins(line.extent().height, scale);
        let setting = Setting {
            style,
            room: (r.w - a - b).max(0.),
            align: Align::Centre,
            fit: Fit::Ellipsis,
        };
        if let Ok(layout) = p.setter.paragraph(self.name(), &setting)
            && let Ok(boxes) = layout.boxes(range)
        {
            let origin = Point::new(
                r.x + if p.flow == Flow::RightToLeft { b } else { a },
                r.y + (r.h - layout.extent().height) / 2.,
            );
            for rect in boxes {
                if rect.w > 0. && rect.end_x() <= setting.room {
                    p.painter.fill(
                        Rect::new(
                            origin.x + rect.x,
                            origin.y + rect.end_y() - 1. / scale,
                            rect.w,
                            1. / scale,
                        ),
                        colour,
                    );
                }
            }
        }
    }
}
impl Control for AnswerButton {
    type Event = controls::button::Pressed;
    fn touch(&self) -> &Touch {
        self.face.touch()
    }
    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Self::Event> {
        self.face.handle(at, input)
    }
    fn access(&self) -> Access<'_> {
        let mut a = self.face.access();
        a.name = self.name();
        a
    }
    fn set_ability(&mut self, c: &Clock, a: Ability) -> Option<Change> {
        self.face.set_ability(c, a)
    }
}
