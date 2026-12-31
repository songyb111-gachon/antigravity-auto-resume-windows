//! `control/records.py`: one record as every interface shows it, and the three listings built from it - Pending,
//! History, the timeline and the statistics. `describe_record` is the wire shape the window, the panel and the
//! command line all read, held to the byte by `tests/golden/`.

use std::collections::{BTreeMap, BTreeSet};

use car_machine::domain::{public, record::Record};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval;
use car_policy::classify::gates::{GATES, decode_gates, would_send_at};
use car_policy::settings::homes;
use car_store::Store;
use car_store::value::{Row, get, number, text_of};

use crate::error::{MAX_BUDGET_RESETS, Res, interruption_id, refuse};
use crate::layer::{Control, from_store};
use crate::look::{self, Look};
use crate::oncewords::OnceWords;
use crate::parts::Names;
use crate::status::other_class;

/// `_REASON_UNCHANGED`: the journal entries that change a schedule or a flag and never the record's stored reason.
const REASON_UNCHANGED: &[&str] = &[
    "retry_now",
    "cancel_requested",
    "would_send",
    "rescan_rechecked",
    "rescan_unresolved",
    "rescan_changed",
];

fn object(pairs: Vec<(&str, Value)>) -> Value {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(key), value);
    }
    Value::Object(map)
}

fn held(row: &Row, name: &str) -> Value {
    get(row, name).clone()
}

/// `history`'s limit: how many rows the Dashboard's History page shows, too.
pub(crate) const HISTORY_ROWS: i64 = 200;

/// `receipts(rows)`: what delivery showed of each continuation of one chain, oldest first.
pub fn receipts(rows: &[Row]) -> Vec<Value> {
    let mut sorted: Vec<&Row> = rows.iter().collect();
    sorted.sort_by(|a, b| {
        let at = |row: &Row| number(get(row, "detected_at")).unwrap_or(0.0);
        at(a)
            .partial_cmp(&at(b))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                text_of(a, "interruption_id")
                    .unwrap_or_default()
                    .cmp(text_of(b, "interruption_id").unwrap_or_default())
            })
    });
    let mut found = Vec::new();
    for row in sorted {
        let id = held(row, "interruption_id");
        let with = |kind: &str, at: Value| {
            object(vec![
                ("interruption_id", id.clone()),
                ("kind", Value::from(kind)),
                ("at", at),
            ])
        };
        if pyval::truthy(get(row, "recovery_turn_id")) && pyval::truthy(get(row, "turn_started_at"))
        {
            found.push(with("seen", held(row, "turn_started_at")));
        } else if text_of(row, "state") == Some("submission_unknown") {
            let at = if pyval::truthy(get(row, "submitted_at")) {
                held(row, "submitted_at")
            } else {
                held(row, "last_claim_at")
            };
            found.push(with("uncertain", at));
        } else if pyval::truthy(get(row, "first_queued_at")) {
            found.push(with("queued", held(row, "first_queued_at")));
        }
    }
    found
}

