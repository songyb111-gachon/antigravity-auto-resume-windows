//! Windows adapter for agy. No ambient store or executable search.
mod activity;
pub use activity::inspect_activity;
mod attempt;
mod conversations;
pub use conversations::is_cli_conversation;
mod job;
mod meter;
pub use meter::inspect_limits;
pub mod models;
mod process;
mod reader;
pub use reader::{Glance, QuotaReader, STALE_SECONDS, Trouble};
mod rm;
pub mod run;
mod send;
mod usage;
use antigravity_io::{
    clock::Clock,
    data::{
        Home,
        picture::{Need, Picture},
        summaries::Summaries,
    },
    home,
    reader::{Desktop, look, words},
};
use app_antigravity::{
    cli::{self, gate, store},
    errors::Category,
    listing,
    relay::name::HomeKind,
};
use app_contract::{
    error::{Answer, FaultKind, Found, Read, ReadFault},
    evidence::*,
    ids::*,
    traits::*,
};
pub use models::{CACHE_SECONDS, ListingProblem, ModelList, ModelLister, RETRY_SECONDS};
pub use process::Program;
use process::plain;
pub use run::{RunFacts, RunWatch, StopHandle};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    fs::{self, OpenOptions},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::Arc,
};
pub use usage::{LiveQuota, USAGE_LIMIT};
use words::*;

fn no(why: &'static str) -> ReadFault {
    ReadFault::new(FaultKind::Undetermined, why)
}

/// Test-only lock-holder probe hook; production code always uses Restart Manager (`rm::is_held`).
#[doc(hidden)]
pub type TestLockProbe<'a> = dyn Fn(&Path) -> Option<bool> + 'a;

