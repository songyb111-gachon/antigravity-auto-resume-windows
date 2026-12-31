//! Rust twin of tests/test_usage_surfaces.py PopupTests
//! `test_the_watchers_own_reading_stays_where_it_is_newer_or_there_is_no_meter`'s `assertIs` (seat amend,
//! tests/tag_amendments.json class W-d; DECISIONS.md "Two maintainer answers", 2026-12-01). The tag test holds that the
//! popup's newest reading IS the watcher's own reading object where it is newer or there is no meter: handed on as it
//! is, never rebuilt in core's window shape. Across the pipe an object has no identity; here the reading carries a field
//! core's shape does not have and must come back whole, field for field.

use car_machine::json::{Map, Str, Value, from_str};
use car_surface::popup::model::{EXTRA, newest_reading};

const NOW: i64 = 1_800_000_000;

fn watcher_reading(read_at: i64) -> Value {
    from_str(&format!(
        r#"{{"read_at": {read_at}, "windows": [{{"bucket": "codex", "window_minutes": 300, "used_percent": 10, "reset_at": {}}}], "kept_as_it_is": "yes"}}"#,
        NOW + 3600
    ))
    .unwrap()
}

fn meter() -> Value {
    from_str(&format!(
        r#"{{"read_at": {}, "notices": [], "windows": [{{"bucket": "codex", "window_minutes": 300, "used_percent": 87.6, "reset_at": {}}}]}}"#,
        NOW - 60,
        NOW + 3600
    ))
    .unwrap()
}

fn status(reading: &Value, with_meter: bool) -> Value {
    let mut watcher = Map::new();
    watcher.insert(Str::from("usage"), reading.clone());
    let mut status = Map::new();
    status.insert(Str::from("watcher"), Value::Object(watcher));
    if with_meter {
        let mut added = Map::new();
        added.insert(Str::from("meter"), meter());
        status.insert(Str::from(EXTRA), Value::Object(added));
    }
    Value::Object(status)
}

#[test]
fn the_watchers_own_reading_stays_where_it_is_newer_or_there_is_no_meter() {
    let newer = watcher_reading(NOW);
    assert_eq!(newest_reading(&status(&newer, true)).unwrap(), newer);
    let older = watcher_reading(NOW - 600);
    assert_eq!(newest_reading(&status(&older, false)).unwrap(), older);
    assert_eq!(newest_reading(&Value::Null).unwrap(), Value::Null);
    // And where the meter's reading is newer, it is the meter's that is shown, not the watcher's.
    assert_ne!(newest_reading(&status(&older, true)).unwrap(), older);
}
