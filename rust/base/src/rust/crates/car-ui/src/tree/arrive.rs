//! SoftReveal.EnterSoon, for every card and note of both editions: one that comes into view in a page already on the screen
//! fades in over its ground. It is laid out at once, nothing moves for it, and its lift is there from the first frame. One
//! built with its page is simply there, and so is every one where nothing may move.
use super::*;
use crate::clock::{Glide, TRANSITION};

pub(super) enum Reveal {
    /// Shown, and not drawn since: the fade's time begins with its first frame.
    Due,
    On(Glide<f32>),
}

impl Tree {
    /// A card or a note that was put in a page already on the screen, where `show` had nothing to show again.
    pub fn arrive(&mut self, id: NodeId) {
        let mut holder = self.holder(id);
        while let Some(held) = holder.and_then(|id| self.node(id)) {
            if held.hidden {
                return;
            }
            holder = held.parent;
        }
        if self.frames > 0
            && let Some(node) = self.node_mut(id)
        {
            node.reveal = Some(Reveal::Due);
        }
    }

    /// What `show` has just shown or hidden.
    pub(super) fn shown(&mut self, id: NodeId) {
        let frames = self.frames;
        let Some(node) = self.node_mut(id) else {
            return;
        };
        node.reveal = None;
        if !node.hidden && node.born < frames && node.widget.as_ref().is_some_and(|w| w.arrives()) {
            self.arrive(id);
        }
    }

    /// Before a frame: a fade begins with it, or is over.
    pub(super) fn reveal(&mut self, id: NodeId, clock: &Clock) {
        let Some(node) = self.node_mut(id) else {
            return;
        };
        match &node.reveal {
            None => {}
            Some(Reveal::Due) => {
                let mut fade = Glide::at(0.);
                fade.go(clock, 1., TRANSITION);
                node.reveal = Some(Reveal::On(fade));
                self.mark_all(id);
            }
            Some(Reveal::On(fade)) if !fade.moves(clock) => {
                node.reveal = None;
                self.mark_all(id);
            }
            Some(Reveal::On(_)) => {}
        }
    }

    /// How opaque it is drawn now.
    pub fn opacity(&self, id: NodeId, clock: &Clock) -> f32 {
        match self.node(id).and_then(|node| node.reveal.as_ref()) {
            Some(Reveal::On(fade)) => fade.value(clock),
            _ => 1.,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{clock::Motion, layout::Style, theme};
    use car_platform::ui::{
        Drawing,
        painter::{Bitmap, Ground},
        text::Reading,
    };
    use std::time::Duration;

    struct Note;
    impl Widget for Note {
        fn arrives(&self) -> bool {
            true
        }
        fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
            with.painter.fill(rect, Colour::rgb(0, 0, 0))
        }
    }
    /// Its words, which fade with it.
    struct Inside;
    impl Widget for Inside {
        fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
            with.painter.fill(rect, Colour::rgb(255, 0, 0))
        }
    }
    struct Stage {
        drawing: Drawing,
        clock: Clock,
        tree: Tree,
        page: NodeId,
    }
    fn column() -> Style {
        Style::of(Kind::Column {
            gap: 0.,
            place: crate::layout::Place::Start,
        })
    }
    fn note(tree: &mut Tree, page: NodeId) -> NodeId {
        let size = column().least(20., 10.);
        let id = tree.add(page, size, Some(Box::new(Note))).unwrap();
        let inner = Style::default().least(5., 5.);
        tree.add(id, inner, Some(Box::new(Inside))).unwrap();
        id
    }
    impl Stage {
        fn new(motion: Motion) -> Self {
            let mut tree = Tree::new(column(), None);
            let page = tree.add(tree.root(), column(), None).unwrap();
            Self {
                drawing: Drawing::new().unwrap(),
                clock: Clock::new(motion),
                tree,
                page,
            }
        }
        /// A frame at `ms`: the note's own pixel, the one of what it holds, and whether another frame is asked for.
        fn frame(&mut self, ms: u64) -> (u8, u8, bool) {
            let theme = theme::Theme::new(theme::Appearance::Light, theme::Design::Plain, None);
            let skin = Skin::new(&self.drawing, theme);
            let setter = Typesetter::new(&self.drawing, "en", Reading::LeftToRight);
            self.clock.tick(Duration::from_millis(ms));
            let room = Room {
                width: 20,
                height: 20,
                scale: 1.,
                flow: Flow::LeftToRight,
            };
            let measure = Measuring {
                measure: &setter,
                scale: 1.,
                text: TextSize::default(),
            };
            self.tree.arrange(room, measure);
            self.tree.settle(&self.clock);
            self.tree.take_dirty();
            let white = Colour::rgb(255, 255, 255);
            let mut bitmap = Bitmap::new(&self.drawing, 20, 20, 1., Ground::Opaque).unwrap();
            let tree = &mut self.tree;
            let clock = &self.clock;
            bitmap
                .draw(|painter| {
                    painter.clear(white);
                    let with = Paint {
                        painter,
                        skin: &skin,
                        setter: &setter,
                        clock,
                        flow: Flow::LeftToRight,
                        text: TextSize::default(),
                        ground: white,
                    };
                    tree.paint(&with, Rect::new(0., 0., 20., 20.))
                })
                .unwrap();
            let pixels = bitmap.pixels().unwrap();
            let at = |x: usize, y: usize| pixels[(y * 20 + x) * 4 + 1];
            (at(15, 7), at(2, 2), self.tree.dirty())
        }
    }

