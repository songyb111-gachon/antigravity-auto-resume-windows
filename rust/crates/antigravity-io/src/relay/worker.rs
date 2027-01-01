//! The relay's end of one send, done with files (`run_relay.Relay`). `app_antigravity::relay::worker` says which value lets
//! which step be done; here each is done once and told on.
use super::child::{self, Launcher};
use super::{Folders, HEARTBEAT, LOG, MAX_NAMES, NOBODY, Step, Told};
use crate::clock::Clock;
use crate::files::{self, Fault, Sharing};
use app_antigravity::relay::{
    BEAT_INTERVAL, MAX_RECORD, Outcome, Refusal,
    document::{Identity, RecordClaim, Request, beat_document, may_beat},
    name::{self, FileKind, Folder, document_file, file_kind, taken_file},
    worker::{ChildEnd, Evidence, Host, Launch, Place, Ready, Taken, may_take},
};
use std::fs;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Starting is inside consent. Only the wait can escape it.
pub type Wait = Box<dyn FnOnce(&dyn Clock) -> ChildEnd>;

/// How often the relay looks into the drop (`relay.POLL_INTERVAL`).
const LOOK: Duration = Duration::from_millis(100);
/// How often old files are removed (`CLEANUP_INTERVAL`).
const CLEAN_EVERY: Duration = Duration::from_secs(30);
/// How long a file that never got its name is left alone. Writing one takes no second.
const UNFINISHED_KEPT: f64 = 60.0 * 60.0;

/// A file nobody finished writing, of this version or of the published one (`relay.atomic_json`: `tmp`, eight of
/// Python's letters for a temporary name, `.part`).
fn is_unfinished(name: &str) -> bool {
    let of_python = |name: &str| {
        let letters = name.strip_prefix("tmp")?.strip_suffix(".part")?.as_bytes();
        let known = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_';
        Some(letters.len() == 8 && letters.iter().all(known))
    };
    files::is_unfinished(name) || of_python(name) == Some(true)
}

/// Where the conversation stands, asked for each of the two checks.
#[derive(Clone, Debug, Default)]
pub struct Standing {
    /// The key of the desktop folder this relay serves (`crate::home::key`).
    pub home_key: Option<String>,
    /// Whether the conversation is fully idle now (`crate::reader`).
    pub idle: Option<bool>,
}
/// What a request asks for, in a copy of its own: the part uses the request itself up on the way to the child.
#[derive(Clone, Debug)]
pub struct Asked {
    pub conversation: String,
    pub text: String,
    pub model: Option<String>,
    pub created_at: f64,
    /// The reservation of a message of the edition's own, where it is one.
    pub record_claim: Option<RecordClaim>,
}
impl Asked {
    fn of(request: &Request) -> Self {
        Self {
            conversation: request.conversation().to_owned(),
            text: request.text().to_owned(),
            model: request.model().map(str::to_owned),
            created_at: request.created_at(),
            record_claim: request.record_claim().cloned(),
        }
    }
}
/// What the relay cannot see for itself: the app around it, and the core's store. No method sends.
pub trait Ground: Sync {
    /// The program that hands a message over. `None` where the app gave none.
    fn launcher(&self) -> Option<Launcher>;
    fn start(&self, launcher: &Launcher, launch: &Launch) -> Option<Wait> {
        let mut child = launcher.start(launch)?;
        Some(Box::new(move |clock| child::wait(&mut child, clock)))
    }
    /// Under the same write lock, compare the reservation (including absence of a model)
    /// and recheck the requested pool, policy, paid use and current listing.
    fn model_permitted(&self, asked: &Asked) -> Option<bool>;
    fn standing(&self, asked: &Asked) -> Standing;
    /// Whether the desktop and the language server that started this relay still live.
    fn app_alive(&self) -> Option<bool>;
    fn plugin_enabled(&self) -> Option<bool>;
    /// Take the store's write lock, read the evidence under it, and call `go` once with it. The child is started inside `go`, so
    /// the lock is kept until `go` comes back and let go at once then, before anybody waits for the child. Returns whether
    /// it was let go in order. Where the lock or the evidence cannot be had, do not call `go`: that is no consent.
    ///
    /// `Evidence::Record::attempted` is filled in by the relay, whatever stands there.
    fn under_lock(&self, asked: &Asked, go: &mut dyn FnMut(Evidence<'_>)) -> bool;
}

/// What came of one name in the drop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handled {
    /// It is not a request's name, another relay took it, or something holds it: the next look finds what is left.
    NotTaken,
    /// Its ID was handled or withdrawn before, or that cannot be told. Nobody is answered.
    EndedBefore,
    /// The watcher removed it while it was taken. Nobody is answered.
    Removed,
    /// The end, and whether the answer could be written.
    Done { outcome: Outcome, answered: bool },
}

pub struct Relay<'a> {
    folders: &'a Folders,
    ground: &'a dyn Ground,
    clock: &'a dyn Clock,
    own: Identity,
    version: String,
    stop: &'a AtomicBool,
    told: Told<'a>,
}
impl<'a> Relay<'a> {
    /// This process as a relay that starts now. `stop` ends [`Self::serve`] and refuses what has not been started.
    pub fn new(
        folders: &'a Folders,
        ground: &'a dyn Ground,
        clock: &'a dyn Clock,
        version: &str,
        stop: &'a AtomicBool,
    ) -> Self {
        Self {
            folders,
            ground,
            clock,
            own: Identity {
                pid: u64::from(std::process::id()),
                started_at: clock.wall(),
            },
            version: version.to_owned(),
            stop,
            told: NOBODY,
        }
    }
    pub fn telling(self, told: Told<'a>) -> Self {
        Self { told, ..self }
    }
    pub fn identity(&self) -> Identity {
        self.own
    }

