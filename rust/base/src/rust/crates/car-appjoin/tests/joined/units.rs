//! The product's rule for usage, what cannot be joined, and the two acts the system itself can do.

use crate::rig::folder;
use crate::world::*;
use car_appjoin::hands::{Did, Hands, SystemHands};
use car_appjoin::{App, Filled, Join, NotJoined, Parts, Stopped, decide};
use car_machine::app::error::{Answer, Found};
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::spec::*;
use car_machine::app::traits::{Application, Claim, Undo, Variable};
use std::path::Path;
use std::time::{Duration, Instant};

fn window(id: &'static str, left: Option<f64>) -> Window {
    Window {
        id: Answer::Known(WindowId::lit(id)),
        remaining: Answer::of(left.map(Remaining::Share), "not_said"),
        used_percent: Answer::of(None, "not_said"),
        length: Answer::of(None, "not_said"),
        reset: Answer::Known(Reset::At(at(RESET))),
    }
}

fn usage(read_at: Option<f64>, windows: Vec<Window>, stops: &[Option<Reset>]) -> Usage {
    let live = read_at.map(|read| Live {
        windows,
        blocked: Answer::Known(None),
        read_at: at(read),
    });
    let stop = |reset: &Option<Reset>| LastStop {
        stopped_at: Answer::Known(at(STOP)),
        reset: Answer::of(*reset, "not_written"),
    };
    Usage {
        quota: QuotaKey {
            owner: Answer::of(None, "not_said"),
            pool: PoolId::lit(FIRST_POOL),
        },
        live: Answer::of(live, "not_read"),
        last_stop: Found::whole(stops.iter().map(stop).collect()),
        paid: Answer::Known(PaidUse::Excluded),
    }
}

fn stopped(reset: Option<Reset>) -> Stopped {
    Stopped {
        limit: true,
        at: Answer::Known(at(STOP)),
        reset: Answer::of(reset, "not_written"),
        window: Answer::Known(WindowId::lit("5h")),
        seen_at: at(RESET + 50.0),
    }
}

fn verdict(rule: PaidRule, stopped: &Stopped, usage: &Usage, now: f64) -> Option<bool> {
    let quota = QuotaSpec {
        paid: rule,
        ..TWO.quotas[0].clone()
    };
    match decide(&quota, stopped, usage, at(now)).available {
        Answer::Known(yes) => Some(yes),
        Answer::Unknown(_) => None,
    }
}

const RULES: [PaidRule; 3] = [
    PaidRule::Excluded,
    PaidRule::LiveReading,
    PaidRule::WrittenReset,
];

fn full() -> Vec<Window> {
    vec![window("5h", Some(0.5)), window("weekly", Some(0.5))]
}

#[test]
fn a_reading_opens_only_when_it_is_whole_and_from_after_the_stop() {
    let past = Some(Reset::At(at(RESET)));
    let now = RESET + 60.0;
    for rule in RULES {
        let is = |usage: &Usage| verdict(rule, &stopped(past), usage, now);
        assert_eq!(
            is(&usage(Some(now), full(), &[past])),
            Some(true),
            "{rule:?}"
        );
        let old = usage(Some(STOP - 5.0), full(), &[past]);
        let later = usage(Some(now + 5.0), full(), &[past]);
        let half = usage(
            Some(now),
            vec![window("5h", Some(0.5)), window("weekly", None)],
            &[past],
        );
        // A written reset that has passed answers in the place of a reading that says nothing.
        let instead = (rule == PaidRule::WrittenReset).then_some(true);
        for (what, usage) in [("old", old), ("from later", later), ("half", half)] {
            assert_eq!(is(&usage), instead, "{rule:?} {what}");
        }
        let empty = usage(
            Some(now),
            vec![window("5h", Some(0.0)), window("weekly", Some(1.0))],
            &[past],
        );
        assert_eq!(is(&empty), Some(false), "{rule:?}");
    }
}

