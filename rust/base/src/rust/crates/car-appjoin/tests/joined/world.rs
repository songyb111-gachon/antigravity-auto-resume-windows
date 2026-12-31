//! A made-up app in memory that lives on while the engine works: turns begin and end, a clock runs, a reply gets lost.

use car_appjoin::hands::{Answering, Did, Hands, Reply};
use car_appjoin::{App, Filled};
use car_machine::app::error::{FaultKind, Read, ReadFault};
use car_machine::app::evidence::{Conversation, Ownership, Scope, TurnOutcome};
use car_machine::app::ids::*;
use car_machine::app::kit::fake::SPEC as BASE;
use car_machine::app::spec::*;
use car_machine::app::traits::{Application, Undo};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

// The store writes the selected product's marker. The reader must check that same product.
pub const P: ProductId = ProductId::THIS;
// The store validates the pool before a waiting record can be read back.
// Keep the single-pool and two-pool fixtures distinct on unrestricted stores.
const NAMES: (&str, &str, &str, &str) = match car_machine::domain::profiles::THIS.pools {
    [] => ("plan", "one", "two", "premium"),
    [first, second, ..] => (first, first, second, first),
    _ => panic!("joined needs two independent pools"),
};
pub const PLAN: &str = NAMES.0;
pub const FIRST_POOL: &str = NAMES.1;
pub const SECOND_POOL: &str = NAMES.2;
pub const BUCKET: &str = NAMES.3;

pub const SPEC: Spec = Spec {
    quotas: &[QuotaSpec {
        pool: PoolId::lit(PLAN),
        ..BASE.quotas[0]
    }],
    product: &ProductSpec {
        id: P,
        ..*BASE.product
    },
    identities: &IdentitySpec {
        product: P,
        ..*BASE.identities
    },
    ..BASE
};
/// The first stop, and when its limit ends.
pub const STOP: f64 = 1_800_000_000.0;
pub const RESET: f64 = STOP + 3_600.0;

pub fn uuid(kind: u32, number: u32) -> String {
    format!("{kind:08x}-0000-4000-8000-{number:012x}")
}

pub fn at(seconds: f64) -> Time {
    Time::new(seconds).unwrap()
}

/// The time here. The store wants a clock it could hand to another thread.
#[derive(Clone)]
pub struct Clock(Arc<AtomicU64>);

impl Clock {
    fn new(seconds: f64) -> Self {
        Self(Arc::new(AtomicU64::new(seconds.to_bits())))
    }
    pub fn get(&self) -> f64 {
        f64::from_bits(self.0.load(Ordering::Relaxed))
    }
    pub fn set(&self, seconds: f64) {
        self.0.store(seconds.to_bits(), Ordering::Relaxed);
    }
}

/// Two pools with two windows each, and a written reset where nothing can be read: Antigravity's rules.
pub static TWO: Spec = Spec {
    failures: &[
        FailureRule {
            category: CategoryId::lit("usage_limit"),
            kind: FailureKind::Limit,
            minimum: Duration::ZERO,
        },
        FailureRule {
            category: CategoryId::lit("server_5xx"),
            kind: FailureKind::Transient,
            minimum: Duration::ZERO,
        },
        FailureRule {
            category: UNKNOWN_CATEGORY,
            kind: FailureKind::Unknown,
            minimum: Duration::ZERO,
        },
    ],
    quotas: &[
        QuotaSpec {
            pool: PoolId::lit(FIRST_POOL),
            windows: WINDOWS,
            paid: PaidRule::WrittenReset,
        },
        QuotaSpec {
            pool: PoolId::lit(SECOND_POOL),
            windows: WINDOWS,
            paid: PaidRule::WrittenReset,
        },
    ],
    ..SPEC
};
const WINDOWS: &[WindowSpec] = &[
    WindowSpec {
        id: WindowId::lit("5h"),
        span: None,
    },
    WindowSpec {
        id: WindowId::lit("weekly"),
        span: None,
    },
];
pub static ONE: Spec = SPEC;
pub static HEX: Spec = Spec {
    identities: &IdentitySpec {
        receipt: Some(Form::Hex(32)),
        ..*SPEC.identities
    },
    ..SPEC
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Call {
    Discover,
    Probe,
    List,
    Scan,
    Check,
    History,
    Counts,
    Prepare,
    Receipt,
    Usage,
    Pending,
    Withdraw,
    Activity,
}

impl Call {
    pub const ALL: [Self; 13] = [
        Self::Discover,
        Self::Probe,
        Self::List,
        Self::Scan,
        Self::Check,
        Self::History,
        Self::Counts,
        Self::Prepare,
        Self::Receipt,
        Self::Usage,
        Self::Pending,
        Self::Withdraw,
        Self::Activity,
    ];
}

pub const FAULTS: [FaultKind; 6] = [
    FaultKind::Unavailable,
    FaultKind::Malformed,
    FaultKind::Changed,
    FaultKind::UnsupportedVersion,
    FaultKind::Io,
    FaultKind::Undetermined,
];

#[derive(Clone, Debug)]
pub struct Turn {
    pub turn: TurnId,
    pub event: EventId,
    pub index: i64,
    pub outcome: TurnOutcome,
    pub marker: Option<Marker>,
    pub began: f64,
    pub ended: Option<f64>,
    pub reset: Option<f64>,
    /// Whether it did anything.
    pub did: bool,
}

pub struct Item {
    pub id: String,
    pub marker: Option<Marker>,
}

/// One conversation.
pub struct Talk {
    pub conversation: Conversation,
    pub turns: Vec<Turn>,
    pub waits: Vec<Item>,
    pub owner: Ownership,
    pub kind: &'static str,
    pub pool: &'static str,
}

/// One pool: whether the app tells what is left of it, how much, and what the next reset is.
#[derive(Clone, Copy)]
pub struct Pool {
    pub told: bool,
    pub left: f64,
    pub reset: f64,
}

/// What comes of an act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    Taken,
    Began,
    Refused,
    /// Words nobody knows. The message arrived.
    Strange,
    /// Nothing comes back, and whether the message arrived.
    Silent(bool),
    Untouched,
    /// The hand itself could not tell, and whether the message arrived.
    Unclear(bool),
}

