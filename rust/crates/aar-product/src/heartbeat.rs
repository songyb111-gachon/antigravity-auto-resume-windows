//! The heartbeat describes the reader's two pools. The engine's usage cache
//! describes one stop and may have reused an older reading for that stop.
use crate::{compat::object, quota::Quota, rules::RULES};
use antigravity_cli::{Glance, STALE_SECONDS};
use app_antigravity::quota::live_windows;
use car_machine::json::{Map, Value};
use car_policy::settings::managed::Managed;
use car_watcher::{
    afterwork::Activity,
    fail::Res,
    join::engine::Driven,
    waking::{Sleeper, WakeCheck},
    watchloop::TickEngine,
};
use std::{rc::Rc, time::Instant};

/// Display only. Never refresh, infer availability from a reset or move a
/// cached reading to the time the watcher asked about a different pool.
fn display(glance: &Glance) -> Option<(Value, Value)> {
    let live = glance.reading.as_ref()?;
    if glance.trouble.is_some() || !(0.0..STALE_SECONDS).contains(&live.age?) {
        return None;
    }
    let windows = live_windows(live.reading.pools())?;
    let mut rows = Vec::new();
    for window in windows {
        let label = RULES.windows.iter().find(|label| {
            label.pool == window.pool.as_str() && label.id == window.window.as_str()
        })?;
        rows.push(object([
            ("bucket", label.bucket.into()),
            ("window", label.slot.into()),
            ("used_percent", Value::Float(window.used_percent)),
            ("window_minutes", i64::from(window.window_minutes).into()),
            (
                "reset_at",
                window
                    .reset_at
                    .map_or(Value::Null, |at| Value::from(at as i64)),
            ),
        ]));
    }
    Some((Value::Float(live.read_at.seconds()), Value::Array(rows)))
}

/// Only last_usage differs from the shared driver. In particular the send
/// gate, wake checks and handover still run on the same engine.
pub(super) struct Dashboard(pub Driven, pub Rc<Quota>);

impl Sleeper for Dashboard {
    fn watch_stop(&mut self, pending: Box<dyn Fn(bool) -> bool>) {
        self.0.watch_stop(pending)
    }

    fn watch_wake(&mut self, pending: WakeCheck) {
        self.0.watch_wake(pending)
    }

    fn after_sleep(&mut self, since: f64, slept: f64, woke: f64) -> Res<()> {
        self.0.after_sleep(since, slept, woke)
    }

    fn woken(&mut self) {
        self.0.woken()
    }
}

impl Activity for Dashboard {
    fn activity(&mut self, threads: &[String]) -> Res<Value> {
        self.0.activity(threads)
    }

    fn follow_option(&self) -> Option<Value> {
        self.0.follow_option()
    }
}

impl TickEngine for Dashboard {
    fn last_usage(&mut self) -> Res<Option<(Value, Value)>> {
        Ok(self.1.newest().as_ref().and_then(display))
    }

    fn exchange_refunds(&mut self, held: &mut car_engine::announce::Refunds) {
        self.0.exchange_refunds(held)
    }

    fn tick(&mut self) -> Res<()> {
        self.0.tick()
    }

    fn documented_wait(&self) -> Option<(Option<f64>, f64)> {
        self.0.documented_wait()
    }

    fn watch_needed(&mut self) -> Res<bool> {
        self.0.watch_needed()
    }

    fn watch(&mut self) -> Res<()> {
        self.0.watch()
    }

    fn handover(&mut self, row: Option<&Map>, until: Instant) -> bool {
        self.0.handover(row, until)
    }

    fn detection_failed(&self) -> Option<bool> {
        self.0.detection_failed()
    }

    fn handed_waits(&self) -> Map {
        self.0.handed_waits()
    }

    fn version_seen(&self) -> Value {
        self.0.version_seen()
    }

    fn reset_grace(&self) -> f64 {
        self.0.reset_grace()
    }

    fn apply_policy(&mut self, values: &Value, managed: &Managed) {
        self.0.apply_policy(values, managed)
    }

    fn set_retiring(&mut self, retiring: bool) {
        self.0.set_retiring(retiring)
    }

    fn set_removal_pending(&mut self, pending: bool) {
        self.0.set_removal_pending(pending)
    }

    fn latest_failures(&mut self, since: f64) -> Res<Vec<Value>> {
        self.0.latest_failures(since)
    }

    fn passed_over(&mut self, since: f64) -> Res<Vec<Value>> {
        self.0.passed_over(since)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use antigravity_cli::{LiveQuota, Trouble};
    use antigravity_io::meter::Reading;
    use app_antigravity::quota::QuotaReason;
    use app_contract::ids::Time;

    fn reading(age: Option<f64>) -> Glance {
        let read_at = Time::new(1800000000.).unwrap();
        let output = br#"{"command":{"data":{"groups":[{"buckets":[
            {"id":"3p-weekly","window":"weekly","remaining_fraction":0.4,"reset_time":"2027-01-15T12:00:00Z"},
            {"id":"gemini-weekly","window":"weekly","remaining_fraction":0.0},
            {"id":"gemini-5h","window":"5h","remaining_fraction":0.001},
            {"id":"3p-5h","window":"5h","remaining_fraction":1.0}
        ]}]}}}"#;
        Glance {
            reading: Some(LiveQuota {
                read_at,
                age,
                reading: Reading::from_output(output, read_at),
            }),
            trouble: None,
            refreshing: true,
        }
    }

    #[test]
    fn two_pools_keep_their_source_time_while_refreshing() {
        let (at, windows) = display(&reading(Some(600.))).unwrap();
        assert_eq!(at, Value::Float(1800000000.));
        let encoded = car_machine::domain::usage::encode(&windows)
            .unwrap()
            .unwrap();
        let rows: serde_json::Value = serde_json::from_str(&encoded).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 4);
        for (i, (pool, used)) in [
            ("gemini", 99.9),
            ("gemini", 100.),
            ("claude_gpt", 0.),
            ("claude_gpt", 60.),
        ]
        .into_iter()
        .enumerate()
        {
            let row = &rows[i];
            assert_eq!(row["bucket"], pool);
            assert_eq!(row["used_percent"].as_f64(), Some(used));
            assert_eq!(
                row["window"],
                if i % 2 == 0 { "primary" } else { "secondary" }
            );
            assert_eq!(row["window_minutes"], if i % 2 == 0 { 300 } else { 10080 });
            if i == 3 {
                assert_eq!(row["reset_at"], 1800014400);
            } else {
                assert!(row["reset_at"].is_null());
            }
        }
    }

    #[test]
    fn never_republish_an_expired_failed_or_undated_reading() {
        for age in [None, Some(-1.), Some(STALE_SECONDS), Some(f64::NAN)] {
            assert!(display(&reading(age)).is_none());
        }
        let mut glance = reading(Some(1.));
        glance.trouble = Some(Trouble {
            at: Time::new(1800000001.).unwrap(),
            reason: QuotaReason::AgyFailed,
        });
        assert!(display(&glance).is_none());
        glance.trouble = None;
        glance.reading = None;
        assert!(display(&glance).is_none());
    }
}
