//! What a sender cannot do through the boundary: prepare a send to somebody else, of another kind, with words of its own,
//! without the proof the core will look for, or without the end its receiver gives it. Each refusal has an ordinary act
//! beside it that is taken.
use car_machine::app::error::Answer;
use car_machine::app::evidence::*;
use car_machine::app::ids::*;
use car_machine::app::kit::fake::{Fake, SPEC};
use car_machine::app::spec::*;
use car_machine::app::traits::*;
use std::time::Duration;

const P: ProductId = ProductId::Codex;

struct Case {
    check: Check,
    stop: Occurrence,
    now: Time,
    proof: Proof,
}

fn case(fake: &Fake) -> Case {
    let world = fake.world();
    let found = fake.scan(&world.scope, world.since).expect("scan");
    let mut stops = found.items.into_iter().filter_map(|seen| match seen.look {
        Look::Failure(failure) => Some(failure.occurrence),
        _ => None,
    });
    let marker = Marker::read(P, "[codex-auto-resume:0123456789abcdef]").expect("marker");
    Case {
        check: fake.check(&world.stopped[..1]).remove(0).expect("check"),
        stop: stops.next().expect("stop"),
        now: world.now,
        proof: Proof::Marker(marker),
    }
}

fn client() -> Proof {
    let id = ClientId::read(P, "00000000-0000-5000-8000-00000000c11e");
    Proof::Client(id.expect("id"))
}

fn route(action: ActionKind, lifetime: Lifetime, words: bool) -> RouteSpec {
    RouteSpec {
        action,
        lifetime,
        words,
        ..SPEC.routes[0].clone()
    }
}

impl Case {
    fn id(&self) -> &str {
        self.stop.conversation().id().as_str()
    }

    fn request<'a>(&'a self, route: &'a RouteSpec) -> PrepareRequest<'a> {
        PrepareRequest {
            check: &self.check,
            cause: Cause::Stop(&self.stop),
            route,
            proof: &self.proof,
            reserved_at: self.now,
            not_before: self.now,
            now: self.now,
        }
    }

    fn body(&self, rest: Vec<Piece>) -> Text {
        let mut pieces = vec![fixed(self.id())];
        pieces.extend(rest);
        Text {
            pieces,
            encoding: Encoding::JsonString,
        }
    }

    /// Written to a pipe, on the made-up product's own route.
    fn with(&self, rest: Vec<Piece>) -> Option<PrepareFault> {
        self.on(&SPEC.routes[0], rest)
    }

    fn on(&self, route: &RouteSpec, rest: Vec<Piece>) -> Option<PrepareFault> {
        let act = Act::Write(Write {
            to: Place::Pipe("queue".to_owned()),
            body: self.body(rest),
        });
        Prepared::new(&self.request(route), act, None, None).err()
    }

    fn start(&self) -> Start {
        Start {
            program: "C:\\app\\app.exe".to_owned(),
            arguments: vec![
                vec![fixed("--thread"), fixed(self.id())],
                vec![Piece::Words],
            ],
            environment: Vec::new(),
            folder: "C:\\home".to_owned(),
            home: None,
        }
    }
}

fn fixed(text: &str) -> Piece {
    Piece::Fixed(text.to_owned())
}

#[test]
fn a_prepared_send_has_one_place_for_the_words_and_none_of_its_own() {
    let fake = Fake::new(None).expect("fake");
    let case = case(&fake);
    let rest = vec![
        fixed("{\"text\":\""),
        Piece::Words,
        fixed("\",\"marker\":\""),
        Piece::Marker,
        fixed("\"}"),
    ];
    assert_eq!(case.with(rest), None);
    assert_eq!(case.with(vec![Piece::Words]), None);
    for wrong in [
        vec![fixed("continue")],
        vec![Piece::Marker],
        vec![Piece::Words, Piece::Words],
        vec![Piece::Words, Piece::Marker, Piece::Marker],
    ] {
        assert_eq!(case.with(wrong), Some(PrepareFault::Places));
    }
    // A marker of its own, also where it is split over two pieces.
    let own = vec![
        Piece::Words,
        fixed("[codex-auto-"),
        fixed("resume:0123456789abcdef]"),
    ];
    assert_eq!(case.with(own), Some(PrepareFault::Fixed));
    let nul = vec![Piece::Words, fixed("a\0b")];
    assert_eq!(case.with(nul), Some(PrepareFault::Fixed));
    let long = |more: usize| {
        let room = MAX_PREPARED - case.id().len();
        vec![Piece::Words, fixed(&"x".repeat(room + more))]
    };
    assert_eq!(case.with(long(1)), Some(PrepareFault::Fixed));
    assert_eq!(case.with(long(0)), None);
}