/// `describe_record(row, enabled=, thread_enabled=, watcher=)`: one record as every interface shows it.
pub fn describe_record(
    row: &Row,
    enabled: &Value,
    thread_enabled: bool,
    watcher: &Value,
) -> Res<Map> {
    let record = Value::Object(row.clone());
    let described = public::describe(&record, enabled, &Value::Bool(thread_enabled), watcher)
        .map_err(other_class)?;
    let Value::Object(described) = &described else {
        unreachable!("describe answers an object")
    };
    let part = |name: &str| described.get(name).cloned().unwrap_or(Value::Null);
    let gates = if pyval::truthy(get(row, "gate_eval")) {
        let vector = decode_gates(get(row, "gate_eval"));
        let mut map = Map::new();
        for name in GATES {
            let (result, reason) = vector.or_unknown(name);
            map.insert(
                Str::from(*name),
                Value::Array(vec![Value::from(result), Value::from(reason)]),
            );
        }
        Value::Object(map)
    } else {
        Value::Null
    };
    let resets = match get(row, "budget_resets") {
        Value::Int(int) => int.as_i64().unwrap_or(0),
        _ => 0,
    };
    let postponed = car_store::machine::own_postponement(row, None)
        .map_err(from_store)?
        .map_or(Value::Null, Value::Float);
    let mut out = Map::new();
    let mut put = |name: &str, value: Value| {
        out.insert(Str::from(name), value);
    };
    put("interruption_id", held(row, "interruption_id"));
    put("thread_id", held(row, "thread_id"));
    put("state", held(row, "state"));
    put("code", part("code"));
    put("reason", part("reason"));
    put("overlays", part("overlays"));
    put("eligible_at", part("eligible_at"));
    put("terminal", part("terminal"));
    put("category", held(row, "category"));
    if !car_machine::domain::profiles::THIS.pools.is_empty() {
        let pool = get(row, "blocked_pool");
        put(
            "blocked_pool",
            if pyval::truthy(pool) {
                pool.clone()
            } else {
                Value::from("")
            },
        );
    }
    put("detected_at", held(row, "detected_at"));
    put("reset_at", held(row, "reset_at"));
    put("next_retry_at", held(row, "next_retry_at"));
    put("recovery_attempts", held(row, "recovery_attempts"));
    put("no_progress_count", held(row, "no_progress_count"));
    put("chain_continuations", held(row, "chain_continuations"));
    put("chain_origin_id", held(row, "chain_origin_id"));
    put(
        "parent_interruption_id",
        held(row, "parent_interruption_id"),
    );
    put("budget_resets", held(row, "budget_resets"));
    put(
        "budget_resets_left",
        Value::from((MAX_BUDGET_RESETS - resets).max(0)),
    );
    put(
        "cancel_requested",
        Value::Bool(pyval::truthy(get(row, "cancel_requested"))),
    );
    put("recovery_turn_status", held(row, "recovery_turn_status"));
    put(
        "user_joined",
        Value::Bool(pyval::truthy(get(row, "user_joined"))),
    );
    put(
        "after_user_work",
        Value::Bool(pyval::truthy(get(row, "after_user_work"))),
    );
    put("outcome_at", held(row, "outcome_at"));
    put("first_queued_at", held(row, "first_queued_at"));
    put("gates", gates);
    put("gates_at", held(row, "gate_eval_at"));
    put("not_before", held(row, "not_before"));
    put("postponed_until", postponed);
    put("hold", held(row, "hold"));
    put("would_send_at", would_send_at(row));
    put("context_tokens", held(row, "context_tokens"));
    Ok(out)
}

/// `_other_homes(configured)`: home_key -> (alias, folder) for each Codex home Settings add.
pub(crate) fn other_homes(control: &Control, configured: &Value) -> Vec<(String, (Value, Str))> {
    let os = control.host.os();
    let configured = if pyval::truthy(configured) {
        configured.clone()
    } else {
        Value::Array(Vec::new())
    };
    let Value::Array(entries) = &homes::coerce(&*os, &configured, &Value::Array(Vec::new())) else {
        return Vec::new();
    };
    let mut found: Vec<(String, (Value, Str))> = Vec::new();
    for entry in entries {
        let Value::Object(map) = entry else { continue };
        let (Some(Value::Str(path)), Some(alias)) = (map.get("path"), map.get("alias")) else {
            continue;
        };
        let keys = path
            .as_str()
            .and_then(|home| control.host.parts().record_keys(home, false))
            .unwrap_or_else(|| homes::key(&*os, path).into_iter().collect());
        for key in keys {
            found.retain(|(each, _)| *each != key);
            found.push((key, (alias.clone(), path.clone())));
        }
    }
    found
}

/// Whether a record that no home in Settings claims is the main folder's own. A product without keys has no other.
pub(crate) fn primary_records(control: &Control) -> impl Fn(&Row) -> bool + use<> {
    let host = &control.host;
    let primary = host.parts().record_keys(&host.codex_home(), true);
    move |row| {
        primary.as_ref().is_none_or(|keys| {
            text_of(row, "home_key").is_some_and(|key| keys.iter().any(|k| k == key))
        })
    }
}

/// `_usage_check(check, row)`: a row's usage check, with whether the recovery has been continued since it lifted the
/// reset.
fn usage_check(check: Option<&Value>, row: &Row) -> Value {
    let Some(Value::Object(check)) = check else {
        return Value::Null;
    };
    if check.is_empty() {
        return Value::Null;
    }
    let sent = match get(row, "submitted_at") {
        Value::Float(x) => Some(*x),
        Value::Int(int) => int.as_i64().map(|each| each as f64),
        _ => None,
    };
    let at = match check.get("at") {
        Some(Value::Float(x)) => *x,
        Some(Value::Int(int)) => int.as_i64().unwrap_or(0) as f64,
        _ => 0.0,
    };
    let lifted = check.get("lifted").is_some_and(pyval::truthy);
    let continued = lifted && sent.is_some_and(|sent| sent >= at);
    let mut merged = check.clone();
    merged.insert(Str::from("continued"), Value::Bool(continued));
    Value::Object(merged)
}

