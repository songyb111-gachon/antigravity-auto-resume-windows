//! Records: registering one, reading them back, and the rules a change must obey.

use car_machine::domain::newtypes::{HomeKey, InterruptionId};
use car_machine::domain::record::Record;
use car_machine::domain::states::{RecordState, plain_move};
use car_machine::json::Str;
use car_machine::json::Value;

use crate::columns::MUTABLE;

use crate::errors::{Error, Result};
use crate::journal::{Event, event, finite_value};
use crate::machine::has;
use crate::machine::policy::gates::{Limits, was_resent};
use crate::machine::vocab::{STATES, TERMINAL, WAITING};
use crate::session::Store;
mod register;
use crate::validate::{now as check_now, validated_record};
use crate::value::{Row, execute, get, marks, py_eq, string, text_of, truthy, words};

/// A record's `columns`, in their order; one it does not have is left out.
fn only(mut row: Row, columns: &[&str]) -> Row {
    let mut kept = Row::with_capacity(columns.len());
    for name in columns {
        if let Some((name, value)) = row.swap_remove_entry(*name) {
            kept.insert(name, value);
        }
    }
    kept
}

/// `register`'s keywords, at their defaults.
#[derive(Clone, Debug)]
pub struct Register {
    /// Compatibility field for callers still passing state words. Use `Register::new` for typed callers.
    pub state: String,
    pub next_retry_at: Option<f64>,
    pub owner_id: Option<String>,
    /// `failed_turn_progress`: None, or a bool; only `True` itself counts as progress.
    pub failed_turn_progress: Value,
    pub legacy_carry: Value,
    pub limits: Option<Limits>,
    pub hold: Value,
    pub task_print: Value,
    pub context_tokens: Value,
    pub home_key: Value,
    /// The key of the folder the default home is now, where the record is the default home's (`folders.rs`).
    pub folder: String,
    /// The conversation's pool and the one that ran out, for the product whose records have them (`POOL_COLUMNS`).
    pub pools: [String; 2],
}

impl Default for Register {
    fn default() -> Self {
        Self::new(RecordState::WaitingReset)
    }
}

impl Register {
    pub fn new(state: RecordState) -> Self {
        Register {
            state: state.as_str().into(),
            next_retry_at: None,
            owner_id: None,
            failed_turn_progress: Value::Null,
            legacy_carry: Value::Null,
            limits: None,
            hold: Value::Null,
            task_print: Value::Null,
            context_tokens: Value::Null,
            home_key: string(""),
            folder: String::new(),
            pools: Default::default(),
        }
    }
}

/// `update`'s keywords besides the changes.
#[derive(Clone, Debug)]
pub struct Update {
    pub at: Option<f64>,
    pub actor: String,
    pub event: Option<String>,
    pub flags: i64,
}

impl Default for Update {
    fn default() -> Self {
        Update {
            at: None,
            actor: "engine".into(),
            event: None,
            flags: 0,
        }
    }
}

/// `failure_marks`' states (v0.6.20, standard J14).
pub const FAILED_STATES: &[&str] = &[
    RecordState::Failed.as_str(),
    RecordState::RecoveryTurnFailed.as_str(),
    RecordState::RetryBudgetExhausted.as_str(),
    RecordState::NoProgressExhausted.as_str(),
    RecordState::HandedOver.as_str(),
];
pub const UNCONFIRMED_STATES: &[&str] = &[
    RecordState::SubmissionUnknown.as_str(),
    RecordState::OutcomeUnverified.as_str(),
];

impl Store {
    /// `get(interruption_id)`.
    pub fn get(&self, interruption_id: &str) -> Result<Option<Row>> {
        self.read(|connection| self.row(connection, interruption_id))
    }

    pub fn record(&self, interruption_id: &InterruptionId) -> Result<Option<Record>> {
        let id = interruption_id
            .as_text()
            .as_str()
            .ok_or_else(|| Error::store("Invalid interruption_id"))?;
        self.read(|connection| self.record_row(connection, id))
    }

    /// `all_records()`, oldest first.
    pub fn all_records(&self) -> Result<Vec<Row>> {
        self.read(|connection| {
            self.sorted_as(
                connection,
                "",
                " ORDER BY detected_at, interruption_id",
                &[],
                Some,
            )
        })
    }

    /// `records_in(states, home_key=None)`.
    pub fn records_in(&self, states: &[String], home_key: Option<&str>) -> Result<Vec<Row>> {
        let names: Vec<_> = states.iter().map(String::as_str).collect();
        self.records_where(&names, home_key, &mut |_| true)
    }

    /// [`Store::records_in`], but for those `wanted` says no to: none of them is held once it is read, however many a
    /// person's history keeps.
    pub fn records_where(
        &self,
        states: &[&str],
        home_key: Option<&str>,
        wanted: &mut dyn FnMut(&Row) -> bool,
    ) -> Result<Vec<Row>> {
        let known: Vec<&str> = STATES
            .iter()
            .copied()
            .filter(|state| states.contains(state))
            .collect();
        self.selected_as(&known, home_key, None, |row| wanted(&row).then_some(row))
    }