/// The core looks for what it chose before the claim. A request without a place for it would arrive and never be
/// recognized.
#[test]
fn a_prepared_send_carries_the_proof_that_will_be_looked_for() {
    let fake = Fake::new(None).expect("fake");
    let mut case = case(&fake);
    let silent = route(ActionKind::WriteRequest, Lifetime::AtTheStop, false);
    let wrong = Some(PrepareFault::Places);
    assert_eq!(case.with(vec![Piece::Words, Piece::Client]), wrong);
    assert_eq!(case.on(&silent, vec![]), wrong);
    case.proof = client();
    assert_eq!(case.with(vec![Piece::Words, Piece::Client]), None);
    assert_eq!(case.with(vec![Piece::Words]), wrong);
    let both = vec![Piece::Words, Piece::Client, Piece::Marker];
    assert_eq!(case.with(both), wrong);
    // With no words there is nothing to find but the turn the receipt names.
    case.proof = Proof::Turn;
    assert_eq!(case.on(&silent, vec![]), None);
    assert_eq!(case.on(&silent, vec![Piece::Words]), wrong);
    assert_eq!(case.with(vec![Piece::Words]), wrong);
    let other = Marker::read(ProductId::Claude, "[claude-auto-resume:0123456789abcdef]");
    case.proof = Proof::Marker(other.expect("marker"));
    let another = Some(PrepareFault::AnotherConversation);
    assert_eq!(case.with(vec![Piece::Words]), another);
}

/// A request that names nobody, or somebody else, would let the app choose; an answer to a hook needs no name, and a relay's
/// file can carry it.
#[test]
fn a_prepared_send_names_its_conversation() {
    let fake = Fake::new(None).expect("fake");
    let mut case = case(&fake);
    let other = fake.world().stopped[1].conversation.clone();
    let body = |first: &str| Text {
        pieces: vec![fixed(first), Piece::Words],
        encoding: Encoding::Plain,
    };
    let write = |first: &str| {
        Act::Write(Write {
            to: Place::Helper(3),
            body: body(first),
        })
    };
    let publish = |file: &str| {
        Act::Publish(Publish {
            claim: car_machine::app::traits::Claim {
                make: "ack\\1.json".into(),
                body: Vec::new(),
            },
            file: file.to_owned(),
            answer_at: "ack\\1.json".to_owned(),
            body: body(""),
        })
    };
    let make = |case: &Case, act: Act| {
        let route = route(act.kind(), Lifetime::UntilWithdrawn, true);
        Prepared::new(&case.request(&route), act, None, None).err()
    };
    let wrong = Some(PrepareFault::AnotherConversation);
    let id = case.id().to_owned();
    assert_eq!(make(&case, write(&id)), None);
    assert_eq!(make(&case, publish(&format!("go\\{id}.json"))), None);
    assert_eq!(make(&case, Act::Reply(body(""))), None);
    assert_eq!(make(&case, write("--last ")), wrong);
    assert_eq!(make(&case, write(other.id().as_str())), wrong);
    assert_eq!(make(&case, publish("go\\1.json")), wrong);
    case.check.conversation = other;
    assert_eq!(make(&case, write(&id)), wrong);
}

#[test]
fn a_prepared_send_is_the_act_of_its_route() {
    let fake = Fake::new(None).expect("fake");
    let case = case(&fake);
    let queue = route(ActionKind::StartProcess, Lifetime::UntilWithdrawn, true);
    let make = |route| {
        let act = Act::Start(case.start());
        Prepared::new(&case.request(route), act, None, None).err()
    };
    assert_eq!(make(&queue), None);
    assert_eq!(make(&SPEC.routes[0]), Some(PrepareFault::AnotherAct));
}

