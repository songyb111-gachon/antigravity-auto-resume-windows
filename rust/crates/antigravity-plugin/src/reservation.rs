//! Final consent in the product's existing state. Store::open_with can create
//! state and rebuild the owner index even with migration and checks off.
use crate::{Model, Store};
use antigravity_io::{
    clock::Clock,
    data::Home,
    files, home,
    reader::{Desktop, words::PRODUCT},
    relay::worker::Asked,
};
use app_antigravity::{
    delivery::find_markers,
    relay::{
        name::HomeKind,
        worker::{ClaimRow, Evidence},
    },
};
use app_contract::{
    evidence::{Conversation, Scope},
    ids::{ConversationId, RootId, SurfaceId},
};
use car_machine::{domain::ids, json::Value};
use car_store::{
    Row,
    codec::ProductCodec,
    schema, validate,
    value::{checked, get, number, rows, string, text_of},
};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const _: () = assert!(matches!(ProductCodec::THIS, ProductCodec::Antigravity));
const WAIT: Duration = Duration::from_secs(3);
const HOLD: Duration = Duration::from_secs(4);

pub struct Native<'a> {
    state: PathBuf,
    desktop: Option<PathBuf>,
    standard: bool,
    clock: &'a dyn Clock,
    active: Mutex<Option<Grant>>,
}

// Only the callback on the thread holding the transaction may use its answer.
struct Grant {
    thread: thread::ThreadId,
    start: Instant,
    conversation: String,
    marker: String,
    created: f64,
}

impl<'a> Native<'a> {
    pub fn new(root: &Path, desktop: Option<&Path>, standard: bool, clock: &'a dyn Clock) -> Self {
        Self {
            state: root.join(product_names::STATE_DIR),
            desktop: desktop.map(Path::to_owned),
            standard,
            clock,
            active: Mutex::new(None),
        }
    }

