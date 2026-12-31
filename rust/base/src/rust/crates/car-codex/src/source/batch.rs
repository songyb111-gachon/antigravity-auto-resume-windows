//! A checked handle belongs to a read, never to the watcher or the source.
use super::*;
use car_platform::files::file_identity;
use std::time::Duration;
mod history;
pub(super) mod stable;
pub use history::HistorySample;

pub(super) struct Checked {
    name: String,
    path: String,
    db: Connection,
    version: Option<((u32, u64), i64, i64)>,
}

pub(super) enum Opened {
    File(Checked),
    Documented(look::Snapshot),
}

enum Refusal {
    Missing,
    Schema,
    Unreadable(Error),
    NotYet,
}
impl Refusal {
    fn error(self, kind: &str) -> Error {
        match self {
            Self::Unreadable(error) => error,
            Self::NotYet => Error::history_not_yet(),
            Self::Missing | Self::Schema => LocalSource::unsupported(kind),
        }
    }
}

impl LocalSource {
    pub(super) fn open_for_read(
        &self,
        index: usize,
        wait: Duration,
        selected: Option<&str>,
        about: About<'_>,
    ) -> Result<Opened> {
        let kind = DB_KINDS[index].name;
        match self.open_checked(kind, wait, selected) {
            Ok(file) => Ok(Opened::File(file)),
            Err(why) => {
                if matches!(why, Refusal::Missing | Refusal::Schema) {
                    if let Some(db) =
                        self.alternative(index, about, matches!(why, Refusal::Missing))
                    {
                        return db.map(Opened::Documented);
                    }
                } else {
                    self.reset_break(index);
                }
                Err(why.error(kind))
            }
        }
    }
    pub(super) fn discover(&self, kind: &str) -> Result<Option<String>> {
        newest_generation(self.os(), &self.home, kind).map_err(|_| Error::unavailable())
    }

    pub(super) fn unsupported(kind: &str) -> Error {
        Error::source(&format!(
            "No Codex {kind} database with the required schema"
        ))
    }

    fn open_checked(
        &self,
        kind: &str,
        wait: Duration,
        selected: Option<&str>,
    ) -> std::result::Result<Checked, Refusal> {
        let spec =
            crate::paths::kind(kind).ok_or(Refusal::Unreadable(Error::Python("KeyError")))?;
        // A prefetch already chose its generation. Check that very file's
        // schema here and still rediscover it after fetching the rows.
        let discovered;
        let file = match selected {
            Some(path) => path,
            None => {
                discovered = self
                    .discover(kind)
                    .map_err(Refusal::Unreadable)?
                    .ok_or_else(|| {
                        if kind == "history" {
                            match self.no_conversation() {
                                Ok(true) => Refusal::NotYet,
                                Err(_) => Refusal::Unreadable(Self::unsupported(kind)),
                                Ok(false) => Refusal::Missing,
                            }
                        } else {
                            Refusal::Missing
                        }
                    })?;
                &discovered
            }
        };
        let checked = self
            .check_file(file, spec, wait)
            .map_err(Refusal::Unreadable)?
            .ok_or(Refusal::Schema)?;
        if !winpath::same_path(&parent_of(&checked.path), &self.home) {
            return Err(Refusal::Unreadable(Error::source(
                "Codex database path is outside configured home",
            )));
        }
        Ok(checked)
    }

    pub(super) fn missing(&self, kind: &str) -> Error {
        if kind == "history" && self.history_not_made() {
            Error::history_not_yet()
        } else {
            Self::unsupported(kind)
        }
    }

    pub(super) fn check_file(
        &self,
        file: &str,
        spec: &Kind,
        wait: Duration,
    ) -> Result<Option<Checked>> {
        let unsupported = || Self::unsupported(spec.name);
        let path = safe_path(self.os(), file).map_err(|_| unsupported())?;
        #[cfg(test)]
        stable::opened();
        #[cfg(test)]
        switch_tests::OPENS.with(|n| n.set(n.get() + 1));
        let db = sql::connect(Path::new(&path)).map_err(|_| unsupported())?;
        db.busy_timeout(wait).map_err(|_| unsupported())?;
        if !Self::schema_ok(&db, spec).map_err(|_| unsupported())? {
            return Ok(None);
        }
        Ok(Some(Checked {
            name: name_of(file),
            path,
            db,
            version: None,
        }))
    }
}

impl Checked {
    pub(super) fn into_connection(self) -> Connection {
        self.db
    }

