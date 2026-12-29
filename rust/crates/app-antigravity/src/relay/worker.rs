//! The relay's end of one send (`run_relay.Relay`): one value for each step, and each step uses the last one up.
//!
//! `Taken` (renamed out of the drop) -> `Marked` (the request ID's marker made) -> `Ready` (first check passed)
//! -> `Permitted` (the durable reservation matches, its store locked) -> `Attempted` (the reservation's own marker
//! made) -> `Launch` (every fact checked again). Only a `Launch` names the command, it comes from one marker made
//! once, and it is used up by starting. None of these values can be copied.
//!
//! The marker is made before the file is read and removed. The published relay reads and removes it first, which
//! leaves a moment in which a taken request has no trace. The marker decides between the two ends, and `crash`
//! relies on it: `watcher::withdraw` makes the same one.
use super::{
    Outcome, Refusal,
    document::{Identity, Reply, Request, read_object},
    name::{self, Reservation},
};
use crate::delivery::find_markers;
use serde_json::Value;

/// Only the live heartbeat owner drains the drop. A former owner polling
/// faster than its replacement would otherwise reject the replacement's work.
/// The owner still checks the named run twice after taking each request.
pub fn may_take(own: Identity, current: Option<Identity>) -> bool {
    current == Some(own)
}

/// What creating an empty marker file came to. The creation must fail where the file exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Created {
    Made,
    Exists,
    /// Another fault, and a look right after it found no such file.
    Failed,
    /// Another fault, and nobody can say whether the file was there before.
    Unknown,
}

/// A request file this relay renamed out of the drop.
#[derive(Debug, PartialEq)]
pub struct Taken {
    id: String,
}
impl Taken {
    /// `file` is the name found in the drop. `renamed` is whether this relay's rename to `name::taken_file`
    /// succeeded: another relay's, or a hold on the file, is no failure, and the next look finds what is left
    /// (`Relay.handle`).
    pub fn new(file: &str, renamed: bool) -> Option<Self> {
        let id = file
            .strip_suffix(".json")
            .filter(|id| name::is_request_id(id))?;
        renamed.then(|| Self { id: id.to_owned() })
    }
    /// The marker to make now, in the claims folder.
    pub fn marker_file(&self) -> &str {
        &self.id
    }
    /// `None`: this ID was handled before, or that cannot be told. It is left without an answer, for an answer
    /// here could speak against the first handling's (`Relay.handle`).
    pub fn mark(self, marker: Created) -> Option<Marked> {
        (marker == Created::Made).then_some(Marked { id: self.id })
    }
}

/// A taken request whose ID can never be handled again.
#[derive(Debug, PartialEq)]
pub struct Marked {
    id: String,
}
impl Marked {
    /// Read the taken file (`Relay._out_of_drop`). `raw` is `None` where it could not be opened after a few looks.
    /// The caller removes the file afterwards.
    ///
    /// The caller opens it with `FILE_SHARE_READ` alone (`OpenOptionsExt::share_mode(1)`), as Python's `open` does
    /// in effect: not for deletion. Rust's `File::open` shares deletion. A published watcher takes a removal that
    /// succeeded for a withdrawal, and it can have opened the file for deletion just before the rename. A reader that
    /// shares that reads on, and the request is sent and called not sent. One that does not share it cannot open the
    /// file until the deletion is done, and then finds none.
    pub fn read(self, raw: Option<&[u8]>, now: f64) -> (Reply, Result<Request, Outcome>) {
        let row = raw.and_then(read_object).unwrap_or(Value::Null);
        (
            Reply::of(&self.id, &row),
            Request::from_row(&row, &self.id, now),
        )
    }
}

/// Where the relay stands, read anew for each of the two checks (`relay.request_problem`, `Relay._request_problem`).
#[derive(Debug, Clone, PartialEq)]
pub struct Place<'a> {
    /// This process and when this relay started.
    pub own: Identity,
    /// The identity the heartbeat file gives, read before and after the other facts. A replacement writes its own.
    pub beat_before: Option<Identity>,
    pub beat_after: Option<Identity>,
    /// The key of the desktop folder this relay serves.
    pub home_key: Option<&'a str>,
    /// Whether the conversation is fully idle now (`history.conversation_is_idle`).
    pub idle: Option<bool>,
}
fn check(request: &Request, now: f64, place: &Place<'_>) -> Result<(), Outcome> {
    // `expired`, or a clock set back past the request's own time, on the second look.
    if !now.is_finite() || request.created_at > now {
        return Err(Outcome::Refused(Refusal::Timestamp));
    }
    if now >= request.expires_at {
        return Err(Outcome::Expired);
    }
    if place.beat_before != Some(place.own) || request.relay != place.own {
        return Err(Outcome::Refused(Refusal::RelayChanged));
    }
    if place.home_key != Some(request.home_key.as_str()) || place.idle != Some(true) {
        return Err(Outcome::Refused(Refusal::ConversationUnavailable));
    }
    if place.beat_after != Some(place.own) {
        return Err(Outcome::Refused(Refusal::RelayChanged));
    }
    Ok(())
}

