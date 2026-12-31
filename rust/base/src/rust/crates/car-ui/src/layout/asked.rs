//! What a layout was told, so that new words which take the room of the old ones lay out nothing.

use super::*;

/// What a pass was told of the nodes it asked: the narrowest and the ideal width, and the height for each width.
#[derive(Default)]
pub(crate) struct Asked {
    pub(super) widths: HashMap<NodeId, (i32, i32)>,
    pub(super) heights: HashMap<(NodeId, i32), i32>,
}

impl Asked {
    /// Whether every one of `these` answers now all it was asked as it did then: laid out again, everything would
    /// stand where it stands. What was not asked had no part in where anything stands.
    pub fn stands(&self, tree: &Tree, measuring: Measuring<'_>, these: &[NodeId]) -> bool {
        let mut pass = Pass::new(tree, measuring);
        let same = these.iter().all(|&id| {
            self.widths
                .get(&id)
                .is_none_or(|&was| pass.widths(id) == was)
                && self
                    .heights
                    .iter()
                    .filter(|((of, _), _)| *of == id)
                    .all(|(&(_, width), &was)| pass.height(id, width) == was)
        });
        // An answer that could not be had is none: the layout asks again, and keeps why.
        measuring.measure.take_failed().is_none() && same
    }
}