pub struct Cli<'a> {
    program: &'a Program,
    clock: &'a dyn Clock,
    home: Home,
    desktop: Home,
    scope: Scope,
    /// Run ceiling in hours (1..=12, default 1). Passed to `--print-timeout` and the follower.
    hours: u8,
    /// Caller checks the signed-in account, reservation and consent again on every guard.
    guard: &'a dyn Fn(&Occurrence) -> bool,
    /// Test-only lock-holder override (`None` always uses Restart Manager).
    inventory: Option<&'a TestLockProbe<'a>>,
    /// Reads the usage beside the looks. Without one, `Meter::usage` waits for `agy`.
    quota: Option<&'a QuotaReader<'a>>,
    pending: RefCell<Option<send::Pending>>,
    outcomes: RefCell<BTreeMap<u64, app_antigravity::cli::run::RunAnswer>>,
    runs: Arc<run::Tracker>,
}
fn db_safe(path: &Path) -> bool {
    plain(path)
        && ["-wal", "-shm", "-journal"].iter().all(|suffix| {
            let mut name = path.as_os_str().to_owned();
            name.push(suffix);
            plain(Path::new(&name))
        })
}
fn paths(home: &Home, id: &ConversationId) -> (PathBuf, PathBuf) {
    let root = home.root();
    (
        root.join(format!("conversations/{id}.db")),
        root.join(format!(
            "brain/{id}/.system_generated/logs/transcript_full.jsonl"
        )),
    )
}
/// Ask about a collision without constructing a program or a sender.
pub fn history_present(root: &Path, id: &ConversationId) -> bool {
    let db = root.join(format!("conversations/{id}.db"));
    let text = root.join(format!(
        "brain/{id}/.system_generated/logs/transcript_full.jsonl"
    ));
    store::history_exists(present(&db), present(&text))
}
fn present(path: &Path) -> store::HistoryFile {
    use store::HistoryFile::*;
    if !plain(path) {
        return Unknown;
    }
    match path.try_exists() {
        Ok(true) => There,
        Ok(false) => Missing,
        Err(_) => Unknown,
    }
}
pub(crate) fn lock_with(
    home: &Home,
    id: &ConversationId,
    inventory: Option<&TestLockProbe<'_>>,
) -> store::LockFile {
    use store::LockFile::*;
    let path = home.root().join(format!("presence/{id}.lock"));
    if !plain(&path) {
        return Unsafe;
    }
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Missing,
        Err(_) => There { held: None },
        Ok(meta) if meta.file_attributes() & 0x400 != 0 || !meta.is_file() => Unsafe,
        Ok(_) => There {
            held: match inventory {
                Some(probe) => probe(&path),
                None => rm::is_held(&path),
            },
        },
    }
}
fn summaries(home: &Home) -> Read<Summaries> {
    if !db_safe(&home.root().join("conversation_summaries.db")) {
        return Err(no("unsafe_summary"));
    }
    Summaries::open(home).map_err(told)
}
impl<'a> Cli<'a> {
    pub fn open(
        program: &'a Program,
        clock: &'a dyn Clock,
        guard: &'a dyn Fn(&Occurrence) -> bool,
    ) -> Read<Self> {
        let parent = program.profile.join(".gemini");
        let open = |name: &str| {
            let root = parent.join(name);
            if !plain(&root) {
                return Err(no("unsafe_home"));
            }
            Home::open(&root).map_err(told)
        };
        let home = open(cli::CLI_DIRECTORY)?;
        let desktop = open("antigravity")?;
        let key = home::key(HomeKind::Cli, home.root()).map_err(told)?;
        let names = app_contract::spec::IdentitySpec {
            product: PRODUCT,
            roots: &[Form::Hex(64)],
            account: None,
            receipt: None,
        };
        let scope = Scope {
            surface: SurfaceId::lit("cli"),
            root: names.root(&key).ok_or(no("bad_root"))?,
        };
        let _ = program.version();
        Ok(Self {
            program,
            clock,
            home,
            desktop,
            scope,
            hours: 1,
            guard,
            inventory: None,
            quota: None,
            pending: RefCell::new(None),
            outcomes: RefCell::new(BTreeMap::new()),
            runs: run::Tracker::new(),
        })
    }
    /// Test-only seam to replace Restart Manager when running at Low integrity in a sandbox.
    #[doc(hidden)]
    pub fn with_test_inventory(mut self, probe: &'a TestLockProbe<'a>) -> Self {
        self.inventory = Some(probe);
        self
    }
    /// Cached live quota reading kept for 300 seconds (`CliBackend.live_quota`).
    /// Passing `refresh = false` never starts `agy`; a clock that went backwards makes it old.
    pub fn live_quota(&self, longest: Option<f64>, refresh: bool) -> Option<LiveQuota> {
        let at = self.now().ok()?;
        self.program.live_quota(at, longest, refresh, USAGE_LIMIT)
    }
    pub(crate) fn lock(&self, id: &ConversationId) -> store::LockFile {
        lock_with(&self.home, id, self.inventory)
    }
    /// Take the usage from a background reader of the same `Program`. A send still asks anew.
    pub fn with_quota_reader(mut self, reader: &'a QuotaReader<'a>) -> Self {
        self.quota = Some(reader);
        self
    }
    /// Set the run ceiling in hours (1 to 12; anything else is refused).
    pub fn with_hours(mut self, hours: i64) -> Read<Self> {
        let valid = u8::try_from(hours)
            .ok()
            .filter(|h| (1..=12).contains(h))
            .ok_or(no("bad_hours"))?;
        self.hours = valid;
        Ok(self)
    }
    pub fn hours(&self) -> u8 {
        self.hours
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
    }
    pub fn has_live_run(&self) -> bool {
        self.runs.live_count() > 0
    }
    pub(crate) fn live_count(&self) -> usize {
        self.runs.live_count()
    }
    /// Read the current or most recent run's facts, ending a live run whose ceiling has passed (`CliBackend.tend`).
    pub fn tend(&self) -> Option<RunFacts> {
        self.runs.tend(self.clock.wall(), false)
    }
    /// Current or most recent run facts (`Cli::tend`).
    pub fn run(&self) -> Option<RunFacts> {
        self.tend()
    }
    /// Stop any prepared, submitting, or live run at a person's word and mark a live run `RunEnd::Interrupted`.
    pub fn stop(&self) -> Option<RunFacts> {
        self.runs.stop(self.clock.wall())
    }
    /// Thread-safe handle that invokes the same stop path while `write_once` may be in flight.
    pub fn stop_handle(&self) -> StopHandle {
        self.runs.stop_handle()
    }
    /// Read-only observer of run facts that stays readable after `Cli` is dropped.
    pub fn run_watch(&self) -> RunWatch {
        self.runs.watch()
    }
    fn now(&self) -> Read<Time> {
        Time::new(self.clock.wall()).ok_or(no("no_time"))
    }
    fn here(&self, scope: &Scope) -> Read<()> {
        if *scope != self.scope {
            return Err(no("another_home"));
        }
        summaries(&self.home).map(drop)
    }
    fn base(&self) -> Desktop<'_> {
        Desktop::new(self.scope.clone(), self.home.clone(), self.clock)
    }
    fn collision(&self, id: &ConversationId) -> bool {
        history_present(self.desktop.root(), id)
    }
    fn files(&self, id: &ConversationId) -> Read<()> {
        let (db, text) = paths(&self.home, id);
        if db_safe(&db) && plain(&text) && db.is_file() && text.is_file() {
            Ok(())
        } else {
            Err(no("incomplete_history"))
        }
    }
    fn picture(&self, c: &Conversation) -> Read<Picture> {
        self.here(c.scope())?;
        self.files(c.id())?;
        let pic = Picture::take(
            &self.home,
            &summaries(&self.home)?,
            c.id(),
            Need::Everything,
            self.clock,
        );
        let row = pic
            .summary
            .as_ref()
            .ok()
            .and_then(Option::as_ref)
            .and_then(|s| s.row.as_deref())
            .ok_or(no("no_row"))?;
        if !listing::is_shown_for_cli(row, true) {
            return Err(no("another_store"));
        }
        Ok(pic)
    }
    fn checked(&self, r: &CheckRequest) -> Read<Check> {
        let c = &r.conversation;
        let pic = self.picture(c)?;
        let mut check = self
            .base()
            .check(std::slice::from_ref(r))
            .pop()
            .ok_or(no("no_check"))??;
        check.owner = if self.collision(c.id()) {
            Answer::Known(Ownership::Elsewhere)
        } else {
            match store::holder(c.id().as_str(), self.lock(c.id())) {
                store::Holder::Session => Answer::Known(Ownership::Elsewhere),
                store::Holder::Nobody => Answer::Known(Ownership::Exact),
                _ => Answer::of(None, "lock_unknown"),
            }
        };
        if let Some((_, pool)) = send::model(&pic, &r.stop) {
            check.pool = words::pool(pool)
        }
        Ok(check)
    }
}
impl Reader for Cli<'_> {
    fn discover(&self) -> Read<Found<Instance>> {
        self.here(&self.scope)?;
        self.base().discover()
    }
    fn probe(&self, inst: &Instance, route: &RouteId) -> Read<Probe> {
        self.here(&inst.scope)?;
        let mut p = self.base().probe(inst, route)?;
        p.evidence = vec![(
            EvidenceId::lit("agy"),
            Answer::of(
                self.program.version().map(|v| v >= gate::MIN_VERSION),
                "version_unknown",
            ),
        )];
        Ok(p)
    }
    fn list(&self, scope: &Scope) -> Read<Found<Listing>> {
        self.here(scope)?;
        let mut list = self.base().list(scope)?;
        let db = summaries(&self.home)?;
        list.items.retain_mut(|item| {
            let id = item.conversation.id();
            let Ok(Some(summary)) = db.one(id) else {
                item.eligible = Answer::of(None, "no_summary");
                return true;
            };
            let Some(row) = summary.row.as_deref() else {
                item.eligible = Answer::of(None, "bad_row");
                return true;
            };
            if !listing::is_shown_for_cli(row, true) {
                return false;
            }
            if self.files(id).is_err() {
                item.eligible = Answer::of(None, "history_missing")
            } else if self.collision(id) || row.is_subagent() {
                item.eligible = Answer::Known(false)
            }
            item.label = listing::cli_labels(Some(row))
                .name
                .as_deref()
                .and_then(SafeLabel::read);
            true
        });
        Ok(list)
    }
    fn scan(&self, scope: &Scope, since: Time) -> Read<Found<Seen>> {
        self.here(scope)?;
        let now = self.now()?;
        let (rows, whole) = summaries(&self.home)?.all().map_err(told)?;
        let mut items = Vec::new();
        for s in rows {
            if s.row
                .as_deref()
                .is_some_and(|row| !listing::is_shown_for_cli(row, true) || row.is_subagent())
            {
                continue;
            }
            let c = Conversation::new(scope.clone(), s.id).ok_or(no("bad_conversation"))?;
            let look = match self.picture(&c) {
                Err(e) => Look::Unread(e),
                Ok(_) if self.collision(c.id()) => Look::Unread(no("two_histories")),
                Ok(pic) => match look(&c, &pic, since, now) {
                    // Only usage limits are taken up for `agy` (`CliSource._failure_record_for`).
                    Some(Look::Failure(f))
                        if f.category.as_str() != Category::UsageLimit.as_str() =>
                    {
                        continue;
                    }
                    Some(Look::Failure(f))
                        if send::model(&pic, &f.occurrence.anchor()).is_none() =>
                    {
                        Look::Unread(no("not_cli_limit"))
                    }
                    Some(other) => other,
                    None => continue,
                },
            };
            items.push(Seen {
                conversation: c,
                kind: Answer::Known(PERSONS),
                look,
            });
        }
        Ok(if whole {
            Found::whole(items)
        } else {
            Found::partial(items, "more_conversations")
        })
    }
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        requests.iter().map(|r| self.checked(r)).collect()
    }
    fn history(&self, r: &HistoryRequest) -> Read<History> {
        self.picture(&r.conversation)?;
        let mut history = self.base().history(r)?;
        if r.outcome_of.is_some()
            && let Answer::Known(ref mut end) = history.outcome
            && let Answer::Known(ref place) = end.position
            && let Ok(begun) = u64::try_from(place.index.get())
        {
            let steps_db =
                antigravity_io::data::steps::Conversation::open(&self.home, r.conversation.id())
                    .map_err(told)?;
            if let Some(stop_epoch) = steps_db.error_stop_for_user(begun).map_err(told)? {
                end.outcome = TurnOutcome::Failed;
                if let Some(at) = stop_epoch.and_then(Time::new) {
                    end.ended_at = Answer::Known(at);
                }
            }
        }
        Ok(history)
    }
}
