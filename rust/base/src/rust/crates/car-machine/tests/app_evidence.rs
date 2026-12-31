//! Unknown spreads and never vanishes; the facts refuse what does not belong together and accept what does.
use car_machine::app::error::*;
use car_machine::app::evidence::*;
use car_machine::app::ids::*;

fn unknown<T>(why: &'static str) -> Answer<T> {
    Answer::Unknown(Reason::new(why))
}

#[test]
fn every_joining_keeps_the_first_reason() {
    let known = Answer::Known(2);
    let gone: Answer<i32> = unknown("unread");
    let why = |answer: &Answer<i32>| answer.why_unknown().map(Reason::as_str);
    assert_eq!(why(&known), None);
    assert_eq!(why(&gone.map(|n| n + 1)), Some("unread"));
    assert_eq!(why(&gone.and_then(Answer::Known)), Some("unread"));
    assert_eq!(why(&known.and_then(|_| gone)), Some("unread"));
    assert_eq!(why(&known.agree(gone)), Some("unread"));
    assert_eq!(
        why(&known.agree(Answer::Known(3))),
        Some("observations_differ")
    );
    assert!(known.agree(Answer::Known(2)).holds(|n| *n == 2));
    assert!(gone.zip(unknown::<()>("later")).why_unknown() == Some(Reason::new("unread")));
    assert!(!gone.holds(|_| true) && !gone.holds(|_| false));
}

/// One that is certainly not settles it, wherever it stands; nothing else is said while one is unknown.
#[test]
fn a_known_no_wins_over_an_unknown() {
    let (yes, no) = (Answer::Known(true), Answer::Known(false));
    assert!(Answer::every([yes, yes]).holds(|all| *all));
    for all in [[unknown("a"), no], [no, unknown("a")], [yes, no]] {
        assert!(Answer::every(all).holds(|all| !*all));
    }
    let why = Answer::every([yes, unknown("a"), unknown("b")]).why_unknown();
    assert_eq!(why, Some(Reason::new("a")));
    assert_eq!(Answer::every([]).why_unknown(), Some(Reason::EMPTY));
}

#[test]
fn a_fault_and_an_unknown_become_each_other_without_a_value() {
    let fault = ReadFault::new(FaultKind::Changed, "changed_while_read");
    let one: Answer<u8> = Err(fault).into();
    assert_eq!(one.why_unknown(), Some(fault.reason));
    let back = one.needed().expect_err("unknown");
    assert_eq!(
        (back.kind, back.reason),
        (FaultKind::Undetermined, fault.reason)
    );
    assert_eq!(Answer::from(Read::Ok(3)).needed(), Ok(3));
    assert!(Answer::of(None::<u8>, "not_said").why_unknown().is_some());
}

#[test]
fn a_reason_is_a_word_or_says_that_it_is_none() {
    for word in [
        "transcript_unread",
        "unmeasured:A-M2",
        "agy_output_unreadable",
    ] {
        assert_eq!(Reason::new(word).as_str(), word);
    }
    for text in ["", "You've hit your limit", "line\nline"] {
        assert_eq!(Reason::new(text), Reason::UNNAMED);
    }
}

#[test]
fn only_a_whole_list_says_none_or_one() {
    let whole = Found::whole(vec![1, 2, 2]);
    let cut = Found::partial(vec![1, 2, 2], "cut");
    assert!(whole.any(|n| *n == 1).holds(|yes| *yes));
    assert!(whole.any(|n| *n == 9).holds(|yes| !*yes));
    assert!(cut.any(|n| *n == 1).holds(|yes| *yes));
    assert_eq!(cut.any(|n| *n == 9).why_unknown(), Some(Reason::new("cut")));
    assert!(whole.only(|n| *n == 1).holds(|one| *one == Some(&1)));
    assert!(whole.only(|n| *n == 9).holds(Option::is_none));
    assert_eq!(
        whole.only(|n| *n == 2).why_unknown(),
        Some(Reason::AMBIGUOUS)
    );
    assert_eq!(
        cut.only(|n| *n == 1).why_unknown(),
        Some(Reason::new("cut"))
    );
}

