//! An unknown pool never borrows another pool's usage or refill advice.
use super::*;
use car_machine::domain::{profiles::THIS, usage::pool};

impl Words<'_> {
    pub(super) fn pool_label(&self, pool: &str) -> String {
        self.data
            .lookup(self.locale, &format!("usage.pool.{pool}"))
            .unwrap_or_else(|| pool.into())
    }
}

pub(crate) fn windows<'a>(reading: &'a Map, record: Option<&Map>) -> impl Iterator<Item = &'a Map> {
    let wanted = record.map(|r| pool(r.get("blocked_pool")));
    car_words::words::grouped(items(reading, "windows")).filter_map(move |entry| {
        let Value::Object(window) = entry else {
            return None;
        };
        if !THIS.pools.is_empty() {
            let bucket = pool(window.get("bucket"))?;
            if wanted.is_some_and(|key| key != Some(bucket)) {
                return None;
            }
        }
        Some(window)
    })
}

pub(crate) fn weekly_reset(reading: &Map, record: &Map) -> f64 {
    windows(reading, Some(record))
        .filter(|w| {
            let minutes = number(w, "window_minutes");
            let weekly = match THIS.weekly {
                Some((slot, length)) => text(w, "window") == Some(slot) && minutes == length as f64,
                None => !THIS.buckets.is_empty() && minutes >= 10080.,
            };
            weekly && number(w, "used_percent") >= 100.
        })
        .map(|w| number(w, "reset_at"))
        .fold(0., f64::max)
}

#[test]
fn product_contract_pool_groups() {
    let [a, b, ..] = THIS.pools else { return };
    let raw = r#"{"windows":[{"bucket":"B"},{"bucket":"A"},{"bucket":"B"}]}"#
        .replace("A", a)
        .replace("B", b);
    let Value::Object(ref reading) = car_machine::json::from_str(&raw).unwrap() else {
        panic!()
    };
    let buckets: Vec<_> = windows(reading, None)
        .map(|w| pool(w.get("bucket")))
        .collect();
    assert_eq!(buckets, [Some(*a), Some(*b), Some(*b)]);
}
