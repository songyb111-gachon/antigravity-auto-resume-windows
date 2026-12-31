//! Codex's own shapes, each copied by hand from the line named beside it, and what an honest part makes of them.
use car_machine::app::error::{Answer, Found, Reason};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::spec::*;
use std::time::Duration;

pub const P: ProductId = ProductId::Codex;
pub const POOL: PoolId = PoolId::lit("codex");
pub const STOP: f64 = 1_800_000_000.0;
pub const MARKER: &str = "[codex-auto-resume:0123456789abcdef]";
/// `ids::continuation_client_id`: the core derives it from the interruption's id, before the claim (car-engine/src/delivery.rs:52).
pub const CLIENT: &str = "00000000-0000-5000-8000-00000000c11e";

pub const QUEUE: RouteSpec = RouteSpec {
    id: RouteId::lit("queue"),
    surface: SurfaceId::lit("desktop"),
    edition: Edition::Standard,
    action: ActionKind::StartProcess,
    lifetime: Lifetime::UntilWithdrawn,
    arrives_as: Origin::User,
    owner: Ownership::Exact,
    words: true,
    max_chars: 30_000, // PROMPT_SEND_LIMIT, car-policy/src/classify/continuation.rs:50
    as_argument: true,
    look_age: None, // in no line of the core: its guard compares nothing with the time of the last look
    reply_wait: Some(Duration::from_secs(45)), // SEND_SECONDS, car-codex/src/transport/mod.rs:53
    time_left: None, // a queued message has no end
    evidence: &[EvidenceId::lit("queue_route")],
};

/// `HeadlessRun::resume` (headless.rs of the other workspace): one turn on a server of our own, for a
/// conversation nobody holds. Nothing of it waits in the app.
pub const ONE_SHOT: RouteSpec = RouteSpec {
    id: RouteId::lit("one_shot"),
    surface: SurfaceId::lit("desktop"),
    edition: Edition::Advanced,
    action: ActionKind::WriteRequest,
    lifetime: Lifetime::AtTheStop,
    arrives_as: Origin::User,
    owner: Ownership::Closed,
    words: true,
    max_chars: 30_000,
    as_argument: false,
    look_age: None,
    reply_wait: Some(Duration::from_secs(25)), // RECEIVE_SECONDS of its session
    time_left: None,
    evidence: &[EvidenceId::lit("queue_route")],
};

pub fn uuid(kind: u32, number: u32) -> String {
    format!("{kind:08x}-0000-4000-8000-{number:012x}")
}

pub fn at(seconds: f64) -> Time {
    Time::new(seconds).expect("time")
}

pub fn conversation(number: u32) -> Conversation {
    let scope = Scope {
        surface: SurfaceId::lit("desktop"),
        root: RootId::standard(P),
    };
    Conversation::new(scope, ConversationId::read(P, &uuid(1, number)).unwrap()).unwrap()
}

pub fn turn(number: u32) -> TurnId {
    TurnId::read(P, &uuid(2, number)).unwrap()
}

