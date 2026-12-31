//! A save interrupted while placing pictures is not a hold that Go on can release.
use super::{Result, prompts::When, sql};
use car_machine::json::Value;
use rusqlite::Connection;

/// Only placement holds have no reason. The older writer left no placing option,
/// even after renaming the first of several pictures. Allow an explicit repair edit.
pub(super) const PLACING: &str = "(state='held' AND reason IS NULL)";

impl super::AdvancedState {
    /// The list of pictures kept of a prompt, as it stands before an edit: for [`Self::undo_edit`].
    pub fn pictures_kept(&self, id: &Value) -> Result<Value> {
        self.read(|db| match db {
            None => Ok(Value::Null),
            Some(db) => Ok(sql::first(
                db,
                "SELECT choice FROM options WHERE capability='prompt_queue' AND choice GLOB 'pictures:'||?||':*'",
                std::slice::from_ref(id),
            )?
            .map_or(Value::Null, |row| row[0].clone())),
        })
    }

    /// An edit whose pictures could not be put in place, taken back: the prompt is as `old` (its row before) says, with
    /// the pictures `kept` lists - one an earlier save had left held stays held (`PLACING`: the only held one an edit
    /// takes). False where it is no longer the prompt that edit left.
    pub fn undo_edit(&self, old: &sql::Row, kept: &Value) -> Result<bool> {
        const FIELDS: [&str; 12] = [
            "words",
            "trigger",
            "at",
            "every",
            "occurrences",
            "until",
            "depends",
            "due_at",
            "while_running",
            "reason",
            "gate",
            "gate_reason",
        ];
        let id = sql::get(old, "prompt_id").clone();
        let held = *sql::get(old, "state") == sql::string("held");
        self.writing(|db| {
            let sets = FIELDS.map(|name| format!("{name}=?")).join(",");
            let mut values: Vec<Value> = FIELDS
                .iter()
                .map(|name| match sql::get(old, name) {
                    Value::Bool(flag) => sql::int(i64::from(*flag)),
                    value => value.clone(),
                })
                .collect();
            values.push(sql::string(if held { "held" } else { "waiting" }));
            values.push(id.clone());
            let put = sql::exec(
                db,
                &format!("UPDATE prompts SET {sets},state=? WHERE prompt_id=? AND {PLACING}"),
                &values,
            )?;
            if put == 0 {
                return Ok(false);
            }
            sql::exec(
                db,
                "DELETE FROM options WHERE capability='prompt_queue' AND \
                 ((NOT ?2 AND choice='placing:'||?1) OR choice GLOB 'pictures:'||?1||':*')",
                &[id.clone(), Value::Bool(held)],
            )?;
            if *kept != Value::Null {
                sql::exec(
                    db,
                    "INSERT INTO options(capability,choice,value) VALUES ('prompt_queue',?,?)",
                    &[kept.clone(), id],
                )?;
            }
            Ok(true)
        })
    }
}

impl When {
    pub(super) fn initial(&self) -> Value {
        sql::string(if sql::truthy(&self.held) {
            "held"
        } else {
            "waiting"
        })
    }

    pub(super) fn saved(&self, db: &Connection, id: &Value) -> Result<()> {
        if self.request != Value::Null {
            sql::exec(
                db,
                "INSERT INTO options(capability,choice,value) VALUES ('prompt_queue','request:'||?,?)",
                &[self.request.clone(), id.clone()],
            )?;
        }
        if let Value::Array(images) = &self.pictures {
            sql::exec(
                db,
                "DELETE FROM options WHERE capability='prompt_queue' AND choice GLOB 'pictures:'||?||':*'",
                std::slice::from_ref(id),
            )?;
            if !images.is_empty() || sql::truthy(&self.held) {
                let ids = images
                    .iter()
                    .map(super::py::py_str)
                    .collect::<Vec<_>>()
                    .join(",");
                sql::exec(
                    db,
                    "INSERT INTO options(capability,choice,value) VALUES ('prompt_queue','pictures:'||?||':'||?,?)",
                    &[
                        id.clone(),
                        sql::string(&format!("{ids}:{}", revision(db, "main", id)?)),
                        id.clone(),
                    ],
                )?;
            }
        } else if let Some(old) = sql::first(
            db,
            "SELECT choice FROM options WHERE capability='prompt_queue' AND choice GLOB 'pictures:'||?||':*'",
            std::slice::from_ref(id),
        )? {
            // An edit here that leaves pictures alone must keep requiring the same copies,
            // even if all have disappeared. Only an older editor leaves a stale revision.
            let saved = super::py::text(&old[0]).ok_or_else(super::Error::stale)?;
            let list = saved.splitn(4, ':').take(3).collect::<Vec<_>>().join(":");
            sql::exec(
                db,
                "UPDATE options SET choice=? WHERE capability='prompt_queue' AND choice=?",
                &[
                    sql::string(&format!("{list}:{}", revision(db, "main", id)?)),
                    old[0].clone(),
                ],
            )?;
        }
        if sql::truthy(&self.held) {
            sql::exec(
                db,
                "INSERT OR REPLACE INTO options(capability,choice,value)
                VALUES ('prompt_queue','placing:'||?,1)",
                std::slice::from_ref(id),
            )?;
        }
        Ok(())
    }
}

