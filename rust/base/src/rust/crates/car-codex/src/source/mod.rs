//! `codex/__init__.py`, `schema.py` and `history.py`: Codex's own files, read.
//!
//! [`LocalSource`] is the reference's reader composed of its two mixins: it finds Codex's databases and refuses one
//! whose schema has moved (`SchemaMixin`), and it asks every statement this product sends to Codex - and nowhere
//! else (`HistoryMixin`). Everything is read-only - the connections are opened `mode=ro`, with `query_only` set - and
//! nothing here writes to Codex, ever.
//!
//! The statements are the reference's, word for word, so what Codex's tables answer is what they answered there; the
//! values are Python's (a column's type is its Python type: [`crate::sql::Cell`]).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use car_config::winpath;
use car_machine::domain::{ids, skips, states};
use car_machine::json::{Map, Str, Value};
use car_machine::pyval;
use car_policy::classify::{failures, guards, projects};
use car_policy::settings::os::Os;
use rusqlite::Connection;

use crate::chains::{ChainMemory, memory};
use crate::eligibility::{self, ThreadRow};
use crate::errors::{Error, Result};
use crate::labels::label;
use crate::paths::{DB_KINDS, Kind, child, name_of, newest_generation, parent_of, safe_path};
use crate::payload::{self, detect, judge, later_turn, queue_has_marker, unknown_reset};
use crate::rollout::{self, SPAN};
use crate::sql::{self, Cell, Param, Row};
use crate::values::{
    AGENT_CREATED_THREAD, COMPOSER, PROGRESS_ITEM_TYPES, epoch, json_of, normalize, row_status,
};
use crate::workspace;

mod batch;
pub(crate) use batch::stable::Views;
mod fallback;
mod look;
mod survey;
pub use batch::HistorySample;
use fallback::About;
pub use fallback::BreakHistory;
mod chain;
mod changes;
use changes::{HistoryChange, Scan};
pub(crate) mod evidence;
mod failed;
mod launch;
mod outcome;
#[cfg(test)]
pub(crate) use outcome::observed;
mod projections;
mod reader;
pub use reader::watch_reader;
mod queue;
mod turns;
mod written;

/// The one history column only a hint reads (NU12a; `paths::DB_KINDS`'s `optional`): the byte where a failed turn's event
/// ends, the reset hint's bound.
const END_OFFSET: &str = "rollout_end_byte_offset";

/// Why a conversation is not taken up: a `domain/skips.py` reason and its kind word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Why {
    pub reason: &'static str,
    pub kind: Option<String>,
}

impl Why {
    fn new(reason: &'static str, kind: Option<String>) -> Why {
        Why { reason, kind }
    }
}

/// `(its file, None)` for a conversation taken up, or `(None, why not)`.
pub type Verdict = (Option<String>, Option<Why>);

/// Two facts of Codex's home (`written`): when the newest state and history databases were last written.
pub struct Written {
    pub state_written: Option<f64>,
    pub history_written: Option<f64>,
}

fn obj(pairs: Vec<(&str, Value)>) -> Map {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert(Str::from(key), value);
    }
    map
}

fn is_uuid(text: &str) -> bool {
    ids::is_uuid(&Value::from(text))
}

fn proof(text: &str) -> bool {
    ids::is_delivery_proof(&Value::from(text))
}

/// `column IN (?,?,...)` for `chain`.
fn of(chain: &[String], column: &str) -> String {
    format!("{column} IN ({})", vec!["?"; chain.len()].join(","))
}

fn texts(list: &[String]) -> Vec<Param<'_>> {
    list.iter().map(|each| Param::Text(each)).collect()
}

/// An int value as the number it is, where it fits (an ordinal, a count).
fn whole(value: &Value) -> Option<i128> {
    match value {
        Value::Int(number) => number.to_string().parse().ok(),
        _ => None,
    }
}

/// Python's `seq[index]` for an int `index` of any sign: None where it would raise IndexError.
fn at(length: usize, index: i128) -> Option<usize> {
    let length = length as i128;
    let resolved = if index < 0 { index + length } else { index };
    (0..length).contains(&resolved).then_some(resolved as usize)
}

