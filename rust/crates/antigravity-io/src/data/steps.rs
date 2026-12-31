//! `conversations/<id>.db`: every step of one conversation, from one moment.
use super::Home;
use super::db::{Db, blob, bounded, columns, fault, value};
use crate::files::Fault;
use app_antigravity::errors::{Category, ErrorRow, Pool, classify_error, is_readable};
use app_antigravity::listing::LatestStep;
use app_antigravity::plan::{self, Plan, Recorded};
use app_antigravity::steps::{LatestError, Step, StepTimes, latest_error, step_times};
use app_antigravity::task::{StepSummary, is_step_queued};
use app_contract::ids::ConversationId;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

/// The most steps the part puts in an order.
pub const MAX_STEPS: usize = 1_000_000;
/// The most error steps looked at for a limit's reset, newest first.
pub const MAX_ERRORS: usize = 1_000;
const USER: u64 = 14;
const ERROR: u64 = 17;
const STEP_QUEUED: u64 = 11;

/// The newest error step.
#[derive(Debug)]
pub struct ErrorStep {
    pub index: u64,
    pub status: Value,
    pub payload: Option<Vec<u8>>,
    pub times: StepTimes,
}
/// A conversation's steps as they stood at one moment.
#[derive(Debug)]
pub struct Steps {
    pub all: Vec<Step>,
    pub latest: LatestError,
    pub error: Option<ErrorStep>,
    pub newest: Option<LatestStep>,
}
impl Steps {
    /// The newest message, answer or error; `None` where there is none, or the order cannot be told.
    pub fn latest_turn(&self) -> Option<u64> {
        if self.latest == LatestError::Unknown {
            return None;
        }
        let turns = self
            .all
            .iter()
            .filter(|step| matches!(step.step_type, 14 | 15 | 17));
        turns.map(|step| step.index).max()
    }
    /// Whether the newest turn ended in an error that nobody can read: it may be a stop on another model than the last
    /// answer's.
    pub fn ends_unreadable(&self) -> bool {
        self.error.as_ref().is_some_and(|error| {
            self.latest_turn() == Some(error.index) && !is_readable(error.payload.as_deref())
        })
    }
    /// The messages after a step, in their order.
    pub fn users_after(&self, after: i64) -> Vec<u64> {
        let all = self.all.iter().filter(|step| step.step_type == USER);
        all.map(|step| step.index)
            .filter(|index| i64::try_from(*index).is_ok_and(|index| index > after))
            .collect()
    }
}

/// A connection to one conversation.
pub struct Conversation {
    db: Db,
}
impl Conversation {
    pub fn open(home: &Home, id: &ConversationId) -> Result<Self, Fault> {
        Ok(Self {
            db: home.database(&home.steps(id))?,
        })
    }
    pub fn version(&self) -> Result<i64, Fault> {
        self.db.version()
    }
    /// The passed-over list also needs earlier errors, which the normal scan skips.
    pub fn errors(&self) -> Result<Vec<ErrorStep>, Fault> {
        self.db.at_once(|connection| {
            let errors = Shape::of(connection)?.errors(connection, None, MAX_ERRORS + 1)?;
            if errors.len() > MAX_ERRORS {
                return Err(Fault::TooLarge);
            }
            Ok(errors)
        })
    }
    pub fn steps(&self) -> Result<Steps, Fault> {
        self.db.at_once(|connection| {
            let shape = Shape::of(connection)?;
            let all = every(connection)?;
            let latest = latest_error(&all);
            let error = match &latest {
                LatestError::Found(found) => {
                    shape.errors(connection, Some(found.error_index), 1)?.pop()
                }
                _ => None,
            };
            let newest = all.iter().map(|step| step.index).max();
            let newest = match newest {
                Some(index) => shape
                    .step(connection, index)?
                    .map(|(status, times)| LatestStep {
                        index: Some(index),
                        status: status.as_u64(),
                        times,
                        user_index: all
                            .iter()
                            .filter(|step| step.step_type == USER && step.index <= index)
                            .map(|step| step.index)
                            .max(),
                    }),
                None => None,
            };
            Ok(Steps {
                all,
                latest,
                error,
                newest,
            })
        })
    }

