//! Core claims, resends and plug claims check the same conversation under the writer lock.
use super::*;

/// A native claim takes only the original ledger and gate checks.
pub(crate) enum OwnerCheck {
    Native,
    Indexed { plug: bool },
}

impl Store {
    pub(crate) fn claim_owners(
        &self,
        db: &Connection,
        thread: &Value,
        id: Option<&str>,
    ) -> Result<(i64, OwnerCheck)> {
        let others = others_in_flight(db, thread, id.unwrap_or_default(), self.indexed)?;
        if !self.indexed {
            return Ok((others, OwnerCheck::Native));
        }
        let thread = crate::value::text(thread).ok_or_else(|| Error::store("Invalid thread_id"))?;
        let id = id.ok_or_else(|| Error::store("Invalid interruption_id"))?;
        let plug = self.check_open(db, thread, id, others)?;
        Ok((others, OwnerCheck::Indexed { plug }))
    }
}

impl OwnerCheck {
    pub(super) fn busy(&self) -> bool {
        matches!(self, Self::Indexed { plug: true })
    }

    pub(super) fn update(
        self,
        db: &Connection,
        row: &Row,
        sql: &str,
        values: &[Value],
    ) -> Result<()> {
        let Self::Indexed { plug } = self else {
            execute(db, sql, values)?;
            return Ok(());
        };
        let mut statement = db.prepare_cached(sql)?;
        let args = rusqlite::params_from_iter(values.iter().map(crate::value::Sql));
        if statement.execute(args)? != 1 {
            return Err(Error::store("State transaction failed"));
        }
        crate::reservations::grant_core(db, row, plug)
    }
}
