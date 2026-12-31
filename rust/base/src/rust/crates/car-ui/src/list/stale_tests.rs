//! What another program kept of a control that is gone, or stands somewhere else now, does nothing to what is there.
use super::{
    providers::{Part, Providers},
    *,
};
use crate::{
    access::{Act, Focus, Key as Told, Node, Role, Said},
    clock::Motion,
    combo::{Combo, DropList},
    layout::{Kind, Place, Style},
    menu::{self, Item, Menu, Metrics},
    tree::{NodeId, Room, Tree},
};
use car_platform::ui::Pixels;

struct Button(&'static str);
impl Widget for Button {
    fn said(&self) -> Said<'_> {
        Said {
            focus: Focus::Can,
            press: Some(access::Press),
            ..Said::new(Role::Button, self.0)
        }
    }
}
fn read<'a>(p: &mut Providers, t: &'a Tree, clock: &Clock) -> Vec<Node<'a>> {
    p.read(t, clock, "Window", None, Flow::LeftToRight).0
}
fn named(nodes: &[Node<'_>], name: &str) -> Told {
    nodes.iter().find(|n| n.said.name == name).unwrap().key
}

#[test]
fn the_same_words_for_another_thing_are_another_button() {
    let clock = Clock::new(Motion::Nothing);
    for page in [false, true] {
        let mut p = Providers::default();
        let mut ask = |whose: &str| {
            let mut t = Tree::new(Style::default(), None);
            let row = t.add(t.root(), Style::default(), None).unwrap();
            let id = t.add(row, Style::default(), Some(Box::new(Button("Send now"))));
            t.belongs(row, whose);
            p.page = page.then(|| (t.root(), "advanced".into()));
            let key = named(&read(&mut p, &t, &clock), "Send now");
            assert_eq!(p.node(key), id);
            key
        };
        let first = ask("a");
        assert_eq!(ask("a"), first, "the same one, built anew");
        let next = ask("b");
        assert_ne!(next, first);
        assert_ne!(ask("a"), first, "gone is gone");
        assert!(p.node(first).is_none() && p.node(next).is_none());
    }
}

struct Layer(Vec<Menu>);
impl Widget for Layer {
    fn menus(&self, visit: &mut dyn FnMut(&Menu, Rect)) {
        for m in &self.0 {
            visit(m, Rect::new(0., 0., 100., 100.))
        }
    }
}
fn menu(clock: &Clock, words: [&str; 2]) -> Menu {
    let metrics = Metrics {
        line: 16.,
        check: 16.,
        separator: 6.,
        arrow: 12.,
        shortcut: 55.,
    };
    let item = |(i, s)| Item::new(s, Some(menu::Action::Command(i as u32)));
    let items = words.into_iter().enumerate().map(item).collect();
    let mut m = Menu::new("Menu", items, metrics);
    m.show(clock, false);
    m
}
fn layer(menus: Vec<Menu>) -> (Tree, NodeId) {
    let mut t = Tree::new(Style::default(), None);
    let id = t.add(t.root(), Style::default(), Some(Box::new(Layer(menus))));
    (t, id.unwrap())
}

#[test]
fn an_entry_of_a_branch_that_closed_is_none_of_the_one_in_its_place() {
    let clock = Clock::new(Motion::Nothing);
    let mut p = Providers::default();
    let main = menu(&clock, ["Postpone", "Policy"]);
    let (mut t, id) = layer(vec![main, menu(&clock, ["15 minutes", "1 hour"])]);
    let nodes = read(&mut p, &t, &clock);
    let (stays, hour) = (named(&nodes, "Policy"), named(&nodes, "1 hour"));
    assert_eq!(p.target(hour), Some((id.key(), &Part::Entry(1, 1))));
    t.change::<Layer>(id, |l| {
        l.0[1] = menu(&clock, ["Default", "Automatic"]);
        None
    });
    let nodes = read(&mut p, &t, &clock);
    assert_eq!(named(&nodes, "Policy"), stays, "the first level stood");
    assert_ne!(named(&nodes, "Automatic"), hour);
    assert!(p.target(hour).is_none());
}

#[test]
fn a_menu_is_found_in_a_window_that_was_built_anew() {
    let clock = Clock::new(Motion::Nothing);
    let mut p = Providers::default();
    let (t, _) = layer(vec![]);
    let window = read(&mut p, &t, &clock)[0].key;
    let menus = ["Main", "Branch"].map(|word| menu(&clock, [word, "Other"]));
    let (t, _) = layer(menus.into());
    let nodes = read(&mut p, &t, &clock);
    assert_eq!(nodes[0].key, window);
    let mut there = std::collections::HashSet::from([window]);
    for n in &nodes[1..] {
        assert!(there.contains(&n.parent.unwrap()), "{:?}", n.said.name);
        there.insert(n.key);
    }
    assert_eq!(nodes[1].parent, Some(window));
}

fn drops() -> DropList {
    DropList {
        card: Pixels::new(0, 0, 100, 160),
        scale: 1.,
        above: false,
        rows: 4,
        pitch: 36,
        pill: 32,
        column: Rect::new(8., 8., 84., 144.),
        track: Rect::default(),
    }
}

#[test]
fn a_choice_is_the_same_one_wherever_it_stands_and_none_once_it_is_gone() {
    let clock = Clock::new(Motion::Nothing);
    let mut p = Providers::default();
    let mut c = Combo::new("Conversation", vec![], None);
    let pair = |id: &str, word: &str| (id.to_owned(), word.to_owned());
    c.choices("All", vec![pair("b", "Same"), pair("c", "Other")]);
    c.expand(&clock, true);
    c.arrange(drops());
    let mut t = Tree::new(Style::default(), None);
    let id = t
        .add(t.root(), Style::default(), Some(Box::new(c)))
        .unwrap();
    let nodes = read(&mut p, &t, &clock);
    let (b, other) = (named(&nodes, "Same"), named(&nodes, "Other"));
    assert_eq!(p.target(b), Some((id.key(), &Part::Choice(2))));
    t.change::<Combo>(id, |c| {
        c.choices("All", vec![pair("a", "Same"), pair("b", "Same")]);
        None
    });
    read(&mut p, &t, &clock);
    assert_eq!(p.target(b), Some((id.key(), &Part::Choice(2))));
    assert!(p.target(other).is_none());
    t.change::<Combo>(id, |c| {
        c.choices("All", vec![pair("a", "Zebra"), pair("b", "Same")]);
        None
    });
    read(&mut p, &t, &clock);
    assert_eq!(p.target(b), Some((id.key(), &Part::Choice(1))));
}

#[test]
fn a_row_says_which_it_is_of_all_there_are() {
    let clock = Clock::new(Motion::Nothing);
    let mut p = Providers::default();
    let mut t = Tree::new(
        Style::of(Kind::Column {
            gap: 0.,
            place: Place::Fill,
        }),
        None,
    );
    let list = List::new("History", vec![Column::new("Title", 1, 48., 96.)], 20., 16.);
    let id = t
        .add(
            t.root(),
            Style::default().least(300., 160.),
            Some(Box::new(list)),
        )
        .unwrap();
    let measuring = crate::layout::Measuring {
        measure: &crate::measure::Recorded::read("").unwrap(),
        text: crate::theme::TextSize::default(),
        scale: 1.,
    };
    let room = Room {
        width: 300,
        height: 160,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    t.arrange(room, measuring);
    let at = Where {
        clock: &clock,
        rect: t.rect(id),
        flow: Flow::LeftToRight,
        scale: 1.,
    };
    let item = |i: usize| Row::new(i.to_string(), vec![format!("Item {i}")]);
    let mut told = |t: &Tree| {
        read(&mut p, t, &clock)
            .iter()
            .filter(|n| n.said.role == Role::Row)
            .map(|n| (n.said.name.to_string(), n.said.place.unwrap()))
            .collect::<Vec<_>>()
    };
    t.change::<List>(id, |l| {
        l.replace(at, (0..10000).map(item).collect());
        None
    });
    assert_eq!(told(&t)[0], ("Item 0".into(), (0, 10000)));
    t.change::<List>(id, |l| {
        l.handle(at, Input::KeyDown(Key::End));
        None
    });
    let last = told(&t).pop().unwrap();
    assert_eq!(last, ("Item 9999".into(), (9999, 10000)));
    t.change::<List>(id, |l| {
        l.replace(at, (0..10000).rev().map(item).collect());
        l.perform(at, Some(&Part::Row("9999".into())), Act::Focus);
        None
    });
    assert!(told(&t).contains(&("Item 9999".into(), (0, 10000))));
}