type Hook = (Call, u32, Box<dyn FnOnce(&World)>);

pub struct World {
    pub spec: &'static Spec,
    pub clock: Clock,
    pub sample: Cell<Option<f64>>,
    pub scope: Scope,
    pub talks: RefCell<Vec<Talk>>,
    pub pools: RefCell<BTreeMap<&'static str, Pool>>,
    /// The process that serves everything here.
    pub process: Cell<Option<(u32, f64)>>,
    /// Whether the app takes an arriving message at once, or lets it wait.
    pub takes_at_once: Cell<bool>,
    pub copied_by_plugin: Cell<bool>,
    pub dedicated: Cell<bool>,
    /// Whether a stop has another name than the turn it ended.
    pub apart: Cell<bool>,
    pub answers: Cell<Answers>,
    /// Every act: when, and its bytes.
    pub acts: RefCell<Vec<(f64, String)>>,
    pub undone: Cell<u32>,
    pub prepared: Cell<i32>,
    pub reserved: Cell<Option<f64>>,
    pub elapsed_extra: Cell<f64>,
    /// The fault of a call, at every time or at the n-th call of all.
    pub faults: RefCell<BTreeMap<Call, FaultKind>>,
    pub fault_at: Cell<Option<(u32, FaultKind)>>,
    pub calls: Cell<u32>,
    pub counts: RefCell<BTreeMap<Call, u32>>,
    pub hooks: RefCell<Vec<Hook>>,
    /// Facts the app does not tell, by name.
    pub blank: RefCell<BTreeSet<&'static str>>,
    pub partial: RefCell<BTreeSet<Call>>,
    pub evidence: Cell<bool>,
    pub names: Cell<u32>,
}

impl World {
    pub fn new(spec: &'static Spec) -> Rc<Self> {
        let pool = Pool {
            told: true,
            left: 0.0,
            reset: RESET,
        };
        let pools = spec.quotas.iter().map(|quota| (quota.pool.as_str(), pool));
        Rc::new(Self {
            spec,
            sample: Cell::new(None),
            clock: Clock::new(STOP + 1.0),
            scope: Scope {
                surface: SurfaceId::lit("app"),
                root: RootId::standard(P),
            },
            talks: RefCell::default(),
            pools: RefCell::new(pools.collect()),
            process: Cell::new(Some((41, STOP - 1000.0))),
            takes_at_once: Cell::new(true),
            copied_by_plugin: Cell::new(false),
            dedicated: Cell::new(false),
            apart: Cell::new(false),
            answers: Cell::new(Answers::Taken),
            acts: RefCell::default(),
            undone: Cell::new(0),
            prepared: Cell::new(0),
            reserved: Cell::new(None),
            elapsed_extra: Cell::new(0.0),
            faults: RefCell::default(),
            fault_at: Cell::new(None),
            calls: Cell::new(0),
            counts: RefCell::default(),
            hooks: RefCell::default(),
            blank: RefCell::default(),
            partial: RefCell::default(),
            evidence: Cell::new(true),
            names: Cell::new(100),
        })
    }

