//! Commit a replacement only when its engine and backend are both ready.
use super::*;
use crate::join::maker::{ELSEWHERE_FIRST_WAIT, ELSEWHERE_LONGEST_WAIT};

pub(super) struct Retry {
    due: f64,
    wait: f64,
    common: bool,
}

impl Homes {
    pub(super) fn refresh_runs(
        &mut self,
        app: &mut dyn HomesApp,
        store: &Rc<Store>,
        exe: &str,
        now: f64,
    ) -> Res<()> {
        let changed = self.exe.as_deref() != Some(exe);
        self.failed
            .retain(|key, _| self.runs.iter().any(|run| run.key == *key));
        for run in &mut self.runs {
            let retry = self.failed.get_mut(&run.key);
            if let Some(retry) = retry {
                retry.common |= changed;
                if now < retry.due {
                    continue;
                }
            }
            let old = self.failed.get(&run.key);
            let common = changed || old.is_some_and(|r| r.common);
            // Once a local retry is due, let the existing pair observe and
            // refund. HomeRun::refresh skips local rebuilds during retirement.
            if run.retiring && !common && old.is_none() {
                continue;
            }
            let result = guarded(|| run.refresh(app, store, exe, now, common));
            match result {
                Ok(()) => {
                    self.failed.remove(&run.key);
                    run.engine.set_retiring(run.retiring);
                    run.engine.set_removal_pending(self.saved.busy);
                }
                Err(error) if error.is_newer() => return Err(error),
                Err(error) => {
                    app.record_failure("other Codex homes", &error);
                    let wait = old.map_or(ELSEWHERE_FIRST_WAIT, |r| {
                        (2. * r.wait).min(ELSEWHERE_LONGEST_WAIT)
                    });
                    self.failed.insert(
                        run.key.clone(),
                        Retry {
                            due: app.monotonic() + wait,
                            wait,
                            common,
                        },
                    );
                }
            }
        }
        if changed {
            self.exe = Some(exe.to_owned());
        }
        Ok(())
    }
}
impl HomeRun {
    fn refresh(
        &mut self,
        app: &mut dyn HomesApp,
        store: &Rc<Store>,
        exe: &str,
        now: f64,
        common: bool,
    ) -> Res<()> {
        if common {
            let backend = app.home_backend(&self.path, exe)?;
            let engine =
                app.home_engine(store, &self.path, exe, &self.key, Rc::clone(&self.lock))?;
            replace(&mut self.engine, engine);
            self.backend = backend;
            self.other_home = false;
            self.asked_at = f64::NEG_INFINITY;
        }
        if !self.retiring {
            self.backend.refresh(now, &mut || {
                let new =
                    app.home_engine(store, &self.path, exe, &self.key, Rc::clone(&self.lock))?;
                replace(&mut self.engine, new);
                self.other_home = false;
                self.asked_at = f64::NEG_INFINITY;
                Ok(())
            })?;
        }
        Ok(())
    }
}
