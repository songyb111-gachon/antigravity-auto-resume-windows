use std::cell::{Cell, RefCell};

use car_machine::domain::newtypes::{HomeKey, InterruptionId};
use car_machine::domain::states::RecordState;
use car_machine::json::{Str, Value};
use car_machine::lax::Fault;
use car_machine::pyval::Py;
use car_scheduler::{Correlate, Row, Store, Withdrawn};

#[derive(Default)]
struct LegacyStore {
    rows: Vec<Row>,
    requested: RefCell<Vec<String>>,
    fail: Cell<bool>,
}

impl Store for LegacyStore {
    fn get(&self, id: &str) -> Py<Option<Row>> {
        self.requested.borrow_mut().push(id.to_owned());
        if self.fail.get() {
            Err("StoreError")
        } else {
            Ok(self.rows.first().cloned())
        }
    }
    fn update(&self, _: &str, _: &Row, _: Option<f64>, _: Option<&str>, _: i64) -> Py<()> {
        unreachable!()
    }
    fn thread_enabled(&self, _: &str) -> Py<bool> {
        unreachable!()
    }
    fn settings(&self) -> Py<Row> {
        unreachable!()
    }
    fn correlate(&self, _: &str, _: &str, _: f64, _: &Correlate) -> Py<bool> {
        unreachable!()
    }
    fn release_withdrawn(&self, _: &str, _: f64, _: &Withdrawn) -> Py<bool> {
        unreachable!()
    }
    fn records_where(
        &self,
        states: &[&str],
        home_key: Option<&str>,
        wanted: &mut dyn FnMut(&Row) -> bool,
    ) -> Py<Vec<Row>> {
        self.requested
            .borrow_mut()
            .extend(states.iter().map(|state| state.to_string()));
        self.requested
            .borrow_mut()
            .push(home_key.unwrap_or("all").to_owned());
        if self.fail.get() {
            Err("StoreError")
        } else {
            Ok(self
                .rows
                .iter()
                .filter(|row| wanted(row))
                .cloned()
                .collect())
        }
    }
}

#[test]
fn typed_defaults_preserve_order_values_and_errors() {
    let mut first = Row::new();
    first.insert(Str::lit("unknown_column"), Value::Array(vec![]));
    first.insert(Str::lit("state"), Value::lit("queued"));
    let mut second = first.clone();
    second.insert(Str::lit("state"), Value::Bool(false));
    second.reverse();
    let store = LegacyStore {
        rows: vec![first.clone(), second.clone()],
        ..LegacyStore::default()
    };
    let store_ref: &dyn Store = &store;
    assert_eq!(
        store_ref
            .record(&InterruptionId::lit("record"))
            .unwrap()
            .unwrap()
            .into_row(),
        first
    );
    let rows = store_ref
        .records_with(
            &[RecordState::Queued, RecordState::Submitting],
            Some(&HomeKey::lit("home")),
        )
        .unwrap();
    assert_eq!(
        rows[0].to_row().iter().collect::<Vec<_>>(),
        first.iter().collect::<Vec<_>>()
    );
    assert_eq!(
        rows[1].to_row().iter().collect::<Vec<_>>(),
        second.iter().collect::<Vec<_>>()
    );
    assert_eq!(
        *store.requested.borrow(),
        ["record", "queued", "submitting", "home"]
    );
    assert!(rows[1].state().is_odd());
    store.fail.set(true);
    assert_eq!(
        store_ref.record(&InterruptionId::lit("record")),
        Err(Fault::from_class("StoreError"))
    );
    assert_eq!(
        store_ref.records_with(&[RecordState::Queued], None),
        Err(Fault::from_class("StoreError"))
    );
}