    /// A new conversation whose first turn stopped at a used-up limit. Returns its id.
    pub fn stopped(&self, number: u32, pool: &'static str) -> String {
        let id = ConversationId::read(P, &uuid(1, number)).unwrap();
        let conversation = Conversation::new(self.scope.clone(), id).unwrap();
        self.talks.borrow_mut().push(Talk {
            conversation,
            turns: Vec::new(),
            waits: Vec::new(),
            owner: Ownership::Exact,
            kind: "persons",
            pool,
        });
        let thread = uuid(1, number);
        self.begin(&thread, None, STOP - 60.0);
        self.end(&thread, TurnOutcome::Failed, STOP, Some(RESET), true);
        thread
    }

    pub fn with<T>(&self, thread: &str, ask: impl FnOnce(&mut Talk) -> T) -> T {
        let mut talks = self.talks.borrow_mut();
        let mut found = talks
            .iter_mut()
            .filter(|one| one.conversation.id().as_str() == thread);
        ask(found.next().expect("a conversation of this world"))
    }

    pub fn name(&self) -> u32 {
        self.names.set(self.names.get() + 1);
        self.names.get()
    }

    /// A turn begins: a person's, or ours by its marker.
    pub fn begin(&self, thread: &str, marker: Option<Marker>, began: f64) {
        let number = self.name();
        let event = if self.apart.get() {
            uuid(3, number)
        } else {
            uuid(2, number)
        };
        self.with(thread, |talk| {
            let index = 10 * (1 + talk.turns.len() as i64);
            talk.turns.push(Turn {
                turn: TurnId::read(P, &uuid(2, number)).unwrap(),
                event: EventId::read(P, &event).unwrap(),
                index,
                outcome: TurnOutcome::Running,
                marker,
                began,
                ended: None,
                reset: None,
                did: false,
            });
        });
    }

    /// The newest turn ends.
    pub fn end(
        &self,
        thread: &str,
        outcome: TurnOutcome,
        ended: f64,
        reset: Option<f64>,
        did: bool,
    ) {
        self.with(thread, |talk| {
            let last = talk.turns.last_mut().unwrap();
            (last.outcome, last.ended, last.reset, last.did) = (outcome, Some(ended), reset, did);
        });
    }

    /// The app takes up the first message that waits.
    pub fn take_up(&self, thread: &str) {
        let item = self.with(thread, |talk| talk.waits.remove(0));
        self.begin(thread, item.marker, self.clock.get());
    }

    /// Our message arrives: it waits, or its turn begins.
    fn arrive(&self, text: &str) -> String {
        let thread = text.split(' ').next().unwrap().to_owned();
        let token = text.rsplit(['\n', ' ']).next().unwrap();
        let marker = Marker::read(P, token);
        assert!(marker.is_some(), "no marker at the end of {text}");
        let mut id = uuid(4, self.name());
        if self.spec.identities.receipt == Some(Form::Hex(32)) {
            id.retain(|c| c != '-');
        }
        if self.takes_at_once.get() {
            self.begin(&thread, marker, self.clock.get());
        } else {
            let item = Item {
                id: id.clone(),
                marker,
            };
            self.with(&thread, |talk| talk.waits.push(item));
        }
        id
    }

    pub fn pass(&self, seconds: f64) {
        self.clock.set(self.clock.get() + seconds);
    }

    pub fn sent(&self) -> usize {
        self.acts.borrow().len()
    }

    pub fn told(&self, name: &'static str) -> bool {
        !self.blank.borrow().contains(name)
    }

    pub fn count(&self, call: Call) -> u32 {
        self.counts.borrow().get(&call).copied().unwrap_or(0)
    }

    /// Do `what` at the n-th next `call`, before it is answered.
    pub fn when(&self, call: Call, nth: u32, what: impl FnOnce(&World) + 'static) {
        let nth = self.count(call) + nth;
        self.hooks.borrow_mut().push((call, nth, Box::new(what)));
    }

    /// Every question goes through here: it is counted, a hook runs, and the fault that is set for it is its answer.
    pub fn gate(&self, call: Call) -> Read<()> {
        self.calls.set(self.calls.get() + 1);
        let nth = {
            let mut counts = self.counts.borrow_mut();
            let count = counts.entry(call).or_insert(0);
            *count += 1;
            *count
        };
        let due = {
            let mut hooks = self.hooks.borrow_mut();
            let at = hooks
                .iter()
                .position(|(one, when, _)| *one == call && *when == nth);
            at.map(|at| hooks.remove(at).2)
        };
        if let Some(due) = due {
            due(self);
        }
        let set = self.faults.borrow().get(&call).copied();
        let here = self
            .fault_at
            .get()
            .filter(|(at, _)| *at == self.calls.get());
        match set.or(here.map(|(_, kind)| kind)) {
            Some(kind) => Err(ReadFault::new(kind, "made_fault")),
            None => Ok(()),
        }
    }
}