    fn version(&self) -> Option<((u32, u64), i64, i64)> {
        let read = |sql: &str| {
            self.db
                .prepare_cached(sql)
                .ok()?
                .query_row([], |r| r.get(0))
                .ok()
        };
        Some((
            file_identity(Path::new(&self.path))?,
            read("PRAGMA data_version")?,
            read("PRAGMA schema_version")?,
        ))
    }

    fn current(&self, source: &LocalSource, kind: &str) -> bool {
        let Some(version) = self.version else {
            return false;
        };
        let Some(file) = newest_generation(source.os(), &source.home, kind)
            .ok()
            .flatten()
        else {
            return false;
        };
        name_of(&file) == self.name
            && safe_path(source.os(), &file).as_ref() == Ok(&self.path)
            && self.version() == Some(version)
    }
}

pub(super) struct ReadBatch<'a> {
    source: &'a LocalSource,
    reuse: bool,
    slots: [Option<Checked>; 3],
}

impl<'a> ReadBatch<'a> {
    pub(super) fn new(source: &'a LocalSource) -> Self {
        Self {
            source,
            reuse: true,
            slots: [None, None, None],
        }
    }

    pub(super) fn once(source: &'a LocalSource) -> Self {
        Self {
            reuse: false,
            ..Self::new(source)
        }
    }

    /// Let go of these databases, before a wait for a lock on another: Windows refuses to replace a file SQLite has open.
    pub(super) fn release(&mut self, kinds: &[&str]) {
        for (spec, slot) in DB_KINDS.iter().zip(&mut self.slots) {
            if kinds.contains(&spec.name) {
                *slot = None;
            }
        }
    }

    pub(super) fn read<T>(
        &mut self,
        kind: &str,
        about: About<'_>,
        body: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        self.read_within(sql::BUSY_TIMEOUT, kind, None, about, |db, _| body(db))
    }

    /// `read`, waiting no longer than `wait` for a lock of Codex's.
    pub(super) fn read_within<T>(
        &mut self,
        wait: Duration,
        kind: &str,
        selected: Option<&str>,
        about: About<'_>,
        body: impl FnOnce(&Connection, Option<&look::Observed>) -> Result<T>,
    ) -> Result<T> {
        let index = DB_KINDS
            .iter()
            .position(|spec| spec.name == kind)
            .ok_or(Error::Python("KeyError"))?;
        let slot = &mut self.slots[index];
        let checked = match slot.take().filter(|old| old.current(self.source, kind)) {
            Some(held) => {
                let _ = held.db.busy_timeout(wait);
                held
            }
            None => {
                let mut fresh = match self.source.open_for_read(index, wait, selected, about)? {
                    Opened::File(file) => file,
                    Opened::Documented(snapshot) => {
                        // Never cache the answer against the broken file's stamp.
                        let db = snapshot.try_lock().map_err(|_| Error::unavailable())?;
                        return Self::answer(body(&db.db, Some(&db)));
                    }
                };
                if self.reuse {
                    fresh.version = fresh.version();
                }
                fresh
            }
        };
        self.source.reset_break(index);
        let answer = body(&checked.db, None);
        if self.reuse && answer.is_ok() {
            // Whether it still serves is asked without waiting: the read that opens it again does the waiting.
            let _ = checked.db.busy_timeout(Duration::ZERO);
            *slot = Some(checked);
        }
        Self::answer(answer)
    }

    fn answer<T>(answer: Result<T>) -> Result<T> {
        match answer {
            Err(Error::Sqlite | Error::Os | Error::Python("ValueError")) => {
                Err(Error::unavailable())
            }
            other => other,
        }
    }
}

// Windows SQLite connections deny replacement. Only detached rows can survive an
// iterator yield. For a rollback database the header contains both the change
// counter and schema cookie. Never extrapolate that counter to WAL or a journal.
// No lock is taken: one over the file covers SQLite's own lock bytes, and a writer
// of Codex's that does not wait would be refused. A write under way leaves a journal,
// or moves the header by the time it is committed; until then the rows still stand.
#[derive(PartialEq)]
struct Stamp {
    path: String,
    id: (u32, u64),
    version: Version,
}

#[derive(PartialEq)]
enum Version {
    Rollback {
        modified: std::time::SystemTime,
        length: u64,
        header: [u8; 100],
    },
    Wal {
        log: (u32, u64),
        index: (u32, u64),
        header: [u32; 12],
    },
}

