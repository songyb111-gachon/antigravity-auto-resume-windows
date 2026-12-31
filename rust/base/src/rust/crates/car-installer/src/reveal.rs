//! Keep the log's editor (including a selection or a scrolled position)
//! through step changes. Only the pixels of a leaving log remain, in its
//! own place. It stops taking input immediately.
use crate::log::Log as Editor;
use crate::{view::View, window::Action};
use car_platform::ui::Rect;
use car_ui::{
    clock::{Clock, Glide, TRANSITION},
    edit::{Field, Kind},
    theme::Token,
    tree::{Change, Paint, Widget},
};

pub(crate) struct Reveal {
    amount: Glide<f32>,
    leaving: Option<(Editor, Rect)>,
}
impl Reveal {
    pub fn new(v: &View) -> Self {
        Self {
            amount: Glide::at(if v.node(Action::Log).is_some() {
                1.
            } else {
                0.
            }),
            leaving: None,
        }
    }
    pub fn refit(&mut self, c: &Clock, old: &mut View, next: &mut View) {
        if old.page != next.page || old.room.scale != next.room.scale {
            *self = Self::new(next);
            return;
        }
        let shown = next.node(Action::Log);
        if let Some(id) = old.node(Action::Log) {
            let at = old.tree.rect(id);
            old.tree.change::<Editor>(id, |e| {
                if let Some(dest) = shown {
                    next.tree.change::<Editor>(dest, |fresh| {
                        std::mem::swap(e, fresh);
                        Some(Change::Look)
                    });
                } else {
                    let editor = std::mem::replace(e, Editor::new(Field::new(Kind::Log, "")));
                    self.leaving = Some((editor, at))
                }
                None
            });
        }
        if shown.is_some() {
            self.leaving = None
        }
        self.amount
            .go(c, if shown.is_some() { 1. } else { 0. }, TRANSITION);
    }
    pub fn paint(&self, v: &mut View, p: &Paint<'_, '_>) {
        let opacity = self.amount.value(p.clock);
        let at = if let Some((e, r)) = &self.leaving {
            if opacity <= 0. {
                return;
            }
            e.paint(p, *r);
            *r
        } else if let Some(id) = v.node(Action::Log) {
            if opacity >= 1. {
                return;
            }
            v.tree.rect(id)
        } else {
            return;
        };
        p.painter
            .fill(at, p.skin.colour(Token::Card).at(f64::from(1. - opacity)));
        v.tree.mark_area(at);
    }
    pub fn settle(&mut self, c: &Clock) {
        if !self.amount.moves(c) {
            self.leaving = None
        }
    }
}

#[cfg(test)]
mod tests {
    //! tests/test_gui_v0623_round_two.py: RevealTests, the installer's log.
    use super::*;
    use crate::{
        flow::{Facts, Flow},
        view::Layout,
        window::Window,
        words::Words,
    };
    use car_platform::ui::{
        Drawing,
        painter::{Bitmap, Ground},
        text::{Reading, Typesetter},
    };
    use car_ui::{
        clock::Motion,
        layout::Measuring,
        paint::Skin,
        theme::{Appearance, Design, TextSize, Theme},
    };
    use std::time::Duration;