    /// The newest plan the model wrote down in this conversation.
    pub fn plan(&self) -> Result<Plan, Fault> {
        self.newest_first(|steps| plan::newest(steps))
    }
    /// Whether the newest turn brought something forth; `None` where that is not known.
    pub fn progress(&self) -> Result<Option<bool>, Fault> {
        self.newest_first(|steps| plan::has_progress(steps))
    }
    /// Payloads are large and the newest ones mostly answer, so they are read one at a time and only as far as asked for.
    fn newest_first<T>(
        &self,
        judge: impl FnOnce(&mut dyn Iterator<Item = Recorded<Vec<u8>>>) -> T,
    ) -> Result<T, Fault> {
        self.db.at_once(|connection| {
            let query = format!(
                "SELECT {}, {}, {}, {} FROM steps ORDER BY idx DESC",
                bounded("idx"),
                bounded("step_type"),
                bounded("status"),
                Shape::of(connection)?.payload
            );
            let mut query = connection.prepare(&query).map_err(|error| fault(&error))?;
            let mut rows = query.query([]).map_err(|error| fault(&error))?;
            let mut next = || -> Result<Option<Recorded<Vec<u8>>>, Fault> {
                let Some(row) = rows.next().map_err(|error| fault(&error))? else {
                    return Ok(None);
                };
                let number = |at| value(row, at).map_err(|error| fault(&error));
                Ok(Some(Recorded {
                    index: number(0)?.as_u64().ok_or(Fault::Malformed)?,
                    step_type: number(1)?.as_u64().ok_or(Fault::Malformed)?,
                    status: number(2)?.as_u64(),
                    payload: row.get(3).map_err(|error| fault(&error))?,
                }))
            };
            // The end of the rows and a row that cannot be read must not look the same.
            let mut broken = None;
            let said = judge(&mut std::iter::from_fn(|| {
                next().unwrap_or_else(|why| {
                    broken = Some(why);
                    None
                })
            }));
            broken.map_or(Ok(said), Err)
        })
    }

    /// The newest used-up limit of each pool in this conversation, where nothing newer may be hidden from either pool.
    pub fn limits(&self) -> Result<Vec<Limit>, Fault> {
        let found = self.stops()?;
        found.hidden.map_or(Ok(found.limits), |one| Err(one.why))
    }

    /// The newest used-up limit of each pool in this conversation, and whether an error nobody can read may be newer than
    /// what was found (`usage._conversation_stops`, which passes over such an error).
    pub fn stops(&self) -> Result<Stops, Fault> {
        self.db.at_once(|connection| {
            let shape = Shape::of(connection)?;
            let errors = shape.errors(connection, None, MAX_ERRORS + 1)?;
            let mut out = Stops::default();
            for step in errors.iter().take(MAX_ERRORS) {
                // The SQL bound substitutes NULL for a payload that is too large or no blob. Like one that is cut, it may be
                // the newest stop of any pool that has none yet, and is older than the stop of one that has.
                if !is_readable(step.payload.as_deref()) {
                    out.hide(step.times.stop_epoch(), Fault::Malformed);
                    continue;
                }
                let index = Value::from(step.index);
                let said = classify_error(
                    Some(&ErrorRow {
                        payload: step.payload.as_deref(),
                        step_index: &index,
                        step_status: &step.status,
                        summary_cut_off: false,
                        summary_refusal: None,
                    }),
                    None,
                    false,
                );
                let pool = said.blocked_pool;
                let first = pool != Pool::Unknown && !out.limits.iter().any(|one| one.pool == pool);
                if let (true, true, Some(reset_at)) = (
                    first && said.category == Some(Category::UsageLimit),
                    said.recoverable,
                    said.reset_at,
                ) {
                    out.limits.push(Limit {
                        pool,
                        stopped_at: said.stopped_at,
                        reset_at,
                        ended_at: said.stopped_at.or(step.times.stop_epoch()),
                        step_at: step.times.stop_epoch(),
                        behind: out.hidden,
                    });
                }
                if out.limits.len() == 2 {
                    // Whatever is hidden is said by the stops behind it.
                    out.hidden = out.limits.iter().find_map(|one| one.behind);
                    return Ok(out);
                }
            }
            // Older ones were not looked at, and one of them may be the pool's newest.
            if errors.len() > MAX_ERRORS {
                out.hide(None, Fault::TooLarge);
            }
            Ok(out)
        })
    }