/// Python's `seq[start:]`.
fn from_start(length: usize, start: i128) -> usize {
    let length = length as i128;
    let resolved = if start < 0 {
        (start + length).max(0)
    } else {
        start.min(length)
    };
    resolved as usize
}

/// The number a time bound is, as a parameter: an int stays an INTEGER, a float a REAL.
fn number_param(value: &Value) -> Param<'static> {
    match value {
        Value::Int(number) => number.as_i64().map_or_else(
            || Param::Real(number.to_string().parse().unwrap_or(f64::INFINITY)),
            Param::Int,
        ),
        Value::Float(number) => Param::Real(*number),
        Value::Bool(on) => Param::Int(i64::from(*on)),
        _ => Param::Null,
    }
}

/// b2fix (beta.2 review): how many failed turns' owners [`LocalSource::passed_over_remembered`] keeps, and for how long
/// (seconds) one stands before it is looked up again.
pub const OWNERS_HELD: usize = 1024;
pub const OWNER_HELD_FOR: f64 = 600.0;

/// What `owner` answered: the conversation, why not, the index in its chain.
type Owned = (Option<String>, Option<Why>, usize);
type Observed = (Owned, HistoryChange);

/// b2fix (beta.2 review): the owners [`LocalSource::passed_over_remembered`] already looked up - one threads scan
/// (`instr(rollout_path, ?)`) and a chain each - keyed by the turn's conversation id and turn id, for this reader's life
/// (the watcher's run): at most [`OWNERS_HELD`], each for at most [`OWNER_HELD_FOR`] seconds, and only under the plug
/// sets (`widened`, `session_kinds`) they were looked up with.
#[derive(Default)]
pub struct Owners {
    scope: (BTreeSet<String>, BTreeSet<String>),
    held: std::collections::HashMap<(String, String), (f64, Observed)>,
    accepted: indexmap::IndexMap<String, String>,
    looked_up: usize,
}

impl Owners {
    fn scoped(&mut self, widened: &BTreeSet<String>, session_kinds: &BTreeSet<String>) {
        if self.scope.0 != *widened || self.scope.1 != *session_kinds {
            self.scope = (widened.clone(), session_kinds.clone());
            self.held.clear();
        }
    }

    fn get(&self, key: &(String, String), now: f64) -> Option<Observed> {
        self.held
            .get(key)
            .filter(|(at, _)| (0.0..OWNER_HELD_FOR).contains(&(now - at)))
            .map(|(_, owned)| owned.clone())
    }

    fn put(&mut self, key: (String, String), now: f64, owned: Observed) {
        self.looked_up += 1;
        // One that no longer stands answers nothing: it goes with the next look-up, not only once OWNERS_HELD of them
        // have gathered, each two or three small texts of their own.
        self.held
            .retain(|_, (at, _)| (0.0..OWNER_HELD_FOR).contains(&(now - *at)));
        self.held.insert(key, (now, owned));
        while self.held.len() > OWNERS_HELD {
            let oldest = self
                .held
                .iter()
                .min_by(|a, b| a.1.0.total_cmp(&b.1.0))
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => self.held.remove(&key),
                None => break,
            };
        }
    }
}

/// Codex's own files, read read-only.
#[derive(Clone)]
pub struct LocalSource {
    /// `_safe_path(Path(codex_home))`: the Codex home, resolved.
    pub home: String,
    os: Arc<dyn Os + Send + Sync>,
    chains: Arc<Mutex<ChainMemory>>,
    /// b2fix: what `passed_over_remembered` already looked up, this reader's own.
    owners: Arc<Mutex<Owners>>,
    /// P19 (v0.6.16-beta.3): which conversations besides a person's own `eligibility` takes up - the engine sets it
    /// from its plug each tick; empty, the standard edition's always, it is A15 as ever.
    pub widened: BTreeSet<String>,
    /// P18 (v0.6.16-beta.4): the kinds of conversation besides the app's `eligibility` takes up, set by the engine
    /// from its plug each tick; empty, the standard edition's always.
    pub session_kinds: BTreeSet<String>,
    /// NU12b: who answers where a database cannot be read. None for everybody but the watcher.
    documented: Option<Arc<dyn crate::documented::Tables>>,
    fallback: Option<Arc<fallback::Memory>>,
    quiet: Arc<Mutex<projections::Quiet>>,
    launch: launch::History,
    #[cfg(any(test, feature = "soak-probe"))]
    clock: Option<Arc<dyn Fn() -> f64 + Send + Sync>>,
    #[cfg(feature = "soak-probe")]
    lag_ms: Option<u64>,
}

