//! Both the host store seam and the tick's owned records feed the same counter.
use car_machine::domain::record::Record;
use car_machine::json::{Map, Value};
use car_machine::lax::Lax;
use car_surface::seam::TrayStore;
use car_surface::tray::model::Counts;
use std::cell::Cell;
use std::collections::BTreeSet;

struct Tray {
    rows: Vec<Record>,
    reads: Cell<usize>,
}
impl TrayStore for Tray {
    fn pending(&self) -> Result<Vec<Value>, &'static str> {
        Ok(self
            .rows
            .iter()
            .map(|r| Value::Object(r.to_row().clone()))
            .collect())
    }
    fn disabled_threads(&self) -> Result<Vec<Value>, &'static str> {
        self.reads.set(self.reads.get() + 1);
        Ok(vec![Value::from("off")])
    }
    fn settings(&self) -> Result<Value, &'static str> {
        Ok(Value::Object(Map::from([(
            "enabled".into(),
            Value::Bool(true),
        )])))
    }
    fn failure_marks(&self) -> Result<Value, &'static str> {
        Ok(Value::Object(Map::new()))
    }
}

#[test]
fn unmatched_candidates_share_one_disabled_read() {
    let rows = ["on", "off", "another"]
        .into_iter()
        .map(|id| {
            Record::from_row(Map::from([
                ("state".into(), Value::from("waiting_retry")),
                (
                    "last_error".into(),
                    Value::from("app_server_unmatched:detail"),
                ),
                ("thread_id".into(), Value::from(id)),
                ("next_retry_at".into(), Value::from(23)),
            ]))
        })
        .collect();
    let mut tray = Tray {
        rows,
        reads: Cell::new(0),
    };
    let typed = Counts::of(
        &tray.rows,
        &BTreeSet::from(["off".to_owned()]),
        Lax::Typed(true),
        &Map::new(),
    )
    .unwrap();
    assert_eq!(typed.unmatched, 2);
    assert_eq!(typed.next_at.to_value(), Value::from(23));
    assert_eq!(Counts::read(&tray).unwrap().to_value(), typed.to_value());
    assert_eq!(tray.reads.get(), 1);
    tray.rows.clear();
    Counts::read(&tray).unwrap().to_value();
    assert_eq!(tray.reads.get(), 1);
}
