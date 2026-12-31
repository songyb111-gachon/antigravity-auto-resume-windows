//! Schema 5 readers require exactly six tables unless a later writer explicitly
//! marks its additions readable from 5. Keep all six intact, including the
//! interruption ids and markers already in use by Codex and once-words.json.
use crate::Store;
use crate::errors::{Error, Result};
use crate::machine::ids;
use crate::schema::{MARK, SCHEMA_VERSION};
use crate::value::{execute, first, integer, string, text};
use rusqlite::Connection;

pub(crate) const VERSION: i64 = SCHEMA_VERSION + 1;
const MARKED: i64 = MARK | (VERSION << 8) | SCHEMA_VERSION;
const CREATE: &str = "CREATE TABLE record_folders (
    interruption_id TEXT PRIMARY KEY REFERENCES interruptions(interruption_id) ON DELETE CASCADE,
    folder TEXT NOT NULL CHECK(length(folder)=64 AND folder NOT GLOB '*[^0-9a-f]*'),
    listed INTEGER NOT NULL DEFAULT 0 CHECK(listed IN (0,1))
)";

pub(super) fn exists(db: &Connection) -> Result<bool> {
    Ok(first(
        db,
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='record_folders'",
        &[],
    )?
    .is_some())
}

/// The hand-requested conversion to pre-home schemas may discard this
/// extension only on a file of our own. A future writer's stays untouched.
pub(crate) fn ours(db: &Connection) -> Result<bool> {
    let schema = first(
        db,
        "SELECT sql FROM sqlite_master WHERE type='table' AND name='record_folders'",
        &[],
    )?;
    Ok(integer(db, "PRAGMA application_id", &[])? == MARKED
        && schema.as_ref().and_then(|row| text(&row[0])) == Some(CREATE))
}

impl Store {
    /// Only the watcher introducing another home or changing roles creates
    /// the extension. Older single-home installations stay at version 5.
    pub fn prepare_folders(&self) -> Result<()> {
        let db = self.open_connection()?;
        if exists(db)? {
            return Ok(());
        }
        let version = integer(db, "PRAGMA user_version", &[])?;
        if version != SCHEMA_VERSION {
            return Err(Error::store("Unsupported or malformed state schema"));
        }
        let receipts = self.single_receipts()?;
        self.forensic_copy(version)?;
        // Only explicit exceptions identify a legacy record. A timestamp
        // may predate an intervening writer that knew nothing of this note.
        let notes = self.default_homes().ok();
        self.transaction(|db| {
            if integer(db, "PRAGMA user_version", &[])? != version {
                return Err(Error::store("Unsupported or malformed state schema"));
            }
            execute(db, CREATE, &[])?;
            self.import_single_owners(db, receipts.as_ref())?;
            if let Some((_, homes)) = notes {
                for (id, key) in homes.owners.into_iter().rev().take(super::OWNERS) {
                    execute(
                        db,
                        "INSERT OR IGNORE INTO record_folders(interruption_id,folder)
                        SELECT interruption_id,? FROM interruptions
                        WHERE home_key='' AND interruption_id=?",
                        &[string(&key), string(&id)],
                    )?;
                }
            }
            execute(db, &format!("PRAGMA application_id={MARKED}"), &[])?;
            execute(db, &format!("PRAGMA user_version={VERSION}"), &[])?;
            Ok(())
        })
    }
}

pub(super) fn owner(db: &Connection, id: &str) -> Result<Option<String>> {
    let row = first(
        db,
        "SELECT folder FROM record_folders WHERE interruption_id=?",
        &[string(id)],
    )?;
    Ok(row.and_then(|row| text(&row[0]).map(str::to_owned)))
}

