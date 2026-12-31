use super::*;

impl Tree {
    /// Whose a thing is, and all it holds, where its words do not tell: the row, the picture, the conversation it acts on.
    /// Nobody sees or hears it. A control of one is never taken for the same control of another.
    pub fn belongs(&mut self, id: NodeId, to: impl Into<String>) {
        if let Some(node) = self.node_mut(id) {
            node.whose = Some(to.into());
        }
    }

    /// Everyone's it is, the innermost first.
    pub fn whose(&self, id: NodeId) -> Vec<String> {
        std::iter::successors(Some(id), |id| self.holder(*id))
            .filter_map(|id| self.node(id)?.whose.clone())
            .collect()
    }
}
