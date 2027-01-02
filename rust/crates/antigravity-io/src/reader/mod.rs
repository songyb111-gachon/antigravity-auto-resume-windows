//! The boundary's [`Reader`] over Antigravity's files. What a stop is, is `app_antigravity::passed`'s to say; here its
//! questions are given what was read, and its answers the boundary's names.
//!
//! What was not read is told as such, for the one conversation it is about. A conversation that changed while it was read
//! says what was seen in it, and never that something is missing from it.
use crate::clock::Clock;
use crate::data::Home;
use crate::data::picture::{Need, Picture};
use crate::data::summaries::{Summaries, Summary};
use crate::data::transcript;
use crate::files::Fault;
use crate::home;
use crate::relay::worker::{Asked, Standing};
use crate::relay::{self, Folders};
use app_antigravity::listing::{self, labels};
use app_antigravity::relay::document::{Identity, RelayStatus};
use app_antigravity::relay::name::HomeKind;
use app_antigravity::task::row_project_key;
use app_contract::error::{Answer, FaultKind, Found, Read, ReadFault};
use app_contract::evidence::{
    Check, Conversation, History, Instance, Listing, Look, Probe, Scope, Seen,
};
use app_contract::ids::{
    ConversationId, EvidenceId, KindId, ProcessStamp, ProjectKey, RouteId, SafeLabel, Time,
};
use app_contract::traits::{CheckRequest, HistoryRequest, Reader};
use std::path::PathBuf;

pub mod activity;
mod binding;
mod chat;
mod check;
mod history;
mod notes;
pub mod rescan;
mod stop;
pub mod tokens;
mod turns;
pub use binding::MessageClaimBinding;
pub use check::app_continues;
pub use notes::{Attempt, Noted, Notes};
pub use stop::look;
pub mod words;
use words::{PERSONS, PRODUCT, SUBAGENTS, told, word};

/// What the relay's route needs: a relay whose heartbeat is fresh.
const RELAY: EvidenceId = EvidenceId::lit("relay");

