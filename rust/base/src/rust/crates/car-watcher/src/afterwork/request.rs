//! The live power port checks again at the Windows call. The final toast can take seconds.
use super::*;

pub(crate) struct AtRequest<P, F>(pub P, pub F);
impl<P: Powerdown, F: Fn() -> bool> Powerdown for AtRequest<P, F> {
    fn available(&self, action: &Value) -> Res<(bool, Option<String>)> {
        self.0.available(action)
    }
    fn other_sessions(&self) -> Res<Value> {
        self.0.other_sessions()
    }
    fn idle_seconds(&self) -> Res<Value> {
        self.0.idle_seconds()
    }
    fn last_error(&self) -> Res<Value> {
        self.0.last_error()
    }

    fn act(&self, action: &Value) -> Res<Value> {
        if (self.1)() {
            return Ok(Value::Null);
        }
        // Idle time describes only this session. Another sign-in could be using the PC.
        if self.other_sessions()? != Value::from(0) {
            return Ok("other_people".into());
        }
        if let Some(reason) =
            decision::judge_presence(action, &Value::from(0), &self.idle_seconds()?)
        {
            return Ok(reason.into());
        }
        if (self.1)() {
            return Ok(Value::Null);
        }
        self.0.act(action)
    }
}

impl PowerControl for car_control::Control {
    fn read_power_action(&self, now: f64) -> Res<(String, Value)> {
        let (why, document) = self.read_power_action_at(now)?;
        Ok((why.to_owned(), document))
    }
    fn power_batch_end(&self, nonce: &Value, result: &str, now: f64) -> Res<bool> {
        Ok(car_control::Control::power_batch_end(
            self,
            nonce,
            &Value::from(result),
            Some(now),
        ))
    }
    fn power_batch_finish(&self, nonce: &Value, now: f64) -> Res<Option<String>> {
        Ok(car_control::Control::power_batch_finish(self, nonce, Some(now)).map(str::to_owned))
    }
    fn power_withheld(&self, finished: f64, by_person: bool, now: f64) -> Res<bool> {
        Ok(car_control::Control::power_withheld(
            self, finished, by_person, now,
        ))
    }
    fn power_refused(&self, now: f64) -> Res<bool> {
        Ok(car_control::Control::power_refused(self, Some(now)))
    }
    fn power_show(&self, nonce: &Value, shown: &Value) -> Res<bool> {
        Ok(car_control::Control::power_show(self, nonce, shown, None))
    }
    fn plug_power(&self, facts: &Value) -> Res<Option<Value>> {
        Ok(self.plug().power(facts))
    }
}

/// The last notice may take seconds. Recheck both Codex and recoveries after it.
pub(super) fn still_idle(look: &mut Look, threads: &[String], now: f64) -> Res<bool> {
    let Some(engine) = look.engine.as_deref_mut() else {
        return Ok(false);
    };
    if decision::judge_activity(&engine.activity(threads)?).is_some() {
        return Ok(false);
    }
    let window = follow_window(Some(engine));
    for row in look.store.all_records()? {
        let row = Value::Object(row);
        if decision::is_open(&row).map_err(py)?
            || car_machine::domain::states::still_followed(&row, &Value::Float(now), &window)
                .map_err(py)?
        {
            return Ok(false);
        }
    }
    Ok(homes_known(look) && !AfterWork::paused(look.store, look.settings, look.managed)?)
}