    /// Count steps with status 11 (QUEUED) not ended by `booted` (`history.count_queued_steps`). A database without the
    /// table has no step yet.
    pub fn queued_steps(&self, booted: f64, summary_modified: Option<f64>) -> Result<u32, Fault> {
        self.db.at_once(|connection| {
            if columns(connection, "steps")?.is_empty() {
                return Ok(0);
            }
            let shape = Shape::of(connection)?;
            let query = format!(
                "SELECT {}, {} FROM steps WHERE status = {STEP_QUEUED} LIMIT {}",
                shape.metadata,
                shape.payload,
                MAX_STEPS + 1
            );
            let read = || {
                let mut stmt = connection.prepare(&query)?;
                let rows = stmt.query_map([], |row| {
                    let metadata: Option<Vec<u8>> = row.get(0)?;
                    let payload: Option<Vec<u8>> = row.get(1)?;
                    Ok((metadata, payload))
                })?;
                rows.collect::<Result<Vec<_>, _>>()
            };
            let rows = read().map_err(|error: rusqlite::Error| fault(&error))?;
            if rows.len() > MAX_STEPS {
                return Err(Fault::TooLarge);
            }
            let mut total = 0u32;
            for (metadata, payload) in rows {
                let times = step_times(metadata.as_deref(), payload.as_deref());
                if is_step_queued(&times, summary_modified, booted) {
                    total = total.checked_add(1).ok_or(Fault::TooLarge)?;
                }
            }
            Ok(total)
        })
    }

    /// Read `steps` metadata rows ordered by `idx` for `message_claim_binding` (`history.read_conversation_steps`).
    pub fn step_summaries(&self) -> Result<Vec<StepSummary>, Fault> {
        self.db.at_once(|connection| {
            let there = columns(connection, "steps")?;
            let has = |name: &str| there.iter().any(|one| one == name);
            if ![
                "idx",
                "step_type",
                "status",
                "has_subtrajectory",
                "error_details",
            ]
            .into_iter()
            .all(has)
            {
                return Err(Fault::OtherShape);
            }
            let query = format!(
                "SELECT {}, {}, {}, has_subtrajectory, length(error_details) \
                 FROM steps ORDER BY idx ASC LIMIT {}",
                bounded("idx"),
                bounded("step_type"),
                bounded("status"),
                MAX_STEPS + 1
            );
            let read = || {
                let mut stmt = connection.prepare(&query)?;
                let rows = stmt.query_map([], |row| {
                    let has_sub = match row.get_ref(3)? {
                        ValueRef::Null => false,
                        ValueRef::Integer(n) => n != 0,
                        ValueRef::Real(n) => n != 0.0,
                        ValueRef::Text(s) => !s.is_empty(),
                        ValueRef::Blob(b) => !b.is_empty(),
                    };
                    let err_bytes = match row.get_ref(4)? {
                        ValueRef::Null => Some(0u64),
                        ValueRef::Integer(n) => u64::try_from(n).ok(),
                        _ => None,
                    };
                    Ok((
                        value(row, 0)?,
                        value(row, 1)?,
                        value(row, 2)?,
                        has_sub,
                        err_bytes,
                    ))
                })?;
                rows.collect::<Result<Vec<_>, _>>()
            };
            let rows = read().map_err(|error: rusqlite::Error| fault(&error))?;
            if rows.len() > MAX_STEPS {
                return Err(Fault::TooLarge);
            }
            rows.into_iter()
                .map(
                    |(idx, step_type, status, has_subtrajectory, error_details_bytes)| {
                        Some(StepSummary {
                            idx: idx.as_i64()?,
                            step_type: step_type.as_i64()?,
                            status,
                            has_subtrajectory,
                            error_details_bytes: error_details_bytes?,
                        })
                    },
                )
                .collect::<Option<Vec<_>>>()
                .ok_or(Fault::Malformed)
        })
    }