/// One installation of the desktop app, as the caller names it.
pub struct Desktop<'a> {
    scope: Scope,
    home: Home,
    /// The relay's folders, of one who also sends.
    relay: Option<Folders>,
    /// Where they are. Without that nobody can say who holds a conversation, nor what waits to be sent.
    relay_root: Option<PathBuf>,
    /// When each process of the app began (100 ns since 1601). Without a relay these say whether the app runs.
    desktop_processes: Option<&'a (dyn Fn() -> Option<Vec<Option<u64>>> + Sync)>,
    /// Whether this edition also answers for `agy`'s conversations. The desktop lists each of them, without a history.
    cli_engine: bool,
    only_looks: bool,
    notes: Option<&'a Notes>,
    clock: &'a dyn Clock,
}
impl<'a> Desktop<'a> {
    pub fn new(scope: Scope, home: Home, clock: &'a dyn Clock) -> Self {
        Self {
            scope,
            home,
            relay: None,
            relay_root: None,
            desktop_processes: None,
            cli_engine: false,
            only_looks: false,
            notes: None,
            clock,
        }
    }
    pub fn with_relay(mut self, relay: Folders) -> Self {
        self.relay_root = Some(relay.root().to_owned());
        self.relay = Some(relay);
        self
    }
    /// The relay's folder for one who only looks: nothing in it is made.
    pub fn with_relay_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.relay_root = Some(root.into());
        self
    }
    pub fn with_desktop_processes(
        mut self,
        processes: &'a (dyn Fn() -> Option<Vec<Option<u64>>> + Sync),
    ) -> Self {
        self.desktop_processes = Some(processes);
        self
    }
    /// Keep there what a check saw of the stop and has no field for.
    pub fn with_notes(mut self, notes: &'a Notes) -> Self {
        self.notes = Some(notes);
        self
    }
    /// For one who sends nothing and has no relay folder to ask who has a conversation: whoever it is, it is not they.
    pub fn only_looking(mut self) -> Self {
        self.only_looks = true;
        self
    }
    pub fn beside_cli_engine(mut self) -> Self {
        self.cli_engine = true;
        self
    }

    pub(crate) fn home(&self) -> &Home {
        &self.home
    }
    /// The run of the relay that beats now.
    pub(crate) fn relay_run(&self) -> Option<Identity> {
        self.relay_status().and_then(|status| status.identity())
    }
    pub fn relay_status(&self) -> Option<RelayStatus> {
        let root = self.relay_root.as_deref()?;
        Some(relay::status_in(root, || self.clock.wall()))
    }
    /// Whether the app runs and since when, by its processes and its relay.
    pub(crate) fn desktop_state(&self) -> listing::Desktop {
        let started = self.relay_run().map(|run| run.started_at);
        let processes = self.desktop_processes.as_ref().and_then(|reader| reader());
        listing::Desktop::read(processes.as_deref(), started)
    }
    fn relay_process(&self) -> Option<ProcessStamp> {
        let Some(RelayStatus::On(beat)) = self.relay_status() else {
            return None;
        };
        let pid = u32::try_from(beat.identity.pid).ok()?;
        ProcessStamp::new(pid, Time::new(beat.identity.started_at)?)
    }
    fn now(&self) -> Read<Time> {
        Time::new(self.clock.wall()).ok_or(ReadFault::new(FaultKind::Undetermined, "clock_not_set"))
    }
    pub(crate) fn here(&self, scope: &Scope) -> Read<()> {
        if *scope == self.scope {
            Ok(())
        } else {
            Err(ReadFault::new(FaultKind::Unavailable, "no_app"))
        }
    }
    /// What the relay asks before each of its two checks ([`crate::relay::worker::Ground::standing`]). A list that cannot
    /// be read leaves it unknown whether the conversation is idle.
    pub fn standing(&self, asked: &Asked) -> Standing {
        let id = ConversationId::read(PRODUCT, &asked.conversation);
        let idle = id.and_then(|id| {
            let one = Summaries::open(&self.home).and_then(|open| open.one(&id));
            one.ok().map(|one| one.is_some_and(|one| one.is_idle()))
        });
        Standing {
            home_key: home::key(HomeKind::Relay, self.home.root()).ok(),
            idle,
        }
    }
    /// The model a message without one would go to now: the one the conversation stopped on while it stands at that stop,
    /// else the one that answered last (`modelchoice._stopped_model`). `None` where its files cannot tell.
    pub fn model_now(&self, id: &ConversationId) -> Option<String> {
        let picture = self.look(&self.summaries().ok()?, id, Need::Everything);
        let text = picture.transcript.as_ref().ok()?.as_ref()?;
        let same = match &picture.steps {
            // No conversation has steps here, so there is no stop to look for.
            Err(Fault::NotFound) => transcript::is_unchanged(&self.home, id, Some(text)),
            // They may hold a stop on another model than the last answer's.
            Err(_) => false,
            Ok(steps) => {
                picture.settled && !steps.as_ref().is_some_and(|steps| steps.ends_unreadable())
            }
        };
        if !same || !text.parsed.complete {
            return None;
        }
        match stop::standing(id, &picture, self.now().ok()?) {
            Some(stop) => stop.classified.conversation_model,
            None => text.parsed.conversation_model.clone(),
        }
    }
    fn conversation(&self, id: &ConversationId) -> Read<Conversation> {
        // The scope is Antigravity's wherever the ID was read, so this is never refused.
        Conversation::new(self.scope.clone(), id.clone())
            .ok_or(ReadFault::new(FaultKind::Malformed, "another_product"))
    }
    pub(crate) fn summaries(&self) -> Read<Summaries> {
        Summaries::open(&self.home).map_err(told)
    }
    /// The list, or `None` in a data folder that has had no conversation yet: nothing is in it, which is not a list that
    /// cannot be read (`history.HistoryNotYet`).
    fn begun(&self) -> Read<Option<Summaries>> {
        match Summaries::open(&self.home) {
            Ok(open) => Ok(Some(open)),
            Err(Fault::NotFound) if self.home.index_written() == Ok(None) => Ok(None),
            Err(fault) => Err(told(fault)),
        }
    }
    /// Every conversation of the list, once each, and whether these are all.
    pub(crate) fn listed(&self) -> Read<(Vec<Summary>, bool)> {
        match self.begun()? {
            Some(open) => open.all().map_err(told),
            None => Ok((Vec::new(), true)),
        }
    }
    fn look(&self, summaries: &Summaries, id: &ConversationId, need: Need<'_>) -> Picture {
        Picture::take(&self.home, summaries, id, need, self.clock)
    }
}

fn kind(summary: &Summary) -> Answer<KindId> {
    let kind = summary.row.as_ref().map(|row| {
        if row.is_subagent() {
            SUBAGENTS
        } else {
            PERSONS
        }
    });
    Answer::of(kind, "damaged_row")
}

