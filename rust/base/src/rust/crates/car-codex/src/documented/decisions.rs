//! Bind the watcher's existing SQL to a private snapshot for comparison.
//! A real home still has healthy databases during a probe. The ordinary
//! checked-open path must never deliberately fail an open to simulate a break.
use super::*;
use crate::documented::{After, LiveProbe, Need, require};
use crate::source::LocalSource as FileSource;

// Intentionally instantiate these implementations on the probe's private
// reader. Importing the modules would bind their methods to FileSource
// and silently compare the healthy history file with itself.
#[allow(dead_code, clippy::duplicate_mod)]
#[path = "../source/chain.rs"]
mod chain;
#[allow(dead_code, clippy::duplicate_mod)]
#[path = "../source/turns.rs"]
mod turns;

struct LocalSource {
    base: FileSource,
    db: Connection,
    anchor: After,
}

impl std::ops::Deref for LocalSource {
    type Target = FileSource;
    fn deref(&self) -> &FileSource {
        &self.base
    }
}

impl LocalSource {
    fn recorded(&self, _id: &str, row: &Row) -> bool {
        row.get("turn_id").text() == Some(self.anchor.turn_id.as_str())
            && row.get("rollout_ordinal") == &Cell::Int(self.anchor.ordinal)
    }
    fn with_origin<T>(
        &self,
        kind: &str,
        about: About<'_>,
        body: impl FnOnce(&Connection, bool) -> Result<T>,
    ) -> Result<T> {
        if kind == "history" {
            return body(&self.db, true);
        }
        self.base.with_origin(kind, about, body)
    }
}

impl FileSource {
    pub(crate) fn probe_decisions(
        &self,
        probe: LiveProbe,
        db: Connection,
        id: &str,
        at: &After,
        completed: Value,
        marker: &str,
    ) -> Result<(Connection, Result<Option<Map>>, Result<Map>)> {
        // The probe has one file-backed anchor. The gate on recorded_turns
        // is intentionally closed, so place this one verified id on the
        // complete snapshot and leave every other position provisional.
        let _ = probe;
        let row = sql::first(
            &db,
            "SELECT completed_at,rollout_ordinal FROM thread_turns
            WHERE thread_id=? AND turn_id=?",
            &[Param::Text(id), Param::Text(&at.turn_id)],
        )?
        .ok_or_else(Error::unavailable)?;
        if !epoch(&completed)?
            || !pyval::eq(&row.at(0).value(), &completed)
            || !(0..SPAN).contains(&i128::from(at.ordinal))
            || db.path().is_some_and(|s| !s.is_empty())
        {
            return Err(Error::unavailable());
        }
        db.execute_batch("PRAGMA query_only=OFF")?;
        db.execute(
            "UPDATE thread_turns SET rollout_ordinal=CASE WHEN turn_id=? THEN ?
            ELSE CAST(rollout_ordinal-?+? AS REAL) END WHERE thread_id=?",
            rusqlite::params![at.turn_id, at.ordinal, row.at(1).param(), at.ordinal, id],
        )?;
        db.execute_batch("PRAGMA query_only=ON")?;
        require(&db, Need::After(at))?;
        let reader = LocalSource {
            base: self.clone(),
            db,
            anchor: at.clone(),
        };
        let latest = reader.latest(id);
        let observation = reader.turn_observation(id, &at.turn_id, marker);
        Ok((reader.db, latest, observation))
    }
}
