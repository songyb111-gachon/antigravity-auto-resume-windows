use super::*;
use std::rc::Rc;
fn notice(id: i32, key: &str, sticky: bool) -> Value {
    object([
        ("id", id.into()),
        ("key", key.into()),
        ("stays", sticky.into()),
    ])
}
fn screen() -> Screen {
    Screen {
        dpi: 96.,
        work: [0, 0, 1920, 1040],
        whole: [0, 0, 1920, 1080],
        anchor: Some([1800, 1045, 1824, 1069]),
    }
}
fn slot(id: i32, key: &str, sticky: bool) -> Slot<()> {
    Slot::new((), (336, 180), &notice(id, key, sticky), 0., false, 6000.)
}
#[test]
fn queued_click_survives_replacement_or_overflow_once() {
    for key in ["a", "d"] {
        let mut slots = vec![
            slot(3, "c", false),
            slot(2, "b", false),
            slot(1, "a", false),
        ];
        admit(&mut slots, slot(4, key, false), 50.);
        let old = slots.iter_mut().find(|s| s.id == Some(1.into())).unwrap();
        assert!(old.motion.is_final);
        assert!(old.take_click(51.));
        assert!(!old.take_click(52.));
        assert!(
            slots
                .iter()
                .find(|s| s.id == Some(4.into()))
                .unwrap()
                .living()
        );
    }
}
#[test]
fn a_failed_replacement_leaves_the_previous_card_live() {
    let mut slots = vec![slot(1, "a", true), slot(2, "b", false)];
    restack(&mut slots, screen(), 0., 0.);
    let original = slots[1].motion.clone();
    let result = try_admit(&mut slots, slot(3, "b", true), 5., |slots, delay| {
        restack(slots, screen(), 5., delay);
        panic!("failed after placement")
    });
    assert!(result.is_err());
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[1].id, Some(2.into()));
    assert_eq!(slots[1].motion, original);
    assert!(!slots[1].replaced);
}
#[test]
fn failed_frames_leave_no_slot_or_second_completion() {
    for panic in [false, true] {
        let mut slots = vec![slot(1, "a", false), slot(2, "b", false)];
        let mut events = vec![];
        visit(
            &mut slots,
            |s| {
                if s.key == "a" {
                    assert!(!panic);
                    Err(())
                } else {
                    s.seen = true;
                    Ok(())
                }
            },
            |a| events.push(a),
        );
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].key, "b");
        visit(&mut slots, |_| Err(()), |a| events.push(a));
        assert!(slots.is_empty());
        assert_eq!(
            events,
            [
                Action::NoticeComplete {
                    id: 1.into(),
                    shown: false
                },
                Action::NoticeComplete {
                    id: 2.into(),
                    shown: true
                }
            ]
        )
    }
}
#[test]
fn closed_window_drops_in_the_same_pass_even_if_the_next_tick_is_never_due() {
    let owned = Rc::new(());
    let weak = Rc::downgrade(&owned);
    let mut slots = vec![Slot::new(
        owned,
        (336, 180),
        &notice(1, "a", false),
        0.,
        true,
        6000.,
    )];
    visit(
        &mut slots,
        |s| {
            s.motion.frame(6000.).unwrap();
            Ok(())
        },
        |_| {},
    );
    assert!(slots.is_empty());
    assert!(weak.upgrade().is_none())
}
#[test]
fn sticky_survives_and_hover_holds_every_card_then_gives_grace() {
    let mut cards = vec![slot(1, "a", true), slot(2, "b", false)];
    cards[0].hover = true;
    hover(&mut cards, 6200.);
    for c in &mut cards {
        assert_eq!(c.motion.frame(20000.).unwrap().alpha, 1.);
        assert!(c.motion.paused)
    }
    cards[0].hover = false;
    hover(&mut cards, 20000.);
    assert_eq!(cards[1].motion.wait_ms(20000.), Some(model::HOVER_GRACE_MS));
    assert_eq!(cards[0].motion.wait_ms(20000.), None);
    assert_eq!(cards[0].motion.frame(1e9).unwrap().alpha, 1.);
}
#[test]
fn replacement_is_delayed_and_counts_as_shown_even_when_superseded_early() {
    let mut cards = vec![slot(1, "a", false)];
    let (_, delay) = admit(&mut cards, slot(2, "a", true), 0.);
    assert_eq!(delay, model::SWAP_MS);
    assert_eq!(cards[0].motion.frame(100.).unwrap().alpha, 0.);
    let mut events = vec![];
    visit(
        &mut cards,
        |s| {
            s.motion.frame(131.).unwrap();
            Ok(())
        },
        |a| events.push(a),
    );
    assert_eq!(cards.len(), 1);
    assert_eq!(
        events,
        [Action::NoticeComplete {
            id: 1.into(),
            shown: true
        }]
    );
}
#[test]
fn three_live_cards_retarget_the_slide_on_a_smaller_monitor() {
    let mut cards = vec![];
    for id in 1..=4 {
        admit(&mut cards, slot(id, "", false), 0.);
        restack(&mut cards, screen(), 0., 0.)
    }
    assert_eq!(cards.iter().filter(|s| s.living()).count(), 3);
    assert!(cards[1].motion.slide().is_some());
    let second = Screen {
        dpi: 144.,
        work: [-1200, 0, 0, 340],
        whole: [-1200, 0, 0, 380],
        anchor: Some([-100, 341, -80, 366]),
    };
    restack(&mut cards, second, 500., 0.);
    assert_eq!(cards.iter().filter(|s| s.living()).count(), 1);
    assert!(cards[0].motion.place(1000.).unwrap()[0] < 0);
    assert_eq!(second.scale(2.), 1.5);
    assert_eq!(screen().scale(2.), 2.);
}
#[test]
fn each_notice_in_a_burst_gets_a_frame() {
    #[derive(Default)]
    struct Burst(Vec<Slot<()>>, Vec<Action>);
    impl Surfaces for Burst {
        fn start(&mut self, _: &Value) {}
        fn snapshot(&mut self, _: &Value, _: &Value) {}
        fn settings(&mut self, _: &Value) {}
        fn strings(&mut self, _: &Value) {}
        fn close(&mut self) {}
        fn notice(&mut self, v: &Value) {
            admit(
                &mut self.0,
                Slot::new((), (300, 100), v, 0., true, 6000.),
                0.,
            );
            restack(&mut self.0, screen(), 0., 0.);
        }
        fn paint_cards(&mut self) {
            visit(
                &mut self.0,
                |s| {
                    assert!(s.motion.place(0.).is_some());
                    s.seen = s.motion.frame(0.).unwrap().alpha >= 1.;
                    Ok(())
                },
                |a| self.1.push(a),
            );
        }
    }
    let mut burst = Burst::default();
    for id in 1..=4 {
        deliver(
            &object([
                ("kind", "notice".into()),
                (
                    "notice",
                    object([("id", id.into()), ("key", id.to_string().into())]),
                ),
            ]),
            &mut burst,
        );
    }
    burst.paint_cards();
    assert_eq!(
        burst.1,
        (1..=4)
            .map(|id| Action::NoticeComplete {
                id: id.into(),
                shown: true
            })
            .collect::<Vec<_>>()
    );
}