impl Reader for Desktop<'_> {
    /// The app is there where its list of conversations is. Its version stands in no file this reads. The process is the
    /// relay the app runs, known only while that one says it does (`transport.app_identity`): another one is another start of
    /// the app.
    fn discover(&self) -> Read<Found<Instance>> {
        match Summaries::open(&self.home) {
            Ok(_) => Ok(Found::whole(vec![Instance {
                companion: app_contract::error::Answer::of(None, "no_verified_pair"),
                scope: self.scope.clone(),
                build: Answer::of(None, "not_in_its_files"),
                process: Answer::of(self.relay_process().map(Some), "no_relay_runs"),
            }])),
            Err(Fault::NotFound) => Ok(Found::whole(Vec::new())),
            Err(fault) => Err(told(fault)),
        }
    }

    fn probe(&self, instance: &Instance, _route: &RouteId) -> Read<Probe> {
        let observed_at = self.now()?;
        let relay = if instance.scope == self.scope {
            match self.relay_status() {
                Some(RelayStatus::On(_)) => Answer::Known(true),
                Some(RelayStatus::Off) => Answer::Known(false),
                Some(RelayStatus::Stale) => Answer::of(None, "relay_stale"),
                None => Answer::of(None, "no_relay_folder"),
            }
        } else {
            Answer::Known(false)
        };
        Ok(Probe {
            build: Answer::of(None, "not_in_its_files"),
            evidence: vec![(RELAY, relay)],
            observed_at,
        })
    }

    fn list(&self, scope: &Scope) -> Read<Found<Listing>> {
        self.here(scope)?;
        let (all, whole) = self.listed()?;
        let folder = self.home.conversations().is_dir();
        let mut items = Vec::with_capacity(all.len());
        for one in &all {
            let row = one.row.as_deref();
            // Whether the file is there is asked of its name. It is not opened.
            let there = folder
                .then(|| crate::files::is_there(&self.home.steps(&one.id)))
                .flatten();
            let killed = row.and_then(|row| row.killed);
            items.push(Listing {
                conversation: self.conversation(&one.id)?,
                project: row_project_key(row).as_deref().and_then(ProjectKey::read),
                label: labels(row).name.as_deref().and_then(SafeLabel::read),
                kind: kind(one),
                eligible: Answer::every([
                    Answer::of(there, "folder_not_read"),
                    Answer::of(killed.map(|killed| !killed), "no_flag"),
                    Answer::of(
                        row.and_then(|r| r.summary.kept_out_of_sight)
                            .map(|hidden| !hidden),
                        "visibility_unknown",
                    ),
                ]),
            });
        }
        Ok(if whole {
            Found::whole(items)
        } else {
            Found::partial(items, "more_conversations")
        })
    }

    fn scan(&self, scope: &Scope, since: Time) -> Read<Found<Seen>> {
        self.here(scope)?;
        let now = self.now()?;
        let Some(summaries) = self.begun()? else {
            return Ok(Found::whole(Vec::new()));
        };
        let (all, whole) = summaries.all().map_err(told)?;
        let mut items = Vec::new();
        let state = std::cell::OnceCell::new();
        let state = || *state.get_or_init(|| self.desktop_state());
        for one in &all {
            let elsewhere = one.row.as_ref().is_some_and(|row| {
                let there = transcript::is_present(&self.home, &one.id);
                listing::is_counted_elsewhere(row, self.cli_engine, there)
            });
            if elsewhere {
                continue;
            }
            let picture = self.look(&summaries, &one.id, Need::ForAStop);
            let conversation = self.conversation(&one.id)?;
            let look = match &one.row {
                Some(_) => stop::seen(&conversation, &picture, since, now, Some(&state)),
                None => Some(Look::Unread(ReadFault::new(
                    FaultKind::Malformed,
                    word(Fault::Malformed),
                ))),
            };
            items.extend(look.map(|look| Seen {
                conversation,
                kind: kind(one),
                look,
            }));
        }
        Ok(if whole {
            Found::whole(items)
        } else {
            Found::partial(items, "more_conversations")
        })
    }

    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        requests
            .iter()
            .map(|request| self.checked(request))
            .collect()
    }

    fn proof_counts(
        &self,
        conversation: &Conversation,
        proof: &app_contract::traits::Proof,
    ) -> Read<app_contract::evidence::ProofCounts> {
        self.here(conversation.scope())?;
        let app_contract::traits::Proof::Marker(marker) = proof else {
            return Err(ReadFault::new(FaultKind::Undetermined, "no_client_proof"));
        };
        if marker.product() != PRODUCT {
            return Err(ReadFault::new(FaultKind::Undetermined, "foreign_marker"));
        }
        let picture = self.look(
            &self.summaries()?,
            conversation.id(),
            Need::Proof(marker.as_str()),
        );
        let mut counts = history::counts(&picture, marker.as_str())?;
        if let Some(relay) = &self.relay
            && let Ok(key) = home::key(HomeKind::Relay, self.home.root())
            && let Some((ours, foreign)) = relay.pending_counts(
                &key,
                conversation.id().as_str(),
                marker.as_str(),
                self.clock.wall(),
            )
        {
            counts.raw_pending = Answer::Known(ours);
            // The app has a queue of its own that nothing here reads: another message is certain, none never is.
            counts.foreign_pending = if foreign > 0 {
                Answer::Known(foreign)
            } else {
                Answer::of(None, "app_queue_unread")
            };
        }
        Ok(counts)
    }

    fn history(&self, request: &HistoryRequest) -> Read<History> {
        self.here(request.conversation.scope())?;
        let id = request.conversation.id();
        let picture = self.look(&self.summaries()?, id, Need::Everything);
        history::after(request, &picture)
    }
}
