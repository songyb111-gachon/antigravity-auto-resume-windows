//! The Codex core through the boundary, with hand-made values. No Codex crate is used: each small shape below is copied by
//! hand from the line named beside it, in `D:/port-prep/car-v0.6.28/rust/crates/`. The tests about a send, a
//! closed app, a reached limit and the kinds come from the independent review. Everything here is synthetic.
use car_machine::app::error::{Answer, Found, Reason};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::kit::fake::{Fake, SPEC};
use car_machine::app::spec::*;
use car_machine::app::traits::*;
use std::time::Duration;

#[path = "../common/app.rs"]
mod common;
mod sending;
mod shapes;
use sending::*;
use shapes::*;

#[test]
fn an_ordinary_usage_limit_with_a_live_reading() {
    let one = conversation(1);
    let mut row = stopped("usage_limit");
    row.reset = Some((STOP + 60.0, "codex:primary"));
    let failure = failure(&one, &row);
    let anchor = failure.occurrence.anchor();
    assert_eq!(anchor.index.get(), (2 << 40) + 7);
    assert!(
        look(&one, Some(&row), "loaded", Later::Nothing)
            .still_stopped()
            .holds(|yes| *yes)
    );
    let full = Reply::of(vec![
        ("codex:primary", 104.0, Some(STOP + 60.0)),
        ("codex:secondary", 30.0, None),
    ]);
    let back = Reply::of(vec![
        ("codex:primary", 0.0, None),
        ("codex:secondary", 30.0, None),
    ]);
    for reply in [full, back] {
        assert!(
            reply
                .live()
                .some_left()
                .holds(|left| *left == reply.available())
        );
    }
}

/// Codex is used up in one window while credits could pay for more: the core calls that unavailable, and so does the boundary.
#[test]
fn a_used_up_window_is_not_opened_by_credits() {
    let reply = Reply::of(vec![("codex:primary", 100.0, Some(STOP + 9e3))]);
    assert!(!reply.available());
    assert!(reply.live().some_left().holds(|left| !left));
}

#[test]
fn a_temporary_error_keeps_its_own_wait_and_wants_a_later_reading() {
    let mut row = stopped("server_overloaded");
    row.retry_after = Some(30);
    let failure = failure(&conversation(1), &row);
    assert_eq!(failure.retry_after, Some(Duration::from_secs(30)));
    let live = Reply::of(vec![("codex:primary", 10.0, None)]).live();
    let stop = *failure.occurrence.stopped_at();
    assert!(live.taken_after(stop).holds(|later| *later));
}

#[test]
fn a_cut_off_turn_says_that_it_had_worked() {
    let mut row = stopped("stream_disconnected");
    row.progress = Some(true);
    assert!(
        failure(&conversation(1), &row)
            .progress
            .holds(|worked| *worked)
    );
    row.progress = None;
    assert!(
        failure(&conversation(1), &row)
            .progress
            .why_unknown()
            .is_some()
    );
}

/// A person sent the next message: the newest turn is another one, whether it runs or is over.
#[test]
fn a_turn_a_person_continued_is_not_ours_to_continue() {
    let (one, row) = (conversation(1), stopped("usage_limit"));
    for status in ["inProgress", "completed", "interrupted"] {
        let mut next = stopped("none");
        (next.turn, next.ordinal, next.status) = (2, row.ordinal + 1, status);
        let check = look(&one, Some(&next), "loaded", Later::Other);
        assert!(check.still_stopped().holds(|yes| !yes), "{status}");
    }
}

/// The desktop's own queue entry, and one of ours that a person edited (`exists` without `has_marker`): both a person's.
#[test]
fn the_desktops_own_queue_entry_is_told_from_ours() {
    let one = conversation(1);
    let all = Found::whole(vec![queued(&one, 1, false), queued(&one, 2, true)]);
    let ours = Marker::read(P, MARKER);
    let own = |item: &PendingItem| item.marker.holds(|marker| *marker == ours);
    assert!(all.any(|item| !own(item)).holds(|foreign| *foreign));
    assert!(
        all.only(own)
            .holds(|item| item.is_some_and(|item| item.id.as_str() == uuid(3, 2)))
    );
}

