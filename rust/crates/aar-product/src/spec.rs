//! Only the desktop relay can carry a standard continuation.
use app_contract::evidence::{Origin, Ownership};
use app_contract::ids::*;
use app_contract::spec::*;
use std::time::Duration;

const P: ProductId = ProductId::Antigravity;
const RELAY: EvidenceId = EvidenceId::lit("relay");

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
pub static SPEC: Spec = Spec {
    product: &ProductSpec {
        id: P,
        name: product_names::NAME,
        app: product_names::APP,
        repository: product_names::REPO,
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
    kinds: &[
        KindSpec {
            id: KindId::lit("persons"),
            watched: Some(Edition::Standard),
        },
        KindSpec {
            id: KindId::lit("subagents"),
            watched: None,
        },
    ],
    routes: &[RouteSpec {
        id: RouteId::lit("relay"),
        surface: SurfaceId::lit("desktop"),
        edition: Edition::Standard,
        action: ActionKind::PublishRelay,
        lifetime: Lifetime::Expires(Duration::from_secs(30)),
        arrives_as: Origin::User,
        owner: Ownership::Exact,
        words: true,
        max_chars: 4096,
        as_argument: true,
        // Bounds of our own, both tighter than the reference, which has none: transport.py:115-117 asks for the relay and an
        // idle conversation once more under the lock (`Relay::bound` does the same here), relay.py:245-247 dates the
        // request there, and the relay itself looks twice before it starts anything. An old look is made again, and a request
        // with less than half its life left is made again; neither says anything of the app, so neither is a measurement.
        // What is left to see on real conversations: that a look takes less than this, or nothing is ever sent.
        look_age: Some(Duration::from_secs(10)),
        time_left: Some(Duration::from_secs(15)),
        // MAX_REQUEST_AGE + SEND_TIMEOUT (relay.py:53-54, transport.py:151).
        reply_wait: Some(Duration::from_secs(50)),
        evidence: &[RELAY],
    }],
    features: &[],
    integration: &[Integration::Plugin, Integration::Relay],
    evidence: &[RELAY],
};
