//! One engine per home. A replacement starts with empty caches, but
//! must retry any proven non-launch against the original reservation.
use super::{Map, Res, Value};

pub trait TickEngine: crate::waking::Sleeper + crate::afterwork::Activity {
    fn exchange_refunds(&mut self, _held: &mut car_engine::announce::Refunds) {}
    fn tick(&mut self) -> Res<()>;
    /// The next full look and the queue interval for a home using documented reads.
    fn documented_wait(&self) -> Option<(Option<f64>, f64)> {
        None
    }
    fn watch_needed(&mut self) -> Res<bool>;
    fn watch(&mut self) -> Res<()>;
    /// Reconcile one claim, or the outgoing plug's watch-only batch for None.
    fn handover(&mut self, _row: Option<&Map>, _until: std::time::Instant) -> bool {
        false
    }
    /// `engine.last_usage()`: (when, windows) of the last reading, or None.
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>>;
    fn detection_failed(&self) -> Option<bool>;
    fn handed_waits(&self) -> Map;
    fn version_seen(&self) -> Value {
        Value::Null
    }
    fn reset_grace(&self) -> f64 {
        0.
    }

    fn apply_policy(&mut self, values: &Value, managed: &car_policy::settings::managed::Managed);
    fn set_retiring(&mut self, retiring: bool);
    fn set_removal_pending(&mut self, _pending: bool) {}
    fn latest_failures(&mut self, since: f64) -> Res<Vec<Value>>;
    fn passed_over(&mut self, _since: f64) -> Res<Vec<Value>> {
        Ok(Vec::new())
    }
    /// The soak probe's look (feature `soak-probe`): each long-lived collection's size, by name.
    #[cfg(feature = "soak-probe")]
    fn probe_sizes(&self) -> Vec<(&'static str, usize)> {
        Vec::new()
    }
}

pub(crate) fn replace(old: &mut Box<dyn TickEngine>, mut new: Box<dyn TickEngine>) {
    let mut held = Default::default();
    old.exchange_refunds(&mut held);
    new.exchange_refunds(&mut held);
    *old = new;
}

impl super::Loop {
    pub(super) fn stop_refunds(
        &mut self,
        engine: &mut Option<Box<dyn TickEngine>>,
        store: &std::rc::Rc<car_store::Store>,
    ) {
        store.try_at_stop(|| {
            let _ = super::guarded(|| {
                let writer = crate::join::store::EngineStore(store.clone(), None);
                self.flush_refunds(engine.as_mut(), &writer);
                Ok(())
            });
        });
    }

    /// All homes use the same store and share one deadline, including
    /// the default home's proof parked here during a failed rebuild.
    pub fn flush_refunds(
        &mut self,
        engine: Option<&mut Box<dyn TickEngine>>,
        store: &dyn car_engine::seam::Store,
    ) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(1);
        self.refunds.flush(store, until, crate::clock::wall);
        for engine in engine
            .into_iter()
            .chain(self.homes.runs.iter_mut().map(|run| &mut run.engine))
        {
            let mut held = Default::default();
            engine.exchange_refunds(&mut held);
            held.flush(store, until, crate::clock::wall);
        }
    }

    pub(super) fn rebuild(
        &mut self,
        world: &mut dyn super::World,
        store: &std::rc::Rc<car_store::Store>,
        engine: &mut Option<Box<dyn TickEngine>>,
    ) -> Res<()> {
        // Keep the receipts even if construction fails for several ticks.
        if let Some(mut old) = engine.take() {
            old.exchange_refunds(&mut self.refunds);
        }
        let retry = &mut self.build_retry;
        retry.skipped = false;
        retry.running = None;
        if retry.due.is_some() {
            world.refresh_waiting(store);
            let running = world
                .settings_good()
                .then(|| world.app_runs() == Some(true));
            retry.running = running;
            let replaced = world.failed_stamp() != retry.stamp;
            if replaced {
                // A source or lock failure may have left the earlier backend cached.
                world.engine_moved();
            }
            if retry.wake
                || running == Some(true) && !retry.was_running
                || retry.settings
                    != Some((
                        world.personal_settings(),
                        world.managed(),
                        world.settings_good(),
                    ))
                || replaced
            {
                retry.due = None;
            }
        }
        let mut built = retry.build(world, |world| {
            let built = super::guarded(|| world.engine(store));
            world.compatibility_tick();
            built
        })?;
        built.exchange_refunds(&mut self.refunds);
        *engine = Some(built);
        Ok(())
    }

    pub(super) fn neighbors(
        &mut self,
        world: &mut dyn super::World,
        store: &std::rc::Rc<car_store::Store>,
        mut waking: Option<&mut super::Waking>,
    ) -> Res<()> {
        if self.homes.runs.is_empty() && super::Homes::configured(world).is_empty() {
            // The wake listener must also work before the very first engine exists.
            if let Some(waking) = waking {
                waking.before(None, &world.values(), &|line| world.info(line))?;
            }
            return Ok(());
        }
        if !self.build_retry.skipped {
            world.refresh_waiting(store);
        }
        self.homes
            .apply_policy(&world.personal_settings(), &world.managed());
        self.homes.look(world, store, &mut |world, homes| {
            // Any one engine can hold work across all homes after sleep.
            let Some(waking) = waking.as_deref_mut() else {
                return Ok(());
            };
            waking
                .before(Some(homes), &world.values(), &|line| world.info(line))
                .map(|_| ())
        })
    }
}
pub(super) fn before(
    world: &dyn super::HomesApp,
    waking: Option<&mut super::Waking>,
    default: &mut dyn TickEngine,
    homes: &mut super::Homes,
) -> Res<()> {
    let Some(waking) = waking else { return Ok(()) };
    let mut every = crate::homes::EveryHome { default, homes };
    waking
        .before(Some(&mut every), &world.values(), &|line| world.info(line))
        .map(|_| ())
}

