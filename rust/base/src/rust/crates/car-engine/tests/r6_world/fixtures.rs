use super::*;
pub fn for_thread(id: Value) -> Row {
    row(vec![
        (
            "interruption_id",
            Value::from("00000000000000000000000000000000000000000000000000000000000000a1"),
        ),
        ("thread_id", id),
        ("state", Value::from("waiting_retry")),
        ("category", Value::from("server_5xx")),
        ("marker", Value::from("[codex-auto-resume:00000000a1]")),
    ])
}

pub(super) struct Clock;
impl LocalClock for Clock {
    fn localtime(&self, _seconds: f64) -> Py<Tm> {
        panic!("unexpected localtime")
    }
    fn mktime(
        &self,
        _year: i64,
        _mon: i64,
        _mday: i64,
        _hour: i64,
        _min: i64,
        _sec: i64,
    ) -> Py<f64> {
        panic!("unexpected mktime")
    }
}
pub(super) struct Paths;
impl Os for Paths {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
    fn is_junction(&self, _path: &Path) -> bool {
        false
    }
    fn normcase(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn abspath(&self, text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
    fn resolve(&self, text: &[u16]) -> Result<Vec<u16>, &'static str> {
        Ok(text.to_vec())
    }
}

impl car_scheduler::Source for World {
    fn marker_rows(&self, _: &str, _: &str) -> Py<Vec<Map>> {
        self.note("marker_rows");
        if self.history_down.get() {
            return Err("OSError");
        }
        Ok(self.receipt.borrow().iter().cloned().collect())
    }
    fn queued_rows(&self, _: &str, _: &str) -> Py<Vec<Map>> {
        self.note("queued_rows");
        if self.visible.get() {
            return Ok(vec![row(vec![("id", "q".into())])]);
        }
        if self.queue_down.get() {
            return Err("OSError");
        }
        Ok(Default::default())
    }
    fn queue_row(&self, _: &str, queue: &str, _: &str) -> Py<Map> {
        self.note("queue_row");
        if self.stored_queue.as_deref() == Some(queue) {
            return Ok(row(vec![
                ("exists", Value::Bool(true)),
                ("has_marker", Value::Bool(true)),
            ]));
        }
        Ok(Default::default())
    }
    fn later_turns(
        &self,
        _: &str,
        ordinal: &Value,
        after_turn: Option<&str>,
        _: &str,
    ) -> Py<Vec<Map>> {
        self.after
            .replace(Some((ordinal.clone(), after_turn.map(str::to_owned))));
        self.note("later_turns");
        Ok(self.receipt.borrow().iter().cloned().collect())
    }
    fn foreign_queued(&self, _: &str, _: &str) -> Py<i64> {
        self.note("foreign_queued");
        let saw = |name: &str| self.calls.borrow().iter().any(|s| s == name);
        if saw("send") {
            self.note("drained");
        }
        let opening = saw("opening") || saw("submission_guard");
        let arrived = opening && self.during_preflight == Some("channel_queue");
        Ok(i64::from(self.changed("queued") || arrived))
    }
}

impl World {
    /// Whether this look, the `flash`th from now, is the only one that sees the message queued.
    pub(super) fn queue_flash(&self) -> bool {
        let left = self.flash.get().map(|n| n - 1);
        self.flash.set(left.filter(|n| *n > 0));
        left == Some(0)
    }

    pub(super) fn changed(&self, name: &str) -> bool {
        self.during_preflight == Some(name) && self.calls.borrow().iter().any(|call| call == "send")
    }

    pub(super) fn note(&self, name: &str) {
        self.calls.borrow_mut().push(name.to_owned());
        assert!(!self.explode, "{name}");
    }

    pub(super) fn busy_reimbursement(&self, changes: &Row) -> bool {
        if self.during_preflight != Some("delay") || !changes.contains_key("gate_eval_at") {
            return false;
        }
        self.note("refund_attempt");
        self.calls
            .borrow()
            .iter()
            .filter(|c| *c == "refund_attempt")
            .count()
            == 1
    }

    pub(super) fn release(
        &self,
        _: &str,
        target: &str,
        reason: &str,
        _: f64,
        _: Option<f64>,
    ) -> Py<bool> {
        if self.changed("daemon") {
            assert_eq!((target, reason), ("waiting_for_app", "engine_incompatible"));
        }
        self.note("release_claim");
        if self.during_preflight == Some("refund") {
            self.current
                .borrow_mut()
                .as_mut()
                .unwrap()
                .insert("state".into(), target.into());
            return Ok(true);
        }
        if self.during_preflight == Some("busy_refund") {
            if self
                .calls
                .borrow()
                .iter()
                .filter(|call| *call == "release_claim")
                .count()
                == 1
            {
                return Err("StoreError");
            }
            self.current
                .borrow_mut()
                .as_mut()
                .unwrap()
                .insert("state".into(), target.into());
            return Ok(true);
        }
        Ok(Default::default())
    }
}