const ONE: &str = "00000000-0000-4000-8000-000000000001";
const TWO: &str = "00000000-0000-4000-8000-000000000002";

fn conversation(product: ProductId) -> Conversation {
    let scope = Scope {
        surface: SurfaceId::lit("app"),
        root: RootId::standard(product),
    };
    Conversation::new(scope, ConversationId::read(product, ONE).unwrap()).expect("one product")
}

fn at(seconds: f64) -> Time {
    Time::new(seconds).expect("time")
}

fn occurrence(
    event: ProductId,
    turn: ProductId,
    history: ProductId,
    stop: f64,
) -> Option<Occurrence> {
    Occurrence::new(
        conversation(ProductId::Antigravity),
        EventId::read(event, TWO).unwrap(),
        Answer::Known(TurnId::read(turn, ONE).unwrap()),
        Position {
            history: HistoryId::read(history, ONE).unwrap(),
            index: Sequence::new(7).unwrap(),
        },
        at(1_700_000_000.5),
        Answer::Known(at(stop)),
    )
}

#[test]
fn names_of_two_products_never_make_one_fact() {
    use ProductId::{Antigravity as A, Claude as C};
    assert!(occurrence(A, A, A, 1_700_000_001.0).is_some());
    assert!(occurrence(C, A, A, 1_700_000_001.0).is_none());
    assert!(occurrence(A, C, A, 1_700_000_001.0).is_none());
    assert!(occurrence(A, A, C, 1_700_000_001.0).is_none());
    let scope = conversation(A).scope().clone();
    assert!(Conversation::new(scope, ConversationId::read(C, ONE).unwrap()).is_none());
}

#[test]
fn a_stop_before_its_own_time_is_unknown_and_not_lost() {
    use ProductId::Antigravity as A;
    let early = occurrence(A, A, A, 1_699_999_999.0).expect("kept");
    assert!(early.stopped_at().why_unknown().is_some());
    assert_eq!(early.identity_at().seconds(), 1_700_000_000.5);
    let same = occurrence(A, A, A, 1_700_000_000.5).expect("kept");
    assert!(same.stopped_at().holds(|t| t.seconds() == 1_700_000_000.5));
    assert_eq!(same.anchor().index.get(), 7);
    assert_eq!(same.anchor().event, *same.failed());
}

#[test]
fn positions_compare_in_one_history_only() {
    let place = |history, index| Position {
        history: HistoryId::read(ProductId::Claude, history).unwrap(),
        index: Sequence::new(index).unwrap(),
    };
    assert!(place(ONE, 5).after(&place(ONE, 4)).holds(|yes| *yes));
    assert!(place(ONE, 5).after(&place(ONE, 5)).holds(|yes| !*yes));
    assert!(place(TWO, 5).after(&place(ONE, 4)).why_unknown().is_some());
}

fn check() -> Check {
    let product = ProductId::Codex;
    Check {
        conversation: conversation(product),
        stop: Anchor {
            event: EventId::read(product, TWO).unwrap(),
            index: Sequence::new(1).unwrap(),
        },
        instance: unknown("not_asked"),
        history: unknown("not_asked"),
        account: unknown("not_said"),
        pool: unknown("not_said"),
        current: Answer::Known(EventId::read(product, TWO).unwrap()),
        owner: Answer::Known(Ownership::Exact),
        running: Answer::Known(false),
        later: Answer::Known(Later::Nothing),
        app_continues: unknown("not_said"),
        task: TaskFacts {
            print: unknown("not_said"),
            context_tokens: unknown("not_said"),
        },
        view: View::Newest,
        observed_at: at(1.0),
    }
}

fn stands(check: Check) -> Answer<bool> {
    check.still_stopped()
}

