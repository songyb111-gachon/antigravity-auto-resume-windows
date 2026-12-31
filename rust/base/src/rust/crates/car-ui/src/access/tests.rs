use super::*;
use crate::clock::Motion;
use crate::layout::{Flow, Kind, Measuring, Place, Style, Widths};
use crate::measure::Recorded;
use crate::theme::TextSize;
use crate::tree::{Change, Room, Widget};

struct Pushed(&'static str, Ready);

impl Widget for Pushed {
    fn name(&self) -> &str {
        self.0
    }

    fn said(&self) -> Said<'_> {
        Said {
            press: Some(Press),
            ready: self.1,
            focus: Focus::Can,
            ..Said::new(Role::Button, self.0)
        }
    }

    fn widths(&self, _with: &Measuring<'_>) -> Widths {
        Widths {
            least: 40.0,
            ideal: 40.0,
        }
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        60.0
    }
}

/// Words of one size, so that no letter has to be measured.
struct Words(String);

impl Widget for Words {
    fn name(&self) -> &str {
        &self.0
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        20.0
    }
}

struct Card;

impl Widget for Card {}

fn words(text: &str) -> Option<Box<dyn Widget>> {
    Some(Box::new(Words(text.to_owned())))
}

struct Stage {
    tree: Tree,
    clock: Clock,
    page: NodeId,
    buttons: Vec<NodeId>,
}

/// A heading, then a page of three cards with a button each, of which one and a half show.
fn stage(flow: Flow) -> Stage {
    let column = Style::of(Kind::Column {
        gap: 0.0,
        place: Place::Fill,
    });
    let mut tree = Tree::new(column, None);
    let root = tree.root();
    tree.add(root, Style::default(), words("상태"));
    let page = tree.add(root, Style::of(Kind::Page).grow(1), None).unwrap();
    let cards = tree.add(page, column, None).unwrap();
    let mut buttons = Vec::new();
    for (name, ready) in [
        ("Retry now", Ready::Yes),
        ("Rescan", Ready::No),
        ("See why", Ready::Yes),
    ] {
        let card = tree.add(cards, column, Some(Box::new(Card))).unwrap();
        tree.add(card, Style::default(), words(""));
        let row = Style::of(Kind::Row {
            gap: 0.0,
            place: Place::Start,
        });
        let row = tree.add(card, row, None).unwrap();
        let button = tree.add(row, Style::default(), Some(Box::new(Pushed(name, ready))));
        buttons.push(button.unwrap());
    }
    let mut stage = Stage {
        tree,
        clock: Clock::new(Motion::Nothing),
        page,
        buttons,
    };
    stage.arrange(flow);
    stage
}

impl Stage {
    fn arrange(&mut self, flow: Flow) {
        let room = Room {
            width: 200,
            height: 140,
            scale: 1.0,
            flow,
        };
        let measuring = Measuring {
            measure: &Recorded::read("").expect("an empty table"),
            text: TextSize::default(),
            scale: 1.0,
        };
        self.tree.arrange(room, measuring);
        self.tree.settle(&self.clock);
    }

    fn perform(&mut self, id: NodeId, act: Act) -> Option<(NodeId, Act)> {
        let request = Request { key: id.key(), act };
        let left = perform(&mut self.tree, &self.clock, request);
        self.tree.settle(&self.clock);
        left
    }

    fn offset(&self) -> i32 {
        self.tree.page(self.page).unwrap().offset(&self.clock)
    }
}

/// Each element: how deep, what it is, its name, whether any of it shows.
fn table(stage: &Stage) -> Vec<(usize, Role, String, bool)> {
    let (nodes, _) = read(&stage.tree, &stage.clock, "Codex Auto Resume", None);
    let depth = |node: &Node<'_>| {
        std::iter::successors(node.parent, |key| {
            nodes.iter().find(|each| each.key == *key)?.parent
        })
        .count()
    };
    nodes
        .iter()
        .map(|each| {
            (
                depth(each),
                each.said.role,
                each.said.name.to_string(),
                each.shown.w > 0 && each.shown.h > 0,
            )
        })
        .collect()
}

#[test]
fn what_is_said_is_what_is_shown_in_the_order_it_is_read() {
    let of = |depth, role, name: &str, shown| (depth, role, name.to_owned(), shown);
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        let stage = stage(flow);
        // Boxes, cards and empty words hold nothing for a reader: the buttons are the page's.
        assert_eq!(
            table(&stage),
            [
                of(0, Role::Window, "Codex Auto Resume", true),
                of(1, Role::Text, "상태", true),
                of(1, Role::Page, "", true),
                of(2, Role::Button, "Retry now", true),
                of(2, Role::Button, "Rescan", true),
                of(2, Role::Button, "See why", false),
            ]
        );
    }
}

#[test]
fn a_page_read_from_the_right_stands_where_it_is_drawn() {
    let at = |flow| {
        let stage = stage(flow);
        let (nodes, _) = read(&stage.tree, &stage.clock, "", None);
        nodes[3].at
    };
    let (left, right) = (at(Flow::LeftToRight), at(Flow::RightToLeft));
    assert_eq!(left, Pixels::new(0, 40, 40, 60));
    assert_eq!(right.x, 200 - 40, "at the other side of the page");
    assert_eq!((right.y, right.w, right.h), (left.y, left.w, left.h));
}