impl Stamp {
    fn readable(&self) -> bool {
        let probe = || -> rusqlite::Result<i64> {
            let db = sql::connect(Path::new(&self.path))?;
            db.busy_timeout(Duration::ZERO)?;
            db.query_row("PRAGMA schema_version", [], |row| row.get(0))
        };
        probe().is_ok()
    }

    fn read(source: &LocalSource, kind: &str) -> Option<Self> {
        let file = newest_generation(source.os(), &source.home, kind).ok()??;
        Self::at(source, &file)
    }

    fn at(source: &LocalSource, file: &str) -> Option<Self> {
        use std::io::Read;
        let path = safe_path(source.os(), file).ok()?;
        if !winpath::same_path(&parent_of(&path), &source.home) || !winpath::same_path(file, &path)
        {
            return None;
        }
        let id = file_identity(Path::new(&path))?;
        let mut db = std::fs::File::open(&path).ok()?;
        let mut header = [0; 100];
        db.read_exact(&mut header).ok()?;
        let version = match header[18..20] {
            [1, 1] if header[24..28] == header[92..96] => {
                for suffix in ["-journal", "-wal"] {
                    if Path::new(&format!("{path}{suffix}")).try_exists().ok()? {
                        return None;
                    }
                }
                let meta = db.metadata().ok()?;
                Version::Rollback {
                    modified: meta.modified().ok()?,
                    length: meta.len(),
                    header,
                }
            }
            [2, 2] if &header[..16] == b"SQLite format 3\0" => {
                if car_platform::files::regular_identity(Path::new(&path))? != id {
                    return None;
                }
                Version::wal(&path)?
            }
            _ => return None,
        };
        if file_identity(Path::new(&path))? != id {
            return None;
        }
        Some(Self { path, id, version })
    }
}

impl Version {
    // SQLite's walIndexTryHdr compares the entire native-order WalIndexHdr,
    // including mxFrame, iChange and the salts. The checkpoint fields starting
    // at byte 96, the main file's mtime and uncommitted frames are not commits.
    fn wal(path: &str) -> Option<Self> {
        use car_platform::files::{mapped_header, regular_identity};
        let wal = format!("{path}-wal");
        let shm = format!("{path}-shm");
        let log = regular_identity(Path::new(&wal))?;
        let (index, [header, other]) = mapped_header(Path::new(&shm))?;
        if header != other
            || header[0] != 3_007_000
            || header[3] & 255 != 1
            || (header[3] >> 8) & 255 > 1
        {
            return None;
        }
        // Spilled frames past mxFrame do not matter. A log too short to
        // contain even the last published frame cannot prove a snapshot.
        let frames = u64::from(header[4]);
        if frames != 0 {
            let page = match header[3] >> 16 {
                1 => 65_536,
                n if n >= 512 && n.is_power_of_two() => u64::from(n),
                _ => return None,
            };
            if std::fs::metadata(&wal).ok()?.len() < 32 + frames * (24 + page) {
                return None;
            }
        }
        // walChecksumBytes(nativeCksum=1), up to (but excluding) aCksum.
        let (mut a, mut b) = (0u32, 0u32);
        for pair in header[..10].as_chunks::<2>().0 {
            a = a.wrapping_add(pair[0]).wrapping_add(b);
            b = b.wrapping_add(pair[1]).wrapping_add(a);
        }
        if header[10..] != [a, b]
            || regular_identity(Path::new(&shm))? != index
            || regular_identity(Path::new(&wal))? != log
            || std::fs::symlink_metadata(format!("{path}-journal"))
                .err()?
                .kind()
                != std::io::ErrorKind::NotFound
        {
            return None;
        }
        Some(Self::Wal { log, index, header })
    }
}

pub(super) fn projection_table(db: &Connection) -> Result<bool> {
    let sql =
        "SELECT 1 FROM sqlite_master WHERE type='table' AND name='thread_history_projection_state'";
    Ok(sql::first(db, sql, &[])?.is_some()
        && sql::projection_columns(&sql::columns(db, "thread_history_projection_state")?))
}

pub(super) const CHUNK: usize = 64;

/// A position in VALUES preserves duplicate inputs, collations and SQLite affinity.
/// A query failure never poisons the next observation.
#[derive(Default)]
pub(super) struct Rows {
    stamp: Option<Stamp>,
    rows: std::collections::HashMap<String, Vec<Row>>,
    table: bool,
}

