//! Only the engine for this home gets a reader. The notifier and diagnostic
//! sources made by the same factory keep their ordinary file-only behaviour.
use super::*;
use crate::afterwork::Activity;
use crate::waking::{Sleeper, WakeCheck};
use car_codex::documented::{self, Tables};
use car_codex::source::LocalSource;

/// Integration point for the measured reader, bound to this home's backend.
fn reader(backend: &Arc<Transport>) -> Arc<dyn Tables> {
    car_codex::source::watch_reader(&backend.0)
}

pub(super) fn attach(
    source: LocalSource,
    backend: &Arc<Transport>,
    breaks: &mut car_codex::source::BreakHistory,
) -> (LocalSource, Option<LocalSource>) {
    if documented::on() {
        let source = source
            .with_documented(Some(reader(backend)))
            .with_break_history(breaks);
        return (source.clone(), Some(source));
    }
    (source, None)
}

pub(super) fn drive(engine: Driven, timer: Option<LocalSource>) -> Box<dyn TickEngine> {
    match timer {
        Some(timer) => Box::new(Timed { engine, timer }),
        None => Box::new(engine),
    }
}

/// The loop can ask the same clock as the SQL reader without reaching
/// through the engine's source trait. There is no timer thread.
struct Timed {
    engine: Driven,
    timer: LocalSource,
}

impl TickEngine for Timed {
    fn documented_wait(&self) -> Option<(Option<f64>, f64)> {
        self.timer.documented_wait()
    }
    fn tick(&mut self) -> Res<()> {
        self.timer.begin_documented_look(false);
        self.engine.tick()
    }
    fn watch(&mut self) -> Res<()> {
        if self.timer.begin_documented_look(true) {
            self.engine.watch()
        } else {
            Ok(())
        }
    }

    fn watch_needed(&mut self) -> Res<bool> {
        self.engine.watch_needed()
    }
    fn exchange_refunds(&mut self, held: &mut car_engine::announce::Refunds) {
        self.engine.exchange_refunds(held)
    }
    fn handover(&mut self, row: Option<&Map>, until: std::time::Instant) -> bool {
        self.engine.handover(row, until)
    }
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>> {
        self.engine.last_usage()
    }
    fn detection_failed(&self) -> Option<bool> {
        self.engine.detection_failed()
    }
    fn handed_waits(&self) -> Map {
        self.engine.handed_waits()
    }
    fn version_seen(&self) -> Value {
        self.engine.version_seen()
    }
    fn reset_grace(&self) -> f64 {
        self.engine.reset_grace()
    }
    fn apply_policy(&mut self, values: &Value, managed: &Managed) {
        self.engine.apply_policy(values, managed)
    }
    fn set_retiring(&mut self, retiring: bool) {
        self.engine.set_retiring(retiring)
    }
    fn set_removal_pending(&mut self, pending: bool) {
        self.engine.set_removal_pending(pending)
    }
    fn latest_failures(&mut self, since: f64) -> Res<Vec<Value>> {
        self.engine.latest_failures(since)
    }
    fn passed_over(&mut self, since: f64) -> Res<Vec<Value>> {
        self.engine.passed_over(since)
    }
    #[cfg(feature = "soak-probe")]
    fn probe_sizes(&self) -> Vec<(&'static str, usize)> {
        self.engine.probe_sizes()
    }
}
impl Sleeper for Timed {
    fn watch_stop(&mut self, pending: Box<dyn Fn(bool) -> bool>) {
        self.engine.watch_stop(pending)
    }
    fn watch_wake(&mut self, pending: WakeCheck) {
        self.engine.watch_wake(pending)
    }
    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        self.engine.after_sleep(since, slept, woke)
    }
    fn woken(&mut self) {
        self.engine.woken()
    }
}
impl Activity for Timed {
    fn activity(&mut self, threads: &[String]) -> Res<Value> {
        self.engine.activity(threads)
    }
    fn follow_option(&self) -> Option<Value> {
        self.engine.follow_option()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_codex::system::{Platform, PolicyOs};
    use car_store::session::connect;
    use std::fs;

    struct Home(std::path::PathBuf, bool);
    impl Drop for Home {
        fn drop(&mut self) {
            documented::set_on(self.1);
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn one_inert_binding_per_engine_and_no_ordinary_look_starts_it() {
        let dir = Home(
            std::env::temp_dir().join(format!("car-inert-{}", std::process::id())),
            documented::on(),
        );
        fs::create_dir(&dir.0).unwrap();
        let home = dir.0.to_str().unwrap();
        for spec in &car_codex::paths::DB_KINDS {
            let db = connect(&dir.0.join(format!("{}1.sqlite", spec.prefix))).unwrap();
            for (name, columns) in spec.tables {
                db.execute_batch(&format!("CREATE TABLE {name}({})", columns.join(",")))
                    .unwrap();
            }
        }
        let system: Arc<dyn System> = Arc::new(Platform::new());
        let make = |exe| {
            Arc::new(Transport::new(Codex::new(
                system.clone(),
                home,
                exe,
                false,
                "test",
            )))
        };
        let source = || LocalSource::new(Arc::new(PolicyOs), home, None).unwrap();
        let backend = make("absent-a");
        documented::set_on(false);
        let mut breaks = Default::default();
        assert!(attach(source(), &backend, &mut breaks).1.is_none());
        assert_eq!(Arc::weak_count(&backend.0), 0);
        documented::set_on(true);
        let (source_a, timer) = attach(source(), &backend, &mut breaks);
        let timer = timer.expect("watcher gave its engine a reader");
        for _ in 0..12 {
            timer.begin_documented_look(false);
            assert!(
                source_a
                    .latest_failures(&Value::from(1700000000), &BTreeSet::new(), false, false)
                    .unwrap()
                    .is_empty()
            );
            assert_eq!(timer.documented_wait(), None);
            assert_eq!(Arc::weak_count(&backend.0), 1);
            assert_eq!(Arc::strong_count(&backend.0), 1);
            assert_eq!(
                Arc::strong_count(&system),
                2,
                "no helper backend or reader opened"
            );
        }
        let next = make("absent-b");
        let second = attach(source(), &next, &mut breaks);
        assert!(second.1.is_some());
        assert_eq!(Arc::weak_count(&next.0), 1);
        drop((source_a, timer));
        assert_eq!(Arc::weak_count(&backend.0), 0);
    }
}