/// The stop is over by any one fact, also where the others are unknown; else one unknown fact leaves it unknown.
#[test]
fn a_stop_stands_until_one_fact_says_that_it_is_over() {
    assert!(stands(check()).holds(|yes| *yes));
    let other = Answer::Known(EventId::read(ProductId::Codex, ONE).unwrap());
    let gone = Answer::Known(Ownership::Gone);
    let mut over = vec![
        Check {
            current: other,
            owner: unknown("a"),
            later: unknown("a"),
            ..check()
        },
        Check {
            current: unknown("a"),
            owner: gone,
            ..check()
        },
    ];
    for later in [Later::Native, Later::Ours, Later::Other] {
        over.push(Check {
            later: Answer::Known(later),
            current: unknown("a"),
            view: View::Settled,
            ..check()
        });
    }
    for one in over {
        assert!(stands(one.clone()).holds(|yes| !*yes), "{one:?}");
    }
    let unread = [
        Check {
            current: unknown("a"),
            ..check()
        },
        Check {
            later: unknown("a"),
            ..check()
        },
        Check {
            owner: unknown("a"),
            ..check()
        },
    ];
    for one in unread {
        assert_eq!(stands(one).why_unknown(), Some(Reason::new("a")));
    }
}

/// Whoever holds the conversation and whatever runs, the stop stands; whether a route could act is another question.
#[test]
fn who_holds_it_is_asked_for_a_route() {
    use Ownership::{Closed, Elsewhere, Exact};
    for owner in [Exact, Closed, Elsewhere] {
        let held = Check {
            owner: Answer::Known(owner),
            ..check()
        };
        assert!(held.still_stopped().holds(|yes| *yes));
        for wanted in [Exact, Closed] {
            assert!(
                held.open_to(wanted)
                    .holds(|open| *open == (owner == wanted))
            );
        }
    }
    let running = Check {
        running: Answer::Known(true),
        ..check()
    };
    assert!(running.still_stopped().holds(|yes| *yes));
    assert!(running.open_to(Exact).holds(|open| !*open));
    for unread in [
        Check {
            owner: unknown("a"),
            ..check()
        },
        Check {
            running: unknown("a"),
            ..check()
        },
    ] {
        assert_eq!(unread.open_to(Exact).why_unknown(), Some(Reason::new("a")));
    }
}

#[test]
fn what_no_window_says_is_not_plenty() {
    let window = |remaining| Window {
        length: car_machine::app::error::Answer::Unknown(
            car_machine::app::error::Reason::NOT_LOOKED_AT,
        ),
        used_percent: car_machine::app::error::Answer::Unknown(
            car_machine::app::error::Reason::NOT_LOOKED_AT,
        ),
        id: unknown("no_word_for_it"),
        remaining,
        reset: unknown("not_said"),
    };
    let reads = |windows, blocked| Live {
        windows,
        blocked,
        read_at: at(1.0),
    };
    let left = |windows| reads(windows, Answer::Known(None)).some_left();
    let share = |n| Answer::of(Remaining::share(n), "not_a_share");
    assert!(left(vec![window(share(0.5)), window(share(1.0))]).holds(|yes| *yes));
    let named = |id| Window {
        id: Answer::Known(WindowId::lit(id)),
        ..window(share(0.5))
    };
    let known = car_machine::app::kit::fake::SPEC.quotas[0].windows;
    let has = |windows| {
        reads(windows, Answer::Known(None)).complete(known.iter().map(|window| &window.id))
    };
    assert!(has(vec![window(share(0.5)), named("5h")]));
    assert!(!has(vec![window(share(0.5)), named("weekly")]));
    // A window without a name binds like any other.
    assert!(left(vec![window(share(0.5)), window(share(0.0))]).holds(|yes| !*yes));
    assert!(
        left(vec![window(share(0.5)), window(share(2.0))])
            .why_unknown()
            .is_some()
    );
    // One that is used up settles it beside one that was not read.
    assert!(left(vec![window(share(2.0)), window(share(0.0))]).holds(|yes| !*yes));
    assert_eq!(left(Vec::new()).why_unknown(), Some(Reason::EMPTY));
    // The app's own word is over every window; one that was not read leaves it open.
    let reached = Answer::Known(Some(Reason::new("spend_control_reached")));
    let half = || vec![window(share(0.5))];
    assert!(reads(half(), reached).some_left().holds(|yes| !*yes));
    assert!(reads(Vec::new(), reached).some_left().holds(|yes| !*yes));
    let unread = reads(half(), unknown("a")).some_left().why_unknown();
    assert_eq!(unread, Some(Reason::new("a")));
    let amount = |n| Answer::of(Remaining::amount(n), "not_an_amount");
    assert!(left(vec![window(amount(250.0))]).holds(|yes| *yes));
    assert!(
        left(vec![window(amount(f64::INFINITY))])
            .why_unknown()
            .is_some()
    );
    assert!(!Remaining::Share(2.0).some() && !Remaining::Share(f64::NAN).some());
}

