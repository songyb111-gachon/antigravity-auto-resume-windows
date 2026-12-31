//! What lies over a window in its picture, apart from the window: the window is drawn, its outer edge cut, and an open list,
//! a menu or a dialog with its veil laid over both (WindowRender.RenderPicture, EdgeFirst).
use super::*;

impl Tree {
    fn over(&self) -> Vec<NodeId> {
        let mut over = Vec::new();
        self.walk(|seen| {
            if seen.widget.is_some_and(|w| w.apart() && w.overhang() > 0.) {
                over.push(seen.id)
            }
        });
        over
    }

    /// Whether anything lies over the window now.
    pub fn covered(&self) -> bool {
        !self.over().is_empty()
    }

    /// The window alone.
    pub fn paint_bare(&mut self, with: &Paint<'_, '_>, area: Rect) {
        self.bare = true;
        self.paint(with, area);
        self.bare = false;
    }

    /// What lies over it, and nothing of the window: no page clips it.
    pub fn paint_over(&mut self, with: &Paint<'_, '_>, area: Rect) {
        with.setter.set_scale(with.painter.scale());
        for id in self.over() {
            self.paint_node(id, with, area, &mut Found::default())
        }
    }
}
