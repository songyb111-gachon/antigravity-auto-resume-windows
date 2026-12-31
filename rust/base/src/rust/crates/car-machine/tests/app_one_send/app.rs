//! A made-up Codex that answers through the boundary, and moves on while a send is on its way. Its shapes are those of
//! `tests/fit_codex`; only the clock and what happens meanwhile are here.
use super::sending;
use super::shapes::*;
use car_machine::app::error::*;
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::spec::*;
use car_machine::app::traits::*;
use std::cell::{Cell, RefCell};

/// Seconds after the stop at which every scene begins.
pub const BEGIN: f64 = STOP + 100.0;

/// What was really done to the app: when, with which home, and what stood on the wire.
#[derive(Clone, Debug)]
pub struct Did {
    pub at: f64,
    pub home: Option<String>,
    pub text: String,
}

pub struct App {
    pub clock: Cell<f64>,
    pub conversation: Conversation,
    pub stop: Occurrence,
    pub home: String,
    /// `loaded`'s word while no helper of ours holds the conversation.
    pub loaded: &'static str,
    /// `holder`'s word while a helper of ours holds it: "ours" (car-codex/src/transport/mod.rs:582), or "unknown" where the
    /// part cannot tell whose it is.
    pub ours: &'static str,
    /// When a person's next turn begins.
    pub person_at: Cell<f64>,
    pub waiting: RefCell<Vec<PendingItem>>,
    pub waiting_unread: Cell<bool>,
    /// The answer to the act; `None` never comes.
    pub answers: Option<String>,
    pub exit: Option<i32>,
    pub helpers: Cell<u32>,
    /// Whether turn 5, ours, has begun.
    pub began: Cell<bool>,
    /// Whether the history has given it a place.
    pub placed: Cell<bool>,
    /// Whether a person's turn 6 came after it.
    pub went_on: Cell<bool>,
    /// How many seconds the reply takes.
    pub takes: Cell<f64>,
    pub did: RefCell<Vec<Did>>,
}

impl App {
    pub fn new(loaded: &'static str) -> Self {
        Self::of(conversation(1), loaded, "C:\\codex")
    }

    pub fn of(conversation: Conversation, loaded: &'static str, home: &str) -> Self {
        Self {
            clock: Cell::new(BEGIN),
            stop: failure(&conversation, &stopped("usage_limit")).occurrence,
            home: home.to_owned(),
            loaded,
            ours: "ours",
            person_at: Cell::new(f64::INFINITY),
            waiting: RefCell::default(),
            waiting_unread: Cell::new(false),
            answers: Some(format!(
                "Queued message {} for thread {}.",
                uuid(3, 1),
                conversation.id()
            )),
            exit: Some(0),
            helpers: Cell::new(0),
            began: Cell::new(false),
            placed: Cell::new(true),
            went_on: Cell::new(false),
            takes: Cell::new(1.0),
            did: RefCell::default(),
            conversation,
        }
    }