    struct Stage {
        skin: Skin,
        drawing: Drawing,
        setter: Typesetter,
        clock: Clock,
        window: Window,
        view: View,
        reveal: Reveal,
    }
    fn build(window: &Window, setter: &Typesetter, skin: &Skin) -> View {
        Layout {
            measure: Measuring {
                measure: setter,
                text: TextSize::default(),
                scale: 1.,
            },
            flow: car_ui::layout::Flow::LeftToRight,
            theme: skin.theme(),
            work_height: 0,
            commands: ["Minimise", "Maximise", "Close"].map(str::to_owned),
        }
        .build(window)
    }
    impl Stage {
        /// The last step, with its log on the screen.
        fn new(motion: Motion) -> Self {
            let drawing = Drawing::new().unwrap();
            let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
            let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
            let clock = Clock::new(motion);
            let facts = Facts {
                version: "0.6.29".into(),
                ..Facts::default()
            };
            let mut window = Window::new(Flow::update(facts, false), Words::new("en"));
            window.shown(&clock);
            window.hear(&clock, "A line of the log");
            window.ended(&clock, 0, true);
            window.log_shown = true;
            let view = build(&window, &setter, &skin);
            let reveal = Reveal::new(&view);
            Self {
                skin,
                drawing,
                setter,
                clock,
                window,
                view,
                reveal,
            }
        }
        fn log(&mut self, shown: bool) {
            self.window.log_shown = shown;
            self.refresh()
        }
        fn refresh(&mut self) {
            let mut next = build(&self.window, &self.setter, &self.skin);
            self.reveal.refit(&self.clock, &mut self.view, &mut next);
            self.view = next;
        }
        /// The middle row of what shows at `at`, and whether it is still on its way.
        fn frame(&mut self, ms: u64, at: Rect) -> (Vec<u8>, bool) {
            self.clock.tick(Duration::from_millis(ms));
            self.view.tree.settle(&self.clock);
            let room = self.view.room;
            let (w, h) = (room.width as u32, room.height as u32);
            let mut bitmap = Bitmap::new(&self.drawing, w, h, 1., Ground::Opaque).unwrap();
            let Self {
                skin,
                setter,
                clock,
                view,
                reveal,
                ..
            } = self;
            bitmap
                .draw(|painter| {
                    let ground = skin.colour(Token::Canvas);
                    painter.clear(ground);
                    let paint = Paint {
                        painter,
                        skin,
                        setter,
                        clock,
                        flow: car_ui::layout::Flow::LeftToRight,
                        text: TextSize::default(),
                        ground,
                    };
                    view.tree
                        .paint(&paint, Rect::new(0., 0., w as f32, h as f32));
                    reveal.paint(view, &paint)
                })
                .unwrap();
            reveal.settle(clock);
            let y = at.centre().y as usize;
            let row = &bitmap.pixels().unwrap()[y * w as usize * 4..][..w as usize * 4];
            let part = row[at.x as usize * 4..at.end_x() as usize * 4].to_vec();
            // The light above it breathes for ever: this is the log's own.
            (part, self.reveal.amount.moves(&self.clock))
        }
    }
    const HALF: u64 = TRANSITION.as_millis() as u64 / 2;

    #[test]
    fn the_log_leaves_at_once_and_its_picture_fades_and_comes_back_the_same_way() {
        let mut s = Stage::new(Motion::All);
        let id = s.view.node(Action::Log).unwrap();
        let at = s.view.tree.rect(id);
        let (there, moves) = s.frame(0, at);
        assert!(!moves);
        s.log(false);
        // Nothing takes the pointer there any more, and its picture is still whole.
        assert!(s.view.node(Action::Log).is_none());
        let (first, moves) = s.frame(0, at);
        assert!(moves && first == there);
        let (half, _) = s.frame(HALF, at);
        let (gone, moves) = s.frame(HALF * 2 + 1, at);
        assert!(!moves && half != there && half != gone && gone != there);
        assert!(s.reveal.leaving.is_none(), "nothing of it is kept");
        s.log(true);
        assert!(s.view.node(Action::Log).is_some());
        let since = HALF * 2 + 1;
        let (first, moves) = s.frame(since, at);
        assert!(moves && first == gone);
        assert!(s.frame(since + HALF, at).0 != gone);
        assert_eq!(s.frame(since + HALF * 2 + 1, at), (there, false));
    }

    #[test]
    fn with_motion_reduced_the_log_is_simply_gone_and_simply_there() {
        let mut s = Stage::new(Motion::Nothing);
        let id = s.view.node(Action::Log).unwrap();
        let at = s.view.tree.rect(id);
        let (there, _) = s.frame(0, at);
        s.log(false);
        let (gone, moves) = s.frame(0, at);
        assert!(gone != there && !moves);
        assert_eq!(s.frame(1000, at), (gone, false));
        s.log(true);
        assert_eq!(s.frame(1000, at), (there, false));
    }

    #[test]
    fn a_step_is_one_finished_frame() {
        let mut s = Stage::new(Motion::All);
        // Back to the step before, whose log is its own, and on to a step that has none.
        for page in [
            crate::Page::Progress,
            crate::Page::Finish,
            crate::Page::Welcome,
        ] {
            s.window.page = page;
            s.refresh();
            assert!(!s.reveal.amount.moves(&s.clock) && s.reveal.leaving.is_none());
            let shown = s.view.node(Action::Log).is_some();
            assert_eq!(shown, page != crate::Page::Welcome);
            assert_eq!(s.reveal.amount.value(&s.clock), if shown { 1. } else { 0. });
        }
    }
}
