use super::*;

impl World {
    pub(super) fn during_delete(&self) {
        let Some(lock) = &self.lock else { return };
        let Ok(_held) = lock.try_lock() else {
            self.locked_deletes.set(self.locked_deletes.get() + 1);
            return;
        };
        if let Some(change) = self.between.take() {
            change(self);
        }
        if self.pause_during_delete.get() {
            self.enabled.set(false);
            self.rows
                .borrow_mut()
                .get_mut(KEY)
                .unwrap()
                .insert("withdraw_reason".into(), "paused".into());
        }
    }
}

#[test]
fn a_pause_during_delete_is_not_overwritten_by_the_old_receipt() {
    let mut core = Core::new(stub(true).0);
    core.world.lock = Some(Arc::new(Mutex::new(())));
    core.world.pause_during_delete.set(true);
    core.queued(&[]);
    core.at(WINDOW + 1.);
    assert_eq!(core.world.deleted.get(), 1);
    assert_eq!(text_of(&core.row(), "withdraw_reason"), Some("paused"));
    assert_eq!(core.world.released.get(), 0);
}

impl Source for World {
    fn marker_rows(&self, _: &str, proof: &str) -> Py<Vec<Map>> {
        if self.outage.get() {
            return Err("SourceError");
        }
        Ok(self
            .history
            .borrow()
            .iter()
            .filter(|(each, _)| each == proof)
            .map(|(_, row)| row.clone())
            .collect())
    }
    fn queued_rows(&self, thread: &str, proof: &str) -> Py<Vec<Map>> {
        if self.queue_outage.get() {
            return Err("SourceError");
        }
        Ok(self
            .queue
            .borrow()
            .iter()
            .filter(|(_, each, held)| each == thread && held == proof)
            .map(|(id, _, _)| row_of(&[("id", Value::from(id.as_str()))]))
            .collect())
    }
    fn queue_row(&self, _: &str, queue_id: &str, proof: &str) -> Py<Map> {
        let found = self
            .queue
            .borrow()
            .iter()
            .find(|(id, _, _)| id == queue_id)
            .map(|(_, _, held)| held == proof);
        Ok(row_of(&[
            ("exists", Value::Bool(found.is_some())),
            ("has_marker", Value::Bool(found == Some(true))),
        ]))
    }
    fn later_turns(&self, _: &str, _: &Value, _: Option<&str>, _: &str) -> Py<Vec<Map>> {
        if self.unreadable.get() {
            return Err("OSError");
        }
        Ok(if !self.later.borrow().is_empty() {
            self.later.borrow().clone()
        } else if self.undetermined.get() {
            vec![row_of(&[("kind", Value::from("undetermined"))])]
        } else {
            Vec::new()
        })
    }
    fn foreign_queued(&self, _: &str, _: &str) -> Py<i64> {
        Ok(0)
    }
}

fn conflicting(duplicate: bool) -> Core {
    let mut core = Core::new(stub(false).0);
    core.world.lock = Some(Arc::new(Mutex::new(())));
    core.queued(&[("recovery_client_id", "mine".into())]);
    let original = core.world.queue.borrow().clone();
    delivered(&core, 2);
    if duplicate {
        delivered(&core, 3);
    }
    *core.world.queue.borrow_mut() = original;
    core.world.deletes.replace(vec![false; 101]);
    core
}

#[test]
fn unchanged_ambiguity_does_not_rewrite_its_deadline() {
    let mut core = conflicting(false);
    for second in 0..100 {
        core.at(second as f64);
    }
    assert_eq!(core.world.writes.get(), 1);
    assert_eq!(core.world.deleted.get(), 0);
    core.world.enabled.set(false);
    core.at(100.);
    assert_eq!(core.world.deleted.get(), 1);
}

#[test]
fn successful_duplicate_cleanup_does_not_keep_writing_delete_deadlines() {
    let mut core = conflicting(true);
    core.world.deletes.replace(vec![true]);
    for second in 0..100 {
        core.at(second as f64);
    }
    assert_eq!(core.world.deleted.get(), 1);
    assert_eq!(core.world.writes.get(), 1);
}