    /// The one-shot turn's app: nobody holds the conversation, and `turn/start` answers with this turn.
    pub fn closed(names: TurnId) -> Self {
        Self {
            answers: Some(format!(r#"{{"turn":{{"id":"{names}"}}}}"#)),
            exit: None,
            ..Self::new("notLoaded")
        }
    }

    pub fn now(&self) -> Time {
        at(self.clock.get())
    }

    pub fn pass(&self, seconds: f64) {
        self.clock.set(self.clock.get() + seconds);
    }

    pub fn acts(&self) -> usize {
        self.did.borrow().len()
    }

    /// How a turn of the app's shows itself now: our stop, or a person's next turn that runs.
    fn look(&self) -> Check {
        let mut row = stopped("usage_limit");
        let mut later = Later::Nothing;
        if self.clock.get() >= self.person_at.get() {
            (row.turn, row.status, later) = (2, "inProgress", Later::Other);
        }
        if self.began.get() {
            (row.turn, row.status, later) = (5, "inProgress", Later::Other);
        }
        if self.went_on.get() {
            (row.turn, row.status, later) = (6, "inProgress", Later::Other);
        }
        let holder = if self.helpers.get() > 0 {
            self.ours
        } else {
            self.loaded
        };
        let found = look(&self.conversation, Some(&row), holder, later);
        Check {
            observed_at: self.now(),
            ..found
        }
    }

    /// What the composition gives the runner beside the boundary, since [`Place::Helper`] is a number and no trait writes to it.
    pub fn write_to_helper(&self, helper: u64, text: String) {
        assert_eq!(helper, 1);
        assert!(self.helpers.get() > 0, "no helper is open");
        self.done(None, text);
        self.began.set(true);
    }

    /// A helper that was not used is closed, and holds the conversation no longer.
    fn close(&self, helper: bool) {
        if helper {
            self.helpers.set(self.helpers.get() - 1);
        }
    }

    pub fn application(&self) -> Application<'_> {
        Application {
            reader: Some(self),
            sender: Some(self),
            meter: Some(self),
            pending: Some(self),
            activity: None,
        }
    }

    pub fn done(&self, home: Option<String>, text: String) {
        let at = self.clock.get();
        self.did.borrow_mut().push(Did { at, home, text });
    }
}

impl Reader for App {
    fn discover(&self) -> Read<Found<Instance>> {
        Ok(Found::whole(Vec::new()))
    }
    fn probe(&self, _: &Instance, _: &RouteId) -> Read<Probe> {
        Err(ReadFault::new(FaultKind::Undetermined, "not_asked"))
    }
    fn list(&self, _: &Scope) -> Read<Found<Listing>> {
        Ok(Found::whole(Vec::new()))
    }
    fn scan(&self, _: &Scope, _: Time) -> Read<Found<Seen>> {
        Ok(Found::whole(Vec::new()))
    }
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        self.pass(1.0);
        requests.iter().map(|_| Ok(self.look())).collect()
    }
    /// The turn asked about is answered for whichever it is: the failed one failed, an old one was completed, ours runs and has its
    /// place once it is `placed`.
    fn history(&self, request: &HistoryRequest) -> Read<History> {
        let place = |index| Position {
            history: self.stop.position().history.clone(),
            index: Sequence::new(index).unwrap(),
        };
        let stands = |named: &TurnId| {
            if EventId::of(named) == *self.stop.failed() {
                (TurnOutcome::Failed, Some(self.stop.position().clone()))
            } else if *named == turn(9) {
                (TurnOutcome::Completed, Some(place((1 << 40) + 3)))
            } else {
                let ours = place((2 << 40) + 9);
                (TurnOutcome::Running, self.placed.get().then_some(ours))
            }
        };
        let ended = |turn: &TurnId| TurnEnd {
            outcome: stands(turn).0,
            position: Answer::of(stands(turn).1, "not_projected"),
            progress: Answer::Known(false),
            joined: Answer::Known(Joined::Nobody),
            ended_at: Answer::of(None, "not_said"),
            only_compacted: Answer::Known(false),
        };
        let messages = self.did.borrow();
        let ours = messages.iter().map(|did| MarkerRow {
            turn: Some(5),
            ordinal: Some((2 << 40) + 9),
            client: did.text.contains(CLIENT).then_some(CLIENT),
            marked: did.text.contains(MARKER),
            starts_turn: true,
        });
        Ok(History {
            later: car_machine::app::error::Answer::Unknown(
                car_machine::app::error::Reason::NOT_LOOKED_AT,
            ),
            conversation: request.conversation.clone(),
            messages: arrivals(&self.conversation, &ours.collect::<Vec<_>>()),
            outcome: Answer::of(request.outcome_of.as_ref().map(ended), "no_turn"),
        })
    }
}

impl Sender for App {
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        self.pass(2.0);
        let (check, route) = (request.check, request.route);
        let made = if route.action == ActionKind::StartProcess {
            sending::queue(check, &self.stop, &self.home)
        } else {
            // The helper is opened and `thread/resume` asked before the guard (headless.rs).
            self.helpers.set(self.helpers.get() + 1);
            sending::one_shot(check, &self.stop, route, request.proof)
        };
        let end = match route.lifetime {
            Lifetime::Expires(life) => Time::new(request.now.seconds() + life.as_secs_f64()),
            _ => None,
        };
        let made = made.and_then(|made| Prepared::new(request, made.act().clone(), None, end));
        if made.is_err() {
            self.close(route.action == ActionKind::WriteRequest);
        }
        made.map_err(|_| ReadFault::new(FaultKind::Undetermined, "not_prepared"))
    }

    fn drop_prepared(&self, prepared: Prepared) {
        self.close(matches!(prepared.act(), Act::Write(_)));
    }

    fn receipt(&self, _: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        let text = String::from_utf8_lossy(reply.bytes);
        let ids = car_machine::app::kit::fake::SPEC.identities;
        let queued = text
            .strip_prefix("Queued message ")
            .filter(|_| reply.exit == Some(0))
            .and_then(|rest| ids.receipt(rest.split_once(' ')?.0))
            .map(|id| Receipt::Accepted(Some(id)));
        let began = || {
            let row: serde_json::Value = serde_json::from_str(&text).ok()?;
            let turn = TurnId::read(P, row["turn"]["id"].as_str()?)?;
            Some(Receipt::Began(turn))
        };
        Answer::of(queued.or_else(began), "queue_response_unconfirmed")
    }
}

impl Meter for App {
    fn usage(&self, _: &Scope, quota: &QuotaKey) -> Read<Usage> {
        let live = Reply::of(vec![("codex:primary", 0.0, None)]).live();
        Ok(Usage {
            quota: quota.clone(),
            live: Answer::Known(Live {
                read_at: self.now(),
                ..live
            }),
            last_stop: Found::whole(Vec::new()),
            paid: Answer::of(None, "not_said"),
        })
    }
}

impl Pending for App {
    fn drop_withdrawal(&self, _: car_machine::app::traits::Withdrawal) {}
    fn pending(&self, _: &Conversation) -> Read<Found<PendingItem>> {
        let coverage = if self.waiting_unread.get() {
            Coverage::Partial(Reason::new("queue_unread"))
        } else {
            Coverage::Whole
        };
        Ok(Found {
            items: self.waiting.borrow().clone(),
            coverage,
        })
    }
    fn withdraw(&self, _: &PendingItem) -> Read<Withdrawal> {
        Err(ReadFault::new(FaultKind::Undetermined, "not_asked"))
    }
}
