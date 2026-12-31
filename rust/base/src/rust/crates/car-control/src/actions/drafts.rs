//! A save confirms these words for the selected home only.
use super::*;
use crate::oncewords::{OnceWords, Put};

impl Control {
    /// `set_once_words(interruption_id, thread_id, text)`: words for this time for one exact waiting recovery, or
    /// taken away (None, or nothing but spaces).
    pub fn set_once_words(&self, id: &Value, thread: &Value, text: &Value) -> Res<Value> {
        let key = interruption_id(id)?;
        let thread = thread_id(thread)?;
        let held = OnceWords::of(&self.paths.once_words_file, &*self.host);
        let blank = match text {
            Value::Null => true,
            Value::Str(each) => each
                .as_str()
                .is_some_and(|plain| car_machine::pytext::strip(plain).is_empty()),
            _ => false,
        };
        let reply = |set: bool| {
            object(vec![
                ("interruption_id", Value::from(key.as_str())),
                ("thread_id", Value::from(thread.as_str())),
                ("set", Value::Bool(set)),
            ])
        };
        let still_waiting = || -> Res<Row> {
            let row = bound_record(&self.open_current()?, &key, &thread)?;
            if pyval::truthy(get(&row, "cancel_requested")) {
                return refuse("that recovery was cancelled", "cancel_requested");
            }
            if among(&row, CLAIMED) {
                return refuse("that recovery is being sent now", "being_sent");
            }
            if among(&row, OBSERVING) {
                return refuse("that recovery is already running in Codex", "observing");
            }
            if !among(&row, WAITING) {
                return refuse("that recovery is already in Codex", "in_flight");
            }
            Ok(row)
        };
        let result = if blank {
            held.clear(&key, || {
                if record(&self.open_current()?, &key)?.is_some_and(|row| among(&row, CLAIMED)) {
                    return refuse("that recovery is being sent now", "being_sent");
                }
                Ok(())
            })
        } else {
            self.validated_text(text)?;
            let row = still_waiting()?;
            let folder = match text_of(&row, "home_key") {
                Some(key) if !key.is_empty() => key.to_owned(),
                _ => car_policy::settings::homes::key(
                    &*self.host.os(),
                    &Str::from(self.host.codex_home()),
                )
                .map_err(|class| Failure::Other(class.into()))?,
            };
            held.in_home(&folder)
                .put(&key, text, None, || still_waiting().map(drop))
        };
        match result {
            Ok(true) => Ok(reply(!blank)),
            Ok(false) => refuse("the state is busy", "state_busy"),
            Err(Put::Guard(failure)) => Err(failure),
            Err(Put::Raised(class)) => Err(Failure::Other(class.to_owned())),
            Err(Put::Words(error)) => match error.code.as_str() {
                "too_many_messages" => refuse(error.message, "too_many_messages"),
                "state_busy" => refuse("the state is busy", "state_busy"),
                _ => refuse(error.message, "request_failed"),
            },
        }
    }
}