/// The same generation and first-on-tie rules as newest_generation, for
/// the two adjacent checks after eligibility. Never retain a listing.
fn newest_pair(source: &LocalSource) -> Option<[String; 2]> {
    newest_pair_within(source, usize::MAX)
}

fn newest_pair_within(source: &LocalSource, limit: usize) -> Option<[String; 2]> {
    let [history, state] = newest_files(source, limit)?;
    Some([history?, state?])
}

fn newest_files(source: &LocalSource, limit: usize) -> Option<[Option<String>; 2]> {
    use crate::paths::{generation, kind};
    let kinds = [kind("history")?, kind("state")?];
    let mut best: [Option<(String, String)>; 2] = [None, None];
    for (i, entry) in std::fs::read_dir(&source.home).ok()?.enumerate() {
        if i == limit {
            return None;
        }
        let name = entry.ok()?.file_name();
        let name = name.to_string_lossy();
        for (slot, spec) in best.iter_mut().zip(kinds) {
            let Some(number) = generation(&name, spec) else {
                continue;
            };
            let full = child(&source.home, &name);
            if Path::new(&full).is_file()
                && !source.os().is_symlink(Path::new(&full))
                && slot
                    .as_ref()
                    .is_none_or(|(old, _)| (number.len(), &number) > (old.len(), old))
            {
                *slot = Some((number, full));
            }
        }
    }
    Some(best.map(|entry| entry.map(|(_, path)| path)))
}

