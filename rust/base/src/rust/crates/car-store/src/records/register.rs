//! Register and link one detection under the same write lock.
use super::*;
use crate::codec::{Codex, ProductCodec};
use crate::machine::ids;
use crate::machine::policy::gates::{birth_stop, inherited};
use crate::validate::is_usage;
use crate::value::{first, set, set_lit, text};
use rusqlite::Connection;

impl Store {
    /// `register(record, now, ...)`: the record with its schedule and its chain, in one transaction. False,
    /// without raising, when this failure is known already (the same turn under another identity is journaled).
    pub fn register(&self, record: &Row, now: f64, options: &Register) -> Result<bool> {
        self.register_inner(record, now, options, false)
    }

    /// Only for products that reuse a step number after an edit. Require the
    /// exact key of this attempt, including its home, before allowing reuse.
    pub fn register_step(
        &self,
        record: &Row,
        now: f64,
        options: &Register,
        identity: &Value,
    ) -> Result<bool> {
        let expected = car_machine::domain::ids::interruption_id(
            get(record, "thread_id"),
            get(record, "turn_id"),
            identity,
            get(record, "ordinal"),
            &options.home_key,
        )
        .map_err(|_| Error::store("Invalid step identity"))?;
        if text(get(record, "interruption_id")) != Some(expected.as_str()) {
            return Err(Error::store("Invalid step identity"));
        }
        self.register_inner(record, now, options, true)
    }

    fn register_inner(
        &self,
        record: &Row,
        now: f64,
        options: &Register,
        step: bool,
    ) -> Result<bool> {
        check_now(now)?;
        let row = Codex::detection(record, now, options)?;
        let key_value = get(&row, "interruption_id").clone();
        let record_key = text(&key_value)
            .ok_or_else(|| Error::store("Invalid interruption_id"))?
            .to_owned();
        let marked = options.home_key == string("") && ids::is_digest_text(&options.folder);
        let register = |connection: &Connection| {
            if let Some(existing) = self.row(connection, &record_key)? {
                if !Codex::same_failure(&existing, &row) {
                    return Err(Error::store("Interruption identity collision"));
                }
                return Ok(false);
            }
            let mut row = row.clone();
            if first(
                connection,
                "SELECT 1 FROM interruptions WHERE thread_id=? AND marker=? LIMIT 1",
                &[get(&row, "thread_id").clone(), get(&row, "marker").clone()],
            )?
            .is_some()
            {
                set_lit(&mut row, "marker", Codex::full_marker(&record_key));
            }
            if self.known_otherwise(connection, now, &row, options, step)? {
                return Ok(false);
            }
            Self::registration_hold(connection, &mut row)?;
            let parent = self.parent(connection, &row, options.owner_id.as_deref())?;
            for (name, value) in inherited(
                parent.as_ref(),
                &options.failed_turn_progress,
                &options.legacy_carry,
            ) {
                set(&mut row, name, value);
            }
            let stop = birth_stop(
                parent.as_ref(),
                &options.failed_turn_progress,
                options.limits.as_ref(),
                is_usage(&row),
                now,
                &options.legacy_carry,
            );
            let mut reason = None;
            if let Some((state, why)) = stop {
                set_lit(&mut row, "state", string(state));
                reason = Some(why);
                if why == "parent_cancelled" {
                    set_lit(&mut row, "cancel_requested", Value::Bool(true));
                }
            }
            set_lit(&mut row, "last_error", crate::value::optional(reason));
            let (row, values) = ProductCodec::THIS.encode(row)?;
            let columns = ProductCodec::THIS.columns();
            execute(
                connection,
                &format!(
                    "INSERT INTO interruptions ({}) VALUES ({})",
                    columns.join(","),
                    marks(columns.len())
                ),
                &values,
            )?;
            event(
                connection,
                now,
                "detected",
                Event {
                    record: Some(&row),
                    to_state: text_of(&row, "state"),
                    reason: crate::value::optional(reason),
                    turn_ref: Some("failed"),
                    ..Event::default()
                },
            )?;
            if marked {
                // Where that cannot be written the record is kept all the same.
                let made = get(&row, "detected_at");
                let _ = self.note_record_home(&record_key, made, &options.folder);
            }
            Ok(true)
        };
        let folder = marked.then_some(options.folder.as_str());
        self.register_in_folder(folder, &record_key, now, register)
    }

    /// `chain_parent(thread_id, turn_id, owner_id)`: the record `register` would continue, nothing written.
    pub fn chain_parent(
        &self,
        thread_id: &str,
        turn_id: &str,
        owner_id: Option<&str>,
    ) -> Result<Option<Row>> {
        self.read(|connection| {
            self.find_parent(
                connection,
                &string(thread_id),
                &string(turn_id),
                owner_id,
                None,
            )
        })
    }

    fn find_parent(
        &self,
        connection: &Connection,
        thread_id: &Value,
        turn_id: &Value,
        owner_id: Option<&str>,
        home: Option<&Value>,
    ) -> Result<Option<Row>> {
        let local = |parent: &Row| home.is_none_or(|key| get(parent, "home_key") == key);
        let found = self.records(
            connection,
            " WHERE thread_id=? AND recovery_turn_id=?",
            &[thread_id.clone(), turn_id.clone()],
        )?;
        if let Some(found) = found.into_iter().find(local) {
            return Ok(Some(found));
        }
        let Some(id) = owner_id else { return Ok(None) };
        Ok(self
            .row(connection, id)?
            .filter(|owner| local(owner) && py_eq(get(owner, "thread_id"), thread_id)))
    }

    fn parent(
        &self,
        connection: &Connection,
        row: &Row,
        owner_id: Option<&str>,
    ) -> Result<Option<Row>> {
        let owner = self.find_parent(
            connection,
            get(row, "thread_id"),
            get(row, "turn_id"),
            owner_id,
            Some(get(row, "home_key")),
        )?;
        let Some(mut owner) = owner else {
            return Ok(None);
        };
        if text_of(&owner, "interruption_id") != owner_id
            || matches!(
                text_of(&owner, "last_error"),
                Some("ambiguous_receipt" | "duplicate_marker")
            )
        {
            return Ok(Some(owner));
        }
        if matches!(get(&owner, "recovery_turn_id"), Value::Null) {
            match execute(
                connection,
                "UPDATE interruptions SET recovery_turn_id=? WHERE interruption_id=? AND recovery_turn_id IS NULL",
                &[
                    get(row, "turn_id").clone(),
                    string(owner_id.unwrap_or_default()),
                ],
            ) {
                Ok(_) => set_lit(&mut owner, "recovery_turn_id", get(row, "turn_id").clone()),
                Err(error) => {
                    let error = Error::from(error);
                    if !error.is_integrity() {
                        return Err(error);
                    }
                }
            }
        }
        Ok(Some(owner))
    }
}
