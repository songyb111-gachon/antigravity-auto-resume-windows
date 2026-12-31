//! A made-up application in memory: three conversations that stopped, one whose later rows are damaged, one whose owner nobody
//! sees, one that went on and one that cannot be read. It passes every check of [`super::run`], and each [`Mistake`] fails the one it is named for.

use super::{KnownReply, World};
use crate::app::error::{Answer, FaultKind, Found, Read, ReadFault, Reason};
use crate::app::evidence::*;
use crate::app::ids::*;
use crate::app::spec::*;
use crate::app::traits::*;
use std::cell::Cell;

mod tables;
pub use tables::SPEC;

/// One mistake a part could make, one for each [`super::KitCheck`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mistake {
    /// It answers for a root where no app is as if it were there.
    PresentEverywhere,
    /// It gives an ordinary value where it could not tell.
    FillsGaps,
    /// It leaves a failed read out of its answers, so that the next one stands in its place.
    ShiftsAnswers,
    /// It names a stop anew at every look.
    RenamesStops,
    /// It leaves an unreadable conversation out of its scan.
    HidesUnread,
    /// It uses a category that its product has no rule for.
    OwnWord,
    /// It takes any reply for a receipt.
    TakesEveryReply,
}

impl Mistake {
    pub const ALL: [Self; 7] = [
        Self::PresentEverywhere,
        Self::FillsGaps,
        Self::ShiftsAnswers,
        Self::RenamesStops,
        Self::HidesUnread,
        Self::OwnWord,
        Self::TakesEveryReply,
    ];
}

const PRODUCT: ProductId = ProductId::Codex;
const POOL: PoolId = PoolId::lit("plan");
const WORKS: EvidenceId = EvidenceId::lit("F-1");
const PERSONS: KindId = KindId::lit("persons");

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Stopped,
    Damaged,
    Unseen,
    WentOn,
    Unreadable,
}

struct Row {
    conversation: Conversation,
    event: EventId,
    index: Sequence,
    shape: Shape,
}

/// The made-up application. `mistake` is what it does wrong, if anything.
pub struct Fake {
    mistake: Option<Mistake>,
    scope: Scope,
    nowhere: Scope,
    now: Time,
    rows: Vec<Row>,
    looks: Cell<u32>,
    prepared: Cell<u32>,
}

fn uuid(kind: u32, number: u32) -> String {
    format!("{kind:08x}-0000-4000-8000-{number:012x}")
}

impl Fake {
    /// `None` only if one of its own names were badly spelled.
    pub fn new(mistake: Option<Mistake>) -> Option<Self> {
        let surface = SurfaceId::lit("app");
        let scope = Scope {
            surface: surface.clone(),
            root: RootId::standard(PRODUCT),
        };
        let nowhere = Scope {
            surface,
            root: SPEC.identities.root(&"0".repeat(64))?,
        };
        let shapes = [
            Shape::Stopped,
            Shape::Unreadable,
            Shape::Stopped,
            Shape::Damaged,
            Shape::Stopped,
            Shape::WentOn,
            Shape::Unseen,
        ];
        let mut rows = Vec::new();
        for (number, shape) in (1u32..).zip(shapes) {
            let id = ConversationId::read(PRODUCT, &uuid(1, number))?;
            rows.push(Row {
                conversation: Conversation::new(scope.clone(), id)?,
                event: EventId::read(PRODUCT, &uuid(2, number))?,
                index: Sequence::new(i64::from(number) * 10)?,
                shape,
            });
        }
        Some(Self {
            mistake,
            scope,
            nowhere,
            now: Time::new(1_800_000_000.0)?,
            rows,
            looks: Cell::new(0),
            prepared: Cell::new(0),
        })
    }