#[test]
fn ordinary_and_returned_items_leave_dispatch_free_during_delete() {
    for outage in [false, true] {
        let mut core = Core::new(Guarded::null());
        core.world.lock = Some(Arc::new(Mutex::new(())));
        core.queued(&[]);
        let original = core.world.queue.borrow().clone();
        core.at(1.);
        assert_eq!(core.world.deleted.get(), 0);
        core.world.enabled.set(false);
        core.world.outage.set(outage);
        core.at(2.);
        assert_eq!(core.state(), "withdrawn_unconfirmed");
        assert_eq!(core.world.deleted.get(), 1);
        assert_eq!(core.world.locked_deletes.get(), 0);
        *core.world.queue.borrow_mut() = original;
        core.at(30.);
        assert_eq!(core.world.deleted.get(), 2);
        assert_eq!(core.world.locked_deletes.get(), 0);
        assert_eq!(core.state(), "submission_unknown");
        assert_eq!(core.world.released.get(), 0);
    }
}

#[test]
fn duplicate_cleanup_is_paced_outside_dispatch_but_pause_is_immediate() {
    let mut core = conflicting(true);
    for second in 0..100 {
        core.at(second as f64);
    }
    assert_eq!(core.world.deleted.get(), 10);
    assert_eq!(core.world.locked_deletes.get(), 0);
    assert!(core.world.writes.get() <= 10);
    core.world.enabled.set(false);
    core.at(99.5);
    assert_eq!(core.world.deleted.get(), 11);
}

fn delivered(core: &Core, ordinal: i64) {
    let turn = row_of(&[
        ("ordinal", Value::from(ordinal)),
        ("turn_id", "receipt".into()),
        ("starts_turn", Value::Bool(true)),
        ("client_id", "other".into()),
        ("kind", "ours".into()),
    ]);
    core.world
        .history
        .borrow_mut()
        .push((MARKER.into(), turn.clone()));
    core.world.later.borrow_mut().push(turn);
    core.world.queue.borrow_mut().clear();
}

#[test]
fn explicit_stops_find_the_original_despite_a_conflicting_history_row() {
    for cancel in [true, false] {
        for kind in ["client", "unset", "placement"] {
            let mut core = Core::new(stub(false).0);
            core.queued(&[
                ("cancel_requested", Value::Bool(cancel)),
                (
                    "recovery_client_id",
                    if kind == "client" { "mine" } else { "other" }.into(),
                ),
            ]);
            core.world.enabled.set(cancel);
            let original = core.world.queue.borrow().clone();
            delivered(&core, 2);
            *core.world.queue.borrow_mut() = original;
            if kind == "unset" {
                core.world.history.borrow_mut()[0]
                    .1
                    .insert("first_unset".into(), Value::Bool(true));
            }
            if kind == "placement" {
                core.world.later.borrow_mut().clear();
            }
            core.at(1.);
            assert_eq!(core.world.deleted.get(), 1, "{kind} {cancel}");
            core.at(400.);
            assert_eq!(core.world.released.get(), 0);
        }
    }
}

#[test]
fn ambiguous_history_keeps_only_a_live_queue_id() {
    for duplicate in [true, false] {
        let mut core = Core::new(stub(false).0);
        core.queued(&[("recovery_client_id", "mine".into())]);
        let queue = core.world.queue.borrow().clone();
        delivered(&core, 2);
        if duplicate {
            delivered(&core, 3);
        }
        *core.world.queue.borrow_mut() = queue;
        core.world.deletes.borrow_mut().push(false);
        core.world.deletes.borrow_mut().push(false);
        core.at(1.0).at(89_000.0);
        assert_eq!(text_of(&core.row(), "queue_id"), Some(QUEUE_ID));
        core.world.queue.borrow_mut().clear();
        core.at(90_000.0);
        assert_eq!(core.state(), "submission_unknown");
        assert_eq!(get(&core.row(), "queue_id"), &Value::Null);
    }
}

#[test]
fn a_later_part_can_have_a_smaller_slot() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[("ordinal", Value::from(2_i64 << 40))]);
    delivered(&core, 1_i64 << 40);
    core.at(1.0);
    assert_eq!(core.state(), "turn_started");
}

