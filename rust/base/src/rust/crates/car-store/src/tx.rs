//! Ownership of one SQLite transaction. Acquisition, commit and rollback keep SQLite's original error;
//! each caller translates it at its existing boundary.

use rusqlite::Connection;

use crate::value::execute;

impl crate::Store {
    /// One last best-effort batch before closing the connection. Never
    /// spend the normal busy timeout waiting for a competing writer.
    pub fn try_at_stop(&self, write: impl FnOnce()) {
        if let Ok(db) = self.open_connection()
            && db.busy_timeout(std::time::Duration::ZERO).is_ok()
        {
            write();
            let _ = db.busy_timeout(crate::session::BUSY_TIMEOUT);
        }
    }

    /// External checks are current only at entry. A competing writer
    /// means no launch, and the next attempt must prepare from scratch.
    pub(crate) fn launch_guard<T>(
        &self,
        consent: impl FnOnce(&Connection) -> crate::errors::Result<bool>,
        launch: impl FnOnce(Option<bool>) -> T,
    ) -> crate::errors::Result<T> {
        let db = self.open_connection()?;
        db.busy_timeout(std::time::Duration::ZERO)?;
        let acquired = Tx::begin(db, Begin::Immediate);
        db.busy_timeout(crate::session::BUSY_TIMEOUT)?;
        let tx = match acquired.map_err(crate::errors::Error::from) {
            Ok(tx) => tx,
            Err(e) if e.is_busy() => return Ok(launch(None)),
            Err(_) => return Err(crate::errors::Error::store("State transaction failed")),
        };
        let answer = launch(Some(consent(db)?));
        tx.commit()?;
        Ok(answer)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Begin {
    Deferred,
    Immediate,
}

pub(crate) struct Tx<'c> {
    connection: &'c Connection,
    active: bool,
}

impl<'c> Tx<'c> {
    pub(crate) fn begin(connection: &'c Connection, mode: Begin) -> rusqlite::Result<Self> {
        let statement = match mode {
            Begin::Deferred => "BEGIN",
            Begin::Immediate => "BEGIN IMMEDIATE",
        };
        execute(connection, statement, &[])?;
        Ok(Self {
            connection,
            active: true,
        })
    }

    /// If commit fails, roll back explicitly: a rollback error has precedence over the commit error.
    pub(crate) fn commit(mut self) -> rusqlite::Result<()> {
        match execute(self.connection, "COMMIT", &[]) {
            Ok(_) => {
                self.active = false;
                Ok(())
            }
            Err(error) => {
                self.rollback()?;
                Err(error)
            }
        }
    }

    pub(crate) fn rollback(mut self) -> rusqlite::Result<()> {
        let outcome = Self::rollback_open(self.connection);
        self.active = false;
        outcome
    }

    /// SQLite can itself roll back a transaction on error. A failed nested acquisition at the session seam
    /// also retains the reference's rollback of the already-open transaction.
    pub(crate) fn rollback_open(connection: &Connection) -> rusqlite::Result<()> {
        if !connection.is_autocommit() {
            execute(connection, "ROLLBACK", &[])?;
        }
        Ok(())
    }
}

impl Drop for Tx<'_> {
    fn drop(&mut self) {
        if self.active && !self.connection.is_autocommit() {
            let _ = self.connection.execute_batch("ROLLBACK");
        }
    }
}