/// The listing adds these fields after the record's public description.
struct Listing<'a> {
    record: &'a Record,
    thread_enabled: bool,
    tier: Value,
    attempt_limit: Value,
    name: Value,
    project: Value,
    cwd_basename: Value,
    home: Value,
    once_words: bool,
    usage_check: Value,
}

impl Listing<'_> {
    fn render(self, enabled: &Value, watcher: &Value) -> Res<Value> {
        let mut item =
            describe_record(self.record.to_row(), enabled, self.thread_enabled, watcher)?;
        item.insert(
            Str::from("thread_enabled"),
            Value::Bool(self.thread_enabled),
        );
        item.insert(Str::from("tier"), self.tier);
        item.insert(Str::from("attempt_limit"), self.attempt_limit);
        item.insert(Str::from("name"), self.name);
        item.insert(Str::from("project"), self.project);
        item.insert(Str::from("cwd_basename"), self.cwd_basename);
        item.insert(Str::from("home"), self.home);
        item.insert(Str::from("once_words"), Value::Bool(self.once_words));
        item.insert(Str::from("usage_check"), self.usage_check);
        Ok(Value::Object(item))
    }
}

/// A list can be rendered from a tick or a one-shot query. Neither needs the other's storage.
struct ListingRead<'a> {
    rows: &'a [Record],
    enabled: bool,
    disabled: &'a BTreeSet<String>,
    tiers: &'a Map,
    watcher: Value,
}

impl Control {
    /// `_described(store, rows, source)`.
    fn described(
        &self,
        store: &Store,
        state: &crate::layer::State,
        rows: Vec<Row>,
        source: Option<&dyn Names>,
    ) -> Res<Vec<Value>> {
        let rows: Vec<_> = rows.into_iter().map(Record::from_row).collect();
        let settings_row = store.settings_facts().map_err(from_store)?;
        let disabled = look::disabled(store)?;
        let tiers = store.thread_tiers().map_err(from_store)?;
        let watcher = self.watcher(state)?;
        self.render_listing(
            store,
            ListingRead {
                rows: &rows,
                enabled: settings_row.enabled,
                disabled: &disabled,
                tiers: &tiers,
                watcher,
            },
            source,
        )
    }

    pub fn pending_with(
        &self,
        store: &Store,
        look: &Look,
        source: Option<&dyn Names>,
    ) -> Res<Vec<Value>> {
        let disabled = look.disabled.as_ref().map_err(Clone::clone)?;
        let tiers = look.tiers.as_ref().map_err(Clone::clone)?;
        // The description has always tolerated a missing or unreadable heartbeat.
        let watcher = self.watcher_value(
            self.watcher_running(),
            look.heartbeat.as_ref().ok().and_then(Option::as_ref),
        )?;
        self.render_listing(
            store,
            ListingRead {
                rows: &look.pending,
                enabled: look.settings.enabled,
                disabled,
                tiers,
                watcher,
            },
            source,
        )
    }

