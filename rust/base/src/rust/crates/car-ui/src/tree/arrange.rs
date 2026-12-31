//! Laying the tree out, and not laying it out.

use super::*;

impl Tree {
    /// Whether [`Tree::arrange`] has something to do for `room`.
    pub fn is_stale(&self, room: Room) -> bool {
        self.stale
            || !self.resized.is_empty()
            || self.room != room
            || self.backdrop.as_ref().is_some_and(|b| b.stale(self))
    }

    /// Lays everything out for `room`, if anything asks for it, and marks what is not where it was. Where something
    /// could not be measured it is laid out without it, is stale still, and the frame drawn of it answers the error.
    /// New words that take the room of the old ones - a countdown's, once a second - lay out nothing.
    pub fn arrange(&mut self, room: Room, measuring: Measuring<'_>) {
        if !self.is_stale(room) {
            return;
        }
        self.arrange_slots(room, measuring, &[]);
    }

    /// How many times it was laid out.
    pub fn laid(&self) -> usize {
        self.laid
    }

    /// Natural height at a supplied device width, for the page audit and width-sensitive columns.
    pub fn needed(&self, id: NodeId, width: i32, measuring: Measuring<'_>) -> i32 {
        Pass::new(self, measuring).height(id, width)
    }

    /// Arrange a window whose chrome already supplied exact pixel rectangles.
    /// A leaf container leaves placement of its children to these slots.
    /// Give each such child once, in logical coordinates before mirroring.
    /// Each assigned subtree still goes through the normal layout pass.
    pub fn arrange_slots(
        &mut self,
        room: Room,
        measuring: Measuring<'_>,
        slots: &[(NodeId, Pixels)],
    ) {
        let another = self.room != room;
        let resized = std::mem::take(&mut self.resized);
        if !self.stale
            && !another
            && !resized.is_empty()
            && !self.backdrop.as_ref().is_some_and(|b| b.stale(self))
            && self.asked.stands(self, measuring, &resized)
        {
            return;
        }
        self.laid += 1;
        self.room = room;
        let mut pass = Pass::new(
            self,
            Measuring {
                scale: room.scale,
                ..measuring
            },
        );
        pass.place(self.root, Pixels::new(0, 0, room.width, room.height));
        for &(id, at) in slots {
            if self.holds(id) {
                pass.place(id, at);
            }
        }
        let (all, asked) = pass.finish(room.flow, room.width);
        self.asked = asked;
        for (id, placed) in all {
            let Some(node) = self.node_mut(id) else {
                continue;
            };
            let moved = node.placed != placed;
            if let (Some(page), Some(extents)) = (&mut node.page, placed.page) {
                page.set_extents(extents, room.scale);
            }
            if moved {
                self.mark(id);
                if let Some(node) = self.node_mut(id) {
                    node.placed = placed;
                }
                self.mark(id);
            }
        }
        if another {
            self.dirty = vec![self.whole()];
        }
        self.failed = measuring.measure.take_failed();
        self.stale = self.failed.is_some();
    }

    /// How tall all of it is `width` pixels wide: how large a surface that fits what it holds is made.
    pub fn tall(&self, width: i32, measuring: Measuring<'_>) -> i32 {
        Pass::new(self, measuring).height(self.root, width)
    }
}

#[cfg(test)]
#[path = "arrange_tests.rs"]
mod tests;