pub(super) fn homes_known(look: &Look) -> bool {
    use car_policy::settings::{self, homes};
    let path = look.store.state_dir.join(car_config::names::SETTINGS_FILE);
    let Ok(_held) = settings::hold(&path) else {
        return false;
    };
    let Ok(saved) = settings::read_for_power(&car_control::host::PlatformOs, &path) else {
        return false;
    };
    let listed = |value: &Value| match field(value, homes::FIELD) {
        Value::Null => Value::Array(vec![]),
        other => other,
    };
    listed(&Value::Object(saved)) == listed(look.settings)
        && car_control::aside::unresolved_homes(&look.store.state_dir).is_some_and(|s| s.is_empty())
}
impl AfterWork {
    /// `_start`: step 15 - a countdown, shown, said once, and logged.
    pub(super) fn start(&mut self, armed: &Value, now: f64, look: &Look) -> Res<()> {
        let grace = key(armed, "grace_seconds")?;
        let enabled_since = look.store.settings_facts()?.armed_at;
        let until = now + number(&grace)?;
        let nonce = key(armed, "nonce")?;
        let action = key(armed, "action")?;
        if !self.show(armed, shown_map("grace", None, Some(until)))? {
            return Ok(());
        }
        if let Err(error) = (look.notice)(
            GRACE,
            for_tasks(
                armed,
                map([
                    ("action", action.clone()),
                    ("until", Value::Float(until)),
                    ("nonce", nonce.clone()),
                ]),
            ),
            false,
        ) {
            self.shown = None;
            self.show(armed, shown_map("waiting", None, None))?;
            return Err(error);
        }
        let started = (self.clock)().max(now);
        let until = started + number(&grace)?;
        if started - now >= 1. && !self.show(armed, shown_map("grace", None, Some(until)))? {
            return Ok(());
        }
        self.countdown = Some(Countdown {
            enabled_since,
            nonce: nonce.clone(),
            started,
            last_look: started,
            until,
        });

        self.said = None;
        let seconds = Some(py_str(&grace));
        self.line("power_countdown", Some(py_str(&action)), seconds, look);
        Ok(())
    }

    /// `_finish`: step 16 - the end written first, under the lock; then the keep-awake request let go, the line, the
    /// last notice, and Windows asked, once.
    pub(super) fn finish(
        &mut self,
        armed: &Value,
        now: f64,
        look: &mut Look,
        threads: &[String],
    ) -> Res<()> {
        let running = self.countdown.take();
        let nonce = key(armed, "nonce")?;
        let Some(ended) = self.control.power_batch_finish(&nonce, now)? else {
            self.line(
                "power_countdown_ended",
                Some("unwritten".into()),
                None,
                look,
            );
            return Ok(());
        };
        self.forget();
        if ended != "done" {
            self.line("power_batch_ended", Some(ended), None, look);
            return Ok(());
        }
        let action = key(armed, "action")?;
        if let Some(waking) = look.waking.as_deref_mut() {
            crate::fail::quietly(|| {
                waking.let_go(look.log);
            });
        }
        self.line("power_now", Some(py_str(&action)), None, look);
        let _ =
            crate::fail::guarded(|| (look.notice)(NOW, map([("action", action.clone())]), true));
        let result = if AfterWork::paused(look.store, look.settings, look.managed).unwrap_or(true) {
            Ok("paused".into())
        } else if !still_idle(look, threads, (self.clock)()).unwrap_or(false)
            || running.is_some_and(|c| {
                look.store
                    .settings_facts()
                    .map_or(true, |s| s.armed_at != c.enabled_since)
            })
        {
            Ok(Value::Null)
        } else {
            crate::fail::guarded(|| self.port.act(&action))
        };
        if let Ok(reason) = &result
            && (matches!(reason, Value::Null)
                || matches!(
                    pyval::text(reason),
                    Some("person_active" | "paused" | "other_people" | "idle_unknown")
                ))
        {
            let person = matches!(pyval::text(reason), Some("person_active" | "paused"));
            self.control.power_withheld(now, person, (self.clock)())?;
            let why = pyval::text(reason).unwrap_or(STOPPING);
            self.line("power_countdown_ended", Some(why.into()), None, look);
        } else if !matches!(result, Ok(Value::Bool(true))) {
            let error = crate::fail::guarded(|| self.port.last_error()).unwrap_or(Value::Null);
            let error = match &error {
                Value::Int(_) if !pyval::less(&error, &Value::from(0)).unwrap_or(true) => {
                    py_str(&error)
                }
                _ => "?".to_owned(),
            };
            self.line("power_failed", None, Some(error), look);
            self.control.power_refused((self.clock)())?;
            raise(look, FAILED, map([("action", action)]));
        }
        Ok(())
    }
}