    fn locked<'scope>(
        &'scope self,
        workers: &'scope thread::Scope<'scope, '_>,
        asked: &'scope Asked,
        go: &mut dyn FnMut(Evidence<'_>),
    ) -> Option<()> {
        let desktop = self.desktop.as_deref()?;
        let id = ConversationId::read(PRODUCT, &asked.conversation)?;
        let markers = find_markers(&asked.text)?;
        let [marker] = markers.as_slice() else {
            return None;
        };
        files::plain_folder(&self.state, false).ok()?;
        let path = self.state.join(product_names::DATABASE);
        // Pin the file against replacement. A hot journal is the watcher's
        // to recover. Wait for a live writer to finish before opening it.
        let _pin = files::pin_database(&path).ok()?;
        let began = Instant::now();
        while files::is_there(&self.state.join(product_names::DB_JOURNAL))? {
            if began.elapsed() >= WAIT {
                return None;
            }
            thread::sleep(Duration::from_millis(20));
        }
        if files::is_there(&self.state.join(product_names::DB_WAL))?
            || files::is_there(&self.state.join(product_names::DB_SHM))?
        {
            return None;
        }
        let flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        let mut db =
            Connection::open_with_flags(car_machine::pyfile::extended(&path), flags).ok()?;
        db.execute_batch("PRAGMA trusted_schema=OFF").ok()?;
        db.busy_timeout(WAIT.checked_sub(began.elapsed())?).ok()?;
        let acquired = std::sync::Arc::new(std::sync::OnceLock::<Instant>::new());
        let deadline = acquired.clone();
        db.progress_handler(
            1000,
            Some(move || deadline.get().is_some_and(|at| at.elapsed() >= HOLD)),
        )
        .ok()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .ok()?;
        let start = Instant::now();
        tx.busy_timeout(Duration::ZERO).ok()?;
        acquired.set(start).ok()?;
        tx.execute_batch("PRAGMA query_only=ON").ok()?;
        let folders = layout(&tx)?;
        let switches = enabled(&tx, id.as_str())?;
        let key = home::key(HomeKind::Record, desktop).ok()?;
        let scope = Scope {
            surface: SurfaceId::lit("desktop"),
            root: RootId::standard(PRODUCT),
        };
        let reader = Desktop::new(scope.clone(), Home::open(desktop).ok()?, self.clock);
        let owner = owner(&tx, id.as_str())?;
        if let Some(claim) = &asked.record_claim {
            let conversation = Conversation::new(scope, id)?;
            let marker = marker.clone();
            let core = switches
                && owner.owns("plug", &claim.record_id)
                && open_claims(&tx, &asked.conversation)? == 0;
            let (bound, still_bound) = within(workers, start, move || {
                let binding = || {
                    reader.message_claim_binding(&conversation, &marker, &asked.text, &key, None)
                };
                let bound = binding();
                let still = bound
                    .as_ref()
                    .and_then(|first| binding().map(|next| *first == next));
                (bound, still)
            })?;
            if start.elapsed() >= HOLD {
                return None;
            }
            go(Evidence::Record {
                attempted: None,
                bound: bound.as_ref().map(|_| true),
                permitted: if core {
                    ADVANCED_LEDGER_REQUIRED
                } else {
                    Some(false)
                },
                still_bound,
            });
        } else {
            // The claims that can be this one. All that this conversation ever had grow without end.
            let claims = checked(
                &tx,
                "SELECT * FROM interruptions WHERE thread_id=? AND state='submitting' LIMIT 3",
                &[string(id.as_str())],
                validate::validated_record,
            )
            .ok()?;
            let rows = claims.iter().map(as_claim).collect::<Option<Vec<_>>>()?;
            let mut fitting = rows.iter().zip(&claims).filter(|(r, _)| {
                r.marker == marker && r.home_key == key && r.submitting && !r.legacy
            });
            let (Some((claim, row)), None) = (fitting.next(), fitting.next()) else {
                return None;
            };
            let again = checked(
                &tx,
                "SELECT * FROM interruptions WHERE interruption_id=?",
                &[string(claim.interruption_id)],
                validate::validated_record,
            )
            .ok()?;
            let unchanged = again.as_slice() == std::slice::from_ref(row);
            let consent = switches
                && !owner.is_a_plug()
                && (!folders || folder_matches(&tx, claim.interruption_id, &key)?)
                && open_claims(&tx, id.as_str())? == 1
                && submission(row)
                && claim.submitted_at.is_some_and(|at| at <= asked.created_at);
            let (consent, same_stop) = if consent && unchanged {
                let proof = marker.clone();
                let state = &self.state;
                let (exclusive, stop) = within(workers, start, move || {
                    let exclusive = no_plug_owner(state, id.as_str())?;
                    let stop = if exclusive {
                        reader.unmarked_stop(&id, &proof)
                    } else {
                        None
                    };
                    Some((exclusive, stop))
                })??;
                (
                    exclusive,
                    stop.and_then(|stop| matches_stop(stop, row, &key)),
                )
            } else {
                (consent, None)
            };
            if start.elapsed() >= HOLD {
                return None;
            }
            let mut active = self.active.lock().ok()?;
            if active.is_some() {
                return None;
            }
            if consent && unchanged && same_stop == Some(true) && self.standard {
                *active = Some(Grant {
                    thread: thread::current().id(),
                    start,
                    conversation: asked.conversation.clone(),
                    marker: marker.to_owned(),
                    created: asked.created_at,
                });
            }
            drop(active);
            let _clear = Clear(&self.active);
            go(Evidence::Recovery {
                rows: &rows,
                record_home_key: &key,
                permitted: Some(consent),
                unchanged: Some(unchanged),
                same_stop,
            });
        }
        tx.rollback().ok()
    }
}

struct Clear<'a>(&'a Mutex<Option<Grant>>);
impl Drop for Clear<'_> {
    fn drop(&mut self) {
        if let Ok(mut active) = self.0.lock() {
            *active = None;
        }
    }
}

fn within<'scope, T: Send + 'scope>(
    workers: &'scope thread::Scope<'scope, '_>,
    start: Instant,
    read: impl FnOnce() -> T + Send + 'scope,
) -> Option<T> {
    let (send, receive) = std::sync::mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn_scoped(workers, move || {
            let _ = send.send(read());
        })
        .ok()?;
    receive
        .recv_timeout(HOLD.checked_sub(start.elapsed())?)
        .ok()
}

// Like car-store/reservations.rs, a standard launch must exclude an
// outstanding plug claim even if an older writer left the index stale.
fn no_plug_owner(state: &Path, thread: &str) -> Option<bool> {
    let folder = state.join(product_names::ADVANCED_DIR);
    if !files::is_there(&folder)? {
        return Some(true);
    }
    files::plain_folder(&folder, false).ok()?;
    let file = folder.join(product_names::ADVANCED_DB);
    if !files::is_there(&file)? {
        return Some(true);
    }
    let _pin = files::pin_database(&file).ok()?;
    let db = Connection::open_with_flags(
        car_machine::pyfile::extended(&file),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    db.busy_timeout(Duration::ZERO).ok()?;
    db.execute_batch("PRAGMA trusted_schema=OFF").ok()?;
    db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM records WHERE thread_id=? AND
        (state IS NULL OR state NOT IN ('waiting','cancelled','finished')))",
        [thread],
        |r| r.get(0),
    )
    .ok()
}