#[test]
fn every_place_of_an_act_is_one() {
    let fake = Fake::new(None).expect("fake");
    let case = case(&fake);
    let started = route(ActionKind::StartProcess, Lifetime::UntilWithdrawn, true);
    let start =
        |start: Start| Prepared::new(&case.request(&started), Act::Start(start), None, None).err();
    let relay = route(ActionKind::PublishRelay, Lifetime::UntilWithdrawn, true);
    let publish = |file: &str, answer_at: &str| {
        let act = Act::Publish(Publish {
            claim: car_machine::app::traits::Claim {
                make: "ack\\1.json".into(),
                body: Vec::new(),
            },
            file: file.to_owned(),
            answer_at: answer_at.to_owned(),
            body: case.body(vec![Piece::Words]),
        });
        Prepared::new(&case.request(&relay), act, None, None).err()
    };
    let variable = |name: &str, value: &str| Variable {
        name: name.to_owned(),
        value: value.to_owned(),
    };
    let wrong = Some(PrepareFault::Endpoint);
    assert_eq!(publish("go\\1.json", "ack\\1.json"), None);
    let telemetry = Start {
        environment: vec![variable("OTEL_SDK_DISABLED", "true")],
        ..case.start()
    };
    assert_eq!(start(telemetry), None);
    for bad in ["", "  ", "a\nb", "a\0b"] {
        assert_eq!(publish(bad, "ack\\1.json"), wrong, "{bad:?}");
        assert_eq!(publish("go\\1.json", bad), wrong, "{bad:?}");
        let program = bad.to_owned();
        assert_eq!(
            start(Start {
                program,
                ..case.start()
            }),
            wrong
        );
        let folder = bad.to_owned();
        assert_eq!(
            start(Start {
                folder,
                ..case.start()
            }),
            wrong
        );
    }
    for bad in [
        variable("", "x"),
        variable("A=B", "x"),
        variable("A", "x\0y"),
    ] {
        let environment = vec![bad];
        let one = Start {
            environment,
            ..case.start()
        };
        assert_eq!(start(one), wrong);
    }
}

/// The program looks in its default home unless it is told another: for a conversation of another root that has to be said.
#[test]
fn a_started_program_is_told_a_home_that_is_not_its_default() {
    let fake = Fake::new(None).expect("fake");
    let mut case = case(&fake);
    let started = route(ActionKind::StartProcess, Lifetime::UntilWithdrawn, true);
    let home = |name: &str| Variable {
        name: name.to_owned(),
        value: "D:\\second".to_owned(),
    };
    let make = |case: &Case, home, environment| {
        let start = Start {
            home,
            environment,
            ..case.start()
        };
        let request = PrepareRequest {
            cause: Cause::Stop(&case.stop),
            ..case.request(&started)
        };
        Prepared::new(&request, Act::Start(start), None, None).err()
    };
    let named = Some(home("CODEX_HOME"));
    assert_eq!(make(&case, None, vec![]), None);
    assert_eq!(make(&case, named.clone(), vec![]), None);
    let root = SPEC.identities.root(&"a".repeat(64)).expect("root");
    let scope = Scope {
        root,
        ..case.stop.conversation().scope().clone()
    };
    let second = Conversation::new(scope, case.stop.conversation().id().clone()).expect("one");
    case.stop = Occurrence::new(
        second.clone(),
        case.stop.failed().clone(),
        Answer::of(None, "not_said"),
        case.stop.position().clone(),
        case.now,
        Answer::Known(case.now),
    )
    .expect("one product");
    case.check.conversation = second;
    let wrong = Some(PrepareFault::Home);
    assert_eq!(make(&case, None, vec![]), wrong);
    assert_eq!(make(&case, named.clone(), vec![]), None);
    // Said twice, it is not known which one counts.
    let twice = make(&case, named, vec![home("codex_home")]);
    assert_eq!(twice, wrong);
}

/// The receiver refuses after 30 seconds, so the request says when, and says no later. The time runs from when it may act.
#[test]
fn a_request_ends_when_its_receiver_ends_it() {
    let fake = Fake::new(None).expect("fake");
    let case = case(&fake);
    let life = Lifetime::Expires(Duration::from_secs(30));
    let relay = route(ActionKind::PublishRelay, life, true);
    let make = |route, from: f64, end: Option<f64>| {
        let after = |seconds: f64| Time::new(case.now.seconds() + seconds).expect("time");
        let act = Act::Publish(Publish {
            claim: car_machine::app::traits::Claim {
                make: "ack\\1.json".into(),
                body: Vec::new(),
            },
            file: "go\\1.json".to_owned(),
            answer_at: "ack\\1.json".to_owned(),
            body: case.body(vec![Piece::Words]),
        });
        let request = PrepareRequest {
            not_before: after(from),
            ..case.request(route)
        };
        Prepared::new(&request, act, None, end.map(after)).err()
    };
    assert_eq!(make(&relay, 0.0, Some(30.0)), None);
    assert_eq!(make(&relay, 60.0, Some(90.0)), None);
    for end in [None, Some(31.0), Some(3600.0)] {
        assert_eq!(make(&relay, 0.0, end), Some(PrepareFault::NoEnd));
    }
    // Not from now where it may not act yet, and not from an earlier moment that has passed.
    assert_eq!(make(&relay, -20.0, Some(30.0)), None);
    for (from, end) in [(0.0, 0.0), (60.0, 60.0)] {
        assert_eq!(make(&relay, from, Some(end)), Some(PrepareFault::Expired));
    }
    // What waits until it is withdrawn may have an end and needs none.
    let waits = route(ActionKind::PublishRelay, Lifetime::UntilWithdrawn, true);
    for end in [None, Some(3600.0)] {
        assert_eq!(make(&waits, 0.0, end), None);
    }
}