    /// Renew the heartbeat, where this relay may (`Relay.beat`). `false` where it was not renewed; the next one is on its own.
    pub fn beat(&self) -> bool {
        let found = match self.folders.heartbeat() {
            Ok(raw) => Some(raw),
            // Whose it is cannot be seen just now. A heartbeat may be missed; one written over a newer relay's would take its
            // requests away.
            Err(Fault::Busy) => return false,
            Err(_) => None,
        };
        let alive = self.ground.app_alive();
        let now = self.clock.wall();
        if !may_beat(found.as_deref(), self.own.started_at, alive, now) {
            return false;
        }
        beat_document(self.own, now, &self.version)
            .is_some_and(|row| self.write(&self.folders.root, HEARTBEAT, &row.to_string()))
    }

    fn write(&self, folder: &std::path::Path, name: &str, text: &str) -> bool {
        let sleep = |time| self.clock.sleep(time);
        files::write_whole(folder, name, text.as_bytes(), sleep, || ()).is_ok()
    }

    /// Handle one name found in the drop, to its end (`Relay.handle`).
    pub fn handle(&self, file: &str) -> Handled {
        self.handle_from(&self.folders.requests, file)
    }

    fn handle_from(&self, drop: &std::path::Path, file: &str) -> Handled {
        if !may_take(
            self.own,
            self.folders.status(|| self.clock.wall()).identity(),
        ) {
            return Handled::NotTaken;
        }
        let id = file.strip_suffix(".json").unwrap_or_default();
        let nonce = crate::win::nonce().unwrap_or_default();
        let Some(working) = taken_file(id, &nonce) else {
            return Handled::NotTaken;
        };
        let working = self.folders.claims.join(working);
        // This decides between two relays. It fails also where something holds the file for a moment.
        let renamed = files::take(&drop.join(file), &working).is_ok();
        let Some(taken) = Taken::new(file, renamed) else {
            return Handled::NotTaken;
        };
        (self.told)(Step::Taken);
        let sleep = |time| self.clock.sleep(time);
        let remove = || {
            // One that stays held is the clean-up's.
            let _ = files::patiently(sleep, || Ok(fs::remove_file(&working)?));
            (self.told)(Step::Removed);
        };
        let marker = files::make_marker(&self.folders.claims.join(taken.marker_file()));
        let Some(marked) = taken.mark(marker) else {
            remove();
            return Handled::EndedBefore;
        };
        (self.told)(Step::Marked);
        // Shared with readers alone: see `Marked::read`. While a watcher that already opened it for removal holds it, this
        // fails, and afterwards the file is gone.
        let raw = files::patiently(sleep, || {
            files::read(&working, MAX_RECORD, Sharing::ReadersOnly)
        });
        (self.told)(Step::Read);
        if raw == Err(Fault::NotFound) {
            return Handled::Removed;
        }
        remove();
        let (reply, request) = marked.read(raw.as_deref().ok(), self.clock.wall());
        let outcome = match request.and_then(|request| self.send(request)) {
            Ok(outcome) | Err(outcome) => outcome,
        };
        let finished_at = self.clock.wall();
        let answered = document_file(id).is_some_and(|name| {
            let row = reply.document(outcome, finished_at);
            self.write(&self.folders.results, &name, &row.to_string())
        });
        (self.told)(Step::Answered);
        let row = reply.log_row(outcome, finished_at);
        files::append_line(&self.folders.root.join(LOG), &row.to_string());
        Handled::Done { outcome, answered }
    }

