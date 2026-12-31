//! Isolated locks and transports for the scripted multi-home loop.
use super::*;
pub(super) struct Local(pub String);
impl HeldLock for Local {
    fn identity(&self) -> Option<String> {
        Some(self.0.clone())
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
    pub(super) fn test_lock(&self, path: &str) -> Result<Box<dyn HeldLock>, Adapter> {
        if !self.whole.contains_key("neighbors") {
            return Err(Adapter("home_lock_busy".into()));
        }
        Ok(Box::new(Local(path.into())))
    }
    pub(super) fn test_engine(&self, path: &str, exe: &str) -> Res<Box<dyn TickEngine>> {
        call(
            &self.calls,
            vec!["neighbor".into(), path.into(), exe.into()],
        );
        if path.ends_with("left") && self.changed_at("fault") && !self.changed_at("fixed") {
            return Err(Fault::named("AdapterError", ""));
        }
        Ok(Box::new(ScriptEngine {
            script: self.script.clone(),
            calls: self.calls.clone(),
            detection_failed: Some(false),
            failures: vec![],
            passed: None,
        }))
    }
}

struct Replaced {
    changed: bool,
    clock: Clock,
    after: f64,
    calls: Calls,
    exe: String,
    path: String,
}
impl HomeBackend for Replaced {
    fn app_identity(&mut self) -> Res<Value> {
        Ok(Value::Null)
    }
    fn refresh(&mut self, _now: f64, rebuild: &mut dyn FnMut() -> Res<()>) -> Res<()> {
        call(
            &self.calls,
            vec![
                "paired".into(),
                self.path.as_str().into(),
                self.exe.as_str().into(),
            ],
        );
        if self.changed && self.clock.now() >= self.after {
            rebuild()?;
            self.changed = false;
        }
        Ok(())
    }
}
impl ScriptWorld {
    pub(super) fn changed_at(&self, key: &str) -> bool {
        self.whole
            .get(key)
            .is_some_and(|v| self.clock.now() >= number(v))
    }
    pub(super) fn test_settings(&self) -> Value {
        if self.changed_at("edit") {
            Value::Null
        } else {
            field(&self.whole, "values").clone()
        }
    }
    pub(super) fn test_exe(&self) -> Option<String> {
        self.whole.contains_key("neighbors").then(|| {
            if self.changed_at("common") {
                "new.exe".into()
            } else {
                "test.exe".into()
            }
        })
    }
    pub(super) fn test_backend(&self, path: &str, exe: &str) -> Box<dyn HomeBackend> {
        Box::new(Replaced {
            changed: self.whole.contains_key("replace"),
            clock: self.clock.clone(),
            after: self.whole.get("replace").map_or(0., number),
            calls: self.calls.clone(),
            exe: exe.into(),
            path: path.into(),
        })
    }
    pub(super) fn test_default(&self) -> Res<Box<dyn TickEngine>> {
        call(&self.calls, vec!["build".into()]);
        if let Some(failed) = raised(&self.script.next("builds", Value::Null)) {
            return Err(failed);
        }
        Ok(Box::new(ScriptEngine {
            script: Rc::clone(&self.script),
            calls: Rc::clone(&self.calls),
            detection_failed: match field(&self.whole, "detection_failed") {
                Value::Bool(flag) => Some(*flag),
                _ => None,
            },
            failures: list(&self.whole, "failures"),
            passed: matches!(field(&self.whole, "passed"), Value::Array(_))
                .then(|| list(&self.whole, "passed")),
        }))
    }
}

impl ScriptWorld {
    pub(super) fn test_awake(&self) -> f64 {
        let elapsed = self.clock.now() - number(field(&self.whole, "clock"));
        let slept = self.whole.get("sleep").map_or(0., number);
        elapsed - if elapsed > 15. { slept } else { 0. }
    }
}
