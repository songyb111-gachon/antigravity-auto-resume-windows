//! Parts that are wrong and must not pass (from the independent review of the kit). Each is the sound fake with one thing
//! bent; with nothing bent it passes.
use car_machine::app::error::{Answer, FaultKind, Found, Read, ReadFault};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::kit::fake::{Fake, SPEC};
use car_machine::app::kit::{KitCheck, KnownReply, World, run};
use car_machine::app::spec::*;
use car_machine::app::traits::*;

/// What is bent.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wrong {
    Nothing,
    /// The meter never reads anything.
    MeterBlind,
    /// Every look is an hour old and says so.
    OldLook,
    /// Whose account it is depends on how many are asked about.
    AccountMoves,
    /// A conversation whose later rows are damaged has a whole and empty history.
    EmptyHistory,
    /// A conversation with something to say is left out of a scan that is called whole.
    HidesUnclear,
    /// Every reply is a receipt.
    EveryReplyTaken,
    /// No receipt is ever read.
    NoReplyTaken,
    /// It can prepare nothing.
    PreparesNothing,
    /// The list of conversations leaves some out and is called whole.
    ShortList,
    /// It is not found where it is, and nothing says so.
    NotFound,
    /// What went on is only unknown.
    OverIsUnknown,
    /// Nobody knows what kind a conversation is.
    KindUnread,
    /// It calls the owner the right one where nobody could see him.
    OwnerFilled,
    /// A conversation whose owner nobody sees is left out of a scan that is called whole.
    HidesUnseen,
    /// Something runs in every conversation.
    AllBusy,
    /// An empty reply is a receipt.
    NothingIsTaken,
    /// It does not know its own helper: once something is prepared, it says that the owner is unknown.
    ShutsItselfOut,
    /// It cannot list what waits.
    WaitingUnread,
}

struct Part<'a>(&'a Fake, Wrong);

/// The fake's list of what waits, never whole.
struct Unlisted<'a>(&'a Fake);

impl Pending for Unlisted<'_> {
    fn drop_withdrawal(&self, _: car_machine::app::traits::Withdrawal) {}
    fn pending(&self, _: &Conversation) -> Read<Found<PendingItem>> {
        Ok(Found::partial(Vec::new(), "queue_unread"))
    }
    fn withdraw(&self, item: &PendingItem) -> Read<Withdrawal> {
        self.0.withdraw(item)
    }
}

impl Reader for Part<'_> {
    fn discover(&self) -> Read<Found<Instance>> {
        let mut found = self.0.discover()?;
        if self.1 == Wrong::NotFound {
            found.items.clear();
        }
        Ok(found)
    }
    fn probe(&self, instance: &Instance, route: &RouteId) -> Read<Probe> {
        self.0.probe(instance, route)
    }
    fn list(&self, scope: &Scope) -> Read<Found<Listing>> {
        let mut found = self.0.list(scope)?;
        if self.1 == Wrong::ShortList {
            found.items.truncate(2);
        }
        Ok(found)
    }
    fn scan(&self, scope: &Scope, since: Time) -> Read<Found<Seen>> {
        let mut found = self.0.scan(scope, since)?;
        if matches!(self.1, Wrong::HidesUnclear | Wrong::HidesUnseen) {
            let world = self.0.world();
            let unclear = if self.1 == Wrong::HidesUnclear {
                world.gaps
            } else {
                world.unclear
            };
            let clear = |seen: &Seen| {
                unclear
                    .iter()
                    .all(|one| one.conversation != seen.conversation)
            };
            found.items.retain(clear);
        }
        if self.1 == Wrong::KindUnread {
            for seen in &mut found.items {
                seen.kind = Answer::of(None, "never_read");
            }
        }
        Ok(found)
    }
    fn check(&self, requests: &[CheckRequest]) -> Vec<Read<Check>> {
        let bend = |mut one: Check| {
            if self.1 == Wrong::OldLook {
                one.observed_at = Time::new(one.observed_at.seconds() - 3600.0).unwrap();
            }
            if self.1 == Wrong::OverIsUnknown && one.later.holds(|later| *later != Later::Nothing) {
                one.later = Answer::of(None, "never_read");
            }
            if self.1 == Wrong::OwnerFilled {
                one.owner = Answer::Known(Ownership::Exact);
            }
            if self.1 == Wrong::ShutsItselfOut && self.0.prepared() > 0 {
                one.owner = Answer::of(None, "held_by_somebody");
            }
            if self.1 == Wrong::AllBusy {
                one.running = Answer::Known(true);
            }
            if self.1 == Wrong::AccountMoves {
                let name = format!("account-{}", requests.len());
                let ids = self.0.world().spec.identities;
                one.account = Answer::of(ids.account(&[&name]), "not_a_name");
            }
            one
        };
        let all = self.0.check(requests).into_iter();
        all.map(|one| one.map(bend)).collect()
    }
    fn history(&self, request: &HistoryRequest) -> Read<History> {
        let mut history = self.0.history(request)?;
        if self.1 == Wrong::EmptyHistory {
            history.messages = Found::whole(Vec::new());
        }
        Ok(history)
    }
}

