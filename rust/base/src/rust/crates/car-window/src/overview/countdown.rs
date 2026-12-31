use super::*;
use crate::{
    actions::tests::{mount, view},
    pages::statistics::audit::matrix_one,
};

fn expect(shell: &Shell, expected: &str) {
    let mut seen = 0;
    shell.tree.walk(|n| {
        if n.widget.is_some_and(|w| w.name() == expected) {
            seen += 1;
        }
    });
    assert_eq!(seen, 1, "{expected}");
}

#[test]
fn only_the_visible_countdown_moves_and_only_new_widths_need_layout() {
    matrix_one("en", |layout, _, setter| {
        let mut d = full();
        d.now += 661.;
        let mut b = Book::default();
        let mut shell = mount(layout, &d, &mut b);
        expect(&shell, "Next check in 50:00");
        for page in ["settings", "history", "pending"] {
            d.page = page.into();
            let mut front = mount(layout, &d, &mut b);
            let update = |s: &mut Shell, b: &mut Book, d: &Data| {
                b.update(&mut view(s, d, layout));
                if s.tree.is_stale(s.room) {
                    s.tree.arrange_slots(s.room, layout.measure, &s.slots);
                }
            };
            update(&mut front, &mut b, &d);
            front.tree.take_dirty();
            let before = (front.tree.laid(), setter.kept());
            for _ in 0..10 {
                d.snapshot_revision += 1;
                b.send(Message::Tick, &d);
                update(&mut front, &mut b, &d);
                assert_eq!((front.tree.laid(), setter.kept()), before, "{page}");
                assert!(!front.tree.dirty(), "{page}");
            }
            if page == "pending" {
                d.now += 600.;
                b.send(Message::Tick, &d);
                update(&mut front, &mut b, &d);
                assert_eq!(front.tree.laid(), before.0);
                expect(&shell, "Next check in 50:00");
            }
        }
        d.page = "overview".into();
        shell = mount(layout, &d, &mut b);
        expect(&shell, "Next check in 40:00");
        let before = shell.tree.laid();
        for second in 0..10 {
            d.now += 1.;
            b.send(Message::Tick, &d);
            b.update(&mut view(&mut shell, &d, layout));
            shell
                .tree
                .arrange_slots(shell.room, layout.measure, &shell.slots);
            expect(&shell, &format!("Next check in 39:{}", 59 - second));
            assert_eq!(shell.tree.laid(), before);
        }
        d.now += 2390.;
        b.send(Message::Tick, &d);
        b.update(&mut view(&mut shell, &d, layout));
        shell
            .tree
            .arrange_slots(shell.room, layout.measure, &shell.slots);
        expect(&shell, "Due to be checked now");
        assert!(shell.tree.laid() > before);
    })
}