impl LocalSource {
    /// `LocalSource(codex_home, chains=None)`. `chains` is the watcher's file of split ids, or this process's own.
    pub fn new(
        os: Arc<dyn Os + Send + Sync>,
        codex_home: &str,
        chains: Option<Arc<Mutex<ChainMemory>>>,
    ) -> Result<LocalSource> {
        let home = safe_path(os.as_ref(), codex_home)?;
        Ok(LocalSource {
            home,
            os,
            chains: chains.unwrap_or_else(|| memory(None, true)),
            owners: Arc::default(),
            widened: BTreeSet::new(),
            session_kinds: BTreeSet::new(),
            documented: None,
            fallback: None,
            quiet: Arc::default(),
            launch: Default::default(),
            #[cfg(any(test, feature = "soak-probe"))]
            clock: None,
            #[cfg(feature = "soak-probe")]
            lag_ms: None,
        })
    }

    /// This reader with a second way for the databases of its own home alone.
    pub fn with_documented(
        mut self,
        by: Option<Arc<dyn crate::documented::Tables>>,
    ) -> LocalSource {
        self.fallback = by.as_ref().map(|_| Arc::default());
        self.documented = by;
        self
    }

    fn os(&self) -> &dyn Os {
        self.os.as_ref()
    }

    /// `elsewhere(codex_home)`: a reader of another Codex home, made as this one is (v0.6.15-beta): for the labels of
    /// that home's records, where the control layer, which builds no reader of its own, is handed this one.
    pub fn elsewhere(&self, codex_home: &str) -> Result<LocalSource> {
        let mut other = LocalSource::new(
            Arc::clone(&self.os),
            codex_home,
            Some(Arc::clone(&self.chains)),
        )?;
        // `type(self)(codex_home, chains=self.chains)`: a fresh reader, its own plug sets empty.
        other.widened = BTreeSet::new();
        other.session_kinds = BTreeSet::new();
        Ok(other)
    }

    // ------------------------------------------------------------------------------------------------ schema.py
    fn chain_get(&self, thread_id: &str) -> Result<Vec<String>> {
        let mut held = self
            .chains
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        Ok(held.get(self.os(), &self.home, thread_id)?)
    }

    fn chain_arrange(&self, thread_id: &str, chain: &[String]) -> Result<Vec<String>> {
        let mut held = self
            .chains
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        held.arrange(self.os(), &self.home, thread_id, chain)
    }

