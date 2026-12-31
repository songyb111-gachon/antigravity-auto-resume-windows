//! tests/test_advanced_page_scheduled.py 194-230: Pending's buttons follow the chosen row's kind, and what follows them never
//! moves.
use super::*;
use car_platform::ui::{
    Drawing, Pixels,
    text::{Reading, Typesetter},
};
use car_ui::{
    access::Act,
    clock::{Clock, Motion},
    layout::{Flow, Style},
    list::providers::Part,
    theme::{Appearance, Design, Theme},
    tree::{Room, Tree},
};
use car_window::{
    page::{Book, Key, Nodes, View, measure},
    pages::STANDARD,
};

const RECOVERY: [Key; 4] = [
    "pending.retry",
    "pending.cancel_recovery",
    "pending.timeline",
    "pending.thread",
];
const AFTER: [Key; 3] = ["pending.cancel_all", "pending.rescan", "schedule.add"];

/// The buttons that show for each chosen row, in the order the Tab key goes, and where each stands.
fn stand(locale: &str, scale: f32, width: f32, queue: bool) -> Vec<Vec<(Key, Pixels)>> {
    stand_in(
        crate::held_tests::words(locale),
        locale,
        scale,
        width,
        queue,
    )
}
fn stand_in(
    words: Map,
    locale: &str,
    scale: f32,
    width: f32,
    queue: bool,
) -> Vec<Vec<(Key, Pixels)>> {
    let flow = Flow::of(locale);
    let reading = if flow == Flow::RightToLeft {
        Reading::RightToLeft
    } else {
        Reading::LeftToRight
    };
    let setter = Typesetter::new(&Drawing::new().unwrap(), locale, reading);
    let room = Room {
        width: (width * scale) as i32,
        height: (484. * scale) as i32,
        scale,
        flow,
    };
    setter.set_scale(scale);
    let plug = Advanced::default();
    let mut s = ready();
    s.c.words.clone_from(&words);
    s.c.locale = locale.into();
    if !queue {
        s.c.adopt(map(
            r#"{"done":true,"capabilities":[{"id":"prompt_queue","state":"off"}]}"#,
        ));
    }
    plug.lists.shared.replace(s);
    plug.adopt_catalog(locale, &words);
    let mut d = data(
        r#"{"ok":true,"status":{},"pending":[{"interruption_id":"a","thread_id":"a","name":"A","code":"scheduled","thread_auto_resume":true},{"interruption_id":"b","thread_id":"b","name":"B","code":"scheduled","thread_auto_resume":false}],"history":[],"week":{}}"#,
    );
    d.page = "pending".into();
    plug.snapshot(d.snapshot.as_ref());
    let mut tree = Tree::new(Style::default(), None);
    let host = tree.root();
    let mut nodes = Nodes::default();
    let clock = Clock::new(Motion::Nothing);
    let mut v = View {
        tree: &mut tree,
        host,
        nodes: &mut nodes,
        data: &d,
        locale,
        theme: &Theme::new(Appearance::Light, Design::ALL[0], None),
        clock: &clock,
        room,
        measure: measure(&setter, room),
        plug: &plug,
    };
    let mut book = Book::default();
    book.mount(STANDARD[1], &mut v);
    let mut looks = vec![];
    // Nothing chosen, both of a conversation's switch, a rule, a held message, one that waits, and back.
    for row in ["", "a", "b", "rule 1", "prompt 6", "prompt 2", "a"] {
        if !row.is_empty() {
            let choose = Message::Virtual("records", Act::Choose, Part::Row(row.into()));
            book.perform(choose, &mut v);
        }
        book.update(&mut v);
        v.tree.arrange(room, v.measure);
        let mut look: Vec<_> = v
            .nodes
            .stops
            .iter()
            .filter_map(|&id| Some((v.nodes.key(id)?, v.tree.pixels(id))))
            .filter(|(key, _)| *key != "records")
            .collect();
        if flow == Flow::RightToLeft {
            for (_, at) in &mut look {
                at.x = room.width - at.x - at.w;
            }
        }
        looks.push(look);
    }
    looks
}

#[test]
fn what_follows_the_kinds_buttons_never_moves_and_all_stand_one_gap_apart() {
    let edit = &crate::slot::MESSAGE[..];
    for &locale in car_words::l10n::LOCALES {
        for (scale, width) in [
            (1f32, 960.),
            (1.25, 1200.),
            (1.5, 960.),
            (2., 760.),
            (3., 1400.),
        ] {
            let looks = stand(locale, scale, width, true);
            let kinds = [
                &RECOVERY[..],
                &RECOVERY,
                &RECOVERY,
                &edit[1..],
                edit,
                edit,
                &RECOVERY,
            ];
            for (look, kind) in looks.iter().zip(kinds) {
                let keys: Vec<_> = look.iter().map(|b| b.0).collect();
                assert_eq!(keys, [kind, &AFTER].concat(), "{locale}");
                let tail = |look: &[(Key, Pixels)]| look[look.len() - 3..].to_vec();
                assert_eq!(tail(look), tail(&looks[0]), "{locale} {scale} {width}");
                let gap = (6. * scale).round_ties_even() as i32;
                for pair in look.windows(2) {
                    let (one, two) = (pair[0].1, pair[1].1);
                    if one.y == two.y {
                        let recovery = pair[1].0 == AFTER[0] && kind.len() == 4;
                        let between = two.x - one.x - one.w;
                        assert!(
                            between == gap || recovery && between > gap,
                            "{locale} {pair:?}"
                        );
                    } else {
                        assert!(two.y > one.y && two.x == look[0].1.x, "a line of its own");
                        assert!(AFTER.contains(&pair[1].0), "a kind's buttons keep one line");
                    }
                }
            }
        }
    }
}

/// Without the queue there is no Schedule..., and the rest stands where it stands with it.
#[test]
fn schedule_shows_only_while_the_queue_stands() {
    let (with, without) = (stand("en", 1., 1200., true), stand("en", 1., 1200., false));
    assert_eq!(without[0].last().unwrap().0, "pending.rescan");
    assert_eq!(without[0][..], with[0][..with[0].len() - 1]);
}

/// Where a message's buttons are the wider, a recovery's four leave the rest of the slot free.
#[test]
fn a_message_with_longer_words_holds_the_slot_open_for_a_recovery() {
    let mut words = crate::held_tests::words("en");
    let long = "Go on with this message after all of the others before it, as it was written then";
    words.insert("page.queue.go_on".into(), long.into());
    let looks = stand_in(words, "en", 1.5, 1600., true);
    let after = |look: &[(Key, Pixels)]| look[look.len() - 3..].to_vec();
    assert!(looks.iter().all(|look| after(look) == after(&looks[0])));
    let gap = |look: &[(Key, Pixels)]| {
        let (last, next) = (look[look.len() - 4].1, look[look.len() - 3].1);
        next.x - last.x - last.w
    };
    assert_eq!(gap(&looks[5]), 9, "a message fills it");
    assert!(gap(&looks[0]) > 100);
}
