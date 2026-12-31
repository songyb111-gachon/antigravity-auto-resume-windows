//! Explicit, bounded sampling of two messages in a throwaway conversation.
//! Only the offsets of first observations from the independent write are returned.
use super::super::*;
use crate::{LocalSource, paths::kind, sql, system::PolicyOs};
use car_machine::{domain::ids, json::Value};
use std::{path::Path, time::SystemTime};

#[derive(Debug, Default, Clone, Copy)]
pub struct Delay {
    pub file_start_ms: Option<u64>,
    pub file_end_ms: Option<u64>,
    pub list_start_ms: Option<u64>,
    pub list_end_ms: Option<u64>,
}

#[derive(Debug, Default)]
pub struct LagMeasurement {
    pub reason: Option<&'static str>,
    pub messages: [Delay; 2],
    pub calls: u64,
    pub milliseconds: u64,
    pub looks: u32,
    pub false_fresh: u32,
}

const TICK: Duration = Duration::from_millis(100);
const LIMIT: Duration = Duration::from_secs(120);

#[derive(PartialEq)]
struct Head {
    id: String,
    ended: bool,
    items: i64,
    turns: i64,
}

fn head(db: &Connection, id: &str) -> Answer<Option<Head>> {
    let mut rows = sql::query(
        db,
        "SELECT t.turn_id,t.completed_at,t.status,
        (SELECT count(*) FROM thread_items i WHERE i.thread_id=t.thread_id AND i.turn_id=t.turn_id)
        ,(SELECT count(*) FROM thread_turns WHERE thread_id=t.thread_id)
        FROM thread_turns t WHERE t.thread_id=? ORDER BY t.rollout_ordinal DESC LIMIT 1",
        &[sql::Param::Text(id)],
    )
    .map_err(|_| "history")?;
    let Some(row) = rows.pop() else {
        return Ok(None);
    };
    let turn = row.at(0).text().ok_or("turn")?;
    if !ids::is_uuid(&Value::from(turn)) {
        return Err("turn");
    }
    let ended = match (row.at(2).text(), row.at(1)) {
        (Some("inProgress"), sql::Cell::Null) => false,
        (Some("completed" | "failed" | "interrupted"), sql::Cell::Int(_)) => true,
        _ => return Err("status"),
    };
    let sql::Cell::Int(items) = row.at(3) else {
        return Err("items");
    };
    let sql::Cell::Int(turns) = row.at(4) else {
        return Err("turns");
    };
    Ok(Some(Head {
        id: turn.into(),
        ended,
        items: *items,
        turns: *turns,
    }))
}

fn ms(time: Duration) -> u64 {
    time.as_millis() as u64
}

struct Race {
    expected: i64,
    previous: Option<String>,
    current: Option<String>,
    origin: SystemTime,
}

impl Race {
    fn note(
        &mut self,
        delay: &mut Delay,
        seen: &Option<Head>,
        file: bool,
        at: SystemTime,
    ) -> Answer<()> {
        let Some(head) = seen else { return Ok(()) };
        if head.turns < self.expected {
            return Ok(());
        }
        if head.turns > self.expected
            || self.previous.as_ref() == Some(&head.id)
            || self.current.get_or_insert_with(|| head.id.clone()) != &head.id
        {
            return Err("overlap");
        }
        let (start, end) = if file {
            (&mut delay.file_start_ms, &mut delay.file_end_ms)
        } else {
            (&mut delay.list_start_ms, &mut delay.list_end_ms)
        };
        let elapsed = ms(at.duration_since(self.origin).map_err(|_| "clock")?);
        start.get_or_insert(elapsed);
        if head.ended {
            end.get_or_insert(elapsed);
        }
        Ok(())
    }
}
fn more(file: &Option<Head>, list: &Option<Head>) -> bool {
    match (file, list) {
        (Some(_), None) => true,
        (Some(a), Some(b)) => {
            a.turns > b.turns
                || (a.turns == b.turns
                    && (a.id != b.id || (a.ended && !b.ended) || a.items > b.items))
        }
        _ => false,
    }
}
#[cfg(test)]
#[path = "../../tests/nu12/lag.rs"]
mod tests;

