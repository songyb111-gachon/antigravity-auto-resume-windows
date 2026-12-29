//! Antigravity's finished part answering through the boundary: which of its results fill which field, and nothing it says
//! is lost on the way. `cargo test -p app-contract --features fit`.
#![cfg(feature = "fit")]
#[path = "../common/mod.rs"]
mod common;
mod reader;
mod sender;
use app_antigravity::delivery::{self, parse_rows};
use app_antigravity::errors::{self, Category, Classification, ErrorRow, Pool, classify_error};
use app_antigravity::quota::{self, QuotaReason, ResetEvidence};
use app_antigravity::relay::{Outcome, Refusal};
use app_contract::error::*;
use app_contract::evidence::*;
use app_contract::ids::*;
use app_contract::spec::*;
use app_contract::traits::*;
use serde_json::{Value, json};
use std::time::Duration;

const P: ProductId = ProductId::Antigravity;
const RELAY: EvidenceId = EvidenceId::lit("relay");
const DESKTOP: SurfaceId = SurfaceId::lit("desktop");
const PERSONS: KindId = KindId::lit("persons");

const fn rule(category: &'static str, kind: FailureKind) -> FailureRule {
    FailureRule {
        category: CategoryId::lit(category),
        kind,
        minimum: Duration::ZERO,
    }
}
const WINDOWS: &[WindowSpec] = &[
    WindowSpec {
        id: WindowId::lit("5h"),
        span: Some(Duration::from_secs(18_000)),
    },
    WindowSpec {
        id: WindowId::lit("weekly"),
        span: Some(Duration::from_secs(604_800)),
    },
];
const fn pool(id: &'static str) -> QuotaSpec {
    QuotaSpec {
        pool: PoolId::lit(id),
        windows: WINDOWS,
        paid: PaidRule::WrittenReset,
    }
}
const SPEC: Spec = Spec {
    product: &ProductSpec {
        id: P,
        name: "Antigravity Auto Resume",
        app: "Antigravity",
        repository: "antigravity-auto-resume",
    },
    identities: &IdentitySpec {
        product: P,
        roots: &[Form::Hex(64)],
        account: None,
        receipt: Some(Form::Hex(32)),
    },
    failures: &[
        rule("usage_limit", FailureKind::Limit),
        rule("server_5xx", FailureKind::Transient),
        rule("timeout", FailureKind::Transient),
        rule("rate_limit_transient", FailureKind::Transient),
        rule("terminal_policy", FailureKind::NeedsPerson),
        rule("terminal_permission", FailureKind::NeedsPerson),
        rule("terminal_auth", FailureKind::NeedsPerson),
        rule("terminal_invalid", FailureKind::NeedsPerson),
        rule("terminal_failure", FailureKind::NeedsPerson),
        rule("terminal_user", FailureKind::NeedsPerson),
        rule("unknown", FailureKind::Unknown),
    ],
    quotas: &[pool("gemini"), pool("claude_gpt")],
    kinds: &[KindSpec {
        id: PERSONS,
        watched: Some(Edition::Standard),
    }],
    routes: &[RouteSpec {
        id: RouteId::lit("relay"),
        surface: DESKTOP,
        edition: Edition::Standard,
        action: ActionKind::PublishRelay,
        lifetime: Lifetime::Expires(Duration::from_secs(30)),
        arrives_as: Origin::User,
        owner: Ownership::Exact,
        words: true,
        max_chars: 4096,
        as_argument: true,
        // `MAX_REQUEST_AGE + SEND_TIMEOUT` is how long its own Python waits (relay.py:235); measured on the app is nothing yet.
        look_age: None,
        reply_wait: None,
        time_left: None,
        evidence: &[RELAY],
    }],
    features: &[],
    integration: &[Integration::Plugin, Integration::Relay],
    evidence: &[RELAY],
};

fn time(value: Option<f64>) -> Option<Time> {
    value.and_then(Time::new)
}
fn pool_of(pool: Pool) -> Answer<PoolId> {
    let known = (pool != Pool::Unknown).then(|| PoolId::read(pool.as_str()));
    Answer::of(known.flatten(), "pool_not_known")
}

/// `Classification` to the fields of `Failure`; `None` when the part refused the evidence, which is no failure.
fn failure(occurrence: Occurrence, said: &Classification) -> Option<Failure> {
    Some(Failure {
        occurrence,
        category: CategoryId::read(said.category?.as_str())?,
        code: said.unknown_code.as_deref().and_then(NativeCode::read),
        retry_after: said.retry_after.map(Duration::from_secs),
        reset: Answer::of(time(said.reset_at).map(Reset::At), "no_reset"),
        window: Answer::of(None, "window_not_said"),
        blocked_pool: pool_of(said.blocked_pool),
        conversation_pool: pool_of(said.conversation_pool),
        progress: Answer::of(None, "not_in_the_part"),
        uncertain: false,
        started_at: Answer::of(None, "not_in_the_part"),
        usage_then: Answer::of(None, "not_in_the_part"),
    })
}