#[test]
fn a_stop_that_is_no_limit_says_why_nothing_was_read() {
    let passing = Stopped {
        limit: false,
        ..stopped(None)
    };
    let quota = QuotaSpec {
        paid: PaidRule::WrittenReset,
        ..TWO.quotas[0].clone()
    };
    let none = usage(None, Vec::new(), &[]);
    let said = decide(&quota, &passing, &none, at(RESET)).available;
    assert_eq!(said.why_unknown().map(|why| why.as_str()), Some("not_read"));
}

#[test]
fn a_written_reset_opens_only_a_limit_whose_every_reset_is_known_and_past() {
    let (past, ahead) = (
        Some(Reset::At(at(RESET))),
        Some(Reset::At(at(RESET + 500.0))),
    );
    let rule = PaidRule::WrittenReset;
    let now = RESET + 60.0;
    let read = |stop: &Stopped, stops: &[Option<Reset>]| {
        verdict(rule, stop, &usage(None, Vec::new(), stops), now)
    };
    assert_eq!(read(&stopped(past), &[past]), Some(true));
    assert_eq!(read(&stopped(past), &[past, ahead]), Some(false));
    assert_eq!(read(&stopped(ahead), &[past]), Some(false));
    assert_eq!(read(&stopped(past), &[past, None]), None);
    assert_eq!(read(&stopped(past), &[Some(Reset::InDays(2))]), None);
    assert_eq!(read(&stopped(past), &[]), None);
    let passing = Stopped {
        limit: false,
        ..stopped(past)
    };
    assert_eq!(read(&passing, &[past]), None);
    let mut holed = usage(None, Vec::new(), &[past]);
    holed.last_stop = Found::partial(holed.last_stop.items, "hole");
    assert_eq!(verdict(rule, &stopped(past), &holed, now), None);
    // The two other rules never take a time for a reading.
    for rule in [PaidRule::Excluded, PaidRule::LiveReading] {
        let none = usage(None, Vec::new(), &[past]);
        assert_eq!(verdict(rule, &stopped(past), &none, now), None, "{rule:?}");
    }
}

#[test]
fn paid_use_that_is_possible_or_unknown_holds_where_the_rule_excludes_it() {
    let past = Some(Reset::At(at(RESET)));
    let now = RESET + 60.0;
    for (paid, wanted) in [
        (Answer::Known(PaidUse::Possible), Some(false)),
        (Answer::of(None, "not_said"), None),
    ] {
        let mut read = usage(Some(now), full(), &[past]);
        read.paid = paid;
        assert_eq!(
            verdict(PaidRule::Excluded, &stopped(past), &read, now),
            wanted
        );
    }
}