#[test]
fn an_element_keeps_its_key_and_leaves_it_to_nobody() {
    let mut stage = stage(Flow::LeftToRight);
    let first = stage.buttons[0];
    assert_eq!(NodeId::of(first.key()), first);
    let holder = stage.tree.holder(first).unwrap();
    stage.tree.remove(first);
    let next = stage
        .tree
        .add(holder, Style::default(), words("another"))
        .unwrap();
    assert_ne!(next.key(), first.key(), "in the same slot");
    assert!(!stage.tree.holds(NodeId::of(first.key())));
    assert_eq!(stage.perform(first, Act::Press), None, "it is gone");
}

#[test]
fn scrolling_is_the_trees_and_the_rest_the_windows() {
    let mut stage = stage(Flow::LeftToRight);
    let (page, last) = (stage.page, stage.buttons[2]);
    let press = Act::Press;
    assert_eq!(stage.perform(last, press.clone()), Some((last, press)));
    assert_eq!(stage.offset(), 0);
    assert_eq!(stage.perform(last, Act::Show), None);
    let shown = |stage: &Stage| table(stage)[5].3;
    assert!(shown(&stage), "it is scrolled to");
    // It is there already: nothing moves.
    let at = stage.offset();
    stage.perform(last, Act::Show);
    assert_eq!(stage.offset(), at);
    stage.perform(page, Act::ScrollTo(0.0));
    assert_eq!(stage.offset(), 0);
    stage.perform(page, Act::ScrollBy(Step::LineOn));
    let line = stage.offset();
    assert!(line > 0);
    stage.perform(page, Act::ScrollBy(Step::PageOn));
    assert!(stage.offset() > 2 * line);
    stage.perform(page, Act::ScrollTo(1.0));
    let (nodes, _) = read(&stage.tree, &stage.clock, "", None);
    let scroll = nodes[2].scroll.unwrap();
    assert_eq!((scroll.at, scroll.view), (1.0, 0.5), "120 of 240 show");
}

#[test]
fn what_is_hidden_is_not_said_and_what_changed_is() {
    let mut stage = stage(Flow::LeftToRight);
    stage.tree.show(stage.buttons[0], false);
    stage.tree.change::<Pushed>(stage.buttons[1], |each| {
        each.1 = Ready::Yes;
        Some(Change::Look)
    });
    let (nodes, focus) = read(&stage.tree, &stage.clock, "", Some(stage.buttons[1]));
    let names: Vec<&str> = nodes.iter().map(|each| &*each.said.name).collect();
    assert_eq!(names, ["", "상태", "", "Rescan", "See why"]);
    assert_eq!(nodes[3].said.ready, Ready::Yes);
    assert_eq!(focus, Some(nodes[3].key));
}

/// A field scrolled half or wholly out of its page says of its words only what still shows.
#[test]
fn the_words_that_show_are_the_ones_the_page_shows() {
    use crate::edit::{Editor, Field, Kind as Edit, TextField};
    use car_platform::ui::text::{Reading, Typesetter};
    let mut tree = Tree::new(Style::of(Kind::Page), None);
    let mut e = Editor::new(Field::new(Edit::Multi, "Message"));
    e.load("one\ntwo\nthree\nfour");
    let column = Style::of(Kind::Column {
        gap: 0.0,
        place: Place::Fill,
    });
    let all = tree.add(tree.root(), column, None).unwrap();
    let field = tree.add(all, Style::default().least(100.0, 80.0), Some(Box::new(e)));
    let field = field.unwrap();
    let blank = Style::default().least(0.0, 400.0);
    tree.add(all, blank, None);
    let setter = Typesetter::new(
        &car_platform::ui::Drawing::new().unwrap(),
        "en",
        Reading::LeftToRight,
    );
    let measuring = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 1.0,
    };
    let room = Room {
        width: 200,
        height: 100,
        scale: 1.0,
        flow: Flow::LeftToRight,
    };
    tree.arrange(room, measuring);
    let clock = Clock::new(Motion::Nothing);
    let mut shown = |to: i32| {
        let root = tree.root();
        tree.scroll(root, |p| p.jump(to));
        tree.settle(&clock);
        let at = tree.rect(field);
        let style = crate::theme::Role::Body.style(TextSize::default());
        tree.get::<Editor>(field)
            .unwrap()
            .arrange(&setter, style, at)
            .unwrap();
        let (nodes, _) = read(&tree, &clock, "", None);
        let text = nodes[1].said.text.clone().unwrap();
        (at, text.clip)
    };
    let (at, clip) = shown(0);
    assert_eq!(clip, at);
    let (at, clip) = shown(50);
    assert_eq!((clip.y, clip.end_y()), (0.0, at.end_y()));
    assert!(clip.h > 0.0 && clip.h < at.h);
    assert!(shown(200).1.is_empty());
}
