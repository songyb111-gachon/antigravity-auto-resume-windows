//! What tests/test_gui_skeleton.py and test_gui_v0617_diagnostics.py held of the C# window's Diagnostics (ledger LED4).
use super::*;
use crate::{
    actions::tests::{data, matrix, mount, view},
    page::{Book, Fact, Nodes},
};
use car_ui::layout::{Kind, Style};
use car_ui::tree::Widget;

fn map(s: &str) -> car_machine::json::Map {
    car_machine::json::from_str(s)
        .unwrap()
        .into_object()
        .unwrap()
}

#[test]
fn a_part_not_known_is_unknown_unless_the_other_is_inside() {
    let mut d = data("diagnostics");
    let reads = crate::compat::Supplements::default();
    let unknown = d.word("en", "diag.unknown");
    let another = d.word("en", "diag.host_app.another");
    let mut read = |answer: Option<&str>| {
        match answer {
            Some(a) => d.results.insert(Read::Host, map(a)),
            None => d.results.remove(&Read::Host),
        };
        let w = Words {
            locale: "en",
            data: &d,
        };
        let mut health = Health::default();
        health.read(&w, None, &reads);
        (
            health.values[11].clone(),
            health.notes[3].clone(),
            w.field("diag.host_app.watcher", "app", &another),
            w.field("diag.host_app_note", "app", &another),
        )
    };
    for answer in [
        Some(r#"{"watcher":{"state":"unknown"},"bridge":{"state":"outside"}}"#),
        None,
    ] {
        let (line, note, ..) = read(answer);
        assert_eq!(
            (line.as_str(), note.as_str()),
            (unknown.as_str(), ""),
            "{answer:?}"
        );
    }
    let (line, note, watcher, said) = read(Some(
        r#"{"watcher":{"state":"inside","app":""},"bridge":{"state":"unknown"}}"#,
    ));
    assert_eq!((line, note), (watcher, said));
}

#[test]
fn check_for_updates_shows_a_bar_where_its_answer_goes_while_it_is_asked() {
    matrix(false, |layout, _, _| {
        let d = data("diagnostics");
        let mut s = mount(layout, &d, &mut Book::default());
        // Only this page's own names, so that the mounted page is not the one asked.
        s.nodes = Nodes::default();
        let mut page = Diagnostics::default();
        page.maintenance.answer_checks_at_once();
        let mut v = view(&mut s, &d, layout);
        let column = Style::of(Kind::Column {
            gap: 0.,
            place: car_ui::layout::Place::Fill,
        });
        v.host = v.tree.add(v.host, column, None).unwrap();
        page.build(&mut v);
        page.update(&mut v);
        let id = v.nodes.id("diag.update").unwrap();
        let fact = |v: &View<'_>| {
            let f = v.tree.get::<Fact>(id).unwrap();
            (f.wait.borrow().waiting(), f.name().to_owned())
        };
        assert!(!fact(&v).0);
        let mut out = vec![];
        page.receive(Message::Press("action.check_updates"), &d, &mut out);
        page.update(&mut v);
        assert!(fact(&v).0, "{:?}", fact(&v));
        page.receive(Message::Tick, &d, &mut out);
        page.update(&mut v);
        assert!(!fact(&v).0);
        assert_ne!(
            fact(&v).1,
            d.word("en", "diag.update_unasked"),
            "its answer is there"
        );
    })
}