    fn schema_ok(connection: &Connection, kind: &Kind) -> rusqlite::Result<bool> {
        for (table, required) in kind.tables {
            if !table.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                || !table.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                return Ok(false);
            }
            let found = sql::columns(connection, table)?;
            if !required
                .iter()
                .all(|column| found.iter().any(|each| each == column))
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// `resolve(kind)`: the newest generation, only if its current schema is supported (the file's name).
    ///
    /// Older files can survive a Codex migration. They are not a fallback: their history and queue can be stale.
    /// Discover on every read so a running watcher never stays attached to the pre-migration database.
    pub fn resolve(&self, kind: &str) -> Result<String> {
        let index = DB_KINDS
            .iter()
            .position(|k| k.name == kind)
            .ok_or(Error::Python("KeyError"))?;
        let reset = |_: &Error| self.reset_break(index);
        if let Some(path) = self.discover(kind).inspect_err(reset)? {
            if self
                .check_file(&path, &DB_KINDS[index], sql::BUSY_TIMEOUT)
                .inspect_err(reset)?
                .is_some()
            {
                self.reset_break(index);
                return Ok(name_of(&path));
            }
            Err(Self::unsupported(kind))
        } else {
            let error = self.missing(kind);
            if error.is_history_not_yet() {
                self.reset_break(index);
            }
            Err(error)
        }
    }

    /// `_history_not_made()` (v0.6.26 final): whether a home with no history database is one Codex has not made it in
    /// yet - its newest state database read, and holding no conversation (`HistoryNotYet`). Anything that cannot be
    /// read is no: the refusal as it always was.
    fn history_not_made(&self) -> bool {
        self.no_conversation().unwrap_or(false)
    }

    /// `_no_conversation()` (`history.py`, v0.6.26 final): whether the newest state database holds no conversation - a
    /// row's being only, never a column of one.
    fn no_conversation(&self) -> Result<bool> {
        self.with_db("state", About::DatabaseOnly, |connection| {
            Ok(sql::query(connection, "SELECT 1 FROM threads LIMIT 1", &[])?.is_empty())
        })
    }

    /// Keep the origin attached to this exact read, even if the next open is already healthy.
    fn with_origin<T>(
        &self,
        kind: &str,
        about: About<'_>,
        body: impl FnOnce(&Connection, bool) -> Result<T>,
    ) -> Result<T> {
        self.with_observed(kind, about, |db, observed| body(db, observed.is_some()))
    }

    /// The same, with the walk that belongs to a documented answer. The last look before a launch asks its own answer.
    fn with_observed<T>(
        &self,
        kind: &str,
        about: About<'_>,
        body: impl FnOnce(&Connection, Option<&look::Observed>) -> Result<T>,
    ) -> Result<T> {
        if kind == "history"
            && self.fallback.is_some()
            && let Some(history) = self.launch.current()?
        {
            return history.read(about, body);
        }
        batch::ReadBatch::once(self).read_within(sql::BUSY_TIMEOUT, kind, None, about, body)
    }

    /// `_db(kind)`: a read-only connection to the newest generation of one of `DB_KINDS`, for the length of `body`.
    /// A failed read of Codex's files is the one refusal (`SourceError`), never what Codex's files said.
    fn with_db<T>(
        &self,
        kind: &str,
        about: About<'_>,
        body: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        batch::ReadBatch::once(self).read(kind, about, body)
    }
}

/// `sorted(placed, key=lambda row: row["rollout_ordinal"])`: numbers sort, a list holding any other pair of values does
/// not (the class Python raises). F5 (AUDIT-v0628): a turn with no ordinal (a NULL) comes last, in the order it was read -
/// v0.6.26's `sorted` raised a TypeError over one among two or more, out of `later_turns`.
fn sort_by_ordinal(placed: &mut [Map]) -> Result<()> {
    let mut failure: Option<&'static str> = None;
    car_machine::pyval::sort_by(placed, &mut |a, b| {
        let (x, y) = (
            a.get("rollout_ordinal").unwrap_or(&car_machine::json::NULL),
            b.get("rollout_ordinal").unwrap_or(&car_machine::json::NULL),
        );
        match (x, y) {
            (Value::Null, Value::Null) => return std::cmp::Ordering::Equal,
            (Value::Null, _) => return std::cmp::Ordering::Greater,
            (_, Value::Null) => return std::cmp::Ordering::Less,
            _ => {}
        }
        match pyval::order(x, y) {
            Ok(Some(order)) => order,
            Ok(None) => std::cmp::Ordering::Equal,
            Err(class) => {
                failure = Some(class);
                std::cmp::Ordering::Equal
            }
        }
    });
    match failure {
        Some(class) => Err(Error::Python(class)),
        None => Ok(()),
    }
}

fn skips_unknown() -> &'static str {
    car_machine::vocab_gen::domain_skips::UNKNOWN_CONVERSATION
}

fn skips_other_kind() -> &'static str {
    car_machine::vocab_gen::domain_skips::OTHER_KIND
}

fn skips_continued() -> &'static str {
    car_machine::vocab_gen::domain_skips::CONTINUED_ELSEWHERE
}

fn skips_newer() -> &'static str {
    car_machine::vocab_gen::domain_skips::NEWER_TURN
}

