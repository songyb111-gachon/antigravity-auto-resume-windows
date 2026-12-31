use super::*;

impl Tree {
    /// Move an existing branch into another slot before layout, keeping all
    /// descendant ids and their focus and access targets.
    pub fn move_child(&mut self, id: NodeId, to: NodeId) -> bool {
        let Some(old) = self.holder(id) else {
            return false;
        };
        if !self.holds(to) || old == to {
            return false;
        }
        let mut at = Some(to);
        while let Some(p) = at {
            if p == id {
                return false;
            }
            at = self.holder(p);
        }
        self.mark_all(id);
        self.node_mut(old).unwrap().children.retain(|&c| c != id);
        self.node_mut(id).unwrap().parent = Some(to);
        self.node_mut(to).unwrap().children.push(id);
        self.stale = true;
        true
    }
}

#[test]
fn moving_a_fact_preserves_its_children_and_cannot_make_a_cycle() {
    let mut t = Tree::new(Style::default(), None);
    let r = t.root();
    let x = t.add(r, Style::default(), None).unwrap();
    let y = t.add(r, Style::default(), None).unwrap();
    let text = t.add(x, Style::default(), None).unwrap();
    assert!(!t.move_child(x, text));
    assert!(t.move_child(x, y));
    assert_eq!(t.holder(text), Some(x));
    assert_eq!(t.shown_children(y), vec![x]);
    assert_eq!(t.shown_children(r), vec![y]);
}
