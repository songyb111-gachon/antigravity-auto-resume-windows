//! Where the person is in each text and number of a page, over a rebuild of its tree: the caret, the selection, and what is
//! being composed there, which goes on in the new control as in a box that was never made anew.
use super::Nodes;
use crate::page::Key;
use car_ui::{
    controls::number::Number,
    edit::Editor,
    tree::{NodeId, Tree},
};

/// Read before the old controls go, given back to the new ones that hold the same words of the same thing ([`Tree::belongs`]).
pub struct Places(Vec<(Key, Vec<String>, Editor)>);

fn at<T>(tree: &mut Tree, id: NodeId, with: impl FnOnce(&mut Editor) -> T) -> Option<T> {
    let mut with = Some(with);
    let mut got = None;
    tree.change::<Editor>(id, |e| {
        got = with.take().map(|with| with(e));
        None
    });
    tree.change::<Number>(id, |n| {
        got = with.take().map(|with| with(n.editor()));
        None
    });
    got
}
impl Places {
    pub fn read(tree: &mut Tree, nodes: &Nodes) -> Self {
        Self(
            nodes
                .named
                .iter()
                .filter_map(|&(key, id)| {
                    Some((key, tree.whose(id), at(tree, id, Editor::hand_over)?))
                })
                .collect(),
        )
    }
    pub fn give(self, tree: &mut Tree, nodes: &Nodes) {
        for (key, whose, was) in self.0 {
            let Some(id) = nodes.id(key).filter(|&id| tree.whose(id) == whose) else {
                continue;
            };
            at(tree, id, |e| e.take_over(was));
        }
    }
}

#[test]
fn a_rebuild_keeps_the_caret_where_the_words_are_the_same() {
    use car_ui::{
        controls::number::Bounds,
        edit::{Field, Kind, TextField},
        layout::Style,
    };
    let page = |words: &str, n: i64| {
        let mut tree = Tree::new(Style::default(), None);
        let mut nodes = Nodes::default();
        let mut e = Editor::new(Field::new(Kind::Multi, "Message"));
        e.load(words);
        let root = tree.root();
        let bounds = Bounds {
            least: 0,
            most: 9999,
            step: 1,
        };
        let text = tree.add(root, Style::default(), Some(Box::new(e))).unwrap();
        let number = Number::new("Count", n, bounds);
        let number = tree.add(root, Style::default(), Some(Box::new(number)));
        nodes.name("words", text);
        nodes.name("count", number.unwrap());
        (tree, nodes)
    };
    // The new controls stand somewhere else already: at the end, as the page's own copy does.
    let page = |words: &str, n| {
        let (mut tree, nodes) = page(words, n);
        for key in ["words", "count"] {
            at(&mut tree, nodes.id(key).unwrap(), |e| e.select(3, 3)).unwrap();
        }
        (tree, nodes)
    };
    for (words, count, expected) in [
        ("hello", 120, [(4, 2), (1, 1)]),
        ("other", 7, [(3, 3), (1, 1)]),
    ] {
        let (mut old, before) = page("hello", 120);
        at(&mut old, before.id("words").unwrap(), |e| e.select(4, 2)).unwrap();
        at(&mut old, before.id("count").unwrap(), |e| e.select(1, 1)).unwrap();
        let (mut new, after) = page(words, count);
        Places::read(&mut old, &before).give(&mut new, &after);
        let found = ["words", "count"].map(|key| {
            let s = at(&mut new, after.id(key).unwrap(), |e| e.selection()).unwrap();
            (s.anchor, s.caret)
        });
        assert_eq!(found, expected, "{words}");
    }
}
#[test]
fn the_very_beginning_is_a_place_too() {
    use car_ui::{
        edit::{Field, Kind, TextField},
        layout::Style,
    };
    let page = |caret| {
        let (mut tree, mut nodes) = (Tree::new(Style::default(), None), Nodes::default());
        let mut e = Editor::new(Field::new(Kind::Multi, "Message"));
        e.load("hello");
        e.select(caret, caret);
        let root = tree.root();
        nodes.name(
            "words",
            tree.add(root, Style::default(), Some(Box::new(e))).unwrap(),
        );
        (tree, nodes)
    };
    let ((mut old, before), (mut new, after)) = (page(0), page(5));
    Places::read(&mut old, &before).give(&mut new, &after);
    let caret = at(&mut new, after.id("words").unwrap(), |e| {
        e.selection().caret
    });
    assert_eq!(caret, Some(0));
}