    fn render_listing(
        &self,
        store: &Store,
        read: ListingRead<'_>,
        source: Option<&dyn Names>,
    ) -> Res<Vec<Value>> {
        let ListingRead {
            rows,
            enabled,
            disabled,
            tiers,
            watcher,
        } = read;
        let values = self.get_settings()?;
        let attempts = values
            .get("max_recovery_attempts")
            .cloned()
            .unwrap_or(Value::Null);
        let others = other_homes(self, values.get(homes::FIELD).unwrap_or(&Value::Null));
        // Each home's reader with the labels of every conversation listed from it, read at once (`Names::identities`).
        let mut readers: Vec<(Str, BTreeMap<String, Map>)> = Vec::new();
        let belongs = primary_records(self);
        let home_of = |row: &Row| {
            let wanted = text_of(row, "home_key").unwrap_or_default();
            others
                .iter()
                .find(|(key, _)| key == wanted)
                .map(|(_, found)| found.clone())
        };
        let named = |reader: &dyn Names, path: Option<&Str>| -> BTreeMap<String, Map> {
            let threads: Vec<&str> = rows
                .iter()
                .filter(|row| path.is_some() || belongs(row.to_row()))
                .filter(|row| home_of(row.to_row()).map(|(_, each)| each).as_ref() == path)
                .map(|row| text_of(row.to_row(), "thread_id").unwrap_or_default())
                .collect();
            reader.identities(&threads)
        };
        let own = source.map(|reader| named(reader, None)).unwrap_or_default();
        let worded: Vec<String> = OnceWords::of(&self.paths.once_words_file, &*self.host)
            .held()
            .map(|entries| entries.into_iter().map(|(key, _)| key).collect())
            .unwrap_or_default();
        let checked = store
            .usage_checks_shown(self.host.now() - 86400.0)
            .unwrap_or_default();
        let enabled = Value::Bool(enabled);
        let mut listed = Vec::new();
        for record in rows {
            let row = record.to_row();
            let thread = text_of(row, "thread_id").unwrap_or_default().to_owned();
            let home = home_of(row);
            let mut labels = &own;
            if let (Some((_, path)), Some(base)) = (&home, source) {
                let at = readers.iter().position(|(each, _)| each == path);
                let at = match at {
                    Some(at) => at,
                    None => {
                        let made = path.as_str().and_then(|text| base.elsewhere(text));
                        let found = made.map(|reader| named(&*reader, Some(path)));
                        readers.push((path.clone(), found.unwrap_or_default()));
                        readers.len() - 1
                    }
                };
                labels = &readers[at].1;
            }
            let identity = labels
                .get(&thread)
                .filter(|_| home.is_some() || belongs(row));
            let thread_enabled = !disabled.contains(&thread);
            let said = |name: &str| {
                identity
                    .and_then(|labels| labels.get(name))
                    .cloned()
                    .unwrap_or(Value::Null)
            };
            let key = text_of(row, "interruption_id").unwrap_or_default();
            listed.push(
                Listing {
                    record,
                    thread_enabled,
                    tier: tiers.get(thread.as_str()).cloned().unwrap_or(Value::Null),
                    attempt_limit: if text_of(row, "category") == Some("usage_limit") {
                        Value::Null
                    } else {
                        attempts.clone()
                    },
                    name: said("name"),
                    project: said("project"),
                    cwd_basename: said("cwd_basename"),
                    home: home
                        .as_ref()
                        .map_or(Value::Null, |(alias, _)| alias.clone()),
                    once_words: worded.iter().any(|each| each == key),
                    usage_check: usage_check(checked.get(key), row),
                }
                .render(&enabled, &watcher)?,
            );
        }
        Ok(listed)
    }

    /// `_labels()`: display names for conversations, read-only from Codex's own state, or None.
    pub fn labels(&self) -> Option<Box<dyn Names>> {
        self.host
            .parts()
            .names(self.host.os(), &self.host.codex_home(), None)
    }

    /// `list_pending(include_terminal=False, source=None)`.
    pub fn list_pending(
        &self,
        include_terminal: bool,
        source: Option<&dyn Names>,
    ) -> Res<Vec<Value>> {
        let state = self.open(false)?;
        let crate::layer::State::Current(store) = &state else {
            return refuse(car_store::open::UPGRADE_PENDING, "upgrade_pending");
        };
        let rows = if include_terminal {
            store.all_records()
        } else {
            store.pending()
        }
        .map_err(from_store)?;
        self.described(store, &state, rows, source)
    }

    /// Only a full History can have missed a more recent outcome.
    pub(crate) fn recent_outcomes(&self, source: Option<&dyn Names>) -> Res<Vec<Value>> {
        let state = self.open(false)?;
        let crate::layer::State::Current(store) = &state else {
            return refuse(car_store::open::UPGRADE_PENDING, "upgrade_pending");
        };
        let rows = store.recent_outcomes().map_err(from_store)?;
        self.described(store, &state, rows, source)
    }

    /// `history(limit=200, include_hidden=False, source=None)`: recent recoveries, newest first.
    pub fn history(&self, source: Option<&dyn Names>) -> Res<Vec<Value>> {
        let state = self.open(false)?;
        let crate::layer::State::Current(store) = &state else {
            return refuse(car_store::open::UPGRADE_PENDING, "upgrade_pending");
        };
        let rows = store.history(false, HISTORY_ROWS).map_err(from_store)?;
        self.described(store, &state, rows, source)
    }