// The SQLite observer runs independently: charging a slow list request to
// both latencies would conceal exactly the delay this probe measures.
#[allow(clippy::too_many_arguments)]
fn observe(
    reader: &Reader,
    source: &LocalSource,
    id: &str,
    lag: u64,
    output: &mut LagMeasurement,
    deadline: Instant,
    mut race: Race,
    index: usize,
) -> Answer<String> {
    let scope = Scope {
        threads: vec![id.into()],
        ..Scope::default()
    };
    let spec = kind("history").ok_or("kind")?;
    let delay = &mut output.messages[index];
    let name = source.resolve("history").map_err(|_| "history")?;
    let path = Path::new(&source.home).join(&name);
    let (tx, rx) = sync_channel(2);
    let (stop, done) = sync_channel::<()>(1);
    std::thread::scope(|threads| {
        let base = race.previous.clone();
        let file = std::thread::Builder::new()
            .name("lag-file".into())
            .spawn_scoped(threads, move || -> Answer<()> {
                let mut last = base;
                let mut ended = last.is_some();
                for _ in 0..1200 {
                    if Instant::now() >= deadline {
                        return Err("timeout");
                    }
                    let db = sql::connect(&path).map_err(|_| "history")?;
                    let row = head(&db, id)?;
                    drop(db);
                    if let Some(h) = &row
                        && (last.as_ref() != Some(&h.id) || ended != h.ended)
                    {
                        let at = SystemTime::now();
                        last = Some(h.id.clone());
                        ended = h.ended;
                        tx.try_send((at, row)).map_err(|_| "overlap")?;
                        if ended {
                            return Ok(());
                        }
                    }
                    if !matches!(done.recv_timeout(TICK), Err(RecvTimeoutError::Timeout)) {
                        return Ok(());
                    }
                }
                Err("timeout")
            })
            .map_err(|_| "observer")?;
        let outcome = (|| {
            for _ in 0..1200 {
                if Instant::now() >= deadline {
                    return Err("timeout");
                }
                let tick = Instant::now();
                let walk = source.observe_rollout(id);
                let db = match reader.fetch(spec, &scope) {
                    Ok(db) => db,
                    // A new turn or completion between pages invalidates that
                    // sample. Keep waiting for a whole answer within the same
                    // deadline. The reader itself enforces the retry hold,
                    // which ends as well, so it is waited out too.
                    Err("refused" | "incomplete" | "hold") => {
                        std::thread::sleep(TICK.saturating_sub(tick.elapsed()));
                        continue;
                    }
                    Err(reason) => return Err(reason),
                };
                let at = SystemTime::now();
                let listed = head(&db, id)?;
                race.note(delay, &listed, false, at)?;
                output.looks += 1;
                for (at, row) in rx.try_iter() {
                    race.note(delay, &row, true, at)?;
                }
                let fresh = source
                    .documented_fresh(&db, id, lag, walk.as_ref())
                    .map_err(|_| "projection")?;
                if fresh == Some(true) {
                    let name = source.resolve("history").map_err(|_| "history")?;
                    let file =
                        sql::connect(&Path::new(&source.home).join(name)).map_err(|_| "history")?;
                    if more(&head(&file, id)?, &listed) {
                        output.false_fresh += 1;
                    }
                }
                if delay.file_end_ms.is_some() && delay.list_end_ms.is_some() {
                    return Ok(());
                }
                if file.is_finished() && delay.file_end_ms.is_none() {
                    for (at, row) in rx.try_iter() {
                        race.note(delay, &row, true, at)?;
                    }
                    if delay.file_end_ms.is_none() {
                        return Err("observer");
                    }
                }
                std::thread::sleep(TICK.saturating_sub(tick.elapsed()));
            }
            Err("timeout")
        })();
        let _ = stop.try_send(());
        let joined = file.join().map_err(|_| "observer")?;
        outcome?;
        joined?;
        race.current.ok_or("turn")
    })
}

fn sample(path: &str) -> Answer<(u64, SystemTime)> {
    let metadata = std::fs::metadata(path).map_err(|_| "rollout")?;
    let modified = metadata.modified().map_err(|_| "rollout")?;
    if modified > SystemTime::now() {
        return Err("clock");
    }
    Ok((metadata.len(), modified))
}

fn run(
    reader: &Reader,
    id: &str,
    since: SystemTime,
    lag: u64,
    output: &mut LagMeasurement,
) -> Answer<()> {
    let deadline = Instant::now() + LIMIT;
    if !ids::is_uuid(&Value::from(id)) || since > SystemTime::now() {
        return Err("identity");
    }
    let source =
        LocalSource::new(Arc::new(PolicyOs), &reader.config.home, None).map_err(|_| "home")?;
    if source.turn_places(id).map_err(|_| "state")? != [(id.to_string(), 0)] {
        return Err("chain");
    }
    let path = source
        .rollout_path(id)
        .map_err(|_| "state")?
        .ok_or("path")?;
    let mut before = sample(&path)?;
    if before.1 >= since {
        return Err("already_changed");
    }
    let name = source.resolve("history").map_err(|_| "history")?;
    let file = sql::connect(&Path::new(&source.home).join(name)).map_err(|_| "history")?;
    let base = head(&file, id)?;
    drop(file);
    if base.as_ref().is_some_and(|h| !h.ended) {
        return Err("running");
    }
    if sample(&path)? != before {
        return Err("already_changed");
    }
    let baseline = base.as_ref().map_or(0, |h| h.turns);
    let mut previous = base.map(|h| h.id);
    let mut last = since;
    for index in 0..2 {
        let stamp = loop {
            if Instant::now() >= deadline {
                return Err("timeout");
            }
            let now = SystemTime::now();
            if now < last {
                return Err("clock");
            }
            let stamp = sample(&path)?;
            if stamp != before {
                break stamp;
            }
            last = now;
            std::thread::sleep(TICK);
        };
        if stamp.1 < before.1 {
            return Err("clock");
        }
        let origin = if stamp.1 > before.1 { stamp.1 } else { last };
        let race = Race {
            previous,
            current: None,
            origin,
            expected: baseline + index as i64 + 1,
        };
        let current = observe(reader, &source, id, lag, output, deadline, race, index)?;
        previous = Some(current);
        if source.rollout_path(id).map_err(|_| "state")?.as_ref() != Some(&path) {
            return Err("path");
        }
        before = sample(&path)?;
        last = SystemTime::now();
    }
    Ok(())
}

impl LiveProbe {
    /// Arm immediately before two separated sends in an idle scratch conversation.
    /// A timeout or ambiguous overlap leaves missing samples as None.
    #[allow(clippy::too_many_arguments)]
    pub fn measure_lag(
        self,
        system: Arc<dyn System>,
        home: &str,
        engine: &str,
        version: &str,
        id: &str,
        since: SystemTime,
        lag_ms: u64,
    ) -> LagMeasurement {
        let start = Instant::now();
        let reader = Reader::with_probe(system, home, engine, version, Some(self));
        let mut output = LagMeasurement::default();
        output.reason = run(&reader, id, since, lag_ms, &mut output).err();
        output.calls = reader.config.calls.load(Ordering::Relaxed);
        drop(reader);
        output.milliseconds = ms(start.elapsed());
        output
    }
}
