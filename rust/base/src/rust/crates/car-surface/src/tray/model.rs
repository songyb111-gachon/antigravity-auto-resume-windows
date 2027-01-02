//! What the icon shows, as data - the snapshot it is updated from, and what the open popup says.
//! Read by the watcher's loop rather than by the icon itself; pure but for the store it is given.

use car_machine::domain::public::eligible_at;
use car_machine::domain::record::Record;
use car_machine::json::{Map, Value};
use car_machine::lax::{Lax, Number};
use car_machine::pyval::{self, Py};
use car_machine::vocab_gen::domain_states::WAITING;
use std::collections::BTreeSet;

use crate::popup::model::PopupModel;
use crate::py::{self, object, str_of};
use crate::seam::TrayStore;

/// `popup_attention(popup)`: whether the open popup says nothing can recover until a person acts - only while it is
/// open (`visible`).
pub fn popup_attention(popup: Option<(bool, &PopupModel)>) -> Py<bool> {
    match popup {
        Some((true, model)) => model.attention(),
        _ => Ok(false),
    }
}

/// `row[key]` of a dict: a KeyError where it has none, a TypeError where it is no dict.
fn item(row: &Value, key: &str) -> Py<Value> {
    match row {
        Value::Object(map) => map.get(key).cloned().ok_or("KeyError"),
        _ => Err("TypeError"),
    }
}

/// The seven facts the tray gets before the edition and the icon add their answers.
#[derive(Clone, Debug)]
pub struct Counts {
    pub enabled: Lax<bool>,
    pub waiting: i64,
    pub running: i64,
    pub held: i64,
    pub unmatched: i64,
    pub next_at: Lax<Option<Number>>,
    pub failures: Value,
}

impl Counts {
    pub fn of(
        rows: &[Record],
        disabled: &BTreeSet<String>,
        enabled: Lax<bool>,
        marks: &Map,
    ) -> Result<Self, &'static str> {
        Self::try_of(rows, Ok(disabled), enabled, marks)
    }

    /// Only an unheld unmatched row asks for disabled threads. A failed read is harmless otherwise.
    pub fn try_of(
        rows: &[Record],
        disabled: Result<&BTreeSet<String>, &'static str>,
        enabled: Lax<bool>,
        marks: &Map,
    ) -> Result<Self, &'static str> {
        // eligible_at reads a Value. Lend it just the columns used by the scan and its date calculation.
        let values = rows.iter().map(|row| {
            Value::Object(
                [
                    "state",
                    "hold",
                    "thread_id",
                    "last_error",
                    "next_retry_at",
                    "reset_at",
                    "not_before",
                ]
                .into_iter()
                .filter_map(|k| row.to_row().get(k).map(|v| (k.into(), v.clone())))
                .collect(),
            )
        });
        Self::scan(
            values,
            |thread| {
                let disabled = disabled?;
                pyval::hashable(thread)?;
                Ok(
                    matches!(thread,Value::Str(text) if text.as_str().is_some_and(|id|disabled.contains(id))),
                )
            },
            || Ok(enabled),
            || Ok(Value::Object(marks.clone())),
        )
    }

    // Keep the seam's failure order: bad row, disabled lookup, settings, minimum, marks.
    fn scan(
        rows: impl IntoIterator<Item = Value>,
        mut disabled: impl FnMut(&Value) -> Result<bool, &'static str>,
        enabled: impl FnOnce() -> Result<Lax<bool>, &'static str>,
        marks: impl FnOnce() -> Result<Value, &'static str>,
    ) -> Result<Self, &'static str> {
        let (mut waiting, mut running, mut held, mut unmatched) = (0i64, 0i64, 0i64, 0i64);
        let mut due: Vec<Value> = Vec::new();
        for row in rows {
            let state = item(&row, "state")?;
            if pyval::in_set(&state, WAITING)? {
                waiting += 1;
                if !matches!(pyval::get(&row, "hold")?, Value::Null) {
                    held += 1;
                } else {
                    let error = str_of(py::or(pyval::get(&row, "last_error")?, &Value::from("")));
                    if car_brand::names::writes_reason("app_server_unmatched")
                        && error.split(':').next() == Some("app_server_unmatched")
                    {
                        let thread = item(&row, "thread_id")?;
                        if !disabled(&thread)? {
                            unmatched += 1;
                        }
                    }
                }
                let at = eligible_at(&row)?;
                if pyval::truthy(&at) {
                    due.push(at);
                }
            } else {
                running += 1;
            }
        }
        let enabled = enabled()?;
        let next_at = if due.is_empty() {
            Value::Null
        } else {
            let listed: Vec<&Value> = due.iter().collect();
            py::min_of(&listed)?.clone()
        };
        Ok(Self {
            enabled,
            waiting,
            running,
            held,
            unmatched,
            next_at: Lax::decode(next_at),
            failures: marks()?,
        })
    }

    pub fn to_value(&self) -> Value {
        object([
            ("enabled", self.enabled.to_value()),
            ("waiting", Value::from(self.waiting)),
            ("running", Value::from(self.running)),
            ("held", Value::from(self.held)),
            ("unmatched", Value::from(self.unmatched)),
            ("next_at", self.next_at.to_value()),
            ("failures", self.failures.clone()),
        ])
    }

    /// Stand-ins may supply non-maps, non-text ids or marks of any kind.
    pub fn read(store: &dyn TrayStore) -> Result<Self, &'static str> {
        let mut disabled = None;
        Self::scan(
            store.pending()?,
            |thread| {
                if disabled.is_none() {
                    disabled = Some(store.disabled_threads()?);
                }
                pyval::hashable(thread)?;
                Ok(disabled
                    .as_ref()
                    .is_some_and(|ids| ids.iter().any(|id| pyval::eq(id, thread))))
            },
            || item(&store.settings()?, "enabled").map(Lax::decode),
            || store.failure_marks(),
        )
    }
}

#[test]
fn card_boundary_only_enabled_unmatched_waits_count() {
    let row = car_machine::json::from_str(
        r#"{"state":"waiting_retry","thread_id":"a","last_error":"app_server_unmatched:named_engine","next_retry_at":42}"#,
    )
    .unwrap();
    for disabled in [false, true] {
        let counts = Counts::scan(
            [row.clone()],
            |_| Ok(disabled),
            || Ok(Lax::Typed(true)),
            || Ok(Value::Null),
        )
        .unwrap();
        assert_eq!(counts.waiting, 1);
        let shown = !disabled && car_brand::names::writes_reason("app_server_unmatched");
        assert_eq!(counts.unmatched, i64::from(shown));
    }
}