#[derive(Default)]
pub(super) struct Retry {
    due: Option<(f64, f64)>,
    pub(super) skipped: bool,
    pub(super) running: Option<bool>,
    pub(super) was_running: bool,
    pub(super) wake: bool,
    settings: Option<(Value, car_policy::settings::managed::Managed, bool)>,
    stamp: Option<(u64, u128)>,
}
impl Retry {
    fn build<T>(
        &mut self,
        world: &mut dyn super::World,
        make: impl FnOnce(&mut dyn super::World) -> Res<T>,
    ) -> Res<T> {
        let result = self.try_build(world, |w| w.monotonic(), |w| make(w));
        if result.is_err() && !self.skipped {
            self.settings = Some((
                world.personal_settings(),
                world.managed(),
                world.settings_good(),
            ));
            self.stamp = world.failed_stamp();
        }
        result
    }
    fn try_build<T, C: ?Sized>(
        &mut self,
        ctx: &mut C,
        clock: impl Fn(&mut C) -> f64,
        make: impl FnOnce(&mut C) -> Res<T>,
    ) -> Res<T> {
        self.skipped = self.due.is_some_and(|(due, _)| clock(ctx) < due);
        if self.skipped {
            return Err(super::Fault::named("Unreadable", ""));
        }
        let result = make(ctx);
        if result.is_err() {
            self.failed(clock(ctx));
        } else {
            *self = Self::default();
        }
        result
    }
    fn failed(&mut self, now: f64) {
        use crate::join::maker::{ELSEWHERE_FIRST_WAIT, ELSEWHERE_LONGEST_WAIT};
        let wait = self.due.map_or(ELSEWHERE_FIRST_WAIT, |(_, last)| {
            (last * 2.).min(ELSEWHERE_LONGEST_WAIT)
        });
        self.due = Some((now + wait, wait));
    }
}
#[test]
fn failed_construction_backs_off_until_a_success() {
    let mut state = super::Loop::new();

    let mut calls = Vec::new();
    for t in (0..=1810).step_by(5) {
        let _ = state.build_retry.try_build(
            &mut (),
            |_| t as f64,
            |_| {
                calls.push(t);
                if t == 1800 {
                    Ok(())
                } else {
                    Err(super::Fault::named("AdapterError", "missing"))
                }
            },
        );
    }
    assert_eq!(calls, [0, 60, 180, 420, 900, 1800, 1805]);
}

impl crate::waking::Sleeper for super::Homes {
    fn watch_wake(&mut self, pending: crate::waking::WakeCheck) {
        for run in &mut self.runs {
            run.engine.watch_wake(pending.clone());
        }
    }
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        if let Some((first, others)) = self.runs.split_first_mut() {
            for run in others {
                run.engine.woken();
            }
            first.engine.after_sleep(since, slept, woke)?;
        }
        Ok(())
    }
}

pub(super) fn enabled(
    world: &dyn super::World,
    store: &car_store::Store,
    last_enabled: &mut Option<bool>,
) -> Res<()> {
    let enabled = store.settings_facts()?.enabled;
    if Some(enabled) != *last_enabled {
        world.info(if enabled {
            "auto-resume is enabled"
        } else {
            "auto-resume is disabled (kill switch active; no submissions)"
        });
        *last_enabled = Some(enabled);
    }
    Ok(())
}