/// Progress of the turn we started can be worked out, but only if a part lists the app's own items too.
#[test]
fn a_recovery_turn_can_be_judged_from_every_item_of_it() {
    let one = conversation(1);
    let row = |ordinal| MarkerRow {
        turn: Some(2),
        ordinal: Some(ordinal),
        client: None,
        marked: ordinal == 11,
        starts_turn: ordinal == 11,
    };
    let mut items = arrivals(&one, &[row(11), row(12), row(13)]);
    items.items[1].origin = Answer::Known(Origin::Tool);
    let place = |test: &dyn Fn(&Message) -> bool| items.items.iter().position(test);
    let worked = place(&|item| item.origin.holds(|from| *from == Origin::Tool));
    let joined =
        place(&|item| item.markers.is_empty() && item.origin.holds(|from| *from == Origin::User));
    assert!(worked < joined);
}

/// Overnight the app is closed: `loaded` says notLoaded, the core waits (`waiting_for_loaded_thread`,
/// car-engine/src/dispatch.rs:29), and the stop is as it was. The one-shot turn is for just that conversation (`unheld`).
#[test]
fn a_closed_app_is_a_reason_to_wait_and_no_end() {
    let (one, row) = (conversation(1), stopped("usage_limit"));
    let open = |loaded, route: &RouteSpec| {
        let check = look(&one, Some(&row), loaded, Later::Nothing);
        assert!(check.still_stopped().holds(|yes| *yes), "{loaded}");
        check.open_to(route.owner)
    };
    for (loaded, queue, one_shot) in [
        ("loaded", true, false),
        ("notLoaded", false, true),
        ("elsewhere", false, false),
    ] {
        assert!(open(loaded, &QUEUE).holds(|yes| *yes == queue), "{loaded}");
        assert!(open(loaded, &ONE_SHOT).holds(|yes| *yes == one_shot));
    }
    let unread = look(&one, Some(&row), "", Later::Nothing);
    assert!(unread.still_stopped().why_unknown().is_some());
    let mut next = stopped("none");
    (next.turn, next.status) = (2, "completed");
    let over = look(&one, Some(&next), "notLoaded", Later::Other);
    assert!(over.still_stopped().holds(|yes| !yes));
}

/// `latest` gives nothing for a deleted or archived conversation (chain.rs:272), and the core ends the recovery at once.
#[test]
fn a_removed_conversation_is_an_end() {
    let check = look(&conversation(1), None, "gone", Later::Nothing);
    let answer = check.still_stopped();
    assert!(answer.holds(|yes| !yes), "{answer:?}");
}

/// Codex says that the spending limit or a rate limit is reached while each window shows some left. The core sends nothing.
#[test]
fn a_reached_limit_that_no_window_shows_closes_the_route() {
    for (spend_control_reached, rate_limit_reached) in
        [(true, false), (false, true), (false, false)]
    {
        let reply = Reply {
            windows: vec![
                ("codex:primary", 40.0, None),
                ("codex:secondary", 30.0, None),
            ],
            spend_control_reached,
            rate_limit_reached,
        };
        let left = reply.live().some_left();
        assert!(left.holds(|left| *left == reply.available()), "{left:?}");
    }
}

fn stop_and_check() -> (Occurrence, Check) {
    let (one, row) = (conversation(1), stopped("usage_limit"));
    let check = look(&one, Some(&row), "loaded", Later::Nothing);
    (failure(&one, &row).occurrence, check)
}

/// The core made the client id before the claim and looks for that one (car-engine/src/delivery.rs:52, payload.rs:253).
#[test]
fn a_send_without_a_marker_is_recognized_by_its_id() {
    let (stop, check) = stop_and_check();
    let arrives = |proof: &Proof| {
        let prepared = one_shot(&check, &stop, &ONE_SHOT, proof).expect("prepared");
        let sent = body(&prepared, "Please go on.");
        let row = MarkerRow {
            turn: Some(2),
            ordinal: Some(11),
            client: sent.contains(CLIENT).then_some(CLIENT),
            marked: false,
            starts_turn: true,
        };
        let ours = ClientId::read(P, CLIENT);
        let found = arrivals(&conversation(1), &[row]);
        found.any(|message| message.client_id == ours)
    };
    assert!(arrives(&client()).holds(|yes| *yes));
    assert!(arrives(&marker()).holds(|yes| !*yes));
}

