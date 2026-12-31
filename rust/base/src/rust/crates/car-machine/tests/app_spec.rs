//! `validate` names every error of a table, and none in a sound one.
use car_machine::app::error::{Answer, Reason};
use car_machine::app::evidence::{Origin, Ownership};
use car_machine::app::ids::*;
use car_machine::app::kit::fake::SPEC;
use car_machine::app::spec::*;
use std::time::Duration;

fn faults(spec: &Spec) -> Vec<String> {
    validate(spec).iter().map(ToString::to_string).collect()
}

#[test]
fn a_sound_product_has_no_error() {
    assert_eq!(faults(&SPEC), Vec::<String>::new());
    assert_eq!(
        SPEC.kind(&CategoryId::lit("usage_limit")),
        FailureKind::Limit
    );
    assert_eq!(
        SPEC.kind(&CategoryId::lit("never_heard_of")),
        FailureKind::Unknown
    );
    assert!(FailureKind::Limit.recoverable() && FailureKind::Transient.recoverable());
    for kind in [
        FailureKind::NeedsPerson,
        FailureKind::Terminal,
        FailureKind::Unknown,
    ] {
        assert!(!kind.recoverable());
    }
}

const fn rule(category: &'static str, kind: FailureKind) -> FailureRule {
    FailureRule {
        category: CategoryId::lit(category),
        kind,
        minimum: Duration::ZERO,
    }
}

#[test]
fn a_product_that_only_watches_needs_no_route_and_no_quota() {
    const QUIET: Spec = Spec {
        failures: &[
            rule("terminal_auth", FailureKind::NeedsPerson),
            rule("unknown", FailureKind::Unknown),
        ],
        quotas: &[],
        routes: &[],
        features: &[],
        ..SPEC
    };
    assert_eq!(faults(&QUIET), Vec::<String>::new());
}

const fn window(id: &'static str, seconds: u64) -> WindowSpec {
    WindowSpec {
        id: WindowId::lit(id),
        span: Some(Duration::from_secs(seconds)),
    }
}

const BAD_ROUTE: RouteSpec = RouteSpec {
    id: RouteId::lit("hook"),
    surface: SurfaceId::lit("the app"),
    edition: Edition::Standard,
    action: ActionKind::ReplyToHook,
    lifetime: Lifetime::Expires(Duration::ZERO),
    arrives_as: Origin::Assistant,
    owner: Ownership::Elsewhere,
    words: true,
    max_chars: 10,
    as_argument: false,
    look_age: None,
    reply_wait: Some(Duration::ZERO),
    time_left: None,
    evidence: &[],
};

const BAD: Spec = Spec {
    product: &ProductSpec {
        id: ProductId::Grok,
        name: "Fake",
        app: " ",
        repository: "fake",
    },
    identities: &IdentitySpec {
        product: ProductId::Codex,
        roots: &[Form::Hex(64), Form::Name { min: 1, max: 80 }, Form::Uuid],
        account: None,
        receipt: Some(Form::Slug { min: 9, max: 8 }),
    },
    failures: &[
        rule("usage_limit", FailureKind::Limit),
        rule("usage_limit", FailureKind::Transient),
        rule("usage limit", FailureKind::Terminal),
        rule("unknown", FailureKind::Transient),
    ],
    quotas: &[
        QuotaSpec {
            pool: PoolId::lit("plan"),
            windows: &[window("5h", 0), window("5h", 1)],
            paid: PaidRule::Excluded,
        },
        QuotaSpec {
            pool: PoolId::lit("plan"),
            windows: &[],
            paid: PaidRule::Excluded,
        },
    ],
    kinds: &[
        KindSpec {
            id: KindId::lit("person"),
            watched: None,
        },
        KindSpec {
            id: KindId::lit("person"),
            watched: None,
        },
    ],
    routes: &[
        BAD_ROUTE,
        RouteSpec {
            id: RouteId::lit("relay"),
            surface: SurfaceId::lit("app"),
            action: ActionKind::PublishRelay,
            arrives_as: Origin::User,
            lifetime: Lifetime::Expires(Duration::from_secs(30)),
            owner: Ownership::Exact,
            words: true,
            max_chars: 0,
            as_argument: false,
            look_age: None,
            reply_wait: None,
            time_left: Some(Duration::from_secs(30)),
            evidence: &[EvidenceId::lit("F-1"), EvidenceId::lit("F-l")],
            edition: Edition::Standard,
        },
    ],
    features: &[
        FeatureSpec {
            id: FeatureId::lit("recovery"),
            edition: Edition::Standard,
            needs: &[Ability::Send],
            evidence: &[],
        },
        FeatureSpec {
            id: FeatureId::lit("status"),
            edition: Edition::Standard,
            needs: &[Ability::Read],
            evidence: &[],
        },
    ],
    integration: &[Integration::Plugin, Integration::Plugin],
    evidence: &[EvidenceId::lit("F-1")],
};