    /// Newest type-17 error step whose preceding user step is `user_index` (`CliSource.turn_observation`).
    /// Returns `Ok(None)` when no error step matches; `Ok(Some(stop_epoch))` when one matches.
    pub fn error_stop_for_user(&self, user_index: u64) -> Result<Option<Option<f64>>, Fault> {
        let user_i64 = i64::try_from(user_index).map_err(|_| Fault::Malformed)?;
        self.db.at_once(|connection| {
            let shape = Shape::of(connection)?;
            let query = format!(
                "SELECT {}, {} FROM steps AS err \
                 WHERE step_type = {ERROR} \
                 AND (SELECT MAX(idx) FROM steps WHERE step_type = {USER} AND idx < err.idx) = ?1 \
                 ORDER BY idx DESC LIMIT 1",
                shape.metadata, shape.payload
            );
            let found = connection
                .query_row(&query, [user_i64], |row| {
                    let metadata: Option<Vec<u8>> = row.get(0)?;
                    let payload: Option<Vec<u8>> = row.get(1)?;
                    Ok(step_times(metadata.as_deref(), payload.as_deref()).stop_epoch())
                })
                .optional()
                .map_err(|error| fault(&error))?;
            Ok(found)
        })
    }
}
/// A used-up limit, as its own error step tells it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub pool: Pool,
    /// By the limit's own words. It alone puts stops of several conversations in an order.
    pub stopped_at: Option<f64>,
    pub reset_at: f64,
    /// The same, or the step's own time where the words give none.
    pub ended_at: Option<f64>,
    /// The step's own time, by this PC's clock.
    pub step_at: Option<f64>,
    /// Errors after it in its conversation that nobody can read.
    pub behind: Option<Hidden>,
}
/// Errors that nobody can read. Any of them may be a used-up limit of either pool.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hidden {
    /// When the last of them was, by this PC's clock. `None` where one of them does not say.
    pub until: Option<f64>,
    pub why: Fault,
}
impl Hidden {
    /// Whether one of them may be newer than every stop in `stops`, which are all of one pool. `own` is the one before them
    /// in their own conversation: it is older, whatever its time says.
    pub fn may_be_newest(&self, own: Option<Limit>, stops: &[Limit]) -> bool {
        !stops.iter().any(|one| {
            Some(*one) != own
                && one
                    .step_at
                    .zip(self.until)
                    .is_some_and(|(stop, until)| stop > until)
        })
    }
}
/// What one conversation says of used-up limits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stops {
    pub limits: Vec<Limit>,
    /// The errors that a pool without a limit here may have one among.
    pub hidden: Option<Hidden>,
}
impl Stops {
    fn hide(&mut self, at: Option<f64>, why: Fault) {
        self.hidden = Some(match self.hidden {
            None => Hidden { until: at, why },
            Some(one) => Hidden {
                until: one.until.zip(at).map(|(a, b)| a.max(b)),
                why: one.why,
            },
        });
    }
    /// The limit of `pool` here, and the errors that may be a newer one.
    pub fn of(&self, pool: Pool) -> (Option<Limit>, Option<Hidden>) {
        match self.limits.iter().find(|one| one.pool == pool) {
            Some(one) => (Some(*one), one.behind),
            None => (None, self.hidden),
        }
    }
}