/// A person's own words for the continuation may hold a quotation mark (`custom_message`): they stay one argument.
#[test]
fn words_with_a_quotation_mark_stay_one_argument() {
    let (stop, check) = stop_and_check();
    let prepared = queue(&check, &stop, "C:\\codex").expect("prepared");
    let to = check.conversation.id().as_str();
    for words in ["Go on.", "Go on.\" --thread other \"", "C:\\a\\", "\\\"x"] {
        let words = format!("{words}\n\n{MARKER}");
        let line = arguments(&command_line(&prepared, &words));
        let message = format!("--message={words}");
        assert_eq!(line, ["queue", "--thread", to, &message]);
    }
}

/// The program is the same for every Codex home; the home and the folder are in the process (transport/mod.rs:776-782).
#[test]
fn a_second_home_is_in_what_is_prepared() {
    let row = stopped("usage_limit");
    let ids = SPEC.identities;
    let of = |root: &str, home| {
        let scope = Scope {
            surface: SurfaceId::lit("desktop"),
            root: ids.root(root).unwrap(),
        };
        let one = Conversation::new(scope, conversation(1).id().clone()).unwrap();
        let stop = failure(&one, &row).occurrence;
        let check = look(&one, Some(&row), "loaded", Later::Nothing);
        let prepared = queue(&check, &stop, home).expect("prepared");
        prepared.act().clone()
    };
    assert_ne!(of("", "C:\\codex"), of(&"a".repeat(64), "D:\\second"));
}

/// The marker is in the history and its turn is not projected yet (payload.rs:160): the message is there all the same.
#[test]
fn an_arrival_without_an_ordinal_is_there() {
    let row = |ordinal: Option<i64>| MarkerRow {
        turn: ordinal.map(|_| 2),
        ordinal,
        client: None,
        marked: true,
        starts_turn: false,
    };
    for (ordinal, placed) in [(None, false), (Some(11), true)] {
        let found = arrivals(&conversation(1), &[row(ordinal)]);
        assert!(found.any(|one| !one.markers.is_empty()).holds(|yes| *yes));
        assert_eq!(found.items[0].position.why_unknown().is_none(), placed);
    }
}

/// Nothing of a one-shot turn waits in the app, so no part is asked to list what waits; the queue's has to be.
#[test]
fn a_one_shot_turn_needs_nothing_that_waits() {
    let nothing_waits = |route: RouteSpec| {
        let spec = Spec {
            routes: Box::leak(Box::new([route])),
            features: &[],
            ..SPEC
        };
        let fake = Fake::new(None).unwrap();
        let application = Application {
            pending: None,
            ..fake.application()
        };
        absent(&spec, Edition::Advanced, &application).is_empty()
    };
    assert!(nothing_waits(ONE_SHOT));
    assert!(!nothing_waits(QUEUE));
}

