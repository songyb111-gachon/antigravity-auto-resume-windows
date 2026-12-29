//! The relay's request as an act, and its answer as a receipt.
use super::common::filled;
use super::reader::Desktop;
use super::*;
use app_antigravity::relay::document::{Identity, RecordClaim, Request};
use app_antigravity::relay::name::{HomeKind, home_key};
use app_antigravity::relay::watcher::{Draft, DraftFacts};
use app_contract::kit::KnownReply;

const ID: &str = "0123456789abcdef0123456789abcdef";
const LIFE: f64 = 30.0;
pub const MARKER: &str = "[antigravity-auto-resume:0123456789abcdef]";

fn desktop_key() -> String {
    home_key(HomeKind::Relay, "c:\\data\\antigravity")
}

fn receipt(end: Outcome) -> Answer<Receipt> {
    use app_antigravity::relay::Meaning;
    match end.meaning() {
        Meaning::Accepted => Answer::Known(Receipt::Accepted(None)),
        Meaning::NotStarted => Answer::Known(Receipt::Refused {
            reason: Reason::new(match end {
                Outcome::Refused(why) => why.as_str(),
                _ => "expired",
            }),
            lasting: matches!(end, Outcome::Refused(why) if why.incurable()),
        }),
        Meaning::Unclear => Answer::of(None, "relay_result_unknown"),
    }
}

fn body(prepared: &Prepared) -> Option<&Text> {
    match prepared.act() {
        Act::Publish(publish) => Some(&publish.body),
        _ => None,
    }
}

impl Sender for Desktop {
    fn prepare(&self, request: &PrepareRequest<'_>) -> Read<Prepared> {
        let not = |why| ReadFault::new(FaultKind::Undetermined, why);
        let relay = self.relay().ok_or(not("no_relay"))?;
        let now = request.now.seconds();
        let mut row = json!({"format": app_antigravity::relay::document::REQUEST_FORMAT, "request_id": ID,
            "conversation_id": request.check.conversation.id().as_str(), "text": "",
            "relay_identity": [relay.pid, relay.started_at], "target_home_key": desktop_key(),
            "created_at": now, "expires_at": now + LIFE});
        if let Cause::Own(record) = request.cause {
            row["record_claim"] =
                json!({"record_id": record.as_str(), "claimed_at": request.reserved_at.seconds()});
        }
        let text = row.to_string();
        let (before, after) = text.split_once(r#""text":""#).ok_or(not("no_text"))?;
        let act = Act::Publish(Publish {
            claim: app_contract::traits::Claim {
                make: format!("claims\\{ID}"),
                body: Vec::new(),
            },
            file: format!("requests\\{ID}.json"),
            answer_at: format!("results\\{ID}.json"),
            body: Text {
                pieces: vec![
                    Piece::Fixed(format!(r#"{before}"text":""#)),
                    Piece::Words,
                    Piece::Fixed(after.to_owned()),
                ],
                encoding: Encoding::JsonString,
            },
        });
        let ends = Time::new(now + LIFE);
        Prepared::new(request, act, SPEC.identities.receipt(ID), ends)
            .map_err(|_| not("not_prepared"))
    }

    /// Nothing was opened for it: the request is only a file, and that is not written yet.
    fn drop_prepared(&self, _: Prepared) {}

    /// The answer is held against the request it is for, which the part reads again from what it prepared.
    fn receipt(&self, prepared: &Prepared, reply: &WireReply<'_>) -> Answer<Receipt> {
        let read = || {
            let raw = filled(body(prepared)?, &format!("x {MARKER}"), MARKER, "");
            let row: Value = serde_json::from_str(&raw).ok()?;
            let made = Request::read(Some(raw.as_bytes()), ID, row["created_at"].as_f64()?).ok()?;
            made.read_answer(reply.bytes)
        };
        Answer::of(read(), "no_answer_to_this").and_then(receipt)
    }
}

/// Answers of the relay run that is up, as bytes: one that was sent, one refused, one that timed out, one of another run.
pub fn answers(relay: Identity, at: f64) -> [Vec<u8>; 4] {
    let answer = |outcome: &str, pid| {
        json!({"format": app_antigravity::relay::document::RESULT_FORMAT, "request_id": ID, "outcome": outcome,
            "relay_identity": [pid, relay.started_at], "target_home_key": desktop_key(), "finished_at": at})
        .to_string()
        .into_bytes()
    };
    [
        answer("sent", relay.pid),
        answer("expired", relay.pid),
        answer("timeout", relay.pid),
        answer("sent", relay.pid + 1),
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

/// What goes into the file is the part's own document, for a stop and for a message of the edition's own.
#[test]
fn a_prepared_request_is_the_parts_own_document() {
    let desktop = Desktop::new();
    let request = desktop.request(0);
    let check = desktop.check(std::slice::from_ref(&request)).remove(0);
    let check = check.expect("check");
    let found = desktop.scan(request.conversation.scope(), request.not_older_than);
    let stop = found
        .expect("scan")
        .items
        .into_iter()
        .find_map(|seen| match seen.look {
            Look::Failure(failure) if seen.conversation == request.conversation => {
                Some(failure.occurrence)
            }
            _ => None,
        });
    let stop = stop.expect("stop");
    let own = RecordId::read(&"a".repeat(64)).expect("record");
    let now = check.observed_at;
    let proof = Proof::Marker(Marker::read(P, MARKER).expect("marker"));
    let text = format!("say \"yes\"\n\\ 계속\n\n{MARKER}");
    // The product's own table: nobody has measured its times, so it prepares nothing.
    let unmeasured = desktop.prepare(&PrepareRequest {
        check: &check,
        cause: Cause::Stop(&stop),
        route: &SPEC.routes[0],
        proof: &proof,
        reserved_at: now,
        not_before: now,
        now,
    });
    assert!(unmeasured.is_err());
    for cause in [Cause::Stop(&stop), Cause::Own(&own)] {
        let prepared = desktop.prepare(&PrepareRequest {
            check: &check,
            cause,
            route: &timed_spec().routes[0],
            proof: &proof,
            reserved_at: now,
            not_before: now,
            now,
        });
        let prepared = prepared.expect("prepared");
        let record_claim = matches!(cause, Cause::Own(_)).then(|| RecordClaim {
            record_id: own.as_str().to_owned(),
            claimed_at: now.seconds(),
        });
        let draft = Draft::new(DraftFacts {
            id: ID,
            conversation: request.conversation.id().as_str(),
            text: &text,
            relay: desktop.relay(),
            home_key: Some(&desktop_key()),
            record_claim,
        });
        let theirs = draft
            .expect("draft")
            .publish(Some(true), now.seconds(), LIFE);
        let ours = filled(body(&prepared).expect("a file"), &text, MARKER, "");
        let ours: Value = serde_json::from_str(&ours).expect("JSON");
        assert_eq!(ours, theirs.expect("request").document());
        assert_eq!(prepared.expires_at(), Time::new(now.seconds() + LIFE));
    }
}

/// Every end of a relay request keeps its meaning: what may hide a send is unknown, never a refusal.
#[test]
fn no_unclear_relay_end_becomes_a_refusal() {
    for end in [Outcome::Timeout, Outcome::Unanswered, Outcome::Failed(1)] {
        assert!(receipt(end).why_unknown().is_some());
    }
    assert!(receipt(Outcome::Sent).holds(|one| *one == Receipt::Accepted(None)));
    for why in Refusal::ALL {
        assert!(receipt(Outcome::Refused(why)).holds(|one| matches!(one,
            Receipt::Refused { reason, lasting } if reason.as_str() == why.as_str() && *lasting == why.incurable())));
    }
}