struct Nothing;
impl App for Nothing {
    fn with(&self, _: &mut dyn FnMut(&Application<'_>)) {}
}

static OTHER_WORD: Spec = Spec {
    failures: &[
        FailureRule {
            category: CategoryId::lit("weekly_limit"),
            kind: FailureKind::Limit,
            minimum: Duration::ZERO,
        },
        FailureRule {
            category: UNKNOWN_CATEGORY,
            kind: FailureKind::Unknown,
            minimum: Duration::ZERO,
        },
    ],
    ..crate::world::SPEC
};

fn joined(spec: &'static Spec, product: ProductId, route: &'static str) -> Option<NotJoined> {
    let parts = Parts {
        spec,
        scope: Scope {
            surface: SurfaceId::lit("app"),
            root: RootId::standard(product),
        },
        edition: Edition::Standard,
        route: RouteId::lit(route),
        app: Box::new(Nothing),
        hands: Box::new(SystemHands { folder: None }),
        clock: Box::new(|| NOW),
    };
    Join::new(parts).err()
}
const NOW: f64 = RESET;

#[test]
fn a_product_that_does_not_fit_is_not_joined() {
    assert_eq!(joined(&ONE, P, "queue"), None);
    assert_eq!(joined(&TWO, P, "queue"), None);
    assert_eq!(joined(&ONE, P, "steer"), Some(NotJoined::Route));
    assert_eq!(
        joined(
            &ONE,
            if P == ProductId::Grok {
                ProductId::Codex
            } else {
                ProductId::Grok
            },
            "queue"
        ),
        Some(NotJoined::Scope)
    );
    assert_eq!(joined(&OTHER_WORD, P, "queue"), Some(NotJoined::LimitWord));
}

fn request(claim: &str) -> Filled {
    Filled::Publish {
        file: "one.request".into(),
        answer_at: "one.answer".into(),
        claim: Claim {
            make: claim.into(),
            body: b"mine".to_vec(),
        },
        body: b"words".to_vec(),
    }
}

fn relay(folder: &Path) -> SystemHands {
    SystemHands {
        folder: Some(folder.to_owned()),
    }
}

#[test]
fn a_request_is_published_whole_and_answered() {
    let folder = folder();
    let Did::Done(answering) = relay(&folder).act(&request("one.claim")) else {
        panic!("published");
    };
    assert_eq!(std::fs::read(folder.join("one.request")).unwrap(), b"words");
    assert_eq!(
        std::fs::read_dir(&**folder).unwrap().count(),
        1,
        "no draft is left"
    );
    std::fs::write(folder.join("one.answer"), b"taken").unwrap();
    let reply = answering.reply(Duration::from_secs(1)).unwrap();
    assert_eq!(
        (reply.bytes.as_slice(), reply.exit),
        (b"taken".as_slice(), None)
    );
}

#[test]
fn a_request_nobody_answers_is_claimed_and_taken_away() {
    let folder = folder();
    let Did::Done(answering) = relay(&folder).act(&request("one.claim")) else {
        panic!("published");
    };
    assert!(answering.reply(Duration::from_millis(120)).is_none());
    assert!(!folder.join("one.request").exists());
    assert_eq!(std::fs::read(folder.join("one.claim")).unwrap(), b"mine");

    // The relay claimed it first: it is the relay's, and stays.
    let _ = std::fs::remove_file(folder.join("one.claim"));
    let Did::Done(answering) = relay(&folder).act(&request("one.claim")) else {
        panic!("published");
    };
    std::fs::write(folder.join("one.claim"), b"relay").unwrap();
    assert!(answering.reply(Duration::from_millis(120)).is_none());
    assert!(folder.join("one.request").exists());
    assert_eq!(std::fs::read(folder.join("one.claim")).unwrap(), b"relay");
}

#[test]
fn a_request_is_not_published_over_another_or_outside_its_folder() {
    let folder = folder();
    let untouched = |what: &Filled| matches!(relay(&folder).act(what), Did::Untouched(_));
    for place in ["../one.claim", "C:/one.claim", "one:claim", "", "a/../../b"] {
        assert!(untouched(&request(place)), "{place}");
    }
    for there in ["one.request", "one.answer", "one.claim"] {
        std::fs::write(folder.join(there), b"old").unwrap();
        assert!(untouched(&request("one.claim")), "{there}");
        assert_eq!(std::fs::read(folder.join(there)).unwrap(), b"old");
        std::fs::remove_file(folder.join(there)).unwrap();
    }
    assert!(matches!(
        SystemHands { folder: None }.act(&request("one.claim")),
        Did::Untouched(_)
    ));
}

#[test]
fn a_withdrawal_takes_only_what_nobody_claimed() {
    let folder = folder();
    std::fs::write(folder.join("one.request"), b"words").unwrap();
    let undo = Undo::Claim {
        claim: Claim {
            make: "one.claim".into(),
            body: b"mine".to_vec(),
        },
        then_remove: "one.request".into(),
    };
    std::fs::write(folder.join("one.claim"), b"relay").unwrap();
    relay(&folder).undo(&undo, Duration::ZERO);
    assert!(folder.join("one.request").exists());
    std::fs::remove_file(folder.join("one.claim")).unwrap();
    relay(&folder).undo(&undo, Duration::ZERO);
    assert!(!folder.join("one.request").exists());
}

fn start(arguments: &[&str], program: &str) -> Filled {
    Filled::Start {
        program: program.into(),
        arguments: arguments.iter().map(|one| (*one).to_owned()).collect(),
        environment: vec![Variable {
            name: "CAR_APPJOIN_TEST".into(),
            value: "here".into(),
        }],
        folder: std::env::temp_dir().to_string_lossy().into_owned(),
        home: None,
    }
}

/// Programs of Windows itself. Nothing freshly built is started here.
#[test]
fn a_program_is_started_and_read_within_its_time() {
    let system = std::env::var("SystemRoot").unwrap() + "\\System32\\";
    let hands = SystemHands { folder: None };
    let Did::Done(answering) = hands.act(&start(
        &["/d", "/c", "echo %CAR_APPJOIN_TEST%&exit 3"],
        &(system.clone() + "cmd.exe"),
    )) else {
        panic!("started");
    };
    let reply = answering.reply(Duration::from_secs(20)).unwrap();
    assert_eq!(
        (reply.bytes.trim_ascii(), reply.exit),
        (b"here".as_slice(), Some(3))
    );

    let sleeps = [
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        "Start-Sleep 60",
    ];
    let shell = system.clone() + "WindowsPowerShell\\v1.0\\powershell.exe";
    let Did::Done(answering) = hands.act(&start(&sleeps, &shell)) else {
        panic!("started");
    };
    let began = Instant::now();
    assert!(answering.reply(Duration::from_millis(300)).is_none());
    assert!(began.elapsed() < Duration::from_secs(10));

    let none = hands.act(&start(&[], &(system + "no-such-program-here.exe")));
    assert!(matches!(none, Did::Untouched(_)));
}

#[test]
fn a_late_claim_never_deletes_a_replacement_in_a_shared_slot() {
    let folder = folder();
    let slot = folder.join("one.request");
    std::fs::write(&slot, b"first").unwrap();
    let undo = Undo::Claim {
        claim: Claim {
            make: "first.claim".into(),
            body: vec![],
        },
        then_remove: "one.request".into(),
    };
    std::fs::remove_file(&slot).unwrap();
    std::fs::write(&slot, b"second").unwrap();
    relay(&folder).undo(&undo, Duration::ZERO);
    assert_eq!(std::fs::read(&slot).unwrap(), b"second");
}

#[test]
fn system_hands_require_a_dedicated_request_path_before_publishing() {
    let folder = folder();
    let hands = relay(&folder);
    assert!(matches!(
        hands.act(&request("another.claim")),
        Did::Untouched("reusable_request_path")
    ));
}

#[test]
fn a_dedicated_publication_can_time_out() {
    let folder = folder();
    let hands = relay(&folder);
    let answer = match hands.act(&request("one.claim")) {
        Did::Done(answer) => answer,
        Did::Untouched(why) | Did::Unclear(why) => panic!("{why}"),
    };
    assert!(answer.reply(Duration::ZERO).is_none());
    assert!(!folder.join("one.request").exists());
}

#[test]
fn a_dedicated_path_allows_the_ordinary_withdrawal() {
    let folder = folder();
    std::fs::write(folder.join("abc.json"), b"request").unwrap();
    let undo = Undo::Claim {
        claim: Claim {
            make: "abc".into(),
            body: vec![],
        },
        then_remove: "abc.json".into(),
    };
    relay(&folder).undo(&undo, Duration::ZERO);
    assert!(!folder.join("abc.json").exists());
    assert!(folder.join("abc").exists());
}

#[test]
fn two_elapsed_times_for_the_same_newest_limit_cannot_open_it() {
    let past = Some(Reset::At(at(RESET)));
    let other = Some(Reset::At(at(RESET - 5.0)));
    let read = usage(None, Vec::new(), &[past, other]);
    assert_eq!(
        verdict(PaidRule::WrittenReset, &stopped(past), &read, RESET + 1.0),
        None
    );
}