/// The world as the adapter is given it.
pub struct Lent(pub Rc<World>);

impl App for Lent {
    fn rules(&self) -> car_appjoin::Rules {
        car_appjoin::Rules {
            reusable_steps: !self.0.told("step_identity"),
            sample_age: std::ptr::eq(self.0.spec, &TWO).then_some(Duration::from_secs(300)),
            lifted_limit: std::ptr::eq(self.0.spec, &TWO),
            allow_anonymous: !self.0.told("allow_anonymous"),
            no_queue: !self.0.told("no_queue"),
            exclusive_claim: !self.0.told("exclusive"),
            refresh_delay: Some(Duration::from_secs(15)),
            windows: &[car_appjoin::WindowLabel {
                pool: PLAN,
                id: "5h",
                bucket: BUCKET,
                slot: "primary",
            }],
        }
    }

    fn step_identity(
        &self,
        seen: &car_machine::app::evidence::Check,
    ) -> car_machine::app::error::Answer<Time> {
        let began = self.0.with(seen.conversation.id().as_str(), |talk| {
            talk.turns.last().unwrap().began
        });
        car_machine::app::error::Answer::of(
            self.0.told("identity").then(|| at(began)),
            "no_identity",
        )
    }

    fn safe_relay_cleanup(&self) -> bool {
        self.0.dedicated.get()
    }

    fn with(&self, ask: &mut dyn FnMut(&Application<'_>)) {
        let world: &World = &self.0;
        let blank = |part: &'static str| !world.told(part);
        ask(&Application {
            reader: (!blank("reader")).then_some(world),
            sender: (!blank("sender")).then_some(world),
            meter: (!blank("meter")).then_some(world),
            pending: (!blank("pending_part")).then_some(world),
            activity: (!blank("activity_part")).then_some(world),
        });
    }
}

#[path = "relay.rs"]
mod relay;

pub struct FakeHands(pub Rc<World>);

struct Late(Option<Vec<u8>>);

impl Answering for Late {
    fn reply(self: Box<Self>, _wait: Duration) -> Option<Reply> {
        self.0.map(|bytes| Reply { bytes, exit: None })
    }
}

impl Hands for FakeHands {
    fn act(&self, what: &Filled) -> Did {
        let world = &self.0;
        let Filled::Write { body, .. } = what else {
            panic!("this app is written to");
        };
        let text = String::from_utf8(body.clone()).unwrap();
        let answers = world.answers.get();
        if answers == Answers::Untouched {
            return Did::Untouched("hand_empty");
        }
        let now = world.clock.get();
        world.acts.borrow_mut().push((now, text.clone()));
        if !world.told("deferred") {
            return relay::hand_over(world, text);
        }
        let arrives = !matches!(
            answers,
            Answers::Refused | Answers::Silent(false) | Answers::Unclear(false)
        );
        let id = if arrives {
            world.arrive(&text)
        } else {
            String::new()
        };
        let reply = match answers {
            Answers::Taken => format!("taken {id}"),
            Answers::Began => "began".to_owned(),
            Answers::Refused => "refused".to_owned(),
            Answers::Strange => "what is this".to_owned(),
            Answers::Silent(_) => return Did::Done(Box::new(Late(None))),
            Answers::Unclear(_) => return Did::Unclear("pipe_broke"),
            Answers::Untouched => unreachable!(),
        };
        Did::Done(Box::new(Late(Some(reply.into_bytes()))))
    }

    fn undo(&self, undo: &Undo, wait: Duration) {
        self.cancel(undo, wait);
    }

    fn cancel(&self, undo: &Undo, _wait: Duration) -> bool {
        let Undo::Ask(ask) = undo else {
            self.0.undone.set(self.0.undone.get() + 1);
            self.0.with(&uuid(1, 1), |talk| talk.waits.clear());
            return true;
        };
        let car_machine::app::traits::Piece::Fixed(text) = &ask.body.pieces[0] else {
            panic!("a withdrawal is fixed text");
        };
        let mut words = text.split(' ').skip(1);
        let (thread, id) = (words.next().unwrap(), words.next().unwrap());
        self.0.undone.set(self.0.undone.get() + 1);
        self.0.with(thread, |talk| {
            let before = talk.waits.len();
            talk.waits.retain(|item| item.id != id);
            talk.waits.len() + 1 == before
        })
    }
}
