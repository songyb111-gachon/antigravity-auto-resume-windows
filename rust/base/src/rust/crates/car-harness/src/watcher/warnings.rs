//! Scripted homes and notification queue for watcher-loop tests.
use super::*;
use car_watcher::homes::{HomeRun, Homes};

struct Local;
impl HeldLock for Local {
    fn identity(&self) -> Option<String> {
        None
    }
    fn held(&self) -> bool {
        true
    }
    fn exit(&mut self) {}
}
impl HomeBackend for Local {
    fn app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
}

impl ScriptWorld {
    // Label-loop scripts have always opted in to notices. An explicit
    // switch in a scenario wins, including the product's off setting.
    pub(super) fn scripted_settings(&self) -> Value {
        let mut values = field(&self.whole, "values").clone();
        if (self.whole.contains_key("passed") || self.whole.contains_key("extra_passed"))
            && let Value::Object(m) = &mut values
        {
            m.entry("notify_needs_you".into())
                .or_insert(Value::Bool(true));
        }
        values
    }

    pub(super) fn queue(&self, event: &str, detail: Map, last: bool) -> Res<bool> {
        call(
            &self.calls,
            vec![
                "notice".into(),
                event.into(),
                Value::Object(detail),
                Value::Bool(last),
            ],
        );
        // F15: a scripted notice that raises (the reference's notifier failing once), after the call is recorded.
        let answer = self.script.next("notices", Value::Null);
        match raised(&answer) {
            Some(failed) => Err(failed),
            None => Ok(answer != Value::Bool(false)),
        }
    }

    pub(super) fn add_scripted_homes(&self, homes: &mut Homes) {
        if !self.whole.contains_key("extra_passed") {
            return;
        }
        for (key, (path, alias)) in Homes::configured(self) {
            homes.runs.push(HomeRun {
                key,
                path,
                alias,
                lock: Rc::new(RefCell::new(Box::new(Local))),
                backend: Box::new(Local),
                engine: Box::new(ScriptEngine {
                    script: self.script.clone(),
                    calls: self.calls.clone(),
                    detection_failed: Some(false),
                    failures: vec![],
                    passed: Some(list(&self.whole, "extra_passed")),
                }),
                retiring: false,
                other_home: false,
                asked_at: 0.,
            });
        }
    }
}

impl ScriptWorld {
    pub(super) fn previous_warning_note(&self) -> Option<Value> {
        if !self.whole.contains_key("restart") {
            return None;
        }
        car_machine::json::from_slice(&std::fs::read(&self.self_check_file).ok()?).ok()
    }
    pub(super) fn offer_warnings(&mut self) {
        if let Some(surface) = self.whole.get("surface") {
            let added = car_policy::plug::Answer::Is(surface.clone());
            let calls = &self.calls;
            self.warnings
                .edition_notices(&added, &mut |event, _| {
                    call(calls, vec!["notice".into(), event.into()]);
                    Ok(())
                })
                .unwrap();
        }
    }
}