// ------------------------------------------------------------------------------------------------ Codex's shapes
/// `LocalSource::latest` (car-codex/src/source/chain.rs:267) as `normalize` gives it (car-codex/src/values.rs:147), with
/// `turn_progress` (source/turns.rs:220) and `choose_reset` (payload.rs:257). The place is the composite ordinal.
pub struct Turn {
    pub turn: u32,
    pub ordinal: i64,
    pub status: &'static str,
    pub category: &'static str,
    pub retry_after: Option<u64>,
    pub progress: Option<bool>,
    pub reset: Option<(f64, &'static str)>,
    /// `choose_reset`: more than one window could be the one (payload.rs:334).
    pub uncertain: bool,
    /// `failure_snapshot`: what the file says of the windows just before the error (car-engine/src/detect.rs:380).
    pub snapshot: Option<Reply>,
}

pub fn stopped(category: &'static str) -> Turn {
    Turn {
        turn: 1,
        ordinal: (2 << 40) + 7,
        status: "failed",
        category,
        retry_after: None,
        progress: Some(false),
        reset: None,
        uncertain: false,
        snapshot: None,
    }
}

/// `latest_failures` (source/failed.rs:14), for a conversation that is taken.
pub fn failure(of: &Conversation, row: &Turn) -> Failure {
    let failed = turn(row.turn);
    Failure {
        occurrence: Occurrence::new(
            of.clone(),
            EventId::of(&failed),
            Answer::Known(failed),
            Position {
                history: HistoryId::of(of.id()),
                index: Sequence::new(row.ordinal).unwrap(),
            },
            at(STOP), // completed_at goes into the interruption's id
            Answer::Known(at(STOP)),
        )
        .expect("one product"),
        category: CategoryId::lit(row.category),
        code: None,
        retry_after: row.retry_after.map(Duration::from_secs),
        reset: Answer::of(row.reset.map(|(when, _)| Reset::At(at(when))), "no_hint"),
        window: Answer::of(row.reset.map(|(_, which)| WindowId::lit(which)), "no_hint"),
        blocked_pool: Answer::Known(POOL),
        conversation_pool: Answer::Known(POOL),
        progress: Answer::of(row.progress, "turn_unread"),
        uncertain: row.uncertain,
        started_at: Answer::Known(at(STOP - 60.0)),
        usage_then: match &row.snapshot {
            Some(reply) => Answer::Known(reply.live()),
            None => Answer::of(None, "no_snapshot"),
        },
    }
}

/// What the core asks before a send: `latest`, `loaded` (transport/mod.rs:493) or `holder` (transport/mod.rs:557), and
/// `later_turns` (source/queue.rs:149). `None` for `newest` is a conversation `latest` gives nothing for.
pub fn look(of: &Conversation, newest: Option<&Turn>, loaded: &str, later: Later) -> Check {
    Check {
        conversation: of.clone(),
        stop: Anchor {
            event: EventId::of(&turn(1)),
            index: Sequence::new((2 << 40) + 7).unwrap(),
        },
        instance: Answer::of(None, "not_asked"),
        history: Answer::Known(HistoryId::of(of.id())),
        account: Answer::of(None, "never_kept"), // car-codex/src/usage.rs:39
        pool: Answer::Known(POOL),
        current: Answer::of(
            newest.map(|row| EventId::of(&turn(row.turn))),
            "no_such_conversation",
        ),
        owner: match loaded {
            "loaded" => Answer::Known(Ownership::Exact),
            // "ours": the one holder is a helper this process started (`own_holder`, car-codex/src/pairing.rs:887).
            "notLoaded" | "none" | "ours" => Answer::Known(Ownership::Closed),
            "elsewhere" | "session" => Answer::Known(Ownership::Elsewhere),
            "gone" => Answer::Known(Ownership::Gone),
            _ => Answer::of(None, "loaded_state_unknown"),
        },
        running: Answer::of(
            newest.map(|row| row.status == "inProgress"),
            "no_such_conversation",
        ),
        later: Answer::Known(later),
        app_continues: Answer::Known(false),
        task: TaskFacts {
            print: Answer::of(None, "not_asked"),
            context_tokens: Answer::of(None, "not_asked"),
        },
        view: View::Newest,
        observed_at: at(STOP + 100.0),
    }
}

/// `parse_usage`'s reply (car-codex/src/usage.rs:40): used percent and reset of each window, and the two words of a bucket that
/// make usage unavailable whatever the windows say (usage.rs:130 and :171).
pub struct Reply {
    pub windows: Vec<(&'static str, f64, Option<f64>)>,
    pub spend_control_reached: bool,
    pub rate_limit_reached: bool,
}

impl Reply {
    pub fn of(windows: Vec<(&'static str, f64, Option<f64>)>) -> Self {
        Self {
            windows,
            spend_control_reached: false,
            rate_limit_reached: false,
        }
    }

    /// `available`, as the Codex core decides it.
    pub fn available(&self) -> bool {
        !self.spend_control_reached
            && !self.rate_limit_reached
            && self.windows.iter().all(|(_, used, _)| *used < 100.0)
    }

    /// Every window as Codex wrote it. Over 100 percent used is nothing left.
    pub fn live(&self) -> Live {
        let window = |(id, used, reset): &(&'static str, f64, Option<f64>)| Window {
            length: car_machine::app::error::Answer::Unknown(
                car_machine::app::error::Reason::NOT_LOOKED_AT,
            ),
            used_percent: car_machine::app::error::Answer::Unknown(
                car_machine::app::error::Reason::NOT_LOOKED_AT,
            ),
            id: Answer::Known(WindowId::lit(id)),
            remaining: Answer::of(
                Remaining::share((1.0 - used / 100.0).max(0.0)),
                "not_a_share",
            ),
            reset: Answer::of(reset.map(|when| Reset::At(at(when))), "not_said"),
        };
        Live {
            windows: self.windows.iter().map(window).collect(),
            blocked: Answer::Known(if self.spend_control_reached {
                Some(Reason::new("spend_control_reached"))
            } else {
                let reached = self.rate_limit_reached;
                reached.then_some(Reason::new("rate_limit_reached"))
            }),
            read_at: at(STOP + 90.0),
        }
    }
}

/// `marker_row` (car-codex/src/payload.rs:143): turn and ordinal are null while the turn is not projected yet.
pub struct MarkerRow {
    pub turn: Option<u32>,
    pub ordinal: Option<i64>,
    pub client: Option<&'static str>,
    pub marked: bool,
    pub starts_turn: bool,
}

pub fn message(of: &Conversation, row: &MarkerRow) -> Message {
    let place = row.ordinal.and_then(Sequence::new).map(|index| Position {
        history: HistoryId::of(of.id()),
        index,
    });
    Message {
        turn: Answer::of(row.turn.map(turn), "not_projected"),
        position: Answer::of(place, "not_projected"),
        origin: Answer::Known(Origin::User),
        markers: Marker::read(P, MARKER)
            .into_iter()
            .filter(|_| row.marked)
            .collect(),
        client_id: row.client.and_then(|id| ClientId::read(P, id)),
        starts_turn: Answer::Known(row.starts_turn),
    }
}

/// `marker_rows` (source/queue.rs:38).
pub fn arrivals(of: &Conversation, rows: &[MarkerRow]) -> Found<Message> {
    Found::whole(rows.iter().map(|row| message(of, row)).collect())
}

/// `queue_row` and `queued_rows` (source/queue.rs:73 and :105): the app's own queue, everybody's.
pub fn queued(of: &Conversation, number: u32, marked: bool) -> PendingItem {
    let ids = IdentitySpec {
        product: P,
        roots: &[Form::Hex(64)],
        account: None,
        receipt: Some(Form::Uuid),
    };
    PendingItem {
        words_hash: car_machine::app::error::Answer::Unknown(
            car_machine::app::error::Reason::NOT_LOOKED_AT,
        ),
        conversation: of.clone(),
        id: ids.receipt(&uuid(3, number)).unwrap(),
        marker: Answer::Known(Marker::read(P, MARKER).filter(|_| marked)),
        client_id: None,
        taken: Answer::Known(false),
    }
}
