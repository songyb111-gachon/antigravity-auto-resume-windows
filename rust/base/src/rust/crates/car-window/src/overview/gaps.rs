//! What tests/test_gui_layout.py held of the C# window's Overview (ledger LED4).
use super::model::Model;
use crate::{
    actions::tests::{matrix, mount, view},
    data::{Data, Read, tests::good},
    page::{Book, Label},
};
use car_ui::tree::{NodeId, Tree, Widget};

fn inside(tree: &Tree, mut id: NodeId, card: NodeId) -> bool {
    while let Some(up) = tree.holder(id) {
        if up == card {
            return true;
        }
        id = up
    }
    false
}

fn ids(tree: &Tree) -> Vec<NodeId> {
    let mut all = vec![];
    tree.walk(|seen| all.push(seen.id));
    all
}

#[test]
fn overview_card_gaps_and_button_rings_at_every_scale() {
    use car_platform::ui::frame::Bounds;
    use car_ui::paint::{RING_GAP, RING_WIDTH};
    matrix(false, |layout, _, _| {
        let d = crate::actions::tests::data("overview");
        let s = mount(layout, &d, &mut Book::default());
        let px = |n: f32| (n * layout.room.scale).round_ties_even() as i32;
        let at = |key| s.tree.pixels(s.nodes.id(key).unwrap());
        let gap = 2 * px(7.);
        let [now, waiting, week, recent] = [
            "overview.now",
            "overview.waiting",
            "overview.week",
            "overview.recent",
        ]
        .map(at);
        assert_eq!(waiting.x - now.x - now.w, gap);
        assert_eq!(recent.x - week.x - week.w, gap);
        assert_eq!(week.y - now.bottom(), gap);
        assert_eq!(recent.y - waiting.bottom(), gap);
        let first = if s.nodes.stops.contains(&s.nodes.id("start").unwrap()) {
            "start"
        } else {
            "overview.toggle"
        };
        let ring = ((RING_GAP + RING_WIDTH) * layout.room.scale).ceil() as i32;
        for (card, key) in [
            (now, first),
            (waiting, "nav.pending"),
            (recent, "nav.history"),
        ] {
            let b = at(key);
            assert_eq!(b.x - card.x, px(18.));
            assert_eq!(card.bottom() - b.bottom(), px(16.));
            assert!(b.x - ring >= card.x && b.x + b.w + ring <= card.x + card.w);
            assert!(b.y - ring >= card.y && b.bottom() + ring <= card.bottom());
        }
    });
}

#[test]
fn a_screen_reader_reaches_a_cards_content_before_its_button() {
    matrix(false, |layout, _, _| {
        let d = crate::actions::tests::data("overview");
        let s = mount(layout, &d, &mut Book::default());
        let (nodes, _) = car_ui::access::read(&s.tree, layout.clock, "", None);
        for (card, lead) in [
            ("overview.now", "overview.toggle"),
            ("overview.waiting", "nav.pending"),
            ("overview.recent", "nav.history"),
        ] {
            let at = s.nodes.id(card).unwrap();
            let lead = s.nodes.id(lead).unwrap();
            let lead = if card == "overview.now"
                && s.nodes.stops.contains(&s.nodes.id("start").unwrap())
            {
                s.nodes.id("start").unwrap()
            } else {
                lead
            };
            let held: Vec<_> = ids(&s.tree)
                .into_iter()
                .filter(|&id| inside(&s.tree, id, at))
                .map(NodeId::key)
                .collect();
            let said: Vec<_> = nodes
                .iter()
                .filter(|n| held.contains(&n.key) && n.shown.w > 0)
                .collect();
            assert!(said.len() > 2, "{card}: {}", said.len());
            assert_eq!(said[0].said.name, d.word("en", card), "the heading first");
            assert_eq!(
                said.last().unwrap().key,
                lead.key(),
                "{card}: the button last"
            );
        }
    })
}

#[test]
fn recently_finished_stays_whole_when_a_recovery_finishes_with_the_overview_open() {
    let history = |rows: &[(&str, &str, i64)]| {
        let rows = rows
            .iter()
            .map(|(name, code, at)| {
                format!(r#"{{"name":"{name}","code":"{code}","outcome_at":{at}}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        good(&format!(
            r#"{{"ok":true,"status":{{"enabled":true,"watcher_running":true}},"pending":[],"week":{{}},"history":[{rows}]}}"#
        ))
    };
    let long = "Example conversation with a name longer than the available line";
    matrix(true, |layout, _, _| {
        let mut d = Data::new();
        d.now = 1800000000.;
        d.still_shift = Some(0.);
        d.complete(
            Read::Dashboard,
            history(&[(long, "recovered", 1799999999)]),
            0,
        );
        let mut book = Book::default();
        let mut s = mount(layout, &d, &mut book);
        // Four more finish while the page is open, with longer outcomes and ages.
        d.complete(
            Read::Dashboard,
            history(&[
                (long, "stopped_by_user", 1799000000),
                (long, "submission_unknown", 1799990000),
                (long, "recovered_externally", 1799999000),
                (long, "failed_terminal", 1700000000),
            ]),
            1,
        );
        book.update(&mut view(&mut s, &d, layout));
        s.tree.arrange_slots(s.room, layout.measure, &s.slots);
        let card = s.nodes.id("overview.recent").unwrap();
        let outcomes = Model::read(layout.locale, &d).recent;
        assert_eq!(outcomes.len(), 4);
        for (_, outcome) in outcomes {
            let id = ids(&s.tree)
                .into_iter()
                .find(|&id| {
                    inside(&s.tree, id, card)
                        && s.tree.get::<Label>(id).is_some_and(|l| l.name() == outcome)
                })
                .unwrap_or_else(|| panic!("{}: {outcome} is not shown", layout.locale));
            let label = s.tree.get::<Label>(id).unwrap();
            let need = layout.measure.up(label.widths(&layout.measure).ideal);
            let room = s.tree.pixels(id).w;
            assert!(
                room >= need,
                "{} {}: {outcome} cut, {room} of {need}",
                layout.locale,
                layout.room.scale
            );
        }
    })
}