/// A request that passed the first check. The next step opens the store.
#[derive(Debug, PartialEq)]
pub struct Ready {
    request: Request,
}
impl Ready {
    /// The first check (`Relay.handle`), then whether the app gave the relay its launcher (`Relay._send`).
    pub fn new(
        request: Request,
        now: f64,
        place: &Place<'_>,
        launcher: bool,
    ) -> Result<Self, Outcome> {
        check(&request, now, place)?;
        if launcher {
            Ok(Self { request })
        } else {
            Err(Outcome::Refused(Refusal::AgentapiUnavailable))
        }
    }
    /// The request, for the reads the permission needs.
    pub fn request(&self) -> &Request {
        &self.request
    }
}

/// One of the store's rows claimed for this conversation (`Store.claimed_on_thread`).
#[derive(Debug, Clone, PartialEq)]
pub struct ClaimRow<'a> {
    pub interruption_id: &'a str,
    pub marker: &'a str,
    /// The stored key of the folder it came from (`name::HomeKind::Record`).
    pub home_key: &'a str,
    /// Whether its state is `submitting`.
    pub submitting: bool,
    /// Whether it is a row of an older product, never sent for.
    pub legacy: bool,
    pub submitted_at: Option<f64>,
}
/// The durable evidence behind a request, read while the store's write lock is held (`Relay._permit`). The lock
/// stays held until the child has been started or refused.
#[derive(Debug, Clone, PartialEq)]
pub enum Evidence<'a> {
    /// An ordinary recovery.
    Recovery {
        rows: &'a [ClaimRow<'a>],
        /// The key records of this desktop folder carry.
        record_home_key: &'a str,
        /// The core's final consent under the lock, for the one row (`Store.submission_guard`).
        permitted: Option<bool>,
        /// Whether a second reader found the row unchanged under the lock.
        unchanged: Option<bool>,
        /// Whether the conversation still stands at that very stop, with no trace of this send
        /// (`source.failure_matches`).
        same_stop: Option<bool>,
    },
    /// A message of the edition's own, for the reservation in the request.
    Record {
        /// Whether the reservation's marker is already there: asked before anything else.
        attempted: Option<bool>,
        /// Whether the conversation can take the message (`source.message_claim_binding`).
        bound: Option<bool>,
        /// The core's and the edition's consent under the lock (`Store.relay_record_guard`).
        permitted: Option<bool>,
        /// Whether the binding was the same when read again under the lock.
        still_bound: Option<bool>,
    },
}

/// A request whose durable reservation is this one, with its store locked.
#[derive(Debug, PartialEq)]
pub struct Permitted {
    request: Request,
    reservation: Reservation,
}
impl Ready {
    /// Find the one reservation behind the request (`Relay._permit`). A drop alone is no authority to send.
    pub fn permit(self, evidence: &Evidence<'_>) -> Result<Permitted, Outcome> {
        let consent = Outcome::Refused(Refusal::Consent);
        let unavailable = Outcome::Refused(Refusal::ConversationUnavailable);
        let markers = find_markers(&self.request.text).unwrap_or_default();
        let [marker] = markers.as_slice() else {
            return Err(consent);
        };
        let reservation = match (evidence, &self.request.record_claim) {
            (
                Evidence::Recovery {
                    rows,
                    record_home_key,
                    permitted,
                    unchanged,
                    same_stop,
                },
                None,
            ) => {
                let mut fitting = rows.iter().filter(|row| {
                    row.marker == marker
                        && row.home_key == *record_home_key
                        && row.submitting
                        && !row.legacy
                });
                let (Some(row), None) = (fitting.next(), fitting.next()) else {
                    return Err(consent);
                };
                let at = row
                    .submitted_at
                    .filter(|at| *at <= self.request.created_at)
                    .ok_or(consent)?;
                if *permitted != Some(true) || *unchanged != Some(true) {
                    return Err(consent);
                }
                if *same_stop != Some(true) {
                    return Err(unavailable);
                }
                Reservation::new(row.interruption_id, at).ok_or(consent)?
            }
            (
                Evidence::Record {
                    attempted,
                    bound,
                    permitted,
                    still_bound,
                },
                Some(claim),
            ) => {
                if *attempted != Some(false) {
                    return Err(Outcome::Unanswered);
                }
                let own = claim
                    .record_id
                    .get(..16)
                    .is_some_and(|head| *marker == format!("[antigravity-auto-resume:{head}]"));
                if *bound != Some(true) || !own {
                    return Err(unavailable);
                }
                if *permitted != Some(true) {
                    return Err(consent);
                }
                if *still_bound != Some(true) {
                    return Err(unavailable);
                }
                Reservation::new(&claim.record_id, claim.claimed_at).ok_or(consent)?
            }
            // The kind of evidence and the kind of request do not belong together.
            _ => return Err(consent),
        };
        Ok(Permitted {
            request: self.request,
            reservation,
        })
    }
}
impl Permitted {
    /// The marker to make now, in the claims folder (`Relay._attempt`).
    pub fn marker_file(&self) -> &str {
        self.reservation.marker_file()
    }
    /// A marker already there, or one nobody can deny, means that a child may have run for this reservation, under
    /// any request ID, even before a crash: the end is unclear. A marker that could not be made and is not there
    /// stops the send before any child. The published relay says the same for every fault, also where the file may be
    /// there.
    pub fn attempt(self, marker: Created) -> Result<Attempted, Outcome> {
        match marker {
            Created::Made => Ok(Attempted {
                request: self.request,
            }),
            Created::Exists | Created::Unknown => Err(Outcome::Unanswered),
            Created::Failed => Err(Outcome::Refused(Refusal::Consent)),
        }
    }
}