#[test]
fn ledger_focus_deadline() {
    let ms = Duration::from_millis;
    let mut f = Follow::default();
    f.shown(Some(1), ms(0));
    f.shown(Some(2), ms(200));
    f.shown(None, ms(300));
    assert_eq!(f.poll(ms(500), || panic!(), |_, _| panic!()), Some(ms(200)));
    let mut seen = vec![];
    assert_eq!(f.poll(ms(700), || Some(3), |a, b| seen.push((a, b))), None);
    assert_eq!(seen, [(1, 3)]);
    assert_eq!(f.poll(ms(800), || panic!(), |_, _| panic!()), None);
    f.shown(Some(4), ms(900));
    assert_eq!(f.poll(ms(1400), || None, |_, _| panic!()), None);
}

#[test]
fn a_reused_place_cannot_return_on_hover() {
    let mut cards = vec![slot(1, "a", false)];
    let now = model::ENTRANCE_MS + 6001.;
    cards[0].motion.frame(now).unwrap();
    assert_eq!(cards[0].motion.phase, "exit");
    admit(&mut cards, slot(2, "b", true), now);
    restack(&mut cards, screen(), now, 0.);
    cards[0].hover = true;
    hover(&mut cards, now + 1.);
    assert_eq!(cards.iter().filter(|s| s.living()).count(), 1);
}