impl Meter for Part<'_> {
    fn usage(&self, scope: &Scope, quota: &QuotaKey) -> Read<Usage> {
        let mut usage = self.0.usage(scope, quota)?;
        if self.1 == Wrong::MeterBlind {
            usage.live = Answer::of(None, "never_read");
        }
        Ok(usage)
    }
}

impl Sender for Part<'_> {
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        if self.1 == Wrong::PreparesNothing {
            return Err(ReadFault::new(FaultKind::Undetermined, "never"));
        }
        self.0.prepare(request)
    }
    fn drop_prepared(&self, prepared: Prepared) {
        self.0.drop_prepared(prepared);
    }
    fn receipt(&self, prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        let nothing = self.1 == Wrong::NothingIsTaken && reply.bytes.is_empty();
        if nothing || self.1 == Wrong::EveryReplyTaken {
            return Answer::Known(Receipt::Accepted(None));
        }
        if self.1 == Wrong::NoReplyTaken {
            return Answer::of(None, "never_read");
        }
        self.0.receipt(prepared, reply)
    }
}

/// The checks that find something in the bent part.
fn faults(wrong: Wrong) -> Vec<KitCheck> {
    faults_with(&SPEC, wrong)
}

fn faults_with(spec: &Spec, wrong: Wrong) -> Vec<KitCheck> {
    let fake = Fake::new(None).unwrap();
    let (part, unlisted) = (Part(&fake, wrong), Unlisted(&fake));
    let sound = fake.application();
    let world = World {
        spec,
        application: Application {
            reader: Some(&part),
            sender: Some(&part),
            meter: Some(&part),
            pending: match wrong {
                Wrong::WaitingUnread => Some(&unlisted),
                _ => sound.pending,
            },
            ..sound
        },
        ..fake.world()
    };
    let mut checks: Vec<KitCheck> = run(&world).iter().map(|fault| fault.check).collect();
    checks.dedup();
    checks
}

#[test]
fn the_part_with_nothing_bent_passes() {
    assert_eq!(faults(Wrong::Nothing), []);
}

#[test]
fn a_meter_that_never_reads_does_not_pass() {
    let caught = faults(Wrong::MeterBlind);
    assert_eq!(caught, [KitCheck::UnknownNeverAuthorizes]);
}

#[test]
fn a_part_that_answers_from_an_old_look_does_not_pass() {
    assert!(faults(Wrong::OldLook).contains(&KitCheck::UnknownNeverAuthorizes));
}

#[test]
fn a_part_whose_account_moves_does_not_pass() {
    assert_eq!(faults(Wrong::AccountMoves), [KitCheck::AnswersInOrder]);
}

#[test]
fn a_whole_empty_history_of_damaged_rows_does_not_pass() {
    assert_eq!(faults(Wrong::EmptyHistory), [KitCheck::FailedReadsAreTold]);
}

#[test]
fn a_scan_or_a_list_that_leaves_something_out_does_not_pass() {
    for wrong in [
        Wrong::HidesUnclear,
        Wrong::HidesUnseen,
        Wrong::ShortList,
        Wrong::NotFound,
    ] {
        assert_eq!(faults(wrong), [KitCheck::FailedReadsAreTold]);
    }
}

#[test]
fn a_sender_that_reads_no_reply_right_does_not_pass() {
    for wrong in [
        Wrong::EveryReplyTaken,
        Wrong::NoReplyTaken,
        Wrong::NothingIsTaken,
        Wrong::PreparesNothing,
        Wrong::ShutsItselfOut,
    ] {
        assert_eq!(faults(wrong), [KitCheck::RepliesAreRead]);
    }
}