/// The app around the relay, read last of all (`Relay._send`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host {
    /// Whether the relay was told to stop.
    pub stopping: bool,
    /// Whether the desktop and the language server that started this relay still live.
    pub app_alive: Option<bool>,
    /// Whether the plugin is switched on (`plugin_enabled`).
    pub plugin_enabled: Option<bool>,
}
/// A reservation that can never be started again, whether or not this one starts.
#[derive(Debug, PartialEq)]
pub struct Attempted {
    request: Request,
}
impl Attempted {
    /// Everything checked once more, in the reference's order (`Relay._send`).
    pub fn last_check(self, now: f64, place: &Place<'_>, host: Host) -> Result<Launch, Outcome> {
        let ordinary = self.request.model().is_none();
        self.last_check_with_model(now, place, host, Some(ordinary))
    }

    /// Under the store lock compare both the presence and the value of a model
    /// with the reservation. Stripping an option must not change the pool spent.
    pub fn last_check_with_model(
        self,
        now: f64,
        place: &Place<'_>,
        host: Host,
        model_permitted: Option<bool>,
    ) -> Result<Launch, Outcome> {
        check(&self.request, now, place)?;
        let refused = |why| Err(Outcome::Refused(why));
        if model_permitted != Some(true) {
            refused(Refusal::Model)
        } else if host.stopping {
            refused(Refusal::Stopping)
        } else if host.app_alive != Some(true) {
            refused(Refusal::AppExited)
        } else if host.plugin_enabled != Some(true) {
            refused(Refusal::Disabled)
        } else {
            Ok(Launch {
                request: self.request,
            })
        }
    }
}

/// How the child ended, as the relay saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChildEnd {
    /// The system refused to start it.
    NeverStarted,
    Exited(i64),
    /// It was still running after `SEND_TIMEOUT` and was ended.
    TimedOut,
    /// It started, and its end could not be read.
    Lost,
}
/// Leave to start one child, once.
#[derive(Debug, PartialEq)]
pub struct Launch {
    request: Request,
}
impl Launch {
    /// What follows `agentapi` on the command line, each its own argument, never through a shell.
    pub fn arguments(&self) -> Vec<String> {
        let mut args = vec!["send-message".to_owned(), "--as-user".to_owned()];
        if let Some(model) = self.request.model() {
            args.push(format!("--model={model}"));
        }
        args.push(self.request.conversation.clone());
        args.push(self.request.text.clone());
        args
    }
    /// The outcome to answer with (`Relay._send`). `guard_kept` is whether the store's lock was let go in order: a
    /// fault there after the start leaves the send unclear, whatever the child said, except that it timed out.
    pub fn ended(self, end: ChildEnd, guard_kept: bool) -> Outcome {
        match end {
            ChildEnd::NeverStarted => Outcome::Refused(Refusal::Launch),
            ChildEnd::TimedOut => Outcome::Timeout,
            ChildEnd::Exited(0) if guard_kept => Outcome::Sent,
            ChildEnd::Exited(code) if guard_kept => Outcome::Failed(code),
            ChildEnd::Exited(_) | ChildEnd::Lost => Outcome::Unanswered,
        }
    }
}

/// Whether Antigravity's own settings leave this plugin on (`Relay._plugin_enabled`). A plugin not named there is
/// on; a file that cannot be read, or an empty one, is no yes.
pub fn plugin_enabled(raw: Option<&[u8]>) -> bool {
    fn read(raw: &[u8]) -> Option<bool> {
        let document = read_object(raw)?;
        if document.as_object()?.is_empty() {
            return None;
        }
        let Some(plugins) = document.get("plugins") else {
            return Some(true);
        };
        let Some(plugin) = plugins.as_object()?.get("antigravity-auto-resume") else {
            return Some(true);
        };
        match plugin.as_object()?.get("enabled") {
            None => Some(true),
            Some(value) => value.as_bool(),
        }
    }
    raw.and_then(read) == Some(true)
}