    /// The same oldest-first query with typed states and home. The legacy row signature remains available.
    pub fn records_with(
        &self,
        states: &[RecordState],
        home_key: Option<&HomeKey>,
    ) -> Result<Vec<Record>> {
        self.records_at(states, home_key, None)
    }

    pub fn records_at(
        &self,
        states: &[RecordState],
        home_key: Option<&HomeKey>,
        follow: Option<(f64, f64)>,
    ) -> Result<Vec<Record>> {
        let wanted: Vec<&str> = STATES
            .iter()
            .copied()
            .filter(|word| states.iter().any(|state| state.as_str() == *word))
            .collect();
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let home = home_key
            .map(|key| {
                key.as_text()
                    .as_str()
                    .ok_or_else(|| Error::store("Invalid home_key"))
            })
            .transpose()?;
        self.selected_as(&wanted, home, follow, |row| Some(Record::from_row(row)))
    }

    fn selected_as<T>(
        &self,
        wanted: &[&str],
        home_key: Option<&str>,
        follow: Option<(f64, f64)>,
        keep: impl FnMut(Row) -> Option<T>,
    ) -> Result<Vec<T>> {
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let mut parameters = words(wanted);
        let home = match home_key {
            Some(home) => {
                parameters.push(string(home));
                " AND home_key=?"
            }
            None => "",
        };
        // still_followed: never age out a queue receipt or a missing timestamp.
        let live = if let Some((now, window)) = follow {
            parameters.extend([now, now, window].map(Value::Float));
            " AND (state<>'submission_unknown' OR queue_id IS NOT NULL OR
             ?-coalesce(nullif(submitted_at,0),nullif(detected_at,0),?)<=?)"
        } else {
            ""
        };
        self.read(|connection| {
            self.sorted_as(
                connection,
                &format!(" AND state IN ({}){home}{live}", marks(wanted.len())),
                " ORDER BY detected_at, interruption_id",
                &parameters,
                keep,
            )
        })
    }

    /// `pending()`: every record not final.
    pub fn pending(&self) -> Result<Vec<Row>> {
        let states: Vec<String> = STATES
            .iter()
            .filter(|state| !TERMINAL.contains(state))
            .map(|state| state.to_string())
            .collect();
        self.records_in(&states, None)
    }

    /// [`Store::pending`]'s records, only these columns of each held: for a look that repeats all day and reads a few.
    pub fn pending_of(&self, columns: &[&str]) -> Result<Vec<Row>> {
        let open: Vec<&str> = STATES
            .iter()
            .copied()
            .filter(|state| !TERMINAL.contains(state))
            .collect();
        self.selected_as(&open, None, None, |row| Some(only(row, columns)))
    }

    /// `failure_marks()`: {failed_at, started_at, unconfirmed_at} for the icon.
    pub fn failure_marks(&self) -> Result<Row> {
        let newest = |states: &[&str]| {
            format!(
                "SELECT max(outcome_at) FROM interruptions WHERE state IN ({}) AND outcome_at IS NOT NULL AND history_hidden_at IS NULL",
                marks(states.len())
            )
        };
        let as_words =
            |states: &[&str]| states.iter().map(|state| string(state)).collect::<Vec<_>>();
        let (failed, unconfirmed, started) = self.read(|connection| {
            let failed = crate::value::scalar(connection, &newest(FAILED_STATES), &as_words(FAILED_STATES))?;
            let unconfirmed = crate::value::scalar(connection, &newest(UNCONFIRMED_STATES), &as_words(UNCONFIRMED_STATES))?;
            let started = crate::value::scalar(
                connection,
                "SELECT max(max(coalesce(submitted_at, 0), coalesce(first_queued_at, 0), coalesce(turn_started_at, 0))) FROM interruptions",
                &[],
            )?;
            Ok((failed, unconfirmed, started))
        })?;
        let started = finite_value(&started, None).filter(|started| *started != 0.0);
        let mut marks_found = Row::new();
        marks_found.insert(
            Str::lit("failed_at"),
            crate::value::float_or_null(finite_value(&failed, None)),
        );
        marks_found.insert(Str::lit("started_at"), crate::value::float_or_null(started));
        marks_found.insert(
            Str::lit("unconfirmed_at"),
            crate::value::float_or_null(finite_value(&unconfirmed, None)),
        );
        Ok(marks_found)
    }

    /// `history(include_hidden=False, limit=500)`: records for display, newest first.
    pub fn history(&self, include_hidden: bool, limit: i64) -> Result<Vec<Row>> {
        self.history_as(include_hidden, limit, Some)
    }

    /// [`Store::history`]'s records, only these columns of each held: for a look that repeats all day and reads a few.
    pub fn history_of(
        &self,
        include_hidden: bool,
        limit: i64,
        columns: &[&str],
    ) -> Result<Vec<Row>> {
        self.history_as(include_hidden, limit, |row| Some(only(row, columns)))
    }

    fn history_as<T>(
        &self,
        include_hidden: bool,
        limit: i64,
        keep: impl FnMut(Row) -> Option<T>,
    ) -> Result<Vec<T>> {
        let limit = limit.clamp(1, 10000);
        let filter = if include_hidden {
            ""
        } else {
            " AND history_hidden_at IS NULL"
        };
        self.read(|connection| {
            self.sorted_as(
                connection,
                filter,
                &format!(" ORDER BY detected_at DESC, interruption_id LIMIT {limit}"),
                &[],
                keep,
            )
        })
    }

    /// `update(interruption_id, at=None, actor="engine", event=None, flags=0, **changes)`: a change within
    /// the transition table.
    pub fn update(&self, interruption_id: &str, changes: &Row, options: &Update) -> Result<()> {
        if changes.is_empty()
            || !changes
                .keys()
                .all(|name| name.as_str().is_some_and(|name| MUTABLE.contains(&name)))
        {
            return Err(Error::store("Invalid record update"));
        }
        let entered = self.transaction(|connection| {
            let Some(old) = self.row(connection, interruption_id)? else {
                return Err(Error::store("Unknown interruption"));
            };
            let mut merged = old.clone();
            for (name, value) in changes {
                merged.insert(name.clone(), value.clone());
            }
            let row = validated_record(merged)?;
            let old_state =
                text_of(&old, "state").ok_or_else(|| Error::store("Unknown record state"))?;
            let new_state =
                text_of(&row, "state").ok_or_else(|| Error::store("Unknown record state"))?;
            if old_state != new_state
                && !RecordState::parse(old_state)
                    .zip(RecordState::parse(new_state))
                    .is_some_and(|(from, to)| plain_move(from, to))
            {
                if has(TERMINAL, old_state) {
                    return Err(Error::store("Cannot reactivate terminal interruption"));
                }
                return Err(Error::store(format!(
                    "Illegal state transition {old_state} -> {new_state}"
                )));
            }
            let was_sent = !matches!(get(&old, "submitted_at"), Value::Null);
            if was_sent && matches!(get(&row, "submitted_at"), Value::Null) {
                if !(old_state == RecordState::Submitting.as_str()
                    && matches!(
                        RecordState::parse(new_state),
                        Some(RecordState::WaitingRetry | RecordState::Failed)
                    )
                    && matches!(get(&old, "queue_id"), Value::Null))
                {
                    return Err(Error::store("Cannot clear possible submission"));
                }
            } else if old_state == RecordState::Submitting.as_str()
                && new_state == RecordState::WaitingRetry.as_str()
            {
                return Err(Error::store(
                    "A claimed record returns to waiting only with its send disproved",
                ));
            }
            let old_turn = get(&old, "recovery_turn_id");
            if !matches!(old_turn, Value::Null) && !py_eq(get(&row, "recovery_turn_id"), old_turn) {
                return Err(Error::store("A recovery turn is written once"));
            }
            if truthy(get(&old, "cancel_requested")) && !truthy(get(&row, "cancel_requested")) {
                return Err(Error::store("A cancellation cannot be withdrawn"));
            }
            if has(WAITING, new_state) && was_resent(&old) {
                return Err(Error::store("A resent continuation never waits again"));
            }
            let mut names: Vec<&str> = changes.keys().filter_map(|name| name.as_str()).collect();
            let row = self.finish_unsent(&old, row, &mut names, options.at)?;
            let new_state = text_of(&row, "state").expect("validated");
            let assignments = names
                .iter()
                .map(|name| format!("{name}=?"))
                .collect::<Vec<_>>()
                .join(",");
            let mut values: Vec<Value> = names.iter().map(|name| get(&row, name).clone()).collect();
            values.push(string(interruption_id));
            execute(
                connection,
                &format!("UPDATE interruptions SET {assignments} WHERE interruption_id=?"),
                &values,
            )?;
            crate::reservations::changed(connection, &old, &row)?;
            let entry = |code: &str| {
                event(
                    connection,
                    self.now(options.at)?,
                    code,
                    Event {
                        record: Some(&row),
                        from_state: Some(old_state),
                        to_state: Some(new_state),
                        reason: get(&row, "last_error").clone(),
                        actor: &options.actor,
                        flags: options.flags,
                        ..Event::default()
                    },
                )
            };
            if let Some(code) = &options.event {
                entry(code)?;
            } else if old_state != new_state
                || !py_eq(get(&old, "last_error"), get(&row, "last_error"))
            {
                entry("state")?;
            }
            Ok((old_state != new_state).then_some(row))
        })?;
        if let Some(row) = entered {
            let _ = self.remember_entry(interruption_id, &row);
        }
        Ok(())
    }
}