#[test]
fn a_person_before_the_receipt_in_a_higher_slot_is_seen() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[]);
    core.world.later.borrow_mut().push(row_of(&[
        ("ordinal", Value::from(2_i64 << 40)),
        ("turn_id", "person".into()),
        ("kind", "foreign".into()),
    ]));
    delivered(&core, 1_i64 << 40);
    core.at(1.0);
    assert_eq!(
        core.world.correlated.borrow()[0].1.as_deref(),
        Some("continuation_after_user_turn")
    );
}

#[test]
fn a_cancel_without_a_delete_receipt_still_follows_late_delivery() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[("cancel_requested", Value::Bool(true))]);
    core.world.queue.borrow_mut().clear();
    core.world.deletes.borrow_mut().push(false);
    let row = core.row();
    watch::withdraw(&mut core, &row, &[QUEUE_ID.into()], "cancel").unwrap();
    core.at(301.0);
    assert_eq!(core.state(), "submission_unknown");
    delivered(&core, 2);
    core.at(1300.0);
    assert_eq!(core.state(), "turn_started");
}

/// v0.6.26's T02b and T02e: our words inside a later turn somebody else started are theirs from then on; inside the
/// failed turn, or one before it, which no later turn is, they are no receipt that can be told.
#[test]
fn a_message_inside_somebody_elses_turn_is_handed_over_and_inside_the_failed_one_is_not_told() {
    for (later, state, reason) in [
        (true, "handed_over", "marker_not_turn_initiator"),
        (false, "submission_unknown", "ambiguous_receipt"),
    ] {
        let mut core = Core::new(stub(false).0);
        core.queued(&[]);
        let turn = row_of(&[
            ("ordinal", Value::from(if later { 2_i64 } else { 1 })),
            ("turn_id", "theirs".into()),
            ("starts_turn", Value::Bool(false)),
            ("kind", "foreign".into()),
        ]);
        core.world
            .history
            .borrow_mut()
            .push((MARKER.into(), turn.clone()));
        if later {
            core.world.later.borrow_mut().push(turn);
        }
        core.world.queue.borrow_mut().clear();
        core.at(1.0);
        assert_eq!(core.state(), state);
        if later {
            assert_eq!(core.world.correlated.borrow().len(), 1, "{reason}");
        } else {
            assert_eq!(text_of(&core.row(), "last_error"), Some(reason));
        }
    }
}

#[test]
fn an_unsettled_withdrawal_keeps_its_stop_if_the_item_returns() {
    for reason in ["paused_unknown", "observe_only_unknown", "projection_stale"] {
        let mut core = Core::new(stub(false).0);
        core.queued(&[
            ("state", "submission_unknown".into()),
            ("queue_id", Value::Null),
            ("withdraw_reason", reason.into()),
            ("withdrawn_at", Value::Float(T0)),
            ("last_error", "withdraw_unconfirmed".into()),
            ("next_retry_at", Value::Float(T0 + 900.)),
        ]);
        core.at(42.);
        assert_eq!(core.world.deleted.get(), 1, "{reason}");
        assert_eq!(core.state(), "withdrawn_unconfirmed");
    }
}

#[test]
fn only_readable_history_can_start_another_non_releasable_settlement() {
    for outage in [false, true] {
        for due in [false, true] {
            let mut core = Core::new(stub(false).0);
            let deadline = if due { T0 + 10. } else { T0 + 900. };
            core.queued(&[
                ("state", "submission_unknown".into()),
                ("queue_id", Value::Null),
                ("withdraw_reason", "paused_unknown".into()),
                ("withdrawn_at", Value::Float(T0)),
                ("last_error", "withdraw_unconfirmed".into()),
                ("next_retry_at", Value::Float(deadline)),
            ]);
            core.world.outage.set(outage);
            core.at(42.);
            assert_eq!(core.world.deleted.get(), 1);
            if outage {
                assert_eq!(core.state(), "submission_unknown");
                assert_eq!(get(&core.row(), "withdrawn_at"), &Value::Float(T0));
            } else {
                assert_eq!(core.state(), "withdrawn_unconfirmed");
                assert_eq!(get(&core.row(), "withdrawn_at"), &Value::Float(T0 + 42.));
            }
            core.world.outage.set(false);
            core.at(400.).at(2000.);
            assert_eq!(core.world.released.get(), 0);
        }
    }
}