fn skips_before() -> &'static str {
    car_machine::vocab_gen::domain_skips::BEFORE_WINDOW
}

fn skips_not_recovered() -> &'static str {
    car_machine::vocab_gen::domain_skips::NOT_RECOVERED
}

/// Whether a kind of Codex's database exists in `DB_KINDS` (the three).
pub fn kinds() -> impl Iterator<Item = &'static str> {
    DB_KINDS.iter().map(|each| each.name)
}

#[cfg(test)]
mod fixa_tests {
    use super::*;

    fn turn(name: &str, ordinal: Value) -> Map {
        let mut row = Map::new();
        row.insert(Str::lit("turn_id"), Value::from(name));
        row.insert(Str::lit("rollout_ordinal"), ordinal);
        row
    }

    fn names(rows: &[Map]) -> Vec<String> {
        rows.iter()
            .map(|row| match row.get("turn_id") {
                Some(Value::Str(text)) => text.as_str().unwrap_or_default().to_owned(),
                other => panic!("no id: {other:?}"),
            })
            .collect()
    }

    /// F5 (AUDIT-v0628): a turn with no ordinal among two or more comes last, in the order read.
    #[test]
    fn a_turn_with_no_ordinal_comes_last() {
        let mut rows = vec![
            turn("none-1", Value::Null),
            turn("nine", Value::from(9i64)),
            turn("seven", Value::from(7i64)),
            turn("none-2", Value::Null),
        ];
        sort_by_ordinal(&mut rows).expect("a sorted list, not an exception");
        assert_eq!(names(&rows), ["seven", "nine", "none-1", "none-2"]);
    }

    /// A list holding any other pair that cannot be compared still raises the class Python raises.
    #[test]
    fn values_that_cannot_be_compared_still_raise() {
        let mut rows = vec![
            turn("text", Value::from("5")),
            turn("number", Value::from(7i64)),
        ];
        assert_eq!(sort_by_ordinal(&mut rows), Err(Error::Python("TypeError")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_owner_that_no_longer_stands_is_not_kept() {
        let mut owners = Owners::default();
        let observed = |number| ((None, None, number), HistoryChange::None);
        let key = |number: usize| (format!("thread-{number}"), format!("turn-{number}"));
        // One failed turn every five minutes: two stand at a time, and a day leaves no more behind.
        for number in 0..288 {
            let now = number as f64 * 300.0;
            owners.put(key(number), now, observed(number));
            assert!(owners.held.len() <= 2, "{} are kept", owners.held.len());
            assert_eq!(owners.get(&key(number), now), Some(observed(number)));
            if number > 1 {
                assert_eq!(
                    owners.get(&key(number - 1), now).map(|(one, _)| one.2),
                    Some(number - 1)
                );
                assert_eq!(owners.get(&key(number - 2), now), None);
            }
        }
        // Within their time OWNERS_HELD of them stand, the oldest let go first.
        for number in 0..OWNERS_HELD + 5 {
            owners.put(key(number), 1e6 + number as f64 * 0.001, observed(number));
        }
        assert_eq!(owners.held.len(), OWNERS_HELD);
        assert_eq!(owners.get(&key(4), 1e6 + 2.0), None);
        assert!(owners.get(&key(5), 1e6 + 2.0).is_some());
    }

    #[test]
    fn the_last_turns_taken_are_kept_for_so_many_conversations() {
        let home = std::env::temp_dir();
        let source = LocalSource::new(
            Arc::new(crate::system::PolicyOs),
            home.to_str().unwrap(),
            None,
        )
        .unwrap();
        let name = |number: usize| format!("thread-{number}");
        for number in 0..OWNERS_HELD + 5 {
            source.accepted(&name(number), "turn");
            // A conversation that takes another turn is kept once, as the newest.
            source.accepted(&name(0), &format!("turn-{number}"));
        }
        let owners = source.owners.lock().unwrap();
        assert_eq!(owners.accepted.len(), OWNERS_HELD);
        assert!(owners.accepted.contains_key(&name(0)));
        assert!(!owners.accepted.contains_key(&name(5)));
        assert!(owners.accepted.contains_key(&name(6)));
    }
}
