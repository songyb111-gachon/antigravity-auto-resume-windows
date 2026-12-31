use super::*;
use crate::{
    controls::{curve, middle, switch::sides},
    paint::{Body, shape},
    theme::{Corner, Recipe, mix},
};

#[derive(Clone, Copy, Debug)]
pub enum Context {
    Double(Point),
    Right(Point),
    Menu,
    ShiftF10,
}
impl List {
    pub fn secondary_down(&mut self, at: Where<'_>, p: Point) -> Option<Event> {
        let i = self.view(at).hit(self, p).0?;
        self.choose(at, i)
    }
    pub fn context(&mut self, at: Where<'_>, command: Context) -> Option<Event> {
        self.menu = None;
        if self.wait.waiting() || !self.touch.is_ready() {
            return None;
        }
        let i = match command {
            Context::Menu | Context::ShiftF10 => self.selected?,
            Context::Double(p) | Context::Right(p) => {
                let v = self.view(at);
                let i = v.hit(self, p).0?;
                if matches!(command, Context::Double(_))
                    && v.heads
                        .iter()
                        .zip(&self.columns)
                        .any(|(r, c)| c.switch && p.x >= r.x && p.x < r.end_x())
                {
                    return None;
                }
                self.choose(at, i);
                i
            }
        };
        let key = self.rows[i].key.clone();
        self.menu = Some(key.clone());
        Some(Event::Menu(key))
    }
    /// The row a double click at `p` opens, chosen as it is.
    pub fn double(&mut self, at: Where<'_>, p: Point) -> Option<String> {
        let hit = self.context(at, Context::Double(p));
        self.menu = None;
        match hit {
            Some(Event::Menu(key)) => Some(key),
            _ => None,
        }
    }
    pub fn menu_target(&self) -> Option<&Row> {
        self.rows.get(*self.index.get(self.menu.as_ref()?)?)
    }
    pub fn dismiss_menu(&mut self) {
        self.menu = None
    }
    pub(super) fn warmth(&self, clock: &Clock, i: usize) -> f32 {
        if self.warm == Some(i) {
            self.fade.value(clock)
        } else if self.departed == Some(i) {
            1. - self.fade.value(clock)
        } else {
            0.
        }
    }
}
// Dashboard.cs:3701-3718. The list owns a single hover transition shared by
// two cells. Each record owns only its press, live state and confirmed travel.
pub(super) struct Face {
    pub press: Touch,
    pub turn: Glide<f32>,
}
impl Face {
    pub fn new(on: bool) -> Self {
        Self {
            press: Touch::new(Keys::Space),
            turn: Glide::at(f32::from(on)),
        }
    }
    pub fn paint(&self, w: &Paint<'_, '_>, hot: f32, cell: Rect) {
        let s = w.painter.scale();
        let size = |key| car_brand::checkbox::LAYOUT.at(key).f() as f32;
        let width = exact(size("switch_width"), s);
        let height = exact(size("switch_height"), s);
        let track = w
            .flow
            .place(
                Rect::new(0., middle(cell.h, height, s), width, height),
                cell.w,
            )
            .moved(cell.x, cell.y);
        let look = self.press.looks(w.clock);
        let [off, on] = sides(w.skin.theme(), w.ground, hot.into(), look.live);
        let turn = self.turn.value(w.clock);
        if turn < 1. {
            w.skin.body(
                w.painter,
                track,
                Body {
                    corner: Corner::Round,
                    fill: off.fill,
                    edge: off.edge,
                    depth: (look.live >= 1.).then_some(Recipe::Inset),
                },
            )
        }
        if turn > 0. {
            w.skin.body(
                w.painter,
                track,
                Body {
                    corner: Corner::Round,
                    fill: on.fill.at(turn.into()),
                    edge: on.edge.at(turn.into()),
                    depth: None,
                },
            )
        }
        let h = size("knob");
        let wider = h * 0.25 * look.down as f32;
        let x = size("knob_inset") + (size("knob_travel") - wider) * turn;
        let knob = w
            .flow
            .place(Rect::new(x, (height - h) / 2., h + wider, h), width)
            .moved(track.x, track.y);
        let ink = mix(off.knob, on.knob, turn.into());
        if wider == 0. {
            w.painter
                .fill_circle(Point::new(knob.x + h / 2., knob.y + h / 2.), h / 2., ink)
        } else if let Some(pill) = curve(w, &shape::outline(knob, h / 2., 0.)) {
            w.painter.fill_shape(&pill, ink)
        }
    }
}