#[test]
fn two_unknown_owners_are_not_one() {
    let key = |owner| QuotaKey {
        owner,
        pool: PoolId::lit("plan"),
    };
    assert!(
        key(unknown("a"))
            .same(&key(unknown("a")))
            .why_unknown()
            .is_some()
    );
    let ids = car_machine::app::spec::IdentitySpec {
        product: ProductId::Claude,
        roots: &[],
        account: Some(Form::Name { min: 1, max: 80 }),
        receipt: None,
    };
    let owner = |name| Answer::of(ids.account(&[name]), "not_said");
    assert!(key(owner("a")).same(&key(owner("a"))).holds(|yes| *yes));
    assert!(key(owner("a")).same(&key(owner("b"))).holds(|yes| !*yes));
}

#[test]
fn a_probe_proves_only_what_was_looked_at() {
    let id = EvidenceId::lit;
    let yes = Answer::Known(true);
    let probe = |evidence| Probe {
        build: unknown("not_said"),
        evidence,
        observed_at: at(1.0),
    };
    let both = [id("E-1"), id("E-2")];
    assert!(
        probe(vec![(id("E-1"), yes), (id("E-2"), yes)])
            .proves(&both)
            .holds(|yes| *yes)
    );
    assert!(
        probe(vec![(id("E-1"), yes), (id("E-2"), Answer::Known(false))])
            .proves(&both)
            .holds(|yes| !*yes)
    );
    // Shown to be missing, also where the other one was not looked at.
    assert!(
        probe(vec![(id("E-2"), Answer::Known(false))])
            .proves(&both)
            .holds(|yes| !*yes)
    );
    let missing = probe(vec![(id("E-1"), yes)]).proves(&both);
    assert_eq!(missing.why_unknown(), Some(Reason::NOT_LOOKED_AT));
    let twice = probe(vec![(id("E-1"), yes), (id("E-1"), Answer::Known(false))]);
    assert_eq!(
        twice.proves(&both[..1]).why_unknown(),
        Some(Reason::CONTRADICTION)
    );
    assert_eq!(
        probe(Vec::new()).proves(&[]).why_unknown(),
        Some(Reason::EMPTY)
    );
}

/// An immutable read misses the turn that runs now, so its "nothing followed" is not one.
#[test]
fn a_look_without_the_write_ahead_log_allows_nothing() {
    let settled = Check {
        view: View::Settled,
        ..check()
    };
    assert!(check().still_stopped().holds(|yes| *yes));
    for answer in [settled.still_stopped(), settled.open_to(Ownership::Exact)] {
        assert_eq!(answer.why_unknown(), Some(Reason::SETTLED_ONLY));
    }
}

#[test]
fn a_reading_from_before_the_stop_is_not_one_after_it() {
    let live = Live {
        windows: Vec::new(),
        blocked: Answer::Known(None),
        read_at: at(10.0),
    };
    assert!(live.taken_after(Answer::Known(at(9.0))).holds(|yes| *yes));
    for stop in [10.0, 11.0] {
        let after = live.taken_after(Answer::Known(at(stop)));
        assert!(after.holds(|yes| !*yes));
    }
    assert!(
        live.taken_after(unknown("not_said"))
            .why_unknown()
            .is_some()
    );
}