#[test]
fn rollback_cannot_extend_a_failed_withdrawal() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[("cancel_requested", Value::Bool(true))]);
    core.world.deletes.borrow_mut().push(false);
    core.at(1.).at(2.);
    assert_eq!(core.world.deleted.get(), 1);
    core.at(-3599.);
    assert_eq!(core.world.deleted.get(), 2);
}

#[test]
fn a_reappearing_item_never_inherits_the_history_poll() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[
        ("state", "submission_unknown".into()),
        ("cancel_requested", Value::Bool(true)),
    ]);
    core.world.deletes.borrow_mut().push(false);
    core.at(1.);
    let old = std::mem::take(&mut *core.world.queue.borrow_mut());
    core.at(3.);
    assert_eq!(get(&core.row(), "queue_id"), &Value::Null);
    *core.world.queue.borrow_mut() = old;
    core.at(4.);
    assert_eq!(core.world.deleted.get(), 2);
}

#[test]
fn history_returning_does_not_accelerate_a_failed_delete() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[
        ("state", "submission_unknown".into()),
        ("queue_id", Value::Null),
        ("withdraw_reason", "paused_unknown".into()),
        ("withdrawn_at", Value::Float(T0)),
        ("last_error", "withdraw_unconfirmed".into()),
        ("next_retry_at", Value::Float(T0 + 900.)),
    ]);
    core.world.outage.set(true);
    core.world.deletes.borrow_mut().push(false);
    core.at(42.);
    assert_eq!(core.world.deleted.get(), 1);
    core.world.outage.set(false);
    core.at(43.);
    assert_eq!(core.world.deleted.get(), 1);
    core.at(53.);
    assert_eq!(core.world.deleted.get(), 2);
    assert_eq!(core.state(), "withdrawn_unconfirmed");
    core.at(400.);
    assert_eq!(core.world.released.get(), 0);
}

#[test]
fn a_returned_item_during_history_failure_is_never_released() {
    for enabled in [false, true] {
        for deleted in [false, true] {
            let mut core = withdrawn("paused", "paused", false);
            core.world.enabled.set(enabled);
            core.world.outage.set(true);
            core.world.deletes.borrow_mut().push(deleted);
            core.world
                .queue
                .borrow_mut()
                .push((QUEUE_ID.into(), THREAD.into(), MARKER.into()));
            core.at(101.0);
            assert_eq!(core.state(), "submission_unknown");
            assert_eq!(
                text_of(&core.row(), "last_error"),
                Some("withdraw_unconfirmed")
            );
            assert_eq!(core.world.deleted.get(), 1);
            core.at(102.0);
            assert_eq!(core.world.deleted.get(), 1);
            if !deleted && enabled {
                core.at(112.0);
                assert_eq!(core.world.deleted.get(), 2);
            }
            assert_eq!(core.state(), "submission_unknown");
            core.world.queue.borrow_mut().clear();
            // The queue can confirm absence even during a long history outage.
            core.at(1_100.0);
            assert_eq!(get(&core.row(), "queue_id"), &Value::Null);
            assert!(!watch::watch_needed(&core).unwrap());
            core.world.outage.set(false);
            core.world.enabled.set(true);
            core.at(90.0).at(400.0).at(1500.0);
            assert_eq!(core.state(), "submission_unknown");
            assert_eq!(core.world.released.get(), 0);
        }
    }
}
/// A continuation withdrawn at +10 s with `reason` stored and `shown` its last error, our delete confirmed; its item
/// back in Codex's queue at +100 s or not.
pub(super) fn withdrawn(reason: &str, shown: &str, back: bool) -> Core {
    let (plug, _) = stub(false);
    let mut core = Core::new(plug);
    core.queued(&[
        ("state", Value::from("withdrawn_unconfirmed")),
        ("withdraw_reason", Value::from(reason)),
        ("last_error", Value::from(shown)),
        ("withdrawn_at", Value::Float(T0 + 10.0)),
        ("withdraw_deleted", Value::Bool(true)),
    ]);
    core.world.queue.borrow_mut().clear();
    core.at(50.0);
    assert_eq!(core.state(), "withdrawn_unconfirmed", "{reason}");
    if back {
        core.world
            .queue
            .borrow_mut()
            .push((QUEUE_ID.into(), THREAD.into(), MARKER.into()));
    }
    core.at(100.0);
    core
}