fn golden() -> Vec<Value> {
    serde_json::from_str(include_str!(
        "../../../app-antigravity/tests/golden/errors.json"
    ))
    .expect("the part's own cases")
}
fn classify(case: &Value, payload: &[u8]) -> Classification {
    let row = ErrorRow {
        payload: Some(payload),
        step_index: &case["step"],
        step_status: &case["status"],
        summary_cut_off: case["cut"] == true,
        summary_refusal: case["refusal"].as_str(),
    };
    classify_error(Some(&row), case["model"].as_str(), true)
}
fn payload(case: &Value) -> Vec<u8> {
    serde_json::from_value(case["data"].clone()).expect("payload")
}
fn conversation(number: u32) -> Conversation {
    let scope = Scope {
        surface: DESKTOP,
        root: RootId::standard(P),
    };
    let id = format!("0a1b2c3d-0001-4000-8000-{number:012x}");
    Conversation::new(scope, ConversationId::read(P, &id).expect("id")).expect("one product")
}

/// The part keeps `step_turn_id` to itself; only a marker's row shows it. It has to be published.
fn event(conversation: &Conversation, step: u64) -> EventId {
    let marker = "[antigravity-auto-resume:0123456789abcdef]";
    let row = json!({"step_index": step, "type": "USER_INPUT", "source": "USER_EXPLICIT", "content": marker});
    let parsed = parse_rows(&[Some(row)], true).expect("row");
    let rows = delivery::marker_rows(conversation.id().as_str(), marker, &parsed).expect("rows");
    EventId::read(P, &rows[0].turn_id).expect("a UUID")
}

/// The tables with times made up for the tests.
fn timed_spec() -> Spec {
    let route = common::timed(SPEC.routes[0].clone());
    Spec {
        routes: Box::leak(Box::new([route])),
        ..SPEC
    }
}

#[test]
fn the_tables_are_sound_and_name_every_word_of_the_part() {
    assert_eq!(validate(&SPEC), []);
    use Category::*;
    for category in [
        UsageLimit,
        Server5xx,
        Timeout,
        RateLimitTransient,
        TerminalPolicy,
        TerminalPermission,
        TerminalAuth,
        TerminalInvalid,
        TerminalFailure,
        TerminalUser,
        Unknown,
    ] {
        let kind = SPEC.kind(&CategoryId::read(category.as_str()).expect("word"));
        assert_eq!(kind.recoverable(), category.recoverable(), "{category:?}");
        assert_eq!(kind == FailureKind::Transient, category.transient());
        assert_eq!(kind == FailureKind::Unknown, category == Unknown);
    }
}

/// All 1,508 error cases of the part: every one that is a failure becomes one, with each value the part gave.
#[test]
fn every_classified_error_is_a_failure_and_no_other() {
    let (mut failures, mut refused, mut codes) = (0, 0, 0);
    for case in golden() {
        let said = classify(&case, &payload(&case));
        let stop = conversation(1);
        let occurrence = Occurrence::new(
            stop.clone(),
            event(&stop, 35),
            Answer::of(None, "not_said"),
            Position {
                history: HistoryId::of(stop.id()),
                index: Sequence::new(35).expect("step"),
            },
            Time::new(1_767_225_000.0).expect("time"),
            Answer::of(time(said.stopped_at), "not_said"),
        )
        .expect("one product");
        let Some(made) = failure(occurrence, &said) else {
            assert_eq!(said.category, None, "{case}");
            assert_eq!(
                Reason::new(said.reason.as_str()).as_str(),
                said.reason.as_str()
            );
            refused += 1;
            continue;
        };
        failures += 1;
        assert_eq!(
            said.category.map(Category::as_str),
            Some(made.category.as_str())
        );
        assert_eq!(SPEC.kind(&made.category).recoverable(), said.recoverable);
        assert_eq!(
            made.code.as_ref().map(NativeCode::as_str),
            said.unknown_code.as_deref()
        );
        codes += usize::from(made.code.is_some());
        assert_eq!(
            made.retry_after.map(|wait| wait.as_secs()),
            said.retry_after
        );
        let reset = said.reset_at;
        assert!(match made.reset {
            Answer::Known(Reset::At(at)) => reset == Some(at.seconds()),
            _ => reset.is_none(),
        });
        for (ours, theirs) in [
            (&made.blocked_pool, said.blocked_pool),
            (&made.conversation_pool, said.conversation_pool),
        ] {
            assert_eq!(
                ours.as_ref().holds(|id| id.as_str() == theirs.as_str()),
                theirs != Pool::Unknown
            );
        }
    }
    assert!(
        failures > 300 && refused > 50 && codes > 5,
        "{failures} {refused} {codes}"
    );
}