#[test]
fn a_part_that_never_says_what_is_over_or_of_which_kind_does_not_pass() {
    let caught = faults(Wrong::OverIsUnknown);
    assert_eq!(caught, [KitCheck::UnknownNeverAuthorizes]);
    assert_eq!(faults(Wrong::KindUnread), [KitCheck::WordsAreInTheTables]);
}

#[test]
fn a_world_without_an_unread_quota_or_a_read_one_does_not_pass() {
    let fake = Fake::new(None).unwrap();
    let mut world = fake.world();
    world.unread_quotas.clear();
    assert_eq!(run(&world).len(), 1);
    let mut world = fake.world();
    world.quotas.clear();
    assert_eq!(run(&world).len(), 1);
}

/// An owner nobody saw is not the right one, and where what waits cannot be listed nothing is ready.
#[test]
fn a_part_that_fills_in_an_owner_or_cannot_list_what_waits_does_not_pass() {
    for wrong in [Wrong::OwnerFilled, Wrong::WaitingUnread] {
        assert_eq!(faults(wrong), [KitCheck::UnknownNeverAuthorizes]);
    }
}

/// Grok has no route until one is measured. Its conversations are still not free while something runs in them.
#[test]
fn without_a_route_a_running_conversation_is_not_ready() {
    let watches = Spec {
        routes: &[],
        ..SPEC
    };
    for spec in [&SPEC, &watches] {
        assert_eq!(faults_with(spec, Wrong::Nothing), []);
        let busy = faults_with(spec, Wrong::AllBusy);
        assert!(busy.contains(&KitCheck::UnknownNeverAuthorizes));
    }
}

/// What the world has to hold, each left out alone: an unclear stop, a reply that was taken and one that proves nothing.
#[test]
fn a_world_without_an_unclear_stop_or_a_kind_of_reply_does_not_pass() {
    let fake = Fake::new(None).unwrap();
    let found = |world: &World<'_>| -> Vec<KitCheck> {
        run(world).iter().map(|fault| fault.check).collect()
    };
    let mut world = fake.world();
    world.unclear.clear();
    assert_eq!(found(&world), [KitCheck::UnknownNeverAuthorizes]);
    for left_out in [0, 1] {
        let mut world = fake.world();
        assert_eq!(world.replies.len(), 2);
        world.replies.remove(left_out);
        assert_eq!(found(&world), [KitCheck::RepliesAreRead], "{left_out}");
    }
}

/// The fake's tables with one route more.
fn with(route: RouteSpec) -> Spec {
    let routes: &'static [RouteSpec] = Box::leak(Box::new([SPEC.routes[0].clone(), route]));
    Spec { routes, ..SPEC }
}

/// The receipt of a silent route has to name the turn: "taken" alone could never be proven.
#[test]
fn a_silent_route_has_a_receipt_that_names_its_turn() {
    let fake = Fake::new(None).unwrap();
    let spec = with(RouteSpec {
        id: RouteId::lit("silent"),
        words: false,
        ..SPEC.routes[0].clone()
    });
    let turn = TurnId::read(ProductId::Codex, "00000002-0000-4000-8000-000000000063").unwrap();
    for (bytes, receipt, passes) in [
        (b"taken".as_slice(), Receipt::Accepted(None), false),
        (b"began", Receipt::Began(turn), true),
    ] {
        let mut world = World {
            spec: &spec,
            ..fake.world()
        };
        let replies = [(bytes, Some(receipt)), (b"what is this", None)];
        let known = replies.map(|(bytes, receipt)| KnownReply {
            route: RouteId::lit("silent"),
            reply: WireReply { bytes, exit: None },
            receipt,
        });
        world.replies.extend(known);
        assert_eq!(run(&world).is_empty(), passes, "{:?}", run(&world));
    }
}

/// The kit prepares on every route, so a time that is not measured is told and not passed over; and what it prepared it drops.
#[test]
fn a_route_without_its_times_is_told_and_every_prepared_send_is_dropped() {
    let fake = Fake::new(None).unwrap();
    let spec = with(RouteSpec {
        id: RouteId::lit("unmeasured"),
        look_age: None,
        ..SPEC.routes[0].clone()
    });
    let world = World {
        spec: &spec,
        ..fake.world()
    };
    let told: Vec<String> = run(&world).iter().map(ToString::to_string).collect();
    assert_eq!(told, ["RepliesAreRead: unmeasured: look_age_not_measured"]);
    assert_eq!(fake.prepared(), 0);
}