pub(super) fn placed(db: &Connection, id: &Value, folder: &std::path::Path) -> Result<bool> {
    if !sql::exists(
        db,
        "SELECT 1 FROM options WHERE capability='prompt_queue' AND choice='placing:'||?",
        std::slice::from_ref(id),
    )? || pictures_missing(db, "main", folder, &super::py::py_str(id), None, false)?
    {
        return Ok(false);
    }
    let arg = std::slice::from_ref(id);
    if sql::exec(
        db,
        "UPDATE prompts SET state='waiting' WHERE prompt_id=? AND state='held' AND reason IS NULL",
        arg,
    )? == 0
    {
        return Ok(false);
    }
    sql::exec(
        db,
        "DELETE FROM options WHERE capability='prompt_queue' AND choice='placing:'||?",
        arg,
    )?;
    Ok(true)
}

/// Preserve a predecessor's result before deletion. Only its immediate successor depended on it.
pub(super) fn settle(db: &Connection, id: &Value, completed_only: bool) -> Result<()> {
    let Some(row) = sql::one(db, "SELECT thread_id,position,reason FROM prompts
        WHERE prompt_id=? AND (NOT ? OR (state='done' AND reason IN ('delivered','handed_over') AND words IS NULL))",
        &[id.clone(),Value::Bool(completed_only)])? else {return Ok(())};
    // One already due goes on to its next occurrence with nothing left to wait for.
    let (change, states) = if sql::get(&row, "reason") == &Value::from("delivered") {
        ("depends=0", "'waiting','ready','held'")
    } else {
        ("state='held',reason='dependency_failed'", "'waiting'")
    };
    sql::exec(
        db,
        &format!(
            "UPDATE prompts SET {change} WHERE depends=1 AND state IN ({states})
        AND prompt_id=(SELECT p.prompt_id FROM prompts p WHERE p.thread_id=?1 AND p.position>?2
        AND {SAME_HOME} ORDER BY p.position LIMIT 1)"
        ),
        &[
            sql::get(&row, "thread_id").clone(),
            sql::get(&row, "position").clone(),
            saved_home(db, id)?,
        ],
    )?;
    Ok(())
}

