//! Codex vocabulary. Neither queue route has a measured maximum age for
//! the last look. Keep this explicit even where reply time is known.
use super::*;
use Edition::*;
use FailureKind::*;
use car_machine::app::spec::*;
use car_policy::classify::{continuation, ladder};

pub const PRODUCT: ProductId = ProductId::Codex;
pub const DESKTOP: SurfaceId = SurfaceId::lit("desktop");
pub const POOL: PoolId = PoolId::lit("codex");

const fn rule(category: &'static str, kind: FailureKind, seconds: u64) -> FailureRule {
    FailureRule {
        category: CategoryId::lit(category),
        kind,
        minimum: Duration::from_secs(seconds),
    }
}
const fn kind(id: &'static str, watched: Option<Edition>) -> KindSpec {
    KindSpec {
        id: KindId::lit(id),
        watched,
    }
}
const fn window(id: &'static str) -> WindowSpec {
    WindowSpec {
        id: WindowId::lit(id),
        span: None,
    }
}
pub const CLI: RouteSpec = RouteSpec {
    id: RouteId::lit("queue"),
    surface: DESKTOP,
    edition: Standard,
    action: ActionKind::StartProcess,
    lifetime: Lifetime::UntilWithdrawn,
    arrives_as: Origin::User,
    owner: Ownership::Exact,
    words: true,
    max_chars: continuation::PROMPT_SEND_LIMIT as u32,
    as_argument: true,
    look_age: None,
    reply_wait: Some(Duration::from_secs(crate::transport::SEND_SECONDS as u64)),
    time_left: None,
    evidence: &[EvidenceId::lit("queue_route")],
};
pub const ADD: RouteSpec = RouteSpec {
    id: RouteId::lit("app_server"),
    action: ActionKind::WriteRequest,
    as_argument: false,
    reply_wait: Some(Duration::from_secs(crate::appserver::CALL_SECONDS as u64)),
    evidence: &[EvidenceId::lit("protocol_queue_add_method")],
    surface: DESKTOP,
    edition: Standard,
    lifetime: Lifetime::UntilWithdrawn,
    arrives_as: Origin::User,
    owner: Ownership::Exact,
    words: true,
    max_chars: continuation::PROMPT_SEND_LIMIT as u32,
    look_age: None,
    time_left: None,
};

pub const SPEC: Spec = Spec {
    product: &ProductSpec {
        id: PRODUCT,
        name: "Codex Auto Resume",
        app: "Codex",
        repository: "codex-auto-resume",
    },
    identities: &IdentitySpec {
        product: PRODUCT,
        roots: &[Form::Hex(64)],
        account: None,
        receipt: Some(Form::Uuid),
    },
    failures: &[
        rule("usage_limit", Limit, 0),
        rule("network_transient", Transient, 0),
        rule("timeout", Transient, 0),
        rule(
            "rate_limit_transient",
            Transient,
            ladder::RATE_LIMIT_FIRST as u64,
        ),
        rule("server_5xx", Transient, 0),
        rule("stream_interrupted", Transient, 0),
        rule("auth_service_transient", FailureKind::Unknown, 0),
        rule("terminal_user", Terminal, 0),
        rule("terminal_permission", Terminal, 0),
        rule("terminal_policy", NeedsPerson, 0),
        rule("terminal_invalid", NeedsPerson, 0),
        rule("terminal_auth", NeedsPerson, 0),
        rule("terminal_failure", NeedsPerson, 0),
        rule("unknown", Unknown, 0),
    ],
    quotas: &[QuotaSpec {
        pool: POOL,
        windows: &[
            window("codex:primary"),
            window("codex:secondary"),
            window("premium:primary"),
            window("premium:secondary"),
            window("legacy:primary"),
            window("legacy:secondary"),
        ],
        paid: PaidRule::LiveReading,
    }],
    kinds: &[
        kind("desktop", Some(Standard)),
        kind("cli", Some(Advanced)),
        kind("ide", Some(Advanced)),
        kind("agent_host", Some(Advanced)),
        kind("subagent", None),
        kind("guardian_review", None),
        kind("memory_consolidation", None),
    ],
    routes: &[CLI, ADD],
    features: &[
        FeatureSpec {
            id: FeatureId::lit("recovery"),
            edition: Standard,
            needs: &[
                Ability::Read,
                Ability::Meter,
                Ability::Pending,
                Ability::Send,
            ],
            evidence: &[EvidenceId::lit("queue_route")],
        },
        FeatureSpec {
            id: FeatureId::lit("power"),
            edition: Standard,
            needs: &[Ability::Read, Ability::Activity],
            evidence: &[],
        },
    ],
    integration: &[Integration::Plugin],
    evidence: &[
        EvidenceId::lit("queue_route"),
        EvidenceId::lit("protocol_queue_add_method"),
    ],
};
