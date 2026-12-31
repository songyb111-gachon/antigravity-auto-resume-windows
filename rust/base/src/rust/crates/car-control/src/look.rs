//! Owned facts for one tick, and narrower reads for a single bridge call.
//! No connection is kept. Only consumers that need the disabled set pay for its failure.

use crate::error::Res;
use crate::layer::{Control, State, from_store};
use crate::status::{WatcherSeen, other_class};
use car_machine::domain::{public, record::Record};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval;
use car_store::value::get;
use car_store::{LegacyStore, Store, session::SettingsFacts};
use std::collections::BTreeSet;

pub struct Look {
    pub settings: SettingsFacts,
    pub pending: Vec<Record>,
    pub disabled: Res<BTreeSet<String>>,
    pub marks: Map,
    pub tiers: Res<Map>,
    pub heartbeat: Res<Option<Map>>,
    pub states: Res<Map>,
}

pub(crate) fn disabled(store: &Store) -> Res<BTreeSet<String>> {
    Ok(store
        .disabled_threads()
        .map_err(from_store)?
        .into_iter()
        .filter_map(|each| match &each {
            Value::Str(text) => text.as_str().map(str::to_owned),
            _ => None,
        })
        .collect())
}

pub(crate) fn heartbeat(store: &Store) -> Res<Option<Map>> {
    #[cfg(test)]
    tests::HEARTBEATS.with(|count| count.set(count.get() + 1));
    store.watcher_status().map_err(from_store)
}

impl Control {
    pub fn look(&self, store: &Store) -> Res<Look> {
        let pending = store
            .pending()
            .map_err(from_store)?
            .into_iter()
            .map(Record::from_row)
            .collect();
        Ok(Look {
            pending,
            disabled: disabled(store),
            settings: store.settings_facts().map_err(from_store)?,
            marks: store.failure_marks().map_err(from_store)?,
            tiers: store.thread_tiers().map_err(from_store),
            heartbeat: heartbeat(store),
            states: store.status_counts().map_err(from_store),
        })
    }
}

/// Exactly the inputs of domain::public::public_code. Store validation still precedes projection.
const CODE_COLUMNS: [&str; 3] = ["state", "last_error", "queue_id"];

fn code_rows(store: &Store) -> Res<Vec<Map>> {
    let rows = store.pending_of(&CODE_COLUMNS).map_err(from_store)?;
    #[cfg(test)]
    tests::PROJECTIONS.with(|seen| {
        seen.borrow_mut().push(
            rows.iter()
                .map(|row| row.keys().cloned().collect())
                .collect(),
        )
    });
    Ok(rows)
}

/// Public codes are a small closed set. Count in first-seen order, not alphabetical order.
fn codes(rows: impl IntoIterator<Item = Map>) -> Res<Vec<(Str, i64)>> {
    let mut counts: Vec<(Str, i64)> = Vec::new();
    for row in rows {
        let code = public::public_code(&Value::Object(row)).map_err(other_class)?;
        if let Some((_, n)) = counts
            .iter_mut()
            .find(|(key, _)| key.as_str() == Some(code))
        {
            *n += 1;
        } else {
            counts.push((Str::from(code), 1));
        }
    }
    Ok(counts)
}

pub(crate) struct StateFacts {
    pub enabled: bool,
    pub observe_only: bool,
    pub counts: Map,
    pub legacy: bool,
    pub watcher: WatcherSeen,
    pub watcher_homes: Value,
    pub codes: Vec<(Str, i64)>,
    pub pending: i64,
    pub marks: Option<Map>,
}

#[derive(Clone, Copy)]
enum Current<'a> {
    Bridge(&'a Store),
    Tick(&'a Look),
}

impl Control {
    /// Drop the per-command store before startup, file or plug questions, as before.
    pub(crate) fn open_status(&self) -> Res<StateFacts> {
        match self.open(true)? {
            State::Current(store) => self.current_status(Current::Bridge(&store)),
            State::Legacy(store) => self.legacy_status(&store),
        }
    }

    pub(crate) fn tick_status(&self, look: &Look) -> Res<StateFacts> {
        self.current_status(Current::Tick(look))
    }

    fn current_status(&self, source: Current<'_>) -> Res<StateFacts> {
        let (settings, counts) = match source {
            Current::Bridge(store) => (
                store.settings_facts().map_err(from_store)?,
                store.status_counts().map_err(from_store)?,
            ),
            Current::Tick(look) => (look.settings.clone(), look.states.clone()?),
        };
        let running = self.watcher_running();
        let read;
        let beat = match source {
            Current::Bridge(store) => {
                read = heartbeat(store);
                &read
            }
            Current::Tick(look) => &look.heartbeat,
        };
        // The watcher itself tolerates a failed read. The homes field requires it to have succeeded.
        let watcher = self.watcher_seen(running, beat.as_ref().ok().and_then(Option::as_ref))?;
        let watcher_homes = beat
            .as_ref()
            .map_err(Clone::clone)?
            .as_ref()
            .and_then(|row| row.get("homes").cloned())
            .unwrap_or(Value::Null);
        let codes = match source {
            Current::Bridge(store) => codes(code_rows(store)?)?,
            Current::Tick(look) => codes(look.pending.iter().map(|record| {
                CODE_COLUMNS
                    .into_iter()
                    .map(|key| (Str::from(key), record.field(key).clone()))
                    .collect()
            }))?,
        };
        let pending = codes.iter().map(|(_, n)| n).sum();
        let marks = match source {
            Current::Bridge(store) => store.failure_marks().map_err(from_store)?,
            Current::Tick(look) => look.marks.clone(),
        };
        Ok(StateFacts {
            enabled: settings.enabled,
            observe_only: settings.observe_only,
            counts,
            legacy: false,
            watcher,
            watcher_homes,
            codes,
            pending,
            marks: Some(marks),
        })
    }

    fn legacy_status(&self, store: &LegacyStore) -> Res<StateFacts> {
        let stored = store.settings().map_err(from_store)?;
        let counts = store.status_counts().map_err(from_store)?;
        let watcher = self.watcher_seen(self.watcher_running(), None)?;
        let pending = counts
            .iter()
            .filter(|(state, _)| {
                !car_machine::vocab_gen::domain_states::TERMINAL
                    .contains(&state.as_str().unwrap_or_default())
            })
            .map(|(_, count)| match count {
                Value::Int(n) => n.as_i64().unwrap_or(0),
                _ => 0,
            })
            .sum();
        Ok(StateFacts {
            enabled: pyval::truthy(get(&stored, "enabled")),
            observe_only: pyval::truthy(get(&stored, "observe_only")),
            counts,
            legacy: true,
            watcher,
            watcher_homes: Value::Null,
            codes: Vec::new(),
            pending,
            marks: None,
        })
    }
}

#[cfg(test)]
mod tests;
