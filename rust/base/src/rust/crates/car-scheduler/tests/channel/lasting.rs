use super::*;
impl Core {
    /// One continuation of the plug's channel, accepted into Codex's queue at T0.
    pub(super) fn queued(&self, extra: &[(&str, Value)]) {
        let mut row = row_of(&[
            ("interruption_id", Value::from(KEY)),
            ("thread_id", Value::from(THREAD)),
            ("state", Value::from("queued")),
            ("marker", Value::from(MARKER)),
            ("queue_id", Value::from(QUEUE_ID)),
            ("submitted_at", Value::Float(T0)),
            ("ordinal", Value::from(1_i64)),
            ("last_error", Value::Null),
            ("withdraw_reason", Value::Null),
            ("withdraw_failures", Value::from(0_i64)),
            ("cancel_requested", Value::Bool(false)),
        ]);
        merge(&mut row, &row_of(extra));
        self.world.rows.borrow_mut().insert(KEY.into(), row);
        self.world
            .queue
            .borrow_mut()
            .push((QUEUE_ID.into(), THREAD.into(), MARKER.into()));
    }
}
#[test]
fn slow_failure_waits_ten_seconds_after_the_attempt() {
    for failures in [0, 4, 5] {
        let mut c = Core::new(stub(false).0);
        c.queued(&[
            ("cancel_requested", true.into()),
            ("withdraw_failures", Value::from(failures as i64)),
            (
                "state",
                if failures == 5 {
                    "submission_unknown"
                } else {
                    "queued"
                }
                .into(),
            ),
        ]);
        c.world.deletes.borrow_mut().push(false);
        c.world.duration.set(25.);
        c.at(1.);
        assert_eq!(c.world.deleted.get(), 1);
        assert_eq!(get(&c.row(), "next_retry_at"), &Value::Float(T0 + 36.));
        c.at(10.);
        assert_eq!(c.world.deleted.get(), 1);
        c.at(11.);
        assert_eq!(c.world.deleted.get(), 2);
    }
}

#[test]
fn losing_the_confirmation_read_does_not_erase_the_wait() {
    let mut c = Core::new(stub(false).0);
    c.queued(&[("cancel_requested", true.into())]);
    c.world.lock = Some(Arc::new(Mutex::new(())));
    c.world.duration.set(25.);
    c.world.deletes.borrow_mut().push(false);
    c.world.between.set(Some(|w| w.queue_outage.set(true)));
    c.at(1.);
    assert_eq!(c.world.deleted.get(), 1);
    c.world.queue_outage.set(false);
    c.at(2.);
    assert_eq!(c.world.deleted.get(), 1);
    c.at(11.);
    assert_eq!(c.world.deleted.get(), 2);
}