fn every(connection: &Connection) -> Result<Vec<Step>, Fault> {
    let query = format!(
        "SELECT {}, {} FROM steps ORDER BY idx LIMIT {}",
        bounded("idx"),
        bounded("step_type"),
        MAX_STEPS + 1
    );
    let read = || {
        let mut query = connection.prepare(&query)?;
        let rows = query.query_map([], |row| Ok((value(row, 0)?, value(row, 1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()
    };
    let rows = read().map_err(|error: rusqlite::Error| fault(&error))?;
    if rows.len() > MAX_STEPS {
        return Err(Fault::TooLarge);
    }
    rows.iter()
        .map(|(index, step_type)| {
            Some(Step {
                index: index.as_u64()?,
                step_type: step_type.as_u64()?,
            })
        })
        // A step without a number stands somewhere, and nobody can say where.
        .collect::<Option<_>>()
        .ok_or(Fault::Malformed)
}

/// Which of the columns that not every version has are there.
struct Shape {
    metadata: String,
    payload: String,
}
impl Shape {
    fn of(connection: &Connection) -> Result<Self, Fault> {
        let there = columns(connection, "steps")?;
        let has = |name: &str| there.iter().any(|one| one == name);
        if !["idx", "step_type", "status", "step_payload"]
            .into_iter()
            .all(has)
        {
            return Err(Fault::OtherShape);
        }
        let metadata = if has("metadata") {
            blob("metadata")
        } else {
            "NULL".to_owned()
        };
        Ok(Self {
            metadata,
            payload: blob("step_payload"),
        })
    }
    /// Error steps newest first, or the one of this index.
    fn errors(
        &self,
        connection: &Connection,
        only: Option<u64>,
        limit: usize,
    ) -> Result<Vec<ErrorStep>, Fault> {
        let only = only.map_or(String::new(), |index| format!("AND idx = {index}"));
        let query = format!(
            "SELECT idx, {}, {}, {} FROM steps WHERE step_type = {ERROR} {only} ORDER BY idx DESC LIMIT {limit}",
            bounded("status"),
            self.payload,
            self.metadata
        );
        let read = || {
            let mut query = connection.prepare(&query)?;
            let rows = query.query_map([], |row| {
                let payload: Option<Vec<u8>> = row.get(2)?;
                let metadata: Option<Vec<u8>> = row.get(3)?;
                Ok((value(row, 0)?, value(row, 1)?, payload, metadata))
            })?;
            rows.collect::<Result<Vec<_>, _>>()
        };
        let rows = read().map_err(|error: rusqlite::Error| fault(&error))?;
        rows.into_iter()
            .map(|(index, status, payload, metadata)| {
                Some(ErrorStep {
                    index: index.as_u64()?,
                    status,
                    times: step_times(metadata.as_deref(), payload.as_deref()),
                    payload,
                })
            })
            .collect::<Option<_>>()
            .ok_or(Fault::Malformed)
    }
    fn step(
        &self,
        connection: &Connection,
        index: u64,
    ) -> Result<Option<(Value, StepTimes)>, Fault> {
        let query = format!(
            "SELECT {}, {}, {} FROM steps WHERE idx = {index} LIMIT 1",
            bounded("status"),
            self.payload,
            self.metadata
        );
        connection
            .query_row(&query, [], |row| {
                let payload: Option<Vec<u8>> = row.get(1)?;
                let metadata: Option<Vec<u8>> = row.get(2)?;
                Ok((
                    value(row, 0)?,
                    step_times(metadata.as_deref(), payload.as_deref()),
                ))
            })
            .optional()
            .map_err(|error| fault(&error))
    }
}
