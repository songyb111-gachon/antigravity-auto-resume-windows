//! Live comparison. The file side uses LocalSource. On the other side only
//! query the real Reader's private in-memory connections. No copy on disk,
//! global switch, conversation identifier or free-form diagnostic in the result.
#[path = "lag.rs"]
mod lag;
use super::*;
use crate::{
    LocalSource,
    paths::kind,
    payload,
    sql::{self, Param},
    system::PolicyOs,
    values,
};
use car_machine::{
    domain::ids,
    json::{Map, Value},
    pyval,
};
use std::path::Path;

#[derive(Clone, Copy, Default)]
struct Cost {
    calls: u64,
    ms: u64,
}

struct Sample {
    db: Answer<Connection>,
    cost: Cost,
}

fn ms(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

impl Sample {
    fn get(reader: &Reader, name: &str, scope: &Scope, ready: Answer<&LocalSource>) -> Self {
        let before = reader.config.calls.load(Ordering::Relaxed);
        let start = Instant::now();
        let db = ready.and_then(|_| reader.fetch(kind(name).ok_or("kind")?, scope));
        let cost = Cost {
            calls: reader.config.calls.load(Ordering::Relaxed) - before,
            ms: ms(start),
        };
        Self { db, cost }
    }
    fn db(&self) -> Answer<&Connection> {
        self.db.as_ref().map_err(|s| *s)
    }
}

impl Measurement {
    fn check(&mut self, name: &'static str, cost: Cost, compare: impl FnOnce() -> Answer<bool>) {
        let start = Instant::now();
        let (status, reason) = match compare() {
            Ok(true) => ("equal", None),
            Ok(false) => ("differs", None),
            Err(reason) => ("refused", Some(reason)),
        };
        self.reads.insert(
            name,
            Check {
                status,
                reason,
                calls: cost.calls,
                milliseconds: cost.ms + ms(start),
            },
        );
    }
}

fn file<T>(result: Result<T>) -> Answer<T> {
    result.map_err(|_| "database")
}
fn reduced<T>(result: Result<T>) -> Answer<T> {
    result.map_err(|_| "table")
}

pub(super) fn compare(reader: Reader, id: &str, after: &After, marker: &str) -> Measurement {
    // What the rows say is compared here. How long they lag behind is measured apart, with looks of its own.
    compare_lag(reader, id, after, marker, 0)
}

impl LiveProbe {
    #[allow(clippy::too_many_arguments)]
    pub fn measure_with_lag(
        self,
        system: Arc<dyn System>,
        home: &str,
        engine: &str,
        version: &str,
        id: &str,
        after: &After,
        marker: &str,
        lag_ms: u64,
    ) -> Measurement {
        compare_lag(
            Reader::with_probe(system, home, engine, version, Some(self)),
            id,
            after,
            marker,
            lag_ms,
        )
    }
}

fn compare_lag(reader: Reader, id: &str, after: &After, marker: &str, lag_ms: u64) -> Measurement {
    let start = Instant::now();
    let mut report = Measurement::default();
    let scope = Scope {
        threads: vec![id.into()],
        ..Scope::default()
    };
    let turn = after.turn_id.as_str();
    let source = (|| {
        if ask::thread(&scope).is_err()
            || !ids::is_uuid(&Value::from(turn))
            || !ids::is_marker(&Value::from(marker))
        {
            return Err("identity");
        }
        let source = file(LocalSource::new(
            Arc::new(PolicyOs),
            &reader.config.home,
            None,
        ))?;
        if file(source.turn_places(id))? != [(id.to_owned(), 0)] {
            return Err("chain");
        }
        Ok(source)
    })();
    let source = source.as_ref().map_err(|reason| *reason);
    let baseline = || {
        let src = source?;
        let name = file(src.resolve("history"))?;
        sql::connect(&Path::new(&src.home).join(name)).map_err(|_| "database")
    };
    let completed = baseline().and_then(|db| {
        let row = sql::first(
            &db,
            "SELECT completed_at FROM thread_turns
            WHERE thread_id=? AND turn_id=? AND rollout_ordinal=?",
            &[
                Param::Text(id),
                Param::Text(turn),
                Param::Int(after.ordinal),
            ],
        )
        .map_err(|_| "database")?
        .ok_or("anchor")?;
        Ok(row.at(0).value())
    });
    // As the product does it: a file is believed only once two looks, further apart than the lag, saw it stand still.
    if (1..=60_000).contains(&lag_ms)
        && let Ok(source) = source
    {
        source.watch_rollout(id);
        std::thread::sleep(std::time::Duration::from_millis(lag_ms + 1000));
    }
    let walk = source.ok().and_then(|s| s.observe_rollout(id));
    let mut full = Sample::get(&reader, "history", &scope, source);
    let walk = walk.filter(|w| source.is_ok_and(|s| w.unchanged(s, id)));
    let q = Sample::get(&reader, "queue", &scope, source);
    // A followed conversation is read in full and placed from the stored
    // record. A later-turn question reuses this exact snapshot too.
    let placed = (|| {
        let db = std::mem::replace(&mut full.db, Err("history"))?;
        let (db, latest, observation) = source?
            .probe_decisions(LiveProbe, db, id, after, completed?, marker)
            .map_err(|_| "anchor")?;
        full.db = Ok(db);
        Ok((latest, observation))
    })();
    if let Err(reason) = placed {
        full.db = Err(reason);
    }
    let suffix = &full;
    report.check("latest", full.cost, || {
        let got = &placed.as_ref().map_err(|e| *e)?.0;
        Ok(reduced(got.clone())? == file(source?.latest(id))?)
    });
    report.check("turn_observation", full.cost, || {
        let got = &placed.as_ref().map_err(|e| *e)?.1;
        Ok(reduced(got.clone())? == file(source?.turn_observation(id, turn, marker))?)
    });
    let number = Value::from(after.ordinal);
    let anchored = || {
        let db = suffix.db()?;
        require(db, Need::After(after)).map_err(|_| "anchor")?;
        Ok(db)
    };
    report.check("later_turns_after", suffix.cost, || {
        let got = reduced(later(anchored()?, id, after.ordinal, marker))?;
        let want = file(source?.later_turns_after(id, &number, Some(turn), marker))?;
        Ok(alike(&got, &want))
    });
    report.check("progress_after", suffix.cost, || {
        let db = anchored()?;
        let query = "SELECT count(*)>0,
                   count(*) FILTER (WHERE status='completed' AND completed_at IS NOT NULL)>0
                   FROM thread_turns WHERE thread_id=? AND rollout_ordinal>?";
        let (any, completed): (bool, bool) = db
            .query_row(query, rusqlite::params![id, after.ordinal], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(|_| "table")?;
        let want = file(source?.progress_after(id, &number, Some(turn)))?;
        // Only the file names a turn's last reply, and only of a completed one: what is decided from the three is the same.
        let ended = ["later_completed", "assistant_reply"]
            .map(|name| want.get(name) == Some(&Value::Bool(true)));
        Ok(want.get("later_turn") == Some(&Value::Bool(any))
            && ended[0] == completed
            && (ended[0] || !ended[1]))
    });
    report.check("turn_count", full.cost, || {
        let db = full.db()?;
        let count = |db: &Connection| {
            db.query_row(
                "SELECT count(*) FROM thread_turns WHERE thread_id=?",
                [id],
                |r| r.get::<_, i64>(0),
            )
        };
        Ok(count(&baseline()?).map_err(|_| "database")? == count(db).map_err(|_| "table")?)
    });
    report.check("turn_item_counts", suffix.cost, || {
        let got = reduced(counts(anchored()?, id, turn))?;
        Ok(got == file(source?.turn_item_counts(id, turn))?.ok_or("database")?)
    });
    report.check("turn_progress", suffix.cost, || {
        let got = reduced(counts(anchored()?, id, turn))?;
        let any = values::PROGRESS_ITEM_TYPES
            .iter()
            .any(|name| got.get(*name).is_some_and(pyval::truthy));
        Ok(any == file(source?.turn_progress(id, turn))?.ok_or("database")?)
    });
    report.check("turn_markers", suffix.cost, || {
        let got = reduced(copies(anchored()?, id, turn, marker))?;
        Ok(got == file(source?.turn_markers(id, turn, &[marker.into()]))?.len())
    });
    report.check("marker_rows", full.cost, || {
        let got = reduced(marked(full.db()?, id, marker))?;
        Ok(alike(&got, &file(source?.marker_rows(id, marker))?))
    });
    report.check(
        "marker_presence",
        Cost {
            calls: q.cost.calls + full.cost.calls,
            ms: q.cost.ms + full.cost.ms,
        },
        || {
            let matching =
                "SELECT count(*) FROM thread_items WHERE thread_id=? AND instr(item_json,?)>0";
            let history: i64 = full
                .db()?
                .query_row(matching, [id, marker], |r| r.get(0))
                .map_err(|_| "table")?;
            let queued = "SELECT count(*) FROM queued_items
                    WHERE thread_id=? AND instr(payload_json,?)>0";
            let queue: i64 = q
                .db()?
                .query_row(queued, [id, marker], |r| r.get(0))
                .map_err(|_| "table")?;
            let want = file(source?.marker_presence(id, marker))?;
            Ok(want.get("history") == Some(&Value::from(history))
                && want.get("queue") == Some(&Value::from(queue)))
        },
    );
    report.check("queued_rows", q.cost, || {
        Ok(reduced(queued(q.db()?, id, marker))? == file(source?.queued_rows(id, marker))?)
    });
    report.check("queue_row", q.cost, || {
        let db = q.db()?;
        let rows = file(source?.queued_rows(id, marker))?;
        let [row] = rows.as_slice() else {
            return Err("queue_id");
        };
        let key = row.get("id").and_then(pyval::text).ok_or("queue_id")?;
        require(db, Need::QueueId(key)).map_err(|_| "queue_id")?;
        let got: (bool, bool) = db
            .query_row(
                "SELECT count(*)>0,count(*) FILTER (WHERE instr(payload_json,?)>0)>0
            FROM queued_items WHERE thread_id=? AND id=?",
                [marker, id, key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "table")?;
        let want = file(source?.queue_row(id, key, marker))?;
        Ok(want.get("exists") == Some(&Value::Bool(got.0))
            && want.get("has_marker") == Some(&Value::Bool(got.1)))
    });
    report.check("foreign_queued", q.cost, || {
        let got: i64 = q
            .db()?
            .query_row(
                "SELECT count(*) FROM queued_items WHERE thread_id=? AND instr(payload_json,?)=0",
                [id, marker],
                |r| r.get(0),
            )
            .map_err(|_| "table")?;
        Ok(got == file(source?.foreign_queued(id, marker))?)
    });
    for name in ["projection", "projections"] {
        report.check(name, full.cost, || {
            let db = full.db()?;
            let fresh = reduced(source?.documented_fresh(db, id, lag_ms, walk.as_ref()))?;
            let want = if name == "projection" {
                file(source?.projection(id))?
            } else {
                file(
                    source?
                        .projections(&scope.threads)
                        .next()
                        .ok_or("database")?,
                )?
            };
            match want.get("fresh") {
                Some(Value::Bool(file)) => Ok(Some(*file) == fresh),
                Some(Value::Null) => Ok(fresh.is_none()),
                _ => Err("file_projection"),
            }
        });
    }
    report.check("reset_hint", suffix.cost, || {
        // There is no byte offset in the documented tables.
        anchored()?;
        Ok(file(source?.reset_hint(id, turn))? == payload::unknown_reset())
    });
    report.check("failure_snapshot", suffix.cost, || {
        // A failed turn with an unknown category would need the rollout
        // fallback. Never turn a missing bound into a negative decision.
        let row = sql::first(
            anchored()?,
            "SELECT thread_id,turn_id,status,error_json,started_at,completed_at,rollout_ordinal,first_user_item_id
             FROM thread_turns WHERE thread_id=? AND turn_id=?",
            &[Param::Text(id), Param::Text(turn)],
        )
        .map_err(|_| "table")?
        .ok_or("anchor")?;
        if payload::needing(
            &Value::Object(row.dict()),
            &[car_policy::classify::failures::UNKNOWN],
        )
        .map_err(|_| "category")?
        .is_some()
        {
            return Err("rollout");
        }
        Ok(file(source?.failure_snapshot(id, turn))? == payload::unknown_reset())
    });
    // These reads need facts which this representation intentionally cannot supply.
    for (name, reason) in [
        ("latest_failures", "stored_ordinal"),
        ("passed_over", "stored_ordinal"),
        ("passed_over_remembered", "stored_ordinal"),
        ("watch_skips", "stored_ordinal"),
        ("stalled_turns", "item_time"),
        ("activity", "projection"),
        ("progress", "missing_anchor"),
        ("later_turns", "missing_anchor"),
        ("queued_fingerprints", "words"),
    ] {
        report.check(name, Cost::default(), || Err(reason));
    }
    report.calls = reader.config.calls.load(Ordering::Relaxed);
    drop(reader);
    report.milliseconds = ms(start);
    report
}

/// The same rows in the same order. `ordinal` is left out: in the file it is a turn's place among all that was written, with
/// gaps, in Codex's answer only which turn came first, and the order of the rows says that.
fn alike(got: &[Map], want: &[Map]) -> bool {
    let rest = |rows: &[Map]| -> Vec<Value> {
        rows.iter()
            .map(|row| {
                let mut row = row.clone();
                row.insert("ordinal".into(), Value::Null);
                Value::Object(row)
            })
            .collect()
    };
    got.len() == want.len()
        && rest(got)
            .iter()
            .zip(&rest(want))
            .all(|(a, b)| pyval::eq(a, b))
}

fn later(db: &Connection, id: &str, ordinal: i64, marker: &str) -> Result<Vec<Map>> {
    let query="SELECT t.turn_id,t.status,t.rollout_ordinal,
        t.first_user_item_id IS NOT NULL AS has_first,
        EXISTS(SELECT 1 FROM thread_items i WHERE i.thread_id=t.thread_id AND i.item_id=t.first_user_item_id
        AND i.item_type='userMessage' AND instr(i.item_json,?)>0) AS first_is_ours
        FROM thread_turns t WHERE thread_id=? AND rollout_ordinal>? ORDER BY rollout_ordinal";
    sql::query(
        db,
        query,
        &[Param::Text(marker), Param::Text(id), Param::Int(ordinal)],
    )?
    .into_iter()
    .map(|r| Ok(payload::later_turn(&r.dict())?))
    .collect()
}

fn counts(db: &Connection, id: &str, turn: &str) -> Result<Map> {
    let mut got = Map::new();
    for name in values::PROGRESS_ITEM_TYPES
        .iter()
        .copied()
        .chain(["userMessage", "other"])
    {
        got.insert(name.into(), Value::from(0));
    }
    let mut other = 0i64;
    for row in sql::query(
        db,
        "SELECT item_type,count(*) FROM thread_items WHERE thread_id=? AND turn_id=? GROUP BY item_type",
        &[Param::Text(id), Param::Text(turn)],
    )? {
        let name = row.at(0).text().ok_or(Error::Sqlite)?;
        if got.contains_key(name) {
            got.insert(name.into(), row.at(1).value());
        } else if let sql::Cell::Int(n) = row.at(1) {
            other += n;
        }
    }
    got.insert("other".into(), Value::from(other));
    Ok(got)
}

fn copies(db: &Connection, id: &str, turn: &str, marker: &str) -> Result<usize> {
    let mut n = 0;
    sql::visit(
        db,
        "SELECT item_json FROM thread_items WHERE thread_id=? AND turn_id=?
        AND item_type='userMessage' AND instr(item_json,?)>0",
        &[Param::Text(id), Param::Text(turn), Param::Text(marker)],
        |row| -> Result<bool> {
            let item = values::json_of(&row.value("item_json")).ok_or(Error::Sqlite)?;
            n += payload::checked_copies(&item, marker)?;
            Ok(n < 2)
        },
    )?;
    Ok(n.min(2))
}

fn marked(db: &Connection, id: &str, marker: &str) -> Result<Vec<Map>> {
    let mut rows = Vec::new();
    let query="SELECT i.turn_id,i.item_json,t.rollout_ordinal,t.status,
        t.first_user_item_id IS NULL AS first_unset,
        coalesce(t.first_user_item_id=i.item_id,0) AS starts_turn FROM thread_items i LEFT JOIN thread_turns t
        ON t.thread_id=i.thread_id AND t.turn_id=i.turn_id
        WHERE i.thread_id=? AND i.item_type='userMessage' AND instr(i.item_json,?)>0";
    sql::visit(
        db,
        query,
        &[Param::Text(id), Param::Text(marker)],
        |row| -> Result<bool> {
            if let Some((mut one, repeated)) = payload::marker_evidence(&row.dict(), marker)? {
                // As the source itself reads it (queue.rs): the answer's number is a place in a list, and says nothing about
                // whether the turn's first message is there.
                if let sql::Cell::Real(_) = row.get("rollout_ordinal") {
                    let unset = row.get("first_unset").truthy();
                    one.insert("first_unset".into(), Value::Bool(unset));
                }
                if repeated && rows.is_empty() {
                    rows.push(one.clone());
                }
                rows.push(one);
            }
            Ok(rows.len() < 2)
        },
    )?;
    Ok(rows)
}

fn queued(db: &Connection, id: &str, marker: &str) -> Result<Vec<Map>> {
    let mut rows = Vec::new();
    for row in sql::query(
        db,
        "SELECT id,payload_json FROM queued_items WHERE thread_id=? AND instr(payload_json,?)>0",
        &[Param::Text(id), Param::Text(marker)],
    )? {
        let payload = values::json_of(&row.value("payload_json")).ok_or(Error::Sqlite)?;
        if payload::queue_has_marker(&payload, marker) {
            let root = reduce::map(&payload)?;
            let user = reduce::map(reduce::get(root, "UserInput")?)?;
            let mut found = Map::new();
            found.insert("id".into(), row.value("id"));
            found.insert("client_id".into(), reduce::get(user, "client_id")?.clone());
            rows.push(found);
        }
    }
    Ok(rows)
}