/// What the runner needs of `usage._combined` is in `Usage`: the reference's own answer, made again from the boundary's
/// two observations and [`PaidRule::WrittenReset`], over every pair of a reading and a stop.
#[test]
fn the_combined_answer_can_be_made_from_the_two_observations() {
    fn again(usage: &Usage, now: f64) -> Option<bool> {
        let reset = match usage.last_stop.items.first().map(|stop| stop.reset) {
            None => None,
            // Of several resets the latest: once it has passed, so has the newest stop's own.
            Some(Answer::Known(Reset::At(at) | Reset::NotBefore(at))) => Some(at.seconds()),
            Some(_) => return None,
        };
        if reset.is_some_and(|reset| now < reset) {
            return Some(false);
        }
        match usage.live.as_ref().and_then(Live::some_left) {
            Answer::Known(left) => Some(left),
            // One conversation could not be read: it may hold a later stop.
            Answer::Unknown(_) if usage.last_stop.coverage != Coverage::Whole => None,
            Answer::Unknown(_) => reset.map(|_| true),
        }
    }
    let bucket = |fraction: Value| json!({"id": "gemini-5h", "window": "5h", "remaining_fraction": fraction, "reset_time": "2027-01-01T00:00:00Z"});
    let reading = |buckets: Vec<Value>| {
        let body = json!({"command": {"data": {"groups": [{"buckets": buckets}]}}});
        quota::parse_usage(body.to_string().as_bytes())
    };
    let mut readings = vec![quota::unread(QuotaReason::AgyTimeout)];
    let mut amount = bucket(json!(null));
    amount["remaining_amount"] = json!(12);
    amount.as_object_mut().unwrap().remove("remaining_fraction");
    let mut other = bucket(json!(0.0));
    other["window"] = json!("monthly");
    let mut off = other.clone();
    off["disabled"] = json!(true);
    for buckets in [
        vec![],
        vec![bucket(json!(0.5))],
        vec![bucket(json!(0.0))],
        vec![bucket(json!(2.0))],
        vec![amount],
        vec![bucket(json!(0.5)), other],
        vec![bucket(json!(0.5)), off.clone()],
        vec![off],
    ] {
        readings.push(reading(buckets));
    }
    let seen: Vec<Option<bool>> = readings.iter().map(|one| one.gemini.available).collect();
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(seen, [None, None, yes, no, None, yes, no, yes, None]);
    let stops = [
        ResetEvidence::NoStop,
        ResetEvidence::Agreed(1000.0),
        ResetEvidence::Conflicting {
            latest_reset: 1000.0,
        },
        ResetEvidence::Unknown,
    ];
    let mut compared = 0;
    let time = |at| Time::new(at).expect("time");
    for pools in &readings {
        for evidence in stops {
            let reset = match evidence {
                ResetEvidence::NoStop => None,
                ResetEvidence::Agreed(at) => Some(Answer::Known(Reset::At(time(at)))),
                ResetEvidence::Conflicting { latest_reset } => {
                    Some(Answer::Known(Reset::NotBefore(time(latest_reset))))
                }
                ResetEvidence::Unknown => Some(Answer::of(None, "reset_not_known")),
            };
            let stop = reset.map(|reset| LastStop {
                stopped_at: Answer::of(None, "not_said"),
                reset,
            });
            for (now, unread) in [999.0, 1000.0, 1001.0]
                .into_iter()
                .zip([false; 3])
                .chain([999.0, 1000.0, 1001.0].into_iter().zip([true; 3]))
            {
                let found = stop.clone().into_iter().collect();
                let usage = Usage {
                    quota: QuotaKey {
                        owner: Answer::of(None, "not_said"),
                        pool: PoolId::lit("gemini"),
                    },
                    live: live(&pools.gemini, now),
                    last_stop: if unread {
                        Found::partial(found, "a_conversation_unread")
                    } else {
                        Found::whole(found)
                    },
                    paid: Answer::of(None, "setting_not_readable"),
                };
                let theirs =
                    quota::combined(Pool::Gemini, evidence, Some(&pools.gemini), now, unread);
                assert_eq!(
                    again(&usage, now),
                    theirs.available,
                    "{evidence:?} {now} {unread} {pools:?}"
                );
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 216);
}

fn live(reading: &quota::Reading, now: f64) -> Answer<Live> {
    // Also where it was impossible: the part then keeps no bucket of it.
    if reading.buckets.iter().all(|bucket| bucket.disabled) {
        return Answer::Unknown(Reason::new(reading.reason.as_str()));
    }
    let window = |bucket: &quota::Bucket| Window {
        used_percent: Answer::of(None, "remaining_only"),
        length: Answer::of(bucket.window.map(quota::Window::length), "unnamed_window"),
        id: Answer::of(
            bucket.window.and_then(|w| WindowId::read(w.as_str())),
            "no_word_for_it",
        ),
        remaining: match (bucket.remaining, bucket.fraction) {
            (Some(left), true) => Answer::of(Remaining::share(left), "fraction_out_of_range"),
            (Some(left), false) => Answer::of(Remaining::amount(left), "not_an_amount"),
            (None, _) => Answer::of(None, "not_said"),
        },
        reset: Answer::of(time(bucket.reset_at).map(Reset::At), "not_said"),
    };
    Answer::Known(Live {
        windows: reading
            .buckets
            .iter()
            .filter(|b| !b.disabled)
            .map(window)
            .collect(),
        // `agy` has no word for it but `disabled`, which takes the bucket away.
        blocked: Answer::Known(None),
        read_at: Time::new(now).expect("time"),
    })
}