#[test]
fn a_resume_preserves_the_take_back_but_only_a_certain_send_can_wait_again() {
    for (state, reason) in [
        ("queued", "paused"),
        ("submission_unknown", "paused_unknown"),
    ] {
        let mut core = Core::new(Guarded::null());
        core.queued(&[
            ("state", Value::from(state)),
            ("withdraw_reason", Value::from("paused")),
        ]);
        core.at(10.);
        assert_eq!(core.world.deleted.get(), 1);
        assert_eq!(text_of(&core.row(), "withdraw_reason"), Some(reason));
        assert_eq!(core.state(), "withdrawn_unconfirmed");
    }
}

#[test]
fn unreadable_history_cannot_delay_a_pause() {
    let mut core = Core::new(Guarded::null());
    core.queued(&[]);
    let row = core.row();
    core.world.unreadable.set(true);
    assert!(watch::withdraw_reason(&mut core, &row).is_err());
    core.world.enabled.set(false);
    assert_eq!(
        watch::withdraw_reason(&mut core, &row)
            .unwrap()
            .unwrap()
            .as_deref(),
        Some("paused")
    );
}

#[test]
fn an_overnight_history_outage_logs_only_its_edges_without_delaying_pause() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[]);
    // Keep the queue item past its ordinary five-minute expiry so
    // only the explicit pause below asks for it back.
    core.world.undetermined.set(true);
    core.world.outage.set(true);
    for second in 0..28_800 {
        core.at(second as f64);
    }
    assert_eq!(core.logs.len(), 1);
    assert_eq!(core.logs[0].0, "reconciliation_unavailable");
    core.world.outage.set(false);
    core.at(28_800.).at(28_801.);
    assert_eq!(core.logs.len(), 2);
    assert_eq!(core.logs[1].0, "reconciliation_available");
    core.world.outage.set(true);
    core.at(28_802.);
    assert_eq!(core.logs.len(), 3);
    core.world.enabled.set(false);
    core.at(28_803.);
    assert_eq!(core.world.deleted.get(), 1);
}

#[test]
fn history_warning_is_retried_until_written() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[]);
    core.world.outage.set(true);
    core.world.log_outage.set(true);
    core.at(0.);
    assert!(core.logs.is_empty());
    core.world.log_outage.set(false);
    core.at(1.).at(2.);
    assert_eq!(core.logs.len(), 1);
    assert_eq!(core.logs[0].0, "reconciliation_unavailable");
}

#[test]
fn history_outage_does_not_hide_a_queue_error_on_pause() {
    let mut core = Core::new(stub(false).0);
    core.queued(&[]);
    core.world.outage.set(true);
    core.at(0.).at(1.);
    assert_eq!(core.logs.len(), 1);
    core.world.enabled.set(false);
    core.world.queue_outage.set(true);
    core.at(2.);
    assert_eq!(core.logs.len(), 2);
    assert_eq!(core.logs[1].0, "reconciliation_unavailable");
    core.world.queue_outage.set(false);
    core.at(3.);
    assert_eq!(core.world.deleted.get(), 1);
}

#[test]
fn slow_duplicate_cleanup_waits_after_each_failed_try() {
    let mut core = conflicting(true);
    core.world.duration.set(25.);
    core.at(1.);
    assert_eq!(get(&core.row(), "next_retry_at"), &Value::Float(T0 + 36.));
    core.at(10.);
    assert_eq!(core.world.deleted.get(), 1);
    core.at(11.);
    assert_eq!(core.world.deleted.get(), 2);
}