impl Store {
    /// The empty home_key alone cannot authorize use of a default's draft.
    /// Older records have only their role and the engine's exact local turn check.
    /// `steps`: a turn id may name the same position again after a person edits a message. Only a record of the same
    /// time is then about the same stop; the attempt before it is no second owner.
    pub fn owns_record(&self, id: &str, folder: &str, steps: bool) -> Result<bool> {
        self.read(|db| {
            // Two older watchers may already have created both ids. Neither
            // can override a decision or a send on the other. An extra's
            // key identifies it, an unmarked default could be either one.
            let folders = if exists(db)? {
                "SELECT interruption_id,folder FROM record_folders"
            } else {
                if let Some(row) = self.row(db, id)?
                    && self
                        .record_owner(db, &row)?
                        .is_some_and(|key| key != folder)
                {
                    return Ok(false);
                }
                "SELECT NULL AS interruption_id, NULL AS folder WHERE 0"
            };
            let stop = if steps {
                "AND other.completed_at=i.completed_at"
            } else {
                ""
            };
            Ok(first(
                db,
                &format!(
                    "WITH folders AS ({folders})
                SELECT 1 FROM interruptions i LEFT JOIN folders f USING(interruption_id)
                WHERE i.interruption_id=? AND COALESCE(f.folder,NULLIF(i.home_key,''),?2)=?2
                AND NOT EXISTS (
                    SELECT 1 FROM interruptions other LEFT JOIN folders g USING(interruption_id)
                    WHERE other.thread_id=i.thread_id AND other.turn_id=i.turn_id {stop}
                    AND other.interruption_id<>i.interruption_id
                    AND (COALESCE(g.folder,NULLIF(other.home_key,''),?2)=?2
                         OR (i.home_key='' AND f.folder IS NULL)))"
                ),
                &[string(id), string(folder)],
            )?
            .is_some())
        })
    }

    /// The watcher calls this once before using an engine, including before
    /// its first queue check. home_key routes work, the immutable folder
    /// identifies it. An extra home already carries its proof in home_key.
    pub fn bind_home(&self, home: &str, default: &str) -> Result<()> {
        let folder = if home.is_empty() { default } else { home };
        if !ids::is_digest_text(folder) {
            return Ok(());
        }
        let db = self.open_connection()?;
        if !exists(db)? {
            if home.is_empty() && !self.roles_changed(db, folder)? {
                return Ok(());
            }
            self.prepare_folders()?;
        }
        let demote = "UPDATE interruptions SET home_key=f.folder FROM record_folders f
            WHERE interruptions.interruption_id=f.interruption_id AND home_key=''
              AND ((?1='' AND f.folder<>?2) OR f.folder=?1)";
        let change = "SELECT 1 FROM interruptions i JOIN record_folders f USING(interruption_id)
            WHERE i.home_key='' AND ((?1='' AND f.folder<>?2) OR f.folder=?1)
            UNION ALL SELECT 1 FROM interruptions WHERE ?1='' AND home_key=?2
            UNION ALL SELECT 1 FROM record_folders WHERE folder=?1 AND listed=0 LIMIT 1";
        let params = [string(home), string(folder)];
        if first(db, change, &params)?.is_none() {
            // An older reader could have cancelled just one id since
            // promotion. No new role change is needed to inherit that stop.
            let (query, args) = twins(true);
            if first(db, &query, &args)?.is_none() {
                return Ok(());
            }
        }
        self.transaction(|db| {
            execute(db, demote, &params)?;
            if home.is_empty() {
                execute(
                    db,
                    "INSERT OR IGNORE INTO record_folders(interruption_id,folder)
                     SELECT interruption_id, home_key FROM interruptions WHERE home_key=?",
                    &[string(folder)],
                )?;
                execute(
                    db,
                    "UPDATE interruptions SET home_key='' WHERE home_key=?",
                    &[string(folder)],
                )?;
            }
            // A switch of default alone is not a removal from Settings.
            // Only the engine for an actual extra home makes its records
            // eligible for the startup sweep of removed homes.
            execute(
                db,
                "UPDATE record_folders SET listed=? WHERE folder=?",
                &[
                    crate::value::int(i64::from(!home.is_empty())),
                    string(folder),
                ],
            )?;
            self.carry_stops(db, self.now(None)?)
        })
    }
}