impl Rows {
    /// Only two detached hits can share this listing. Check history first,
    /// then the state path, just as for separate reads. A miss goes through
    /// the ordinary read and rechecks state *after* any SQL or wait.
    pub(super) fn cached_offsets(
        &mut self,
        source: &LocalSource,
        id: &str,
        state: &Self,
    ) -> Option<(Vec<Row>, bool)> {
        if !self.table || self.rows.get(id)?.len() > 1 {
            return None;
        }
        let (history, threads) = (self.stamp.as_ref()?, state.stamp.as_ref()?);
        let [history_file, state_file] = newest_pair(source)?;
        if Stamp::at(source, &history_file).as_ref() != Some(history) {
            self.clear();
            return None;
        }
        let current = Stamp::at(source, &state_file).as_ref() == Some(threads);
        Some((self.rows.remove(id)?, current))
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(super) fn current(&self, source: &LocalSource, kind: &str) -> bool {
        self.stamp.is_some() && Stamp::read(source, kind) == self.stamp
    }

    pub(super) fn get(
        &mut self,
        batch: &mut ReadBatch<'_>,
        kind: &str,
        ids: &[String],
        select: &str,
    ) -> Option<(bool, Vec<Row>)> {
        let id = ids.first()?;
        if self.rows.contains_key(id) && self.current(batch.source, kind) {
            return Some((self.table, self.rows.remove(id)?));
        }
        self.clear();
        let before = Stamp::read(batch.source, kind);
        // With no detached proof, fetch just this observation.
        let count = if before.is_some() { CHUNK } else { 1 };
        let mut keys = Vec::new();
        for key in ids.iter().take(count).filter(|k| is_uuid(k)) {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        let values = (0..keys.len())
            .map(|i| format!("({i},?)"))
            .collect::<Vec<_>>()
            .join(",");
        let statement = format!("WITH wanted(pos,key) AS (VALUES {values}) {select}");
        // The single read that follows a refusal waits for the lock: waiting here too would double it.
        let (table, found) = batch
            .read_within(
                Duration::ZERO,
                kind,
                before.as_ref().map(|s| s.path.as_str()),
                // Speculative reads only fill the file cache. A miss retries one scoped read.
                About::DatabaseOnly,
                |db, _| {
                    if kind == "history" && !projection_table(db)? {
                        return Ok((false, Vec::new()));
                    }
                    Ok((true, sql::query(db, &statement, &texts(&keys))?))
                },
            )
            .ok()?;
        if before.is_some() && before != Stamp::read(batch.source, kind) {
            // Reacquire even the first input if discovery changed during the fetch.
            return None;
        }
        self.table = table;
        for key in &keys {
            self.rows.insert(key.clone(), Vec::new());
        }
        for row in found {
            let Cell::Int(pos) = row.get("pos") else {
                return None;
            };
            self.rows.get_mut(keys.get(*pos as usize)?)?.push(row);
        }
        self.stamp = before;
        Some((table, self.rows.remove(id)?))
    }
}

/// Only this listing's state rows. Neither the plug's verdict nor the rollout
/// identity is stored here. Invalid history ids never initiate a state read.
pub(super) struct Candidates {
    ids: Vec<String>,
    matches: Rows,
}

impl Candidates {
    pub(super) fn new(history: &[Row]) -> Self {
        Self {
            ids: history
                .iter()
                .map(|row| row.get("thread_id").text().unwrap_or_default().to_owned())
                .collect(),
            matches: Rows::default(),
        }
    }

    pub(super) fn owner(
        &mut self,
        source: &LocalSource,
        at: usize,
        turn: Option<&str>,
    ) -> Result<Owned> {
        self.inspect(source, at, turn, None)
    }

    pub(super) fn inspect(
        &mut self,
        source: &LocalSource,
        at: usize,
        turn: Option<&str>,
        change: Option<&mut HistoryChange>,
    ) -> Result<Owned> {
        let id = &self.ids[at];
        if !is_uuid(id) {
            return source.owner(None, turn);
        }
        // BEGIN EXCLUSIVE can precede a journal. Check readability before the stamp. Only the scalar fallback waits.
        if self.matches.rows.contains_key(id)
            && let Some(stamp) = &self.matches.stamp
            && !stamp.readable()
        {
            self.matches.clear();
            return source.inspect_owner(Some(id), turn, change);
        }
        let Some((_, rows)) = self.matches.get(
            &mut ReadBatch::once(source),
            "state",
            &self.ids[at..],
            "SELECT t.id,t.rollout_path,t.source,t.thread_source,t.archived,t.history_mode,w.pos
             FROM wanted w JOIN threads t ON t.id=w.key OR instr(t.rollout_path,w.key)>0",
        ) else {
            return source.inspect_owner(Some(id), turn, change);
        };
        if let [row] = rows.as_slice()
            && row.at(0).text() == Some(id)
        {
            let verdict = source.inspect_row(id, turn, row, change)?;
            if projections::split(id, verdict.0.as_deref()) {
                self.matches.clear();
            }
            return source.place_owner(id, id, turn, verdict);
        }
        // Distinct owners, collisions, named_after, extension and latest turn:
        // execute the scalar algorithm once, in history order.
        self.matches.clear();
        source.owner_from(id, turn, &rows, change)
    }
}

#[cfg(test)]
mod wal_tests;

#[cfg(test)]
mod switch_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exclusive_lock_before_the_first_write_waits_like_owner() {
        let home = std::env::temp_dir().join(format!("car-owner-lock-{}", std::process::id()));
        std::fs::create_dir(&home).unwrap();
        let source = LocalSource::new(
            Arc::new(crate::system::PolicyOs),
            home.to_str().unwrap(),
            None,
        )
        .unwrap();
        let path = home.join("state_5.sqlite");
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE threads(id TEXT PRIMARY KEY,rollout_path,source,thread_source,archived,history_mode)").unwrap();
        let a = "0a1b2c3d-0001-7000-8000-00000000000a";
        let b = "0a1b2c3d-0001-7000-8000-00000000000b";
        for id in [a, b] {
            db.execute(
                "INSERT INTO threads VALUES(?,NULL,'vscode','user',0,'paginated')",
                [id],
            )
            .unwrap();
        }
        let history =
            sql::query(&db, "SELECT id AS thread_id FROM threads ORDER BY id", &[]).unwrap();
        for scalar in [true, false] {
            db.execute("UPDATE threads SET archived=0", []).unwrap();
            let mut candidates = Candidates::new(&history);
            if scalar {
                source.owner(Some(a), None).unwrap();
            } else {
                candidates.owner(&source, 0, None).unwrap();
                assert!(candidates.matches.rows.contains_key(b));
            }
            let writer = Connection::open(&path).unwrap();
            writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
            assert!(!home.join("state_5.sqlite-journal").exists());
            let release = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                writer
                    .execute_batch("UPDATE threads SET archived=1; COMMIT")
                    .unwrap();
            });
            let answer = if scalar {
                source.owner(Some(b), None)
            } else {
                candidates.owner(&source, 1, None)
            };
            release.join().unwrap();
            assert_eq!(
                answer.unwrap().1.unwrap().kind.as_deref(),
                Some("archived"),
                "scalar={scalar}"
            );
        }
        drop(db);
        std::fs::remove_dir_all(home).unwrap();
    }
}