/// Every fault of the enum but `absent_ability` and `no_quota` (below), each found in one pass.
#[test]
fn every_error_is_reported_at_once() {
    let want = [
        "Product  : bad_word",
        "Identities codex-auto-resume: another_product",
        "Identities Slug { min: 9, max: 8 }: empty_form",
        "Identities Hex(64)/Name { min: 1, max: 80 }: overlapping_forms",
        "Identities Name { min: 1, max: 80 }/Uuid: overlapping_forms",
        "Failures usage_limit: duplicate",
        "Failures usage limit: bad_word",
        "Failures unknown: unknown_not_unknown",
        "Quotas plan: duplicate",
        "Quotas 5h: duplicate",
        "Quotas 5h: zero_length",
        "Kinds person: duplicate",
        "Kinds Fake: nothing_watched",
        "Routes hook: bad_word",
        "Routes hook: not_installed",
        "Routes hook: hook_must_answer_at_once",
        "Routes hook: zero_length",
        "Routes hook: not_an_owner",
        "Routes hook: not_an_arrival",
        "Routes hook: no_evidence",
        "Routes relay: not_installed",
        "Routes relay: zero_length",
        "Routes relay: no_time_to_act",
        "Routes relay/F-l: undeclared_evidence",
        "Features recovery: no_evidence",
        "Integration Plugin: duplicate",
    ];
    assert_eq!(faults(&BAD), want);
}

#[test]
fn a_limit_or_a_route_without_a_quota_is_an_error() {
    let bare = Spec {
        quotas: &[],
        ..SPEC
    };
    assert_eq!(
        faults(&bare),
        ["Failures usage_limit: no_quota", "Routes queue: no_quota"]
    );
}

/// A silent continuation writes nothing, so it needs no room for words; a route with words does.
#[test]
fn only_a_route_with_words_needs_room_for_them() {
    let with = |words| {
        let route = RouteSpec {
            lifetime: Lifetime::AtTheStop,
            owner: Ownership::Closed,
            words,
            max_chars: 0,
            ..SPEC.routes[0].clone()
        };
        faults(&Spec {
            routes: Box::leak(Box::new([route])),
            ..SPEC
        })
    };
    assert_eq!(with(false), Vec::<String>::new());
    assert_eq!(with(true), ["Routes queue: zero_length"]);
}

/// The kinds are the product's and the choice the person's; one that no table has is never watched, and an unread one is
/// not known to be.
#[test]
fn a_kind_is_watched_where_the_table_says_so() {
    use Edition::{Advanced, Standard};
    let kind = |word| Answer::Known(KindId::lit(word));
    for (word, standard, advanced) in [
        ("persons", true, true),
        ("command_line", false, true),
        ("subagent", false, false),
        ("never_heard_of", false, false),
    ] {
        let may = |edition| SPEC.may_watch(&kind(word), edition);
        assert!(may(Standard).holds(|yes| *yes == standard), "{word}");
        assert!(may(Advanced).holds(|yes| *yes == advanced), "{word}");
    }
    let unread = SPEC.may_watch(&Answer::of(None, "kind_unread"), Advanced);
    assert_eq!(unread.why_unknown(), Some(Reason::new("kind_unread")));
}

#[test]
fn an_advanced_route_asks_nothing_of_a_standard_build() {
    const ROUTE: RouteSpec = RouteSpec {
        id: RouteId::lit("cli"),
        surface: SurfaceId::lit("cli"),
        edition: Edition::Advanced,
        action: ActionKind::StartProcess,
        lifetime: Lifetime::AtTheStop,
        arrives_as: Origin::User,
        owner: Ownership::Closed,
        words: true,
        max_chars: 4096,
        as_argument: false,
        look_age: None,
        reply_wait: None,
        time_left: None,
        evidence: &[EvidenceId::lit("F-1")],
    };
    const SPEC_WITH: Spec = Spec {
        routes: &[ROUTE],
        features: &[],
        ..SPEC
    };
    let nothing = car_machine::app::traits::Application::default();
    assert_eq!(absent(&SPEC_WITH, Edition::Standard, &nothing), []);
    assert_eq!(absent(&SPEC_WITH, Edition::Advanced, &nothing).len(), 3);
}
