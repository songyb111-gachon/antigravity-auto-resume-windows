use super::*;

fn paused() -> Core {
    let mut core = Core::new(Guarded::null());
    core.world.lock = Some(Arc::new(Mutex::new(())));
    core.queued(&[("attempt_count", 1.into())]);
    core.world.enabled.set(false);
    core
}

fn resume(world: &World) {
    world.enabled.set(true);
    world
        .rows
        .borrow_mut()
        .get_mut(KEY)
        .unwrap()
        .insert("withdraw_reason".into(), "paused".into());
}

#[test]
fn resume_during_delete_keeps_the_receipt_until_safe_release() {
    for during in [false, true] {
        let mut core = paused();
        if during {
            core.world.between.set(Some(resume));
        }
        core.at(1.);
        if !during {
            core.world.enabled.set(true);
        }
        assert_eq!(core.state(), "withdrawn_unconfirmed");
        assert_eq!(get(&core.row(), "withdraw_deleted"), &Value::Bool(true));
        core.at(300.);
        assert_eq!(core.world.released.get(), 0);
        core.at(302.);
        assert_eq!(core.world.released.get(), 1);
        assert_eq!(core.world.deleted.get(), 1);
    }
}

#[test]
fn resume_during_a_refusal_keeps_the_retry_deadline() {
    let mut core = paused();
    core.world.deletes.borrow_mut().push(false);
    core.world.between.set(Some(resume));
    core.at(1.).at(2.);
    assert_eq!(core.world.deleted.get(), 1);
    core.at(12.);
    assert_eq!(core.world.deleted.get(), 2);
    assert_eq!(core.state(), "withdrawn_unconfirmed");
}

#[test]
fn a_changed_submission_never_inherits_the_answer() {
    let changes: [fn(&World); 4] = [
        |w| {
            w.rows
                .borrow_mut()
                .get_mut(KEY)
                .unwrap()
                .insert("queue_id".into(), "other".into());
        },
        |w| {
            w.rows
                .borrow_mut()
                .get_mut(KEY)
                .unwrap()
                .insert("attempt_count".into(), 2.into());
        },
        |w| {
            w.rows
                .borrow_mut()
                .get_mut(KEY)
                .unwrap()
                .insert("state".into(), "turn_started".into());
        },
        |w| {
            w.rows
                .borrow_mut()
                .get_mut(KEY)
                .unwrap()
                .insert("submitted_at".into(), Value::Float(T0 + 1.));
        },
    ];
    for change in changes {
        let mut core = paused();
        core.world.between.set(Some(change));
        core.at(1.);
        assert_eq!(core.world.writes.get(), 0);
        assert_ne!(core.state(), "withdrawn_unconfirmed");
    }
}

#[test]
fn a_missing_item_without_a_receipt_stays_unproven_after_resume() {
    let mut core = paused();
    core.world.deletes.borrow_mut().push(false);
    core.world.between.set(Some(|w| {
        resume(w);
        w.queue.borrow_mut().clear();
    }));
    core.at(1.);
    assert_eq!(core.state(), "withdrawn_unconfirmed");
    assert_eq!(get(&core.row(), "withdraw_deleted"), &Value::Bool(false));
    core.at(302.);
    assert_eq!(core.world.released.get(), 0);
}

#[test]
fn a_cancel_while_deleting_keeps_proof_but_never_releases() {
    let mut core = paused();
    core.world.between.set(Some(|w| {
        resume(w);
        w.rows
            .borrow_mut()
            .get_mut(KEY)
            .unwrap()
            .insert("cancel_requested".into(), true.into());
    }));
    core.at(1.);
    assert_eq!(core.state(), "withdrawn_unconfirmed");
    assert_eq!(get(&core.row(), "withdraw_deleted"), &Value::Bool(true));
    assert_eq!(text_of(&core.row(), "withdraw_reason"), Some("cancel"));
    core.at(302.);
    assert_eq!(core.world.released.get(), 0);
}
