//! Windows adapter for agy. No ambient store or executable search.
mod attempt;
mod job;
mod meter;
mod process;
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
    listing,
    relay::name::HomeKind,
};
use app_contract::{
    error::{Answer, FaultKind, Found, Read, ReadFault},
    evidence::*,
    ids::*,
    traits::*,
};
pub use process::Program;
use process::plain;
use std::{
    cell::RefCell,
    fs::OpenOptions,
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use words::*;

fn no(why: &'static str) -> ReadFault {
    ReadFault::new(FaultKind::Undetermined, why)
}

pub struct Cli<'a> {
    program: &'a Program,
    clock: &'a dyn Clock,
    home: Home,
    desktop: Home,
    scope: Scope,
    version: Option<gate::Version>,
    /// Caller checks the signed-in account, reservation and consent again on every guard.
    guard: &'a dyn Fn(&Occurrence) -> bool,
    pending: RefCell<Option<send::Pending>>,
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
fn lock(home: &Home, id: &ConversationId) -> store::LockFile {
    use store::LockFile::*;
    let path = home.root().join(format!("presence/{id}.lock"));
    if !plain(&path) {
        return Unsafe;
    }
    match OpenOptions::new().read(true).share_mode(0).open(path) {
        Ok(file) if file.metadata().is_ok_and(|m| m.is_file() && m.len() == 0) => {
            There { held: Some(false) }
        }
        Err(e) if e.raw_os_error() == Some(32) => There { held: Some(true) },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Missing,
        _ => Unsafe,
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
        Ok(Self {
            program,
            clock,
            home,
            desktop,
            scope,
            version: program.version(),
            guard,
            pending: RefCell::new(None),
        })
    }
    pub fn scope(&self) -> &Scope {
        &self.scope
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
        let (db, text) = paths(&self.desktop, id);
        store::history_exists(present(&db), present(&text))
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
            match store::holder(c.id().as_str(), lock(&self.home, c.id())) {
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
                self.version.map(|v| v >= gate::MIN_VERSION),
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
            let steps_db = antigravity_io::data::steps::Conversation::open(
                &self.home,
                r.conversation.id(),
            )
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