    /// Both checks, the lock, the reservation's marker and the child (`Relay._send`).
    fn send(&self, request: Request) -> Result<Outcome, Outcome> {
        let begun = self.clock.steady();
        let remaining = request.expires_at() - self.clock.wall();
        let asked = Asked::of(&request);
        let launcher = self.ground.launcher();
        let ready = self.at_its_place(&asked, |now, place| {
            Ready::new(request, now, place, launcher.is_some())
        })?;
        let launcher = launcher.ok_or(Outcome::Refused(Refusal::AgentapiUnavailable))?;
        // For a message of the edition's own this is asked before anything else.
        let attempted = asked.record_claim.as_ref().and_then(|claim| {
            let name = name::attempt_file(&claim.record_id, claim.claimed_at)?;
            files::is_there(&self.folders.claims.join(name))
        });
        let mut ready = Some(ready);
        // Where `go` is never called there was no consent.
        let mut end = Err(Outcome::Refused(Refusal::Consent));
        let in_order = self.ground.under_lock(&asked, &mut |evidence| {
            // Once: a second call finds nothing to start.
            if let Some(ready) = ready.take() {
                end = self.start(
                    (begun, remaining),
                    ready,
                    &with_attempted(evidence, attempted),
                    &asked,
                    &launcher,
                );
            }
        });
        (self.told)(Step::Unlocked);
        let (launch, wait) = end?;
        let ended = wait(self.clock);
        (self.told)(Step::ChildEnded);
        Ok(launch.ended(ended, in_order))
    }

    /// Under the store's lock: the evidence, the marker, everything looked at once more, the child.
    fn start(
        &self,
        budget: (Duration, f64),
        ready: Ready,
        evidence: &Evidence<'_>,
        asked: &Asked,
        launcher: &Launcher,
    ) -> Result<(Launch, Wait), Outcome> {
        let permitted = ready.permit(evidence)?;
        let marker = files::make_marker(&self.folders.claims.join(permitted.marker_file()));
        let attempted = permitted.attempt(marker)?;
        (self.told)(Step::Attempted);
        // Reading settings can block or span a suspend. Sample both deadlines
        // and the final heartbeat after those calls, immediately before launch.
        let app_alive = self.ground.app_alive();
        let plugin_enabled = self.ground.plugin_enabled();
        let launch = self.at_its_place(asked, |now, place| {
            let host = Host {
                stopping: self.stop.load(Ordering::SeqCst),
                app_alive,
                plugin_enabled,
            };
            let model_permitted = self.ground.model_permitted(asked);
            // Ground reads may block. Recheck both deadlines after the last one: the wall clock can be
            // set back, the steady one cannot.
            let last = self.clock.wall();
            if !now.is_finite() || last < now {
                return Err(Outcome::Refused(Refusal::Timestamp));
            }
            if self.clock.steady().saturating_sub(budget.0).as_secs_f64() >= budget.1 {
                return Err(Outcome::Expired);
            }
            attempted.last_check_with_model(last, place, host, model_permitted)
        })?;
        match self.ground.start(launcher, &launch) {
            Some(child) => {
                (self.told)(Step::Started);
                Ok((launch, child))
            }
            None => Err(launch.ended(ChildEnd::NeverStarted, true)),
        }
    }