pub(super) fn prune(db: &Connection, before: f64, limit: i64) -> Result<()> {
    sql::exec(
        db,
        "DELETE FROM options WHERE capability='prompt_queue' AND choice GLOB 'pictures:*'
        AND value NOT IN (SELECT prompt_id FROM prompts WHERE state IN ('waiting','ready','held'))",
        &[],
    )?;
    sql::exec(db,"DELETE FROM options WHERE capability='prompt_queue' AND choice GLOB 'request:*' AND value <=
        (SELECT max(prompt_id)-5000 FROM prompts) AND value NOT IN (SELECT prompt_id FROM prompts)",&[])?;
    let excess = sql::number(db, "SELECT count(*) FROM prompts", &[])? - limit;
    let rows = sql::tuples(db,"SELECT prompt_id FROM prompts
        WHERE state IN ('done','cancelled') AND (coalesce(finished_at,created_at) < ? OR prompt_id IN
        (SELECT prompt_id FROM prompts WHERE state IN ('done','cancelled') ORDER BY coalesce(finished_at,created_at) LIMIT ?))",
        &[Value::Float(before),sql::int(excess.max(0))])?;
    for row in &rows {
        settle(db, &row[0], false)?;
    }
    for row in rows {
        sql::exec(db, "DELETE FROM prompts WHERE prompt_id=?", &row)?;
    }
    prune_homes(db)?;
    sql::exec(
        db,
        "DELETE FROM options WHERE capability='prompt_queue' AND choice GLOB 'placing:*'
        AND NOT EXISTS(SELECT 1 FROM prompts WHERE choice='placing:'||prompt_id AND state='held')",
        &[],
    )?;
    Ok(())
}

pub(super) fn current(db: &Connection, row: &sql::Row) -> Result<bool> {
    let stored = sql::one(
        db,
        &format!("{} WHERE p.prompt_id=?", SELECT),
        std::slice::from_ref(sql::get(row, "prompt_id")),
    )?;
    Ok(stored.is_some_and(|stored| prompt_row(stored) == *row))
}

impl super::AdvancedState {
    /// The occurrences a watcher that ended left between their launch and Codex's answer went when they were launched: from
    /// then on Cancel asks for them back. For a look's beginning, when nothing is being sent.
    pub fn settle_launched_prompts(&self) -> Result<()> {
        self.transaction(false, |db| match db {
            None => Ok(()),
            Some(db) => sql::exec(
                db,
                "UPDATE prompts SET sent_at=launching_at WHERE state='ready' AND launching_at IS NOT NULL AND \
                 sent_at IS NULL AND record_id IN (SELECT record_id FROM records WHERE state='in_flight')",
                &[],
            )
            .map(|_| ()),
        })
    }

    /// Sweep only names already present when the current owners are read.
    pub fn sweep_images(&self, pending: &[String]) {
        crate::images::sweep_checked(self.folder(), pending, |id| {
            self.read(|db| match db {
                Some(db)=> sql::exists(db,"SELECT 1 FROM prompts WHERE prompt_id=? AND state IN ('ready','waiting','held')",&[Value::from(id)]),
                None=>Ok(false)
            }).unwrap_or(true)
        });
    }

    pub fn pictures_missing(&self, id: &str) -> bool {
        self.check_pictures(id).unwrap_or(true)
    }

    /// A failed read cannot be used as evidence for expiring a message.
    pub fn check_pictures(&self, id: &str) -> Result<bool> {
        self.read(|db| match db {
            Some(db) => pictures_missing(db, "main", self.folder(), id, None, false),
            None => Err(super::Error::stale()),
        })
    }
}

// Only fields the editor writes, never the moving due time, progress or dependency state.
// Keep no second copy of the words. Earlier picture lists have no revision and remain binding.
fn revision(db: &Connection, schema: &str, id: &Value) -> Result<String> {
    let fields = sql::first(
        db,
        &format!(
            "SELECT words,trigger,at,every,occurrences,until,while_running
        FROM {schema}.prompts WHERE prompt_id=?"
        ),
        std::slice::from_ref(id),
    )?
    .ok_or_else(super::Error::stale)?;
    Ok(crate::profiles::digest(
        car_machine::json::to_string(&Value::Array(fields), &Default::default())
            .map_err(|_| super::Error::stale())?
            .as_bytes(),
    ))
}

// The copy names can tell us one of several is gone. Only the saved list can tell us all are gone.
pub(crate) fn pictures_missing(
    db: &Connection,
    schema: &str,
    folder: &std::path::Path,
    id: &str,
    channel: Option<bool>,
    adopt: bool,
) -> Result<bool> {
    let expected = sql::first(
        db,
        &format!(
            "SELECT choice FROM {schema}.options WHERE capability='prompt_queue'
        AND choice GLOB 'pictures:'||?||':*'"
        ),
        &[Value::from(id)],
    )?;
    let actual = crate::images::of(folder, id);
    if let Some(expected) = expected {
        let ids: Vec<_> = actual.iter().map(|(id, _)| id.as_str()).collect();
        let current = format!("pictures:{id}:{}", ids.join(","));
        let saved = super::py::text(&expected[0]).ok_or_else(super::Error::stale)?;
        if saved != current {
            let Some((_, stamp)) = saved
                .strip_prefix(&format!("pictures:{id}:"))
                .and_then(|s| s.split_once(':'))
            else {
                return Ok(true);
            };
            let prompt = Value::from(id);
            let latest = revision(db, schema, &prompt)?;
            let choice = format!("{current}:{latest}");
            if saved != choice {
                // A completed older edit changed the row and the copies but left our list.
                // Adopt that edit once, before dispatch. A torn placement or a loss within
                // the same revision needs repair, never a text-only send.
                if stamp == latest
                    || stamp.len() != 64
                    || !stamp.bytes().all(|c| c.is_ascii_hexdigit())
                    || channel.is_some()
                    || crate::images::problem(folder, id)
                    || !sql::exists(
                        db,
                        "SELECT 1 FROM prompts WHERE prompt_id=?1 AND state='waiting'
                        AND record_id IS NULL AND NOT EXISTS (SELECT 1 FROM options
                        WHERE capability='prompt_queue' AND choice='placing:'||?1)",
                        &[prompt],
                    )?
                {
                    return Ok(true);
                }
                // Only the occurrence transaction may bind the copies to this revision.
                if adopt {
                    sql::exec(
                        db,
                        "UPDATE options SET choice=? WHERE capability='prompt_queue' AND choice=?",
                        &[sql::string(&choice), expected[0].clone()],
                    )?;
                }
            }
        }
    }
    Ok(!actual.is_empty() && (channel == Some(false) || crate::images::problem(folder, id)))
}

impl When {
    pub(super) fn duplicate(
        &self,
        db: &Connection,
        thread: &Value,
        words: &Value,
        trigger: &str,
    ) -> Result<Option<i64>> {
        if self.request == Value::Null {
            return Ok(None);
        }
        let token = super::py::text(&self.request)
            .filter(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(super::Error::stale)?;
        let Some(old)=sql::first(db,"SELECT o.value,p.thread_id,p.words,p.state,p.trigger,p.every,p.occurrences,p.at,p.depends,p.while_running FROM options o LEFT JOIN prompts p ON p.prompt_id=o.value
            WHERE o.capability='prompt_queue' AND o.choice='request:'||?", &[Value::from(token)])? else {return Ok(None)};
        if old[1] != *thread
            || old[2] != *words
            || !matches!(super::py::text(&old[3]), Some("waiting" | "ready"))
            || old[4] != Value::from(trigger)
            || old[5] != self.every
            || !sql::py_eq(&old[6], &self.occurrences)
            || !sql::py_eq(&old[7], &self.at)
            || !sql::py_eq(&old[8], &self.depends)
            || old[9] != self.while_running
        {
            return Err(super::Error::stale());
        }
        // A replay must never run picture placement against an already published message.
        if matches!(&self.pictures,Value::Array(ids) if !ids.is_empty())
            || sql::exists(
                db,
                "SELECT 1 FROM options WHERE capability='prompt_queue' AND choice GLOB 'pictures:*' AND value=?",
                std::slice::from_ref(&old[0]),
            )?
        {
            return Err(super::Error::stale());
        }
        Ok(super::py::small(&old[0]))
    }

    pub(super) fn check_edit(
        &self,
        db: &Connection,
        id: &Value,
        folder: &std::path::Path,
    ) -> Result<()> {
        if self.revision == Value::Null {
            return Ok(());
        }
        let Value::Object(old) = &self.revision else {
            return Err(super::Error::stale());
        };
        let Some(row) = sql::one(
            db,
            "SELECT * FROM prompts WHERE prompt_id=?",
            std::slice::from_ref(id),
        )?
        else {
            return Err(super::Error::stale());
        };
        let row = prompt_row(row);
        for key in [
            "words",
            "trigger",
            "every",
            "occurrences",
            "due_at",
            "sent_count",
            "depends",
            "while_running",
            "created_at",
            "thread_id",
        ] {
            if !sql::py_eq(sql::get(old, key), sql::get(&row, key)) {
                return Err(super::Error::stale());
            }
        }
        let prompt = super::py::py_str(id);
        if let Some(Value::Array(images)) = old.get("images") {
            let ids = crate::images::of(folder, &prompt);
            if images.len()!=ids.len() || images.iter().zip(ids).any(|(im,(id,_))|
                !matches!(im,Value::Object(m) if sql::get(m,"id")==&sql::string(&id))) {
                return Err(super::Error::stale());
            }
        }
        Ok(())
    }
}

/// Turning the feature off while a request is out also ends the rest of that series.
pub(super) fn stop_series(db: &Connection) -> Result<()> {
    sql::exec(db,"UPDATE records SET withdraw=1 WHERE state='in_flight' AND record_id IN
        (SELECT record_id FROM prompts WHERE state='ready' AND (launching_at IS NOT NULL OR sent_at IS NOT NULL))",&[])?;
    sql::exec(
        db,
        "UPDATE prompts SET occurrences=sent_count+1 WHERE state='ready' AND sent_count<occurrences
        AND record_id IN (SELECT record_id FROM records WHERE state='in_flight' AND withdraw=1)",
        &[],
    )?;
    Ok(())
}

/// Only the guard can report a changed image on a reserved occurrence. Undo
/// that reservation's spend and pace, leaving the release and cancellation to P14.
pub(super) fn refund_image(db: &Connection, key: &Value) -> Result<()> {
    let args = std::slice::from_ref(key);
    let Some(row) = sql::first(
        db,
        "SELECT r.thread_id,r.claimed_at FROM records r
        JOIN prompts p USING(record_id) WHERE r.record_id=? AND r.state='in_flight'
        AND r.claims>0 AND p.sent_at IS NULL AND p.state='ready'",
        args,
    )?
    else {
        return Ok(());
    };
    sql::exec(
        db,
        "DELETE FROM spend WHERE spend_id=(SELECT max(spend_id) FROM spend
        WHERE capability='prompt_queue' AND interruption_id IS NULL AND thread_id=? AND at=?)",
        &row,
    )?;
    sql::exec(
        db,
        "UPDATE records SET claims=claims-1, claimed_at=CASE WHEN claims>1 THEN
        (SELECT max(at) FROM spend WHERE capability='prompt_queue' AND thread_id=records.thread_id
         AND at<records.claimed_at) END WHERE record_id=?",
        args,
    )?;
    Ok(())
}

pub(super) fn stop_released(db: &Connection, key: &Value, now: f64) -> Result<()> {
    let args = [Value::Float(now), key.clone()];
    sql::exec(
        db,
        "UPDATE records SET state='cancelled', finished_at=?, withdraw=0 WHERE record_id=?",
        &args,
    )?;
    sql::exec(
        db,
        "UPDATE prompts SET state='cancelled', words=NULL, reason='by_person', finished_at=? WHERE record_id=?",
        &args,
    )?;
    Ok(())
}

pub(super) const SELECT: &str = "SELECT p.*, c.state AS record_state, c.queue_id AS queue_id, c.withdraw AS withdraw, \
    c.created_at AS waiting_since,
    (SELECT group_concat(choice) FROM options WHERE capability='prompt_queue'
     AND choice >= 'home:'||p.prompt_id||':' AND choice < 'home:'||p.prompt_id||';'
     AND value=p.prompt_id) AS home_note FROM prompts p LEFT JOIN records c ON c.record_id = p.record_id";

pub(super) fn prompt_row(mut row: sql::Row) -> sql::Row {
    if row.get("home_note") == Some(&Value::Null) {
        row.shift_remove("home_note");
    }
    let depends = sql::truthy(sql::get(&row, "depends"));
    row.insert(sql::key("depends"), Value::Bool(depends));
    if row.contains_key("withdraw") {
        let withdraw = sql::truthy(sql::get(&row, "withdraw"));
        row.insert(sql::key("withdraw"), Value::Bool(withdraw));
    }
    row
}

// The two bounds use the options primary key for just this id's prefix.
pub(super) const SAME_HOME: &str = "(?3 IS NULL OR NOT EXISTS (
    SELECT 1 FROM options WHERE capability='prompt_queue' AND value=p.prompt_id
    AND choice >= 'home:'||p.prompt_id||':' AND choice < 'home:'||p.prompt_id||';'
    AND choice != 'home:'||p.prompt_id||':'||?3))";

// Keep positions unique across all homes. Only the earlier rows in this
// home's queue can delay a resumed occurrence.
pub(super) fn has_before(
    db: &Connection,
    thread: &Value,
    position: &Value,
    home: &Value,
) -> Result<bool> {
    sql::exists(
        db,
        &format!(
            "SELECT 1 FROM prompts p WHERE p.thread_id=?1 AND p.position<?2
         AND p.state IN ('waiting','ready','held')
         AND {SAME_HOME}"
        ),
        &[thread.clone(), position.clone(), home.clone()],
    )
}

pub(super) fn saved_home(db: &Connection, id: &Value) -> Result<Value> {
    sql::scalar(
        db,
        "SELECT max(substr(choice,length('home:'||?1||':')+1)) FROM options
         WHERE capability='prompt_queue' AND value=?1
         AND choice >= 'home:'||?1||':' AND choice < 'home:'||?1||';'",
        std::slice::from_ref(id),
    )
}

pub(super) fn digest(path: &str) -> String {
    crate::profiles::digest(car_platform::paths::normcase(path).as_bytes())
}

// A home is its path. Replacing the directory at that path does not change the home.
fn note(id: &Value, path: &str) -> String {
    format!("home:{}:{}", super::py::py_str(id), digest(path))
}

impl super::AdvancedState {
    /// Reuse the in-flight scan, including on a paused look. A failed write leaves
    /// unbound rows ineligible until the next ordinary scan. Never retry in this look.
    pub fn watched_prompts(&self, home: impl FnOnce() -> Option<String>) -> Result<Vec<sql::Row>> {
        let pending = || self.prompts(&Value::Null, &Value::Bool(true));
        let mut rows = pending()?;
        if rows.iter().any(|row| !row.contains_key("home_note"))
            && let Some(home) = home()
            && self.bind_prompt_homes(&home).is_ok()
        {
            rows = pending()?;
        }
        rows.retain(|row| super::py::is_word(sql::get(row, "record_state"), &["in_flight"]));
        Ok(rows)
    }

    /// Bind the entire backlog before offering even its first occurrence. BEGIN IMMEDIATE
    /// serializes competing starts. Only rows still missing a note under that lock qualify.
    fn bind_prompt_homes(&self, home: &str) -> Result<()> {
        if home.is_empty() {
            return Err(super::Error::stale());
        }
        self.transaction(false, |db| {
            let Some(db) = db else { return Ok(()) };
            let ids = sql::tuples(
                db,
                "SELECT prompt_id FROM prompts p
                WHERE state IN ('waiting','ready','held') AND NOT EXISTS
                (SELECT 1 FROM options WHERE capability='prompt_queue'
                 AND choice GLOB 'home:*' AND value=p.prompt_id) LIMIT ?",
                &[sql::int(super::prompts::PROMPTS_LIMIT as i64 + 1)],
            )?;
            if ids.len() > super::prompts::PROMPTS_LIMIT {
                return Err(super::Error::stale());
            }
            prune_homes(db)?;
            for id in ids {
                save_home(db, &id[0], home)?;
            }
            Ok(())
        })
    }
}

fn save_home(db: &Connection, id: &Value, path: &str) -> Result<()> {
    sql::exec(
        db,
        "INSERT INTO options(capability,choice,value) VALUES ('prompt_queue',?,?)",
        &[sql::string(&note(id, path)), id.clone()],
    )?;
    Ok(())
}

impl When {
    pub(super) fn save_home(&self, db: &Connection, id: &Value) -> Result<()> {
        if self.home != Value::Null {
            // Keep the home for as long as its row can be a predecessor.
            prune_homes(db)?;
            let path = super::py::text(&self.home)
                .filter(|s| !s.is_empty())
                .ok_or_else(super::Error::stale)?;
            save_home(db, id, path)?;
        }
        Ok(())
    }
}

// Older rows can lack a home note.
pub fn same_queue(row: &sql::Row, other: &sql::Row) -> bool {
    fn home(row: &sql::Row) -> Option<&str> {
        let Value::Str(note) = row.get("home_note")? else {
            return None;
        };
        Some(note.as_str()?.rsplit_once(':')?.1)
    }
    home(other).is_none_or(|other| home(row) == Some(other))
}

/// Until a watcher binds a legacy row, the dashboard has no mismatch to show.
pub fn matches_home(row: &sql::Row, current: impl FnOnce() -> Option<String>) -> bool {
    let Some(saved) = row.get("home_note") else {
        return true;
    };
    current().is_some_and(|home| *saved == sql::string(&note(sql::get(row, "prompt_id"), &home)))
}

pub(super) fn prune_homes(db: &Connection) -> Result<()> {
    sql::exec(
        db,
        "DELETE FROM options WHERE capability='prompt_queue' AND choice GLOB 'home:*'
        AND value NOT IN (SELECT prompt_id FROM prompts)",
        &[],
    )?;
    Ok(())
}
