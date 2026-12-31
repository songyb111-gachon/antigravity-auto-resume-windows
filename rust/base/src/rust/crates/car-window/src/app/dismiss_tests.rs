use super::super::{
    Event,
    floating::{combo, outside},
};
use crate::{
    actions::tests::*,
    page::{Book, Message},
};
use car_ui::{access::Act, clock::Motion};
use std::{rc::Rc, time::Duration};

#[test]
fn a_dismissed_list_stops_requesting_frames_and_dies_with_its_page() {
    matrix(false, |layout, _, _| {
        let clock = layout.clock;
        clock.set_motion(Motion::All);
        for event in [Event::Focus(false), Event::Uncaptured, Event::Seen(false)] {
            let d = data("history");
            let mut book = Book::default();
            let mut shell = mount(layout, &d, &mut book);
            let id = shell.nodes.id("history.date").unwrap();
            shell.nodes.focused = Some(id);
            for _ in 0..4 {
                book.perform(
                    Message::Access("history.date", Act::Open),
                    &mut view(&mut shell, &d, layout),
                );
                book.update(&mut view(&mut shell, &d, layout));
                let (target, list) = combo(&shell.tree).unwrap();
                assert_eq!(target, id);
                let frame = |ms| {
                    clock.tick(clock.now() + Duration::from_millis(ms));
                    clock.asks(|| list.borrow().frame(clock).0)
                };
                assert_eq!(frame(0), (0, true));
                assert_eq!(frame(160), (255, false));
                let selected = list.borrow().selected();
                assert!(!outside(&mut shell.tree, clock, &event));
                assert!(combo(&shell.tree).is_none());
                assert_eq!(list.borrow().selected(), selected);
                assert_eq!(frame(0), (255, true));
                assert_eq!(frame(80), (0, false));
                assert_eq!(frame(1000), (0, false));
            }
            let list = shell.tree.widget(id).unwrap().combo().unwrap();
            let weak = Rc::downgrade(&list);
            drop(list);
            drop(shell);
            drop(book);
            assert!(weak.upgrade().is_none(), "dismissed history list retained");
        }
    });
}