    /// Read where the relay stands now, the heartbeat before and after the rest, and ask `check` with it. The time is read last,
    /// so that a slow look cannot let a request through that has expired meanwhile.
    fn at_its_place<T>(
        &self,
        asked: &Asked,
        check: impl FnOnce(f64, &Place<'_>) -> Result<T, Outcome>,
    ) -> Result<T, Outcome> {
        let beat = || self.folders.status(|| self.clock.wall()).identity();
        let beat_before = beat();
        let standing = self.ground.standing(asked);
        let beat_after = beat();
        let place = Place {
            own: self.own,
            beat_before,
            beat_after,
            home_key: standing.home_key.as_deref(),
            idle: standing.idle,
        };
        check(self.clock.wall(), &place)
    }

    /// Remove what is old enough (`Relay.cleanup`): plain files with a name of the protocol's, and those of this version that
    /// never got their name. The age is the last write's by the wall clock; a file from the future stays.
    pub fn clean_up(&self) {
        let now = self.clock.wall();
        let protocol = [
            (&self.folders.requests, Some(Folder::Requests)),
            (&self.folders.legacy, Some(Folder::Requests)),
            (&self.folders.claims, Some(Folder::Claims)),
            (&self.folders.results, Some(Folder::Results)),
            (&self.folders.root, None),
        ];
        for (path, folder) in protocol {
            let Ok((all, _)) = files::list(path, MAX_NAMES) else {
                continue;
            };
            for one in all.iter().filter(|one| one.plain_file) {
                let Some(age) = one.written_at.map(|at| now - at) else {
                    continue;
                };
                let kind = folder.and_then(|folder| file_kind(folder, &one.name));
                let old = match kind {
                    Some(kind) => kind.may_remove(age),
                    None => is_unfinished(&one.name) && age > UNFINISHED_KEPT,
                };
                if old {
                    // A reader or another relay can be first.
                    let _ = fs::remove_file(path.join(&one.name));
                }
            }
        }
    }

    /// Everything in the drop once, in the order of the names. How many names there were.
    pub fn look(&self) -> usize {
        self.look_in(&self.folders.requests)
            .saturating_add(self.look_in(&self.folders.legacy))
    }

    fn look_in(&self, drop: &std::path::Path) -> usize {
        let Ok((all, _)) = files::list(drop, MAX_NAMES) else {
            return 0;
        };
        let requests = all.iter().filter(|one| {
            one.plain_file && file_kind(Folder::Requests, &one.name) == Some(FileKind::Request)
        });
        let mut seen = 0;
        for one in requests {
            if self.stop.load(Ordering::SeqCst) {
                break;
            }
            self.handle_from(drop, &one.name);
            seen += 1;
        }
        seen
    }

    /// Run until `stop` is set (`Relay.serve`). The heartbeat has a thread of its own, since one request can take longer than a
    /// heartbeat counts.
    pub fn serve(&self) {
        self.beat();
        let every = Duration::from_secs_f64(BEAT_INTERVAL);
        std::thread::scope(|threads| {
            threads.spawn(|| {
                let mut last = self.clock.steady();
                while !self.stop.load(Ordering::SeqCst) {
                    self.clock.sleep(LOOK);
                    if self.clock.steady().saturating_sub(last) >= every {
                        last = self.clock.steady();
                        self.beat();
                    }
                }
            });
            let mut cleaned: Option<Duration> = None;
            while !self.stop.load(Ordering::SeqCst) {
                let now = self.clock.steady();
                if cleaned.is_none_or(|last| now.saturating_sub(last) >= CLEAN_EVERY) {
                    self.clean_up();
                    cleaned = Some(now);
                }
                self.look();
                self.clock.sleep(LOOK);
            }
        });
    }
}

/// The evidence with this relay's own look at the reservation's marker in it.
fn with_attempted(evidence: Evidence<'_>, seen: Option<bool>) -> Evidence<'_> {
    match evidence {
        Evidence::Record {
            bound,
            permitted,
            still_bound,
            ..
        } => Evidence::Record {
            attempted: seen,
            bound,
            permitted,
            still_bound,
        },
        recovery @ Evidence::Recovery { .. } => recovery,
    }
}