// A previous reader knows the two ids, but not the folder extension.
// A stop during submission sets only cancel_requested. The extra's role
// key already proves its folder before promotion. Exclude administrative
// removals and any pair whose known physical folders disagree.
const TWINS: &str = "SELECT w.rowid,w.interruption_id,c.interruption_id,
 coalesce(f.folder,nullif(w.home_key,''),g.folder,nullif(c.home_key,''))
 FROM interruptions c JOIN interruptions w
 ON c.thread_id=w.thread_id AND c.turn_id=w.turn_id AND c.ordinal=w.ordinal
 AND c.completed_at=w.completed_at AND c.started_at IS w.started_at
 LEFT JOIN record_folders f ON f.interruption_id=w.interruption_id
 LEFT JOIN record_folders g ON g.interruption_id=c.interruption_id
 WHERE c.cancel_requested=1 AND coalesce(c.last_error,'') NOT IN ('home_removed','home_not_watched')
 AND w.cancel_requested=0
 AND w.submitted_at IS NULL AND w.state IN ({})
 AND coalesce(f.folder,nullif(w.home_key,''),g.folder,nullif(c.home_key,''))=
     coalesce(g.folder,nullif(c.home_key,''),f.folder,nullif(w.home_key,''))
 AND w.rowid>? ORDER BY w.rowid LIMIT 1";

fn twins(extended: bool) -> (String, Vec<car_machine::json::Value>) {
    use crate::value::{int, marks, words};
    let mut args = words(crate::machine::vocab::WAITING);
    let mut query = TWINS.replace("{}", &marks(args.len()));
    if !extended {
        query.insert_str(
            0,
            "WITH record_folders(interruption_id,folder) AS (SELECT NULL,NULL WHERE 0) ",
        );
    }
    args.push(int(i64::MIN));
    (query, args)
}

impl Store {
    pub(crate) fn carry_stops(&self, db: &Connection, now: f64) -> Result<()> {
        use crate::journal::{Event, event};
        use crate::value::{get, text_of};
        let extended = exists(db)?;
        if !extended
            && first(
                db,
                "SELECT 1 FROM interruptions WHERE home_key<>'' LIMIT 1",
                &[],
            )?
            .is_none()
        {
            return Ok(());
        }
        let (query, mut args) = twins(extended);
        while let Some(pair) = first(db, &query, &args)? {
            *args.last_mut().unwrap() = pair[0].clone();
            let Some(row) = self.row(db, text(&pair[1]).unwrap_or_default())? else {
                continue;
            };
            let identity = |folder| {
                car_machine::domain::ids::interruption_id(
                    get(&row, "thread_id"),
                    get(&row, "turn_id"),
                    get(&row, "completed_at"),
                    get(&row, "ordinal"),
                    folder,
                )
                .ok()
                .map(|id| string(&id))
            };
            let (Some(bare), Some(other)) = (identity(&string("")), identity(&pair[3])) else {
                continue;
            };
            if !(pair[1] == bare && pair[2] == other || pair[1] == other && pair[2] == bare) {
                continue;
            }
            if !extended
                && let Some(bare_row) = self.row(db, text(&bare).unwrap_or_default())?
                && self
                    .record_owner(db, &bare_row)?
                    .is_some_and(|key| string(&key) != pair[3])
            {
                continue;
            }
            execute(
                db,
                "UPDATE interruptions SET state='cancelled',cancel_requested=1,last_error='user_cancelled',outcome_at=? WHERE interruption_id=?",
                &[car_machine::json::Value::Float(now), pair[1].clone()],
            )?;
            event(
                db,
                now,
                "state",
                Event {
                    record: Some(&row),
                    from_state: text_of(&row, "state"),
                    to_state: Some("cancelled"),
                    reason: string("user_cancelled"),
                    ..Event::default()
                },
            )?;
        }
        Ok(())
    }
}
