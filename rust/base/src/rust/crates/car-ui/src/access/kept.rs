//! One rule for every window that builds its tree anew: a control keeps the key it was told of for as long as it is there,
//! and a key whose control is gone names nothing any more.
//!
//! A node's own key is never another's ([`NodeId`]), so an element of a page that is gone answers that it is not
//! available. A window that builds the same page again (another size, a status that adds a card) has new nodes for the
//! same controls, though, and a screen reader is not to lose its place for that: such a node goes on under the old key.
//! The same control is the one of the same part of the window and of the same thing, in the same holder, of the same kind
//! and name; two that are alike are not told apart, and neither goes on.

use super::{Key, Node, Role};
use crate::tree::NodeId;
use std::collections::HashMap;

/// Whose control a node is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// Of the window itself, on whatever page.
    Window,
    /// Of this page, or this section of one.
    Page(String),
    /// Of these ([`crate::tree::Tree::belongs`]), on this page.
    Of(Vec<String>, Option<String>),
    /// This very control, whatever it is called now.
    Control(String),
}
type Same = (Part, Option<Key>, Role, String);

#[derive(Default)]
pub struct Kept {
    /// The key a node is told by, from its own.
    told: HashMap<Key, Key>,
    /// The node a told key names.
    nodes: HashMap<Key, NodeId>,
    alike: HashMap<Same, Option<Key>>,
}
impl Kept {
    /// Gives `nodes`, each after what holds it, and `focus` the keys they are told by.
    pub fn tell(
        &mut self,
        nodes: &mut [Node<'_>],
        focus: &mut Option<Key>,
        part: impl Fn(NodeId) -> Part,
    ) {
        let there: std::collections::HashSet<Key> = nodes.iter().map(|n| n.key).collect();
        let before = std::mem::take(&mut self.told);
        let mut alike: HashMap<Same, Option<Key>> = HashMap::new();
        let mut counts: HashMap<Same, usize> = HashMap::new();
        let mut same = Vec::with_capacity(nodes.len());
        for n in nodes.iter() {
            let part = part(NodeId::of(n.key));
            let (role, name) = if matches!(part, Part::Control(_)) {
                (Role::Group, String::new())
            } else {
                (n.said.role, n.said.name.to_string())
            };
            let one = (part, n.parent, role, name);
            *counts.entry(one.clone()).or_default() += 1;
            same.push(one)
        }
        self.nodes.clear();
        for (n, one) in nodes.iter_mut().zip(same) {
            let own = n.key;
            let alone = counts[&one] == 1;
            n.parent = n.parent.map(|p| self.told.get(&p).copied().unwrap_or(p));
            let one = (one.0, n.parent, one.2, one.3);
            n.key = before.get(&own).copied().unwrap_or_else(|| {
                self.alike
                    .get(&one)
                    .copied()
                    .flatten()
                    .filter(|_| alone)
                    // One that is still there is not this one.
                    .filter(|key| {
                        !before
                            .iter()
                            .any(|(node, told)| told == key && there.contains(node))
                    })
                    .unwrap_or(own)
            });
            self.told.insert(own, n.key);
            self.nodes.insert(n.key, NodeId::of(own));
            alike
                .entry(one)
                .and_modify(|key| *key = None)
                .or_insert(Some(n.key));
        }
        self.alike = alike;
        *focus = focus.map(|key| self.told.get(&key).copied().unwrap_or(key));
    }
    /// The node a key was told for; None once it is gone.
    pub fn node(&self, key: Key) -> Option<NodeId> {
        self.nodes.get(&key).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        access::{Focus, Said, read},
        clock::{Clock, Motion},
        layout::Style,
        tree::{Tree, Widget},
    };
    struct Button(&'static str);
    impl Widget for Button {
        fn said(&self) -> Said<'_> {
            Said {
                focus: Focus::Can,
                ..Said::new(Role::Button, self.0)
            }
        }
    }
    fn tree(names: &[&'static str]) -> Tree {
        let mut t = Tree::new(Style::default(), None);
        for name in names {
            t.add(t.root(), Style::default(), Some(Box::new(Button(name))));
        }
        t
    }
    fn keys(kept: &mut Kept, t: &Tree, page: &str) -> Vec<Key> {
        let clock = Clock::new(Motion::Nothing);
        let (mut nodes, mut focus) = read(t, &clock, "", None);
        kept.tell(&mut nodes, &mut focus, |id| {
            if id == t.root() {
                Part::Window
            } else {
                Part::Page(page.into())
            }
        });
        nodes.iter().map(|n| n.key).collect()
    }
    #[test]
    fn a_control_goes_on_through_a_rebuild_and_a_page_that_is_gone_names_nothing() {
        let mut kept = Kept::default();
        let first = keys(&mut kept, &tree(&["Pause", "Timeline"]), "one");
        // The same page, built anew with one more: each keeps its key, and the key leads to the new node.
        let wider = tree(&["New", "Pause", "Timeline"]);
        let next = keys(&mut kept, &wider, "one");
        assert_eq!([next[0], next[2], next[3]], first[..]);
        assert!(!first.contains(&next[1]));
        assert!(wider.holds(kept.node(first[1]).unwrap()));
        // Another page in the same slots, with a button of the same name.
        let other = tree(&["Retry now", "Timeline"]);
        let last = keys(&mut kept, &other, "two");
        assert_eq!(last[0], first[0], "the window");
        for key in &first[1..] {
            assert!(!last.contains(key) && kept.node(*key).is_none());
            assert!(!other.holds(NodeId::of(*key)));
        }
        // Nor does going back bring an old key to life.
        let back = keys(&mut kept, &tree(&["Pause", "Timeline"]), "one");
        assert!(!back.contains(&first[1]));
    }
    #[test]
    fn two_that_are_alike_are_never_taken_for_one_another() {
        let mut kept = Kept::default();
        let first = keys(&mut kept, &tree(&["Remove", "Remove"]), "one");
        assert_ne!(first[1], first[2]);
        let next = keys(&mut kept, &tree(&["Remove"]), "one");
        assert!(!first.contains(&next[1]));
        let last = keys(&mut kept, &tree(&["Remove", "Remove"]), "one");
        assert!(!last.contains(&next[1]));
    }
}