// Only the advanced ledger can confirm the binding, claim time and policy.
// The wire answer for missing final permission is refused:consent.
const ADVANCED_LEDGER_REQUIRED: Option<bool> = None;

impl Store for Native<'_> {
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool {
        // On a slow read, drop the transaction before joining the reader.
        thread::scope(|workers| self.locked(workers, asked, go).is_some())
    }

    fn model(&self, asked: &Asked) -> Option<Model<'_>> {
        let active = self.active.lock().ok()?;
        let grant = active.as_ref()?;
        // Standard reserves no model. Advanced may have reserved a switch
        // even if the request no longer names one.
        (grant.thread == thread::current().id()
            && asked.record_claim.is_none()
            && asked.model.is_none()
            && grant.conversation == asked.conversation
            && grant.created == asked.created_at
            && find_markers(&asked.text)?.as_slice() == std::slice::from_ref(&grant.marker)
            && grant.start.elapsed() < HOLD)
            .then_some(Model::Ordinary)
    }
}

// bind_home installs car-store/folders/owners.rs's one known extension
// when the engine has a nonempty home key. Do not accept a general newer reader.
fn layout(db: &Connection) -> Option<bool> {
    use car_store::SCHEMA_VERSION;
    const FOLDERS: i64 = SCHEMA_VERSION + 1;
    let mut tables = schema::table_set(schema::TABLES_V4);
    let folders = match car_store::value::integer(db, "PRAGMA user_version", &[]).ok()? {
        SCHEMA_VERSION if schema::marked(db).ok()? => false,
        FOLDERS
            if car_store::value::integer(db, "PRAGMA application_id", &[]).ok()?
                == schema::MARK | (FOLDERS << 8) | SCHEMA_VERSION =>
        {
            tables.insert("record_folders".into());
            if schema::table_info(db, "record_folders").ok()?
                != [
                    ("interruption_id".into(), 1),
                    ("folder".into(), 0),
                    ("listed".into(), 0),
                ]
            {
                return None;
            }
            true
        }
        _ => return None,
    };
    if schema::tables(db).ok()? != tables {
        return None;
    }
    schema::validate_schema(db, false).ok()?;
    Some(folders)
}

/// Whether the record is of this folder, and no other record of the folder is about the same stop. A message that was edited
/// and stopped again has the turn of the attempt before it and another time.
fn folder_matches(db: &Connection, id: &str, key: &str) -> Option<bool> {
    db.query_row("SELECT EXISTS(
        SELECT 1 FROM interruptions i LEFT JOIN record_folders f USING(interruption_id)
        WHERE i.interruption_id=?1 AND coalesce(f.folder,i.home_key)=?2
        AND NOT EXISTS (SELECT 1 FROM interruptions other LEFT JOIN record_folders g USING(interruption_id)
        WHERE other.thread_id=i.thread_id AND other.turn_id=i.turn_id AND other.interruption_id<>?1
        AND other.completed_at=i.completed_at
        AND coalesce(g.folder,nullif(other.home_key,''),?2)=?2))",
        [id, key], |r| r.get(0)).ok()
}

fn as_claim(row: &Row) -> Option<ClaimRow<'_>> {
    Some(ClaimRow {
        interruption_id: text_of(row, "interruption_id")?,
        marker: text_of(row, "marker")?,
        home_key: text_of(row, "home_key")?,
        submitting: text_of(row, "state")? == "submitting",
        legacy: validate::flag(get(row, "legacy"), "legacy").ok()?,
        submitted_at: number(get(row, "submitted_at")),
    })
}

fn matches_stop(stop: app_antigravity::passed::Record, row: &Row, key: &str) -> Option<bool> {
    let ordinal = Value::from(i64::try_from(stop.step_index).ok()?);
    let found = ids::interruption_id(
        &string(&stop.conversation),
        &string(&stop.turn_id),
        &Value::Float(stop.identity_at),
        &ordinal,
        &string(key),
    )
    .ok()?;
    let pool = text_of(row, "blocked_pool")?;
    if stop.classified.category == Some(app_antigravity::errors::Category::UsageLimit)
        && (pool.is_empty()
            || stop.classified.blocked_pool == app_antigravity::errors::Pool::Unknown)
    {
        return None;
    }
    Some(
        stop.conversation == text_of(row, "thread_id")?
            && text_of(row, "turn_id")? == stop.turn_id
            && get(row, "ordinal") == &ordinal
            && text_of(row, "interruption_id")? == found
            && (pool.is_empty() || pool == stop.classified.blocked_pool.as_str()),
    )
}

