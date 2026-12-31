use super::*;

impl Control {
    /// `cancel_interruption(interruption_id, actor="gui")`: one exact interruption stopped, and what continues it.
    /// Retried while the watcher is writing, for CANCEL_RETRY_SECONDS.
    pub fn cancel_interruption(&self, id: &Value, actor: &str) -> Res<Value> {
        let key = interruption_id(id)?;
        let deadline = self.host.monotonic() + CANCEL_RETRY_SECONDS;
        let (result, row) = loop {
            // A notification may outlive an installation. Only its exact cancellation
            // can use the older store here, just as in the notification history handler.
            let store = self.open(actor == "toast")?;
            let attempt = match &store {
                State::Legacy(older) => match older.cancel_for_notice(&key, self.host.now()) {
                    Ok(Some((thread, changed, requested))) => {
                        let effect = if requested {
                            "cancel_requested"
                        } else {
                            "cancelled"
                        };
                        return Ok(object(vec![
                            ("thread_id", thread.into()),
                            ("changed", changed.into()),
                            (
                                "effects",
                                object(if changed {
                                    vec![(&key, effect.into())]
                                } else {
                                    vec![]
                                }),
                            ),
                        ]));
                    }
                    Ok(None) => return Err(no_such()),
                    Err(error) => Err(error),
                },
                // Retry a StoreError from the cancel or its following read.
                State::Current(current) => current
                    .cancel_interruption(&key, self.host.now(), actor)
                    .and_then(|result| match result {
                        Some(result) => {
                            self.host
                                .after_cancel(self.paths.path(Which::StateDir), &key);
                            current.get(&key).map(|row| Some((result, row)))
                        }
                        None => Ok(None),
                    }),
            };
            match attempt {
                Ok(None) => return Err(no_such()),
                Ok(Some((result, Some(row)))) => break (result, row),
                // F10 (AUDIT-v0628): a record gone between the cancel and the read after it is one that is no more -
                // the refusal for an interruption that does not exist - where v0.6.26 answered the generic refusal
                // (a TypeError reading its row) for a cancel that had worked.
                Ok(Some((_, None))) => return Err(no_such()),
                Err(StoreError::Store(..)) => {
                    drop(store);
                    if self.host.monotonic() >= deadline {
                        return refuse(
                            "the state is busy; the cancel was not recorded",
                            "state_busy",
                        );
                    }
                    self.host.sleep(CANCEL_PAUSE_SECONDS);
                }
                Err(other) => return Err(from_store(other)),
            }
        };
        let changed = pyval::truthy(get(&result, "changed"));
        let effects = get(&result, "effects").clone();
        let requested = match &effects {
            Value::Object(map) => map
                .values()
                .any(|effect| pyval::text(effect) == Some("cancel_requested")),
            _ => false,
        };
        let message = if !changed {
            "already finished; nothing to stop"
        } else if requested && car_config::names::IS_CODEX {
            concat!(
                "cancelled; a continuation already handed to ",
                car_config::product_text!(app),
                " is withdrawn if it is still queued, and one already running is not stopped"
            )
        } else if requested {
            "cancellation requested; a continuation may already have started"
        } else {
            "cancelled"
        };
        Ok(object(vec![
            ("interruption_id", Value::from(key.as_str())),
            ("thread_id", get(&row, "thread_id").clone()),
            ("state", get(&row, "state").clone()),
            ("changed", get(&result, "changed").clone()),
            ("effects", effects),
            ("message", Value::from(message)),
        ]))
    }
}