#[test]
fn tray_pending_cancel_survives_a_burst_and_can_show_failure() {
    for next in ["a", "d"] {
        let (actions, completed) = crate::stage::actions();
        let mut stack = Stack::new(actions);
        let icon = crate::stage::icon();
        let make = |id, key| {
            let mut n = notice(id, key, true);
            crate::plan::set(
                &mut n,
                "view",
                decode(r#"{"title":"Example","locale":"en","line":"Waiting","actions":[]}"#),
            );
            n
        };
        stack.add(&make(1, "a"), &icon).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        stack.slots[0].body.pending_for_test(rx);
        for (id, key) in [(2, "b"), (3, "c"), (4, next)] {
            stack.show(&make(id, key), &icon);
        }
        let old = stack
            .slots
            .iter_mut()
            .find(|s| s.key == "a" && s.id == Some(1.into()))
            .unwrap();
        assert!(old.living());
        assert_eq!(
            completed
                .recv_timeout(std::time::Duration::from_secs(2))
                .unwrap(),
            Action::NoticeComplete {
                id: 4.into(),
                shown: false
            }
        );
        tx.send(Value::Null).unwrap();
        assert!(old.messages(&stack.actions, 100.));
        assert!(old.body.failed_for_test());
    }
}

#[test]
fn a_countdown_is_withdrawn_when_the_watcher_leaves_grace() {
    let (actions, _) = crate::stage::actions();
    let mut stack = Stack::new(actions);
    let mut icon = crate::stage::icon();
    let notice = decode(
        r#"{"id":1,"stays":true,"key":"power_grace","view":{"title":"Example","locale":"en","line":"Waiting","actions":[]}}"#,
    );
    stack.add(&notice, &icon).unwrap();
    let clock = Clock::new(car_ui::clock::Motion::All);
    icon.content.snapshot = decode(r#"{"power_countdown":true}"#);
    // The host drains both snapshots before the next paint.
    stack.snapshot(&icon.content.snapshot);
    assert!(stack.slots[0].living());
    icon.content.snapshot = decode(r#"{"power_countdown":false}"#);
    stack.snapshot(&icon.content.snapshot);
    stack.step(&clock, &icon);
    assert!(!stack.slots.iter().any(Slot::living));
}

#[test]
fn presence_lock_returns_unseen_cards_only_once() {
    let (actions, completed) = crate::stage::actions();
    let mut stack = Stack::new(actions);
    let mut icon = crate::stage::icon();
    let notice = decode(
        r#"{"id":1,"stays":true,"view":{"title":"Example","locale":"en","line":"Waiting","actions":[]}}"#,
    );
    stack.add(&notice, &icon).unwrap();
    let clock = Clock::new(car_ui::clock::Motion::All);
    icon.message(car_platform::ui::tray::Message::Session(7), false);
    stack.step(&clock, &icon);
    assert!(stack.slots.is_empty());
    icon.message(car_platform::ui::tray::Message::Session(8), false);
    stack.step(&clock, &icon);
    assert_eq!(
        completed.recv_timeout(Duration::from_secs(2)).unwrap(),
        Action::NoticeComplete {
            id: 1.into(),
            shown: false
        }
    );
    assert!(completed.try_recv().is_err());
}

#[test]
fn a_failed_reply_while_locked_is_available_on_return() {
    use car_platform::ui::tray::Message;
    let (actions, completed) = crate::stage::actions();
    let mut stack = Stack::new(actions);
    let mut icon = crate::stage::icon();
    let notice = decode(
        r#"{"id":1,"stays":true,"view":{"title":"Example","locale":"en","line":"Waiting","actions":[]}}"#,
    );
    stack.add(&notice, &icon).unwrap();
    let clock = Clock::new(car_ui::clock::Motion::All);
    let (tx, rx) = std::sync::mpsc::channel();
    stack.slots[0].body.pending_for_test(rx);
    stack.slots[0].seen = true;
    icon.message(Message::Session(7), false);
    stack.step(&clock, &icon);
    tx.send(Value::Null).unwrap();
    stack.step(&clock, &icon);
    assert!(stack.slots[0].body.suspended());
    icon.message(Message::Session(8), false);
    stack.epoch -= Duration::from_secs(1);
    stack.step(&clock, &icon);
    assert!(!stack.slots[0].body.suspended());
    assert!(stack.slots[0].body.failed_for_test());
    assert_eq!(
        completed.recv_timeout(Duration::from_secs(2)).unwrap(),
        Action::NoticeComplete {
            id: 1.into(),
            shown: true
        }
    );
    assert!(completed.try_recv().is_err());
}