    /// The history's rows and every recovery that waits, oldest first, and whether older ones may be left out (v0.6.29:
    /// what a model's list with the finished ones is). None the history was cleared of; one read, as one list is.
    pub fn history_and_waiting(&self) -> Res<(Vec<Value>, bool)> {
        let state = self.open(false)?;
        let crate::layer::State::Current(store) = &state else {
            return refuse(car_store::open::UPGRADE_PENDING, "upgrade_pending");
        };
        let mut rows = store.history(false, HISTORY_ROWS).map_err(from_store)?;
        let full = rows.len() as i64 >= HISTORY_ROWS;
        for row in store.pending().map_err(from_store)? {
            let id = text_of(&row, "interruption_id");
            if !rows
                .iter()
                .any(|each| text_of(each, "interruption_id") == id)
            {
                rows.push(row);
            }
        }
        car_machine::pyval::sort_by(&mut rows, &mut |a, b| {
            let at = |row: &Row| number(get(row, "detected_at")).unwrap_or(0.0);
            at(a)
                .total_cmp(&at(b))
                .then_with(|| text_of(a, "interruption_id").cmp(&text_of(b, "interruption_id")))
        });
        Ok((self.described(store, &state, rows, None)?, full))
    }

    /// `timeline(interruption_id)`: the content-free journal of one recovery's whole chain, oldest first.
    pub fn timeline(&self, id: &Value) -> Res<Value> {
        let key = interruption_id(id)?;
        let store = self.open_current()?;
        let Some(record) = store.get(&key).map_err(from_store)? else {
            return refuse("no such interruption", "no_such_interruption");
        };
        let origin = text_of(&record, "chain_origin_id")
            .unwrap_or_default()
            .to_owned();
        let mut events = store.events(None, Some(&origin), 500).map_err(from_store)?;
        let chain: Vec<Row> = store
            .all_records()
            .map_err(from_store)?
            .into_iter()
            .filter(|row| text_of(row, "chain_origin_id") == Some(origin.as_str()))
            .collect();
        drop(store);
        let mut previous: Vec<(Value, Value)> = Vec::new();
        for event in &mut events {
            let to_state = held(event, "to_state");
            let owner = held(event, "interruption_id");
            let code = if pyval::truthy(&to_state)
                && pyval::eq(&held(event, "from_state"), &to_state)
                && text_of(event, "code").is_some_and(|word| REASON_UNCHANGED.contains(&word))
                && previous.iter().any(|(each, _)| pyval::eq(each, &owner))
            {
                previous
                    .iter()
                    .find(|(each, _)| pyval::eq(each, &owner))
                    .map(|(_, code)| code.clone())
                    .unwrap_or(Value::Null)
            } else if pyval::truthy(&to_state) {
                let mut probe = Map::new();
                probe.insert(Str::from("state"), to_state.clone());
                probe.insert(Str::from("last_error"), held(event, "reason"));
                Value::from(public::public_code(&Value::Object(probe)).map_err(other_class)?)
            } else {
                Value::Null
            };
            event.insert(Str::from("to_code"), code.clone());
            if !matches!(code, Value::Null) {
                previous.retain(|(each, _)| !pyval::eq(each, &owner));
                previous.push((owner, code));
            }
        }
        Ok(object(vec![
            ("interruption_id", Value::from(key)),
            ("chain_origin_id", Value::from(origin)),
            (
                "events",
                Value::Array(events.into_iter().map(Value::Object).collect()),
            ),
            ("receipts", Value::Array(receipts(&chain))),
        ]))
    }

    /// `statistics(days=None)`.
    pub fn statistics(&self, days: Option<&Value>) -> Res<Value> {
        let seconds = match days {
            Some(Value::Float(x)) if *x != 0.0 => Some(*x),
            Some(Value::Int(int)) if int.as_i64() != Some(0) => Some(
                int.as_i64()
                    .map(|each| each as f64)
                    .unwrap_or_else(|| int.to_string().parse().unwrap_or(f64::INFINITY)),
            ),
            _ => None,
        };
        let since = match seconds {
            None => 0.0,
            Some(days) => (self.host.now() - days * 86400.0).max(0.0),
        };
        let store = self.open_current()?;
        let mut result = store.statistics(since, None).map_err(from_store)?;
        result.insert(
            Str::from("period_days"),
            days.cloned().unwrap_or(Value::Null),
        );
        Ok(Value::Object(result))
    }
}
