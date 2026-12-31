//! The tables of the made-up product.

use super::{PERSONS, POOL, PRODUCT, WORKS};
use crate::app::evidence::{Origin, Ownership};
use crate::app::ids::*;
use crate::app::spec::*;
use std::time::Duration;

/// The tables of the made-up product.
pub const SPEC: Spec = Spec {
    product: &ProductSpec {
        id: PRODUCT,
        name: "Fake Auto Resume",
        app: "Fake",
        repository: "fake-auto-resume",
    },
    identities: &IdentitySpec {
        product: PRODUCT,
        roots: &[Form::Hex(64)],
        account: Some(Form::Name { min: 1, max: 80 }),
        receipt: Some(Form::Uuid),
    },
    failures: &[
        FailureRule {
            category: CategoryId::lit("usage_limit"),
            kind: FailureKind::Limit,
            minimum: Duration::ZERO,
        },
        FailureRule {
            category: UNKNOWN_CATEGORY,
            kind: FailureKind::Unknown,
            minimum: Duration::ZERO,
        },
    ],
    quotas: &[QuotaSpec {
        pool: POOL,
        windows: &[WindowSpec {
            id: WindowId::lit("5h"),
            span: Some(Duration::from_secs(18_000)),
        }],
        paid: PaidRule::Excluded,
    }],
    kinds: &[
        KindSpec {
            id: PERSONS,
            watched: Some(Edition::Standard),
        },
        KindSpec {
            id: KindId::lit("command_line"),
            watched: Some(Edition::Advanced),
        },
        KindSpec {
            id: KindId::lit("subagent"),
            watched: None,
        },
    ],
    routes: &[RouteSpec {
        id: RouteId::lit("queue"),
        surface: SurfaceId::lit("app"),
        edition: Edition::Standard,
        action: ActionKind::WriteRequest,
        lifetime: Lifetime::UntilWithdrawn,
        arrives_as: Origin::User,
        owner: Ownership::Exact,
        words: true,
        max_chars: 4096,
        as_argument: false,
        look_age: Some(Duration::from_secs(5)),
        reply_wait: Some(Duration::from_secs(5)),
        time_left: Some(Duration::from_secs(5)),
        evidence: &[WORKS],
    }],
    features: &[FeatureSpec {
        id: FeatureId::lit("recovery"),
        edition: Edition::Standard,
        needs: &[Ability::Read, Ability::Send],
        evidence: &[WORKS],
    }],
    integration: &[],
    evidence: &[WORKS],
};
