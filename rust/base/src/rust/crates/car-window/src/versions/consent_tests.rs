use super::*;

#[test]
fn deleting_saved_accounts_needs_a_new_choice_on_each_confirmation() {
    let fake = Fake::default();
    let mut h = Harness::default();
    for (index, (listing, consent)) in [(CHANGE, Some(true)), (LISTED, None), (CHANGE, Some(false))]
        .into_iter()
        .enumerate()
    {
        let mut p = fake.prepared_for(&mut h, listing);
        let d = build(&mut p);
        assert_eq!(d.tree.widget(d.accept.unwrap()).unwrap().name(), "Install");
        assert_eq!(d.tree.widget(d.cancel.unwrap()).unwrap().name(), "Not now");
        assert_eq!(d.focus, d.cancel);
        assert_eq!(d.checked(), consent.map(|_| false));
        if let Some(id) = d.choice {
            assert_eq!(
                d.tree.widget(id).unwrap().name(),
                "Also delete the Codex accounts you saved for switching"
            );
        }
        assert_eq!(fake.picked.borrow().len(), index);
        p.finish(
            ResultOf::Dialog(Action::Accept, consent),
            &h.data,
            &mut h.out,
        );
        assert!(p.setup().is_some());
        assert!(p.setup().is_none());
        assert_eq!(fake.picked.borrow().len(), index + 1);
    }
    let calls = fake.picked.borrow();
    assert_eq!(
        calls[0].flags,
        [
            "-Pick",
            "0.6.22-beta",
            "-Edition",
            "Standard",
            "-Force",
            "-DeleteSavedAccounts"
        ]
    );
    assert_eq!(calls[1].flags, ["-Pick", "0.6.13", "-Edition", "Standard"]);
    assert_eq!(
        calls[2].flags,
        ["-Pick", "0.6.22-beta", "-Edition", "Standard", "-Force"]
    );
}

/// Replay the four close paths in different orders. No native window or installer.
#[test]
fn closing_a_picker_disconnects_late_replies_and_releases_its_owner() {
    use car_ui::{
        clock::{Clock, Motion},
        dialog::Fade,
    };
    use std::time::Duration;
    let mut reached = [0; 4];
    for order in [[1, 0, 3, 2], [2, 3, 1, 0], [3, 1, 2, 0], [0, 2, 1, 3]] {
        for action in order {
            reached[action] += 1;
            let fake = Fake::default();
            let owner = Rc::downgrade(&fake.picked);
            let mut h = Harness::default();
            let mut p = if action == 0 {
                let mut picker = fake.new_picker("en");
                let mut listing = build(&mut picker);
                h.step(&mut picker, &mut listing, 0, None, None);
                assert_eq!(fake.listed.borrow().len(), 1);
                picker
            } else {
                let picker = fake.prepared(&mut h);
                let clock = Clock::new(if action == 1 {
                    Motion::Nothing
                } else {
                    Motion::All
                });
                let mut fade = Fade::default();
                assert_eq!(fade.step(&clock), if action == 1 { 255 } else { 0 });
                assert_eq!(fade.moving(), action != 1);
                for frame in 1..=11 {
                    clock.tick(Duration::from_millis(15 * frame));
                    fade.step(&clock);
                }
                assert!(!fade.moving());
                clock.tick(Duration::from_secs(2));
                assert_eq!(fade.step(&clock), 255);
                picker
            };
            let question = build(&mut p);
            if action != 0 {
                assert_eq!(question.checked(), Some(false));
                assert_eq!(question.focus, question.cancel);
            }
            p.finish(
                ResultOf::Dialog(
                    if action == 3 {
                        Action::Accept
                    } else {
                        Action::Cancel
                    },
                    Some(true),
                ),
                &h.data,
                &mut h.out,
            );
            if action == 0 {
                let (_, reply) = fake.listed.borrow_mut().pop().unwrap();
                assert!(
                    reply.send(done(End::Done(0), CHANGE)).is_err(),
                    "late listing reached a dismissed picker"
                );
            }
            assert_eq!(p.setup().is_some(), action == 3);
            assert!(p.setup().is_none());
            assert_eq!(fake.picked.borrow().len(), usize::from(action == 3));
            drop(question);
            drop(p);
            drop(fake);
            assert!(
                owner.upgrade().is_none(),
                "picker retained on close path {action}"
            );
        }
    }
    assert_eq!(reached, [4; 4]);
}

/// Each plant owns a real object until after the same checks that run on a clean close.
/// The dialog, the pending listing and the picker can outlive one another.
#[test]
fn a_late_reply_a_retained_dialog_and_an_early_close_are_distinguished() {
    for (plant, expected) in [
        (0, &[][..]),
        (1, &["late listing"][..]),
        (2, &["dialog retained"][..]),
        (3, &["picker retained"][..]),
        (
            4,
            &["late listing", "dialog retained", "picker retained"][..],
        ),
    ] {
        let mut h = Harness::default();
        let fake = Fake::default();
        let mut p = fake.new_picker("en");
        let mut dialog = build(&mut p);
        h.step(&mut p, &mut dialog, 0, None, None);
        let (_, reply) = fake.listed.borrow_mut().pop().unwrap();
        let saved = matches!(plant, 1 | 4).then(|| p.rx.take().unwrap());
        p.finish(ResultOf::Dialog(Action::Cancel, None), &h.data, &mut h.out);
        let mut problems = vec![];
        if reply.send(done(End::Done(0), CHANGE)).is_ok() {
            problems.push("late listing");
        }
        assert!(p.picker.is_none(), "dismissed table still attached");
        let dialog = Rc::new(dialog);
        let view = Rc::downgrade(&dialog);
        let runner = Rc::downgrade(&fake.picked);
        drop(fake);
        let held_view = matches!(plant, 2 | 4).then_some(dialog);
        let held_picker = matches!(plant, 3 | 4).then_some(p);
        if view.upgrade().is_some() {
            problems.push("dialog retained");
        }
        if runner.upgrade().is_some() {
            problems.push("picker retained");
        }
        assert_eq!(problems, expected);
        drop((saved, held_view, held_picker));
        assert!(view.upgrade().is_none() && runner.upgrade().is_none());
    }
}