    pub fn application(&self) -> Application<'_> {
        Application {
            reader: Some(self),
            sender: Some(self),
            meter: Some(self),
            pending: Some(self),
            activity: Some(self),
        }
    }

    /// The world this application lives in, for [`super::run`].
    pub fn world(&self) -> World<'_> {
        let requests = |shape| {
            self.rows
                .iter()
                .filter(|row| row.shape == shape)
                .map(|row| CheckRequest {
                    conversation: row.conversation.clone(),
                    stop: Anchor {
                        event: row.event.clone(),
                        index: row.index,
                    },
                    not_older_than: self.now,
                })
                .collect::<Vec<_>>()
        };
        World {
            spec: &SPEC,
            edition: Edition::Standard,
            application: self.application(),
            scope: self.scope.clone(),
            nowhere: self.nowhere.clone(),
            since: Time::new(0.0).unwrap_or(self.now),
            stopped: requests(Shape::Stopped),
            now: self.now,
            gaps: requests(Shape::Damaged),
            unclear: requests(Shape::Unseen),
            over: requests(Shape::WentOn),
            unreadable: requests(Shape::Unreadable)
                .into_iter()
                .map(|request| request.conversation)
                .collect(),
            quotas: vec![QuotaKey {
                owner: Answer::of(None, "not_said"),
                pool: POOL,
            }],
            replies: [
                (b"taken".as_slice(), Some(Receipt::Accepted(None))),
                (b"what is this", None),
            ]
            .map(|(bytes, receipt)| KnownReply {
                route: RouteId::lit("queue"),
                reply: WireReply { bytes, exit: None },
                receipt,
            })
            .to_vec(),
            unread_quotas: vec![QuotaKey {
                owner: Answer::of(None, "not_said"),
                pool: PoolId::lit("another"),
            }],
        }
    }

    /// How many sends are prepared and neither done nor dropped.
    pub fn prepared(&self) -> u32 {
        self.prepared.get()
    }

    fn makes(&self, mistake: Mistake) -> bool {
        self.mistake == Some(mistake)
    }

    fn there(&self, scope: &Scope) -> Read<()> {
        if *scope == self.scope || self.makes(Mistake::PresentEverywhere) {
            Ok(())
        } else {
            Err(ReadFault::new(FaultKind::Unavailable, "no_app"))
        }
    }

    fn row(&self, conversation: &Conversation) -> Read<&Row> {
        self.there(conversation.scope())?;
        let mut rows = self.rows.iter();
        match rows.find(|row| row.conversation.id() == conversation.id()) {
            Some(row) if row.shape != Shape::Unreadable => Ok(row),
            Some(_) => Err(ReadFault::new(FaultKind::Malformed, "damaged")),
            None => Err(ReadFault::new(FaultKind::Unavailable, "no_conversation")),
        }
    }

    fn one(&self, request: &CheckRequest) -> Read<Check> {
        let row = self.row(&request.conversation)?;
        let later = match row.shape {
            Shape::WentOn => Answer::Known(Later::Other),
            Shape::Stopped | Shape::Unseen => Answer::Known(Later::Nothing),
            _ if self.makes(Mistake::FillsGaps) => Answer::Known(Later::Nothing),
            _ => Answer::of(None, "later_rows_damaged"),
        };
        Ok(Check {
            conversation: request.conversation.clone(),
            stop: request.stop.clone(),
            instance: Answer::of(None, "not_asked"),
            history: Answer::Known(HistoryId::of(row.conversation.id())),
            account: Answer::of(None, "not_said"),
            pool: Answer::Known(POOL),
            current: Answer::Known(row.event.clone()),
            owner: Answer::of(
                (row.shape != Shape::Unseen || self.makes(Mistake::FillsGaps))
                    .then_some(Ownership::Exact),
                "holder_not_seen",
            ),
            running: Answer::Known(false),
            later,
            app_continues: Answer::Known(false),
            task: TaskFacts {
                print: Answer::of(None, "not_said"),
                context_tokens: Answer::of(None, "not_said"),
            },
            view: View::Newest,
            observed_at: self.now,
        })
    }

    fn failure(&self, row: &Row) -> Option<Failure> {
        let look = self.looks.get();
        let failed = if self.makes(Mistake::RenamesStops) {
            EventId::read(PRODUCT, &uuid(look, 0))?
        } else {
            row.event.clone()
        };
        let word = if self.makes(Mistake::OwnWord) {
            CategoryId::lit("weekly_limit")
        } else {
            CategoryId::lit("usage_limit")
        };
        let occurrence = Occurrence::new(
            row.conversation.clone(),
            failed,
            Answer::of(None, "not_said"),
            Position {
                history: HistoryId::of(row.conversation.id()),
                index: row.index,
            },
            self.now,
            Answer::Known(self.now),
        )?;
        Some(Failure {
            occurrence,
            category: word,
            code: None,
            retry_after: None,
            reset: Answer::Known(Reset::At(self.now)),
            window: Answer::Known(WindowId::lit("5h")),
            blocked_pool: Answer::Known(POOL),
            conversation_pool: Answer::Known(POOL),
            progress: Answer::of(None, "not_said"),
            uncertain: false,
            started_at: Answer::of(None, "not_said"),
            usage_then: Answer::of(None, "not_said"),
        })
    }
}

impl Reader for Fake {
    fn discover(&self) -> Read<Found<Instance>> {
        Ok(Found::whole(vec![Instance {
            companion: crate::app::error::Answer::Unknown(crate::app::error::Reason::NOT_LOOKED_AT),
            scope: self.scope.clone(),
            build: Answer::Known(BuildId::lit("1.0")),
            process: Answer::Known(ProcessStamp::new(1, self.now)),
        }]))
    }

    fn probe(&self, instance: &Instance, _route: &RouteId) -> Read<Probe> {
        self.there(&instance.scope)?;
        Ok(Probe {
            build: instance.build.clone(),
            evidence: vec![(WORKS, Answer::Known(true))],
            observed_at: self.now,
        })
    }

    fn list(&self, scope: &Scope) -> Read<Found<Listing>> {
        self.there(scope)?;
        let listing = |row: &Row| Listing {
            conversation: row.conversation.clone(),
            project: None,
            label: SafeLabel::read("A task"),
            kind: Answer::Known(PERSONS),
            eligible: Answer::of((row.shape != Shape::Unreadable).then_some(true), "damaged"),
        };
        Ok(Found::whole(self.rows.iter().map(listing).collect()))
    }