/// A silent continuation is a turn with no input at all (engine/silent.rs; headless.rs:682). Its proof is the turn that
/// `turn/start` answered with (`silent_proven`, car-engine/src/routes.rs).
#[test]
fn a_silent_continuation_has_no_words() {
    let (stop, check) = stop_and_check();
    let silent = RouteSpec {
        words: false,
        ..ONE_SHOT
    };
    let prepared = one_shot(&check, &stop, &silent, &Proof::Turn).expect("prepared");
    assert!(body(&prepared, "unused").contains(r#""input":[]"#));
    let refused = one_shot(&check, &stop, &silent, &marker()).err();
    assert_eq!(refused, Some(PrepareFault::Places));
}

/// `eligibility` (source/written.rs:165) answers for the kinds it is given, which the advanced edition changes while it runs
/// (car-engine/src/kinds.rs:37). Here the part says which kind it is, and the core whether it is watched.
#[test]
fn the_kind_of_a_conversation_is_told() {
    let watched = |kind: &'static str, edition| {
        let row = Listing {
            conversation: conversation(4),
            project: None,
            label: None,
            kind: Answer::Known(KindId::lit(kind)),
            eligible: Answer::Known(true),
        };
        SPEC.may_watch(&row.kind, edition)
    };
    for (kind, yes) in [("command_line", true), ("subagent", false)] {
        assert!(watched(kind, Edition::Standard).holds(|may| !*may));
        assert!(watched(kind, Edition::Advanced).holds(|may| *may == yes));
    }
}

/// `passed_over`'s rows and `stalled_turns` (source/turns.rs): what a person is told, with the names and times it needs.
#[test]
fn a_stop_passed_over_and_a_turn_that_hangs_are_told() {
    let over = PassedOver {
        reason: Reason::new("ephemeral"),
        event: Answer::Known(EventId::of(&turn(1))),
        at: Answer::Known(at(STOP)),
        category: Answer::Known(CategoryId::lit("usage_limit")),
    };
    let running = Running {
        turn: turn(2),
        started_at: Answer::Known(at(STOP)),
        moved_at: Answer::Known(at(STOP + 5.0)),
    };
    let looks = [
        Look::PassedOver(Box::new(over)),
        Look::Running(Box::new(running)),
    ];
    let failed = looks.iter().any(|look| matches!(look, Look::Failure(_)));
    assert!(!failed);
}

/// An error nobody knows, a moment after a window was used up: the core takes it for a limit (`snapshot_spent`,
/// car-engine/src/detect.rs:380-430). The reset of two windows is a guess and says so.
#[test]
fn what_stood_before_the_failure_is_told() {
    let mut row = stopped("unknown");
    let spent = failure(&conversation(1), &row).usage_then;
    assert!(spent.why_unknown().is_some());
    row.snapshot = Some(Reply::of(vec![("codex:primary", 100.0, Some(STOP + 60.0))]));
    (row.reset, row.uncertain) = (Some((STOP + 60.0, "codex:primary")), true);
    let made = failure(&conversation(1), &row);
    let left = made.usage_then.as_ref().and_then(Live::some_left);
    assert!(left.holds(|left| !left) && made.uncertain);
}

/// `turn_observation` (source/turns.rs:91) tells a recovery that worked from one that did nothing, and one a person took over
/// from one that was already done; the core counts the second against its budget (car-engine/src/outcome.rs:140-160).
#[test]
fn a_recovery_that_did_nothing_is_told_from_one_that_worked() {
    let end = |worked, joined| TurnEnd {
        outcome: TurnOutcome::Completed,
        position: Answer::of(None, "not_asked"),
        progress: Answer::Known(worked),
        joined: Answer::Known(joined),
        ended_at: Answer::Known(at(STOP + 200.0)),
        only_compacted: Answer::Known(false),
    };
    let recovered = |end: &TurnEnd| {
        let theirs = end.joined.map(|joined| joined != Joined::BeforeWork);
        Answer::every([end.progress, theirs])
    };
    assert!(recovered(&end(true, Joined::Nobody)).holds(|yes| *yes));
    assert!(recovered(&end(true, Joined::AfterWork)).holds(|yes| *yes));
    assert!(recovered(&end(false, Joined::Nobody)).holds(|yes| !*yes));
    assert!(recovered(&end(true, Joined::BeforeWork)).holds(|yes| !*yes));
}

/// `delete_queue` (transport/mod.rs:785) needs the conversation and the entry.
#[test]
fn a_withdrawal_names_its_conversation() {
    let item = queued(&conversation(1), 1, true);
    let text = format!(
        r#"{{"method":"thread/queue/delete","params":{{"threadId":"{}","queueId":"{}"}}}}"#,
        item.conversation.id(),
        item.id
    );
    let ask = Undo::Ask(Write {
        to: Place::Helper(1),
        body: Text {
            pieces: vec![Piece::Fixed(text)],
            encoding: Encoding::JsonString,
        },
    });
    let made = Withdrawal::new(&item, ask).expect("taken");
    assert_eq!(made.conversation(), &item.conversation);
}