// Mirror car-store's private read_settings_facts and thread_enabled. Only
// the lack of a per-thread override is an affirmative default.
fn enabled(db: &Connection, thread: &str) -> Option<bool> {
    let settings = rows(db, "SELECT * FROM settings LIMIT 2", &[]).ok()?;
    let [s] = settings.as_slice() else {
        return None;
    };
    let armed = get(s, "armed_at");
    validate::timestamp(armed, "armed_at", false).ok()?;
    let on = validate::flag(get(s, "enabled"), "enabled").ok()?;
    let observe = validate::flag(get(s, "observe_only"), "observe_only").ok()?;
    let poll = validate::integer(get(s, "poll_seconds"), "poll_seconds").ok()?;
    if validate::integer(get(s, "singleton"), "singleton").ok()? != 1
        || !(5..=3600).contains(&poll)
        || (on && number(armed)? == 0.)
    {
        return None;
    }
    let threads = rows(
        db,
        "SELECT enabled FROM threads WHERE thread_id=?",
        &[string(thread)],
    )
    .ok()?;
    let allowed = match threads.as_slice() {
        [] => true,
        [one] => validate::flag(get(one, "enabled"), "thread enabled").ok()?,
        _ => return None,
    };
    Some(on && !observe && allowed)
}

// car-store/claims/release.rs submission_consent, on the validated row.
fn submission(row: &Row) -> bool {
    matches!(get(row, "queue_id"), Value::Null)
        && matches!(get(row, "cancel_requested"), Value::Bool(false))
        && matches!(get(row, "hold"), Value::Null)
        && !matches!(
            text_of(row, "withdraw_reason"),
            Some("paused" | "observe_only")
        )
}

struct Owner(Vec<Row>);
impl Owner {
    /// The index is derived, and only this program's own store keeps it: after a way back the watcher is Python's, and its
    /// claims are not in it. So it can take a recovery's reservation away, and never has to confirm one: that this claim is
    /// the only open one of the conversation is counted in the records (`open_claims`, `no_plug_owner`).
    fn is_a_plug(&self) -> bool {
        self.0
            .iter()
            .any(|row| text_of(row, "ledger") != Some("core"))
    }

    fn owns(&self, ledger: &str, id: &str) -> bool {
        let [row] = self.0.as_slice() else {
            return false;
        };
        let generation = validate::integer(get(row, "generation"), "generation").ok();
        text_of(row, "ledger") == Some(ledger)
            && text_of(row, "owner") == Some(id)
            && generation.is_some_and(|n| if ledger == "core" { n == 0 } else { n > 0 })
    }
}

fn owner(db: &Connection, thread: &str) -> Option<Owner> {
    let kept = "SELECT count(*) FROM sqlite_master WHERE name='sqlite5_one_open_reservation'";
    if car_store::value::integer(db, kept, &[]).ok()? == 0 {
        return Some(Owner(Vec::new()));
    }
    rows(
        db,
        "SELECT ledger,owner,generation FROM sqlite5_one_open_reservation
        INDEXED BY sqlite_autoindex_sqlite5_one_open_reservation_1 WHERE thread_id=? LIMIT 2",
        &[string(thread)],
    )
    .ok()
    .map(Owner)
}

// The derived index alone cannot speak for a second, older writer.
fn open_claims(db: &Connection, thread: &str) -> Option<i64> {
    car_store::value::integer(
        db,
        "SELECT count(*) FROM interruptions WHERE thread_id=? AND
        (state IN ('submitting','queued','withdrawn_unconfirmed')
        OR (state='submission_unknown' AND queue_id IS NOT NULL))",
        &[string(thread)],
    )
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edited_message_has_a_record_of_its_own() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE interruptions(interruption_id, thread_id, turn_id, completed_at, home_key);
             CREATE TABLE record_folders(interruption_id, folder);
             INSERT INTO interruptions VALUES
               ('first', 't', 'step', 100.0, 'here'), ('again', 't', 'step', 900.0, 'here'),
               ('told', 't', 'other', 50.0, 'here'), ('twice', 't', 'other', 50.0, 'here'),
               ('away', 't', 'else', 70.0, 'there');",
        )
        .unwrap();
        let ours = |id| folder_matches(&db, id, "here").unwrap();
        assert!(ours("first") && ours("again"));
        assert!(!ours("told") && !ours("twice"), "one stop, two records");
        assert!(!ours("away"));
    }
}