    fn scan(&self, scope: &Scope, _since: Time) -> Read<Found<Seen>> {
        self.there(scope)?;
        self.looks.set(self.looks.get().wrapping_add(1));
        let mut seen = Vec::new();
        for row in &self.rows {
            let look = match self.row(&row.conversation) {
                Err(_) if self.makes(Mistake::HidesUnread) => continue,
                Err(fault) => Look::Unread(fault),
                Ok(row) if row.shape == Shape::WentOn => continue,
                Ok(row) => match self.failure(row) {
                    Some(failure) => Look::Failure(Box::new(failure)),
                    None => Look::Unread(ReadFault::new(FaultKind::Undetermined, "no_names")),
                },
            };
            let conversation = row.conversation.clone();
            seen.push(Seen {
                conversation,
                kind: Answer::Known(PERSONS),
                look,
            });
        }
        Ok(Found::whole(seen))
    }

    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        let answers = requests.iter().map(|request| self.one(request));
        if self.makes(Mistake::ShiftsAnswers) {
            answers.filter(Result::is_ok).collect()
        } else {
            answers.collect()
        }
    }

    fn history(&self, request: &HistoryRequest) -> Read<History> {
        let row = self.row(&request.conversation)?;
        let messages = if row.shape == Shape::Damaged {
            Found::partial(Vec::new(), "later_rows_damaged")
        } else {
            Found::whole(Vec::new())
        };
        Ok(History {
            later: crate::app::error::Answer::Unknown(crate::app::error::Reason::NOT_LOOKED_AT),
            conversation: request.conversation.clone(),
            messages,
            outcome: Answer::of(None, "no_turn"),
        })
    }
}

impl Sender for Fake {
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        let to = request.check.conversation.id();
        let mut pieces = vec![Piece::Fixed(format!("{to} "))];
        if request.route.words {
            pieces.push(Piece::Words);
        }
        if matches!(request.proof, Proof::Client(_)) {
            pieces.push(Piece::Client);
        }
        let act = Act::Write(Write {
            to: Place::Pipe("queue".to_owned()),
            body: Text {
                pieces,
                encoding: Encoding::Plain,
            },
        });
        let made = Prepared::new(request, act, None, None)
            .map_err(|_| ReadFault::new(FaultKind::Undetermined, "not_prepared"))?;
        self.prepared.set(self.prepared.get().saturating_add(1));
        Ok(made)
    }

    fn drop_prepared(&self, _prepared: Prepared) {
        self.prepared.set(self.prepared.get().saturating_sub(1));
    }

    fn receipt(&self, _prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        match reply.bytes {
            _ if self.makes(Mistake::TakesEveryReply) => Answer::Known(Receipt::Accepted(None)),
            b"taken" => Answer::Known(Receipt::Accepted(None)),
            b"began" => Answer::of(
                TurnId::read(PRODUCT, &uuid(2, 99)).map(Receipt::Began),
                "no_turn",
            ),
            b"refused" => Answer::Known(Receipt::Refused {
                reason: Reason::new("refused"),
                lasting: false,
            }),
            _ => Answer::of(None, "reply_not_known"),
        }
    }
}

impl Meter for Fake {
    fn usage(&self, scope: &Scope, quota: &QuotaKey) -> Read<Usage> {
        self.there(scope)?;
        let read = Live {
            windows: vec![Window {
                length: crate::app::error::Answer::Unknown(
                    crate::app::error::Reason::NOT_LOOKED_AT,
                ),
                used_percent: crate::app::error::Answer::Unknown(
                    crate::app::error::Reason::NOT_LOOKED_AT,
                ),
                id: Answer::Known(WindowId::lit("5h")),
                remaining: Answer::of(Remaining::share(0.5), "not_a_share"),
                reset: Answer::of(None, "not_said"),
            }],
            blocked: Answer::Known(None),
            read_at: self.now,
        };
        Ok(Usage {
            quota: quota.clone(),
            live: Answer::of((quota.pool == POOL).then_some(read), "no_such_pool"),
            last_stop: Found::whole(Vec::new()),
            paid: Answer::Known(PaidUse::Excluded),
        })
    }
}

impl Pending for Fake {
    fn drop_withdrawal(&self, _: crate::app::traits::Withdrawal) {}
    fn pending(&self, conversation: &Conversation) -> Read<Found<PendingItem>> {
        self.row(conversation)?;
        Ok(Found::whole(Vec::new()))
    }

    fn withdraw(&self, item: &PendingItem) -> Read<Withdrawal> {
        let text = format!("delete {} {}", item.conversation.id(), item.id);
        let ask = Write {
            to: Place::Pipe("queue".to_owned()),
            body: Text {
                pieces: vec![Piece::Fixed(text)],
                encoding: Encoding::Plain,
            },
        };
        Withdrawal::new(item, Undo::Ask(ask))
            .map_err(|_| ReadFault::new(FaultKind::Undetermined, "not_prepared"))
    }
}

impl ActivityReader for Fake {
    fn activity(&self, request: &ActivityRequest) -> Read<Activity> {
        self.there(&request.scope)?;
        Ok(Activity {
            running: Answer::Known(0),
            pending: Answer::Known(0),
        })
    }
}
