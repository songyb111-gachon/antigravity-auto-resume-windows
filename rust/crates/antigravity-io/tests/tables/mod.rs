//! The product's tables as the boundary's own test has them, with times made up for the kit; and the runner's one step made
//! small: the words put into their place.
#![allow(dead_code)]
use antigravity_io::reader::Desktop;
use app_antigravity::relay::document::RESULT_FORMAT;
use app_contract::error::{Answer, Read, Reason};
use app_contract::evidence::{Origin, Ownership};
use app_contract::ids::*;
use app_contract::kit::KnownReply;
use app_contract::spec::*;
use app_contract::traits::{
    Act, Encoding, Piece, PrepareRequest, Prepared, Receipt, Sender, Text, WireReply,
};
use serde_json::Value;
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
pub const SPEC: Spec = Spec {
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

/// The tables with times nobody has measured made up: only for tests.
pub fn timed_spec() -> Spec {
    let made_up = Some(Duration::from_secs(5));
    let route = RouteSpec {
        look_age: made_up,
        reply_wait: made_up,
        time_left: made_up,
        ..SPEC.routes[0].clone()
    };
    Spec {
        routes: Box::leak(Box::new([route])),
        ..SPEC
    }
}

pub fn filled(text: &Text, words: &str) -> String {
    assert!(matches!(text.encoding, Encoding::JsonString));
    let quoted = Value::from(words).to_string();
    let piece = |piece: &Piece| match piece {
        Piece::Fixed(text) => text.clone(),
        Piece::Words => quoted[1..quoted.len() - 1].to_owned(),
        Piece::Marker | Piece::Client => panic!("no place for it"),
    };
    text.pieces.iter().map(piece).collect()
}

/// The kit gives replies whose bytes stand before anything is prepared, and every request has a fresh name and the key of
/// its home. This puts both into the reply, as the relay does, and changes nothing else.
pub struct Fixed<'a>(pub &'a Desktop<'a>);
impl Sender for Fixed<'_> {
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        self.0.prepare(request)
    }
    fn drop_prepared(&self, prepared: Prepared) {
        self.0.drop_prepared(prepared);
    }
    fn receipt(&self, prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        let Act::Publish(publish) = prepared.act() else {
            panic!()
        };
        let row: Value = serde_json::from_str(&filled(&publish.body, "x")).unwrap();
        let text = String::from_utf8(reply.bytes.to_vec()).unwrap();
        let text = text
            .replace("@ID@", row["request_id"].as_str().unwrap())
            .replace("@HOME@", row["target_home_key"].as_str().unwrap())
            .replace("\"@RELAY@\"", &row["relay_identity"].to_string());
        self.0.receipt(
            prepared,
            &WireReply {
                bytes: text.as_bytes(),
                exit: reply.exit,
            },
        )
    }
}
/// Taken, refused, timed out, and of another run of the relay.
pub fn answers() -> [Vec<u8>; 4] {
    let answer = |outcome: &str, relay: &str| {
        format!(
            r#"{{"format":"{RESULT_FORMAT}","request_id":"@ID@","outcome":"{outcome}","relay_identity":{relay},"target_home_key":"@HOME@","finished_at":1797768600.0}}"#
        )
        .into_bytes()
    };
    let same = r#""@RELAY@""#;
    [
        answer("sent", same),
        answer("expired", same),
        answer("timeout", same),
        answer("sent", "[8,1.0]"),
    ]
}
pub fn replies(answers: &[Vec<u8>; 4]) -> Vec<KnownReply<'_>> {
    let expired = Receipt::Refused {
        reason: Reason::new("expired"),
        lasting: false,
    };
    let wanted = [Some(Receipt::Accepted(None)), Some(expired), None, None];
    let known = answers
        .iter()
        .zip(wanted)
        .map(|(bytes, receipt)| KnownReply {
            route: RouteId::lit("relay"),
            reply: WireReply { bytes, exit: None },
            receipt,
        });
    known.collect()
}