    // SoftLayout.cs:942-947, SoftCallout.cs:101-106, SoftDepth.cs:905-1062.
    #[test]
    fn a_card_or_a_note_shown_on_the_screen_fades_in_and_one_built_is_simply_there() {
        let mut s = Stage::new(Motion::All);
        let id = note(&mut s.tree, s.page);
        s.tree.show(id, false);
        s.tree.show(id, true);
        assert_eq!(s.frame(0), (0, 0, false), "built with its page");
        s.tree.show(id, false);
        assert_eq!(s.frame(1000), (255, 255, false));
        s.tree.show(id, true);
        // However late the first frame is, the fade begins with it.
        assert_eq!(s.frame(9000), (255, 255, true));
        let (own, inside, moves) = s.frame(9060);
        assert!((1..255).contains(&own) && own == inside && moves);
        assert!(s.frame(9100).0 < own);
        assert_eq!(s.frame(9000 + TRANSITION.as_millis() as u64), (0, 0, false));
        // The page comes back, not the note.
        s.tree.show(s.page, false);
        s.frame(10000);
        s.tree.show(s.page, true);
        assert_eq!(s.frame(11000), (0, 0, false));
        // Shown while its page is out of sight.
        s.tree.show(s.page, false);
        s.tree.show(id, false);
        s.frame(12000);
        s.tree.show(id, true);
        s.tree.show(s.page, true);
        assert_eq!(s.frame(13000), (0, 0, false));
        // Built hidden and shown before it was ever drawn, in a window that is up.
        let other = note(&mut s.tree, s.page);
        s.tree.show(other, false);
        s.tree.show(other, true);
        assert_eq!(s.tree.opacity(other, &s.clock), 1.);
        s.tree.settle(&s.clock);
        assert_eq!(s.tree.opacity(other, &s.clock), 1.);
        s.tree.remove(other);
        // Put there anew in place of nothing.
        s.tree.remove(id);
        s.frame(14000);
        let id = note(&mut s.tree, s.page);
        s.tree.arrive(id);
        assert_eq!(s.frame(15000), (255, 255, true));
    }

    #[test]
    fn with_motion_reduced_a_card_is_there_with_its_first_frame() {
        let mut s = Stage::new(Motion::Nothing);
        let id = note(&mut s.tree, s.page);
        s.frame(0);
        s.tree.show(id, false);
        s.frame(100);
        s.tree.show(id, true);
        assert_eq!(s.frame(200), (0, 0, false));
        assert_eq!(s.tree.opacity(id, &s.clock), 1.);
    }
}