/// The reservation comes first, for a stop and for a message of the edition's own.
#[test]
fn a_prepared_send_is_reserved() {
    let fake = Fake::new(None).expect("fake");
    let case = case(&fake);
    let own = RecordId::read(&"a".repeat(64)).expect("record");
    let make = |cause, reserved_at| {
        let request = PrepareRequest {
            cause,
            reserved_at,
            ..case.request(&SPEC.routes[0])
        };
        let act = Act::Write(Write {
            to: Place::Pipe("queue".to_owned()),
            body: case.body(vec![Piece::Words]),
        });
        Prepared::new(&request, act, None, None).err()
    };
    let later = Time::new(case.now.seconds() + 1.0).unwrap();
    for cause in [Cause::Stop(&case.stop), Cause::Own(&own)] {
        assert_eq!(make(cause, case.now), None);
        assert_eq!(make(cause, later), Some(PrepareFault::NotReserved));
    }
}

#[test]
fn a_reply_nobody_knows_is_not_a_refusal() {
    let fake = Fake::new(None).expect("fake");
    let case = case(&fake);
    let prepared = fake.prepare(&case.request(&SPEC.routes[0]));
    let prepared = prepared.expect("prepared");
    let says = |bytes| fake.receipt(&prepared, &WireReply { bytes, exit: None });
    assert!(says(b"taken").holds(|one| *one == Receipt::Accepted(None)));
    assert!(says(b"refused").holds(|one| matches!(one, Receipt::Refused { lasting: false, .. })));
    assert!(matches!(says(b""), Answer::Unknown(_)));
}

/// Taking one message back names the conversation and the message, and writes nothing of ours.
#[test]
fn a_withdrawal_names_what_it_takes_back() {
    let fake = Fake::new(None).expect("fake");
    let of = |number: usize| fake.world().stopped[number].conversation.clone();
    let id = "00000003-0000-4000-8000-000000000001";
    let item = PendingItem {
        words_hash: car_machine::app::error::Answer::Unknown(
            car_machine::app::error::Reason::NOT_LOOKED_AT,
        ),
        conversation: of(0),
        id: SPEC.identities.receipt(id).expect("id"),
        marker: Answer::of(None, "not_said"),
        client_id: None,
        taken: Answer::Known(false),
    };
    let ask = |pieces: Vec<Piece>| {
        let encoding = Encoding::JsonString;
        Withdrawal::new(
            &item,
            Undo::Ask(Write {
                to: Place::Helper(1),
                body: Text { pieces, encoding },
            }),
        )
    };
    let (mine, other) = (of(0).id().to_string(), of(1).id().to_string());
    let whole = ask(vec![fixed(&format!("{mine} {id}"))]).expect("taken");
    assert_eq!((whole.conversation(), whole.item()), (&of(0), &item.id));
    for text in [mine.clone(), id.to_owned(), format!("{other} {id}")] {
        let wrong = PrepareFault::AnotherConversation;
        assert_eq!(ask(vec![fixed(&text)]).err(), Some(wrong), "{text}");
    }
    let words = vec![fixed(&format!("{mine} {id}")), Piece::Words];
    assert_eq!(ask(words).err(), Some(PrepareFault::Places));
    let remove = |file: &str| {
        let file = file.to_owned();
        let claim = car_machine::app::traits::Claim {
            make: format!("ack\\{id}.json"),
            body: vec![],
        };
        Withdrawal::new(
            &item,
            Undo::Claim {
                claim,
                then_remove: file,
            },
        )
        .err()
    };
    assert_eq!(remove("go\\1.json"), None);
    assert_eq!(remove(" "), Some(PrepareFault::Endpoint));
    let plan = |make: String, size: usize| {
        let claim = car_machine::app::traits::Claim {
            make,
            body: vec![0; size],
        };
        Withdrawal::new(
            &item,
            Undo::Claim {
                claim,
                then_remove: "go/session.json".into(),
            },
        )
    };
    assert!(plan(format!("claims/{id}"), 0).is_ok());
    assert!(plan(format!("ack/{id}.json"), 64).is_ok());
    assert!(plan(format!("ack/{id}.json"), 65537).is_err());
    assert!(plan(format!("ack/new-{id}.json"), 24).is_err());
    assert!(remove(&format!("ACK\\{id}.json")).is_some());
    let made = fake.withdraw(&item).expect("the fake's own");
    assert!(matches!(made.undo(), Undo::Ask(_)));
}
