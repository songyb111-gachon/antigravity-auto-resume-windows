//! Short, owned read snapshots. No read transaction or callback escapes the methods here; callers must
//! acquire new facts at later decision boundaries.

use car_machine::domain::newtypes::{InterruptionId, ThreadId};
use car_machine::domain::record::Record;

use crate::errors::{Error, Result};
use crate::policy::thread_enabled;
use crate::session::{SettingsFacts, Store, read_settings_facts};
use crate::validate::uuid_text;

#[derive(Debug)]
pub struct ReadFacts {
    /// One validated record or absence per requested record ID, in request order.
    pub records: Vec<Option<Record>>,
    /// One consent flag per requested thread ID, in request order.
    pub thread_enabled: Vec<bool>,
}

impl Store {
    pub fn recent_outcomes(&self) -> Result<Vec<crate::value::Row>> {
        self.read(|connection| {
            self.sorted_as(
                connection,
                " AND history_hidden_at IS NULL AND outcome_at > 0",
                " ORDER BY outcome_at DESC, detected_at DESC, interruption_id LIMIT 4",
                &[],
                Some,
            )
        })
    }

    pub fn settings_facts(&self) -> Result<SettingsFacts> {
        self.read(read_settings_facts)
    }

    /// Read only the requested record and thread facts in one SQLite snapshot. A failed batch may be
    /// retried by scalar callers at their ordinary error boundaries. No validation is bypassed.
    pub fn read_facts(
        &self,
        records: &[InterruptionId],
        threads: &[ThreadId],
    ) -> Result<ReadFacts> {
        self.read(|connection| {
            let records = records
                .iter()
                .map(|id| {
                    let id = id
                        .as_text()
                        .as_str()
                        .ok_or_else(|| Error::store("Invalid interruption_id"))?;
                    self.record_row(connection, id)
                })
                .collect::<Result<Vec<_>>>()?;
            let thread_enabled = threads
                .iter()
                .map(|id| {
                    let id = id
                        .as_text()
                        .as_str()
                        .ok_or_else(|| Error::store("Invalid thread_id"))?;
                    uuid_text(id, "thread_id")?;
                    thread_enabled(connection, id)
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(ReadFacts {
                records,
                thread_enabled,
            })
        })
    }
}
