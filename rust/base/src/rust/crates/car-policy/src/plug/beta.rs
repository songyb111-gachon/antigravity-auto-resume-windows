//! The plug's beta vocabulary (v0.6.27 betas, GOAL-FALLBACK-DESIGN section 3): hand-written, beside the tag's.
//!
//! `vocab_gen.rs` stays what the v0.6.26 tag generates (`gen_policy.py --check` holds it to that, and
//! `diffs_settings_plug` compares its tables with the tag's). What a beta adds to the interface joins it here:
//!
//! * [`Point`] and [`Alternative`] are the tag's two enums with one member each added at the end - P23 `verify` and
//!   its one answer `not_confirmed` (#70, the Goal channel's try, verify and fall back). Their `ALL` is still the tag's
//!   list, in the tag's order, so every table built from `ALL` (the plug's export, the advanced registry's
//!   `CAPABILITY_POINTS`, the journal's points) is the tag's; [`Point::BETA`] and [`Alternative::BETA`] name what is new,
//!   and `parse` knows both.
//! * [`HOOKS`] and [`ALTERNATIVES`] are the new point's hook and closed set, read by `hook_name` and `alternatives`
//!   before the generated maps.
//!
//! Every member here is an intended difference from v0.6.26 (the stage-2 rule): with the NULL plug none of them is ever
//! asked or answered (`Guarded::verify` asks only a plug that wants P23).

/// Core's launch guard asked again by a channel (v0.6.29, FLOW-4): false, and nothing may be written to Codex any more.
pub type Still<'a> = &'a dyn Fn() -> bool;

/// The points core asks a plug at (`domain.plugwords.Point`), P23 added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Point {
    Records,
    Gates,
    Text,
    Sender,
    Outcome,
    Schedule,
    Tick,
    StartRoute,
    Surfaces,
    ClaimLedger,
    Concurrency,
    Supervision,
    Moved,
    Delivery,
    Unloaded,
    Admission,
    Sessions,
    Eligibility,
    Notice,
    Power,
    Resident,
    /// P23 (v0.6.27 beta): a continuation a plug's channel queued is still in Codex's queue - was it taken in time?
    Verify,
}

impl Point {
    /// The tag's points, in the tag's order: what every table of the interface lists.
    pub const ALL: &[Point] = &[
        Point::Records,
        Point::Gates,
        Point::Text,
        Point::Sender,
        Point::Outcome,
        Point::Schedule,
        Point::Tick,
        Point::StartRoute,
        Point::Surfaces,
        Point::ClaimLedger,
        Point::Concurrency,
        Point::Supervision,
        Point::Moved,
        Point::Delivery,
        Point::Unloaded,
        Point::Admission,
        Point::Sessions,
        Point::Eligibility,
        Point::Notice,
        Point::Power,
        Point::Resident,
    ];
    /// The points a beta added.
    pub const BETA: &[Point] = &[Point::Verify];

    pub const fn as_str(self) -> &'static str {
        match self {
            Point::Records => "records",
            Point::Gates => "gates",
            Point::Text => "text",
            Point::Sender => "sender",
            Point::Outcome => "outcome",
            Point::Schedule => "schedule",
            Point::Tick => "tick",
            Point::StartRoute => "start_route",
            Point::Surfaces => "surfaces",
            Point::ClaimLedger => "claim_ledger",
            Point::Concurrency => "concurrency",
            Point::Supervision => "supervision",
            Point::Moved => "moved",
            Point::Delivery => "delivery",
            Point::Unloaded => "unloaded",
            Point::Admission => "admission",
            Point::Sessions => "sessions",
            Point::Eligibility => "eligibility",
            Point::Notice => "notice",
            Point::Power => "power",
            Point::Resident => "resident",
            Point::Verify => "verify",
        }
    }

    pub fn parse(text: &str) -> Option<Point> {
        Point::ALL
            .iter()
            .chain(Point::BETA)
            .find(|point| point.as_str() == text)
            .copied()
    }
}

/// What a decision point accepts besides DEFER (`domain.plugwords.Alternative`), NOT_CONFIRMED added.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Alternative {
    Hold,
    ClientId,
    Silent,
    QueueForOpen,
    ToSession,
    Admit,
    AsNetworkTransient,
    AsTimeout,
    AsRateLimitTransient,
    AsServer5xx,
    AsStreamInterrupted,
    Capacity,
    VerifiedReset,
    Early,
    Resend,
    SendNow,
    Supervise,
    Restart,
    /// P23's one answer (v0.6.27 beta): Codex did not take the queued continuation in time - core takes it back.
    NotConfirmed,
}

impl Alternative {
    /// The tag's words, in the tag's order.
    pub const ALL: &[Alternative] = &[
        Alternative::Hold,
        Alternative::ClientId,
        Alternative::Silent,
        Alternative::QueueForOpen,
        Alternative::ToSession,
        Alternative::Admit,
        Alternative::AsNetworkTransient,
        Alternative::AsTimeout,
        Alternative::AsRateLimitTransient,
        Alternative::AsServer5xx,
        Alternative::AsStreamInterrupted,
        Alternative::Capacity,
        Alternative::VerifiedReset,
        Alternative::Early,
        Alternative::Resend,
        Alternative::SendNow,
        Alternative::Supervise,
        Alternative::Restart,
    ];
    /// The words a beta added.
    pub const BETA: &[Alternative] = &[Alternative::NotConfirmed];

    pub const fn as_str(self) -> &'static str {
        match self {
            Alternative::Hold => "hold",
            Alternative::ClientId => "client_id",
            Alternative::Silent => "silent",
            Alternative::QueueForOpen => "queue_for_open",
            Alternative::ToSession => "to_session",
            Alternative::Admit => "admit",
            Alternative::AsNetworkTransient => "as_network_transient",
            Alternative::AsTimeout => "as_timeout",
            Alternative::AsRateLimitTransient => "as_rate_limit_transient",
            Alternative::AsServer5xx => "as_server_5xx",
            Alternative::AsStreamInterrupted => "as_stream_interrupted",
            Alternative::Capacity => "capacity",
            Alternative::VerifiedReset => "verified_reset",
            Alternative::Early => "early",
            Alternative::Resend => "resend",
            Alternative::SendNow => "send_now",
            Alternative::Supervise => "supervise",
            Alternative::Restart => "restart",
            Alternative::NotConfirmed => "not_confirmed",
        }
    }

    pub fn parse(text: &str) -> Option<Alternative> {
        Alternative::ALL
            .iter()
            .chain(Alternative::BETA)
            .find(|word| word.as_str() == text)
            .copied()
    }
}

/// `HOOKS[point]` for the points a beta added.
pub const HOOKS: &[(Point, &str)] = &[(Point::Verify, "verify")];

/// `ALTERNATIVES[point]` for the points a beta added: P23 is a decision point whose one answer is NOT_CONFIRMED.
pub const ALTERNATIVES: &[(Point, &[Alternative])] =
    &[(Point::Verify, &[Alternative::NotConfirmed])];

#[cfg(test)]
mod tests {
    use super::super::vocab_gen::domain_plugwords as tag;
    use super::*;

    #[test]
    fn the_tag_members_are_the_generated_ones_in_order() {
        let ours: Vec<&str> = Point::ALL.iter().map(|point| point.as_str()).collect();
        let theirs: Vec<&str> = tag::Point::ALL.iter().map(|point| point.as_str()).collect();
        assert_eq!(ours, theirs);
        let ours: Vec<&str> = Alternative::ALL.iter().map(|word| word.as_str()).collect();
        let theirs: Vec<&str> = tag::Alternative::ALL
            .iter()
            .map(|word| word.as_str())
            .collect();
        assert_eq!(ours, theirs);
        for point in Point::ALL {
            assert_eq!(Point::parse(point.as_str()), Some(*point));
            assert!(tag::Point::parse(point.as_str()).is_some());
        }
        for word in Alternative::ALL {
            assert_eq!(Alternative::parse(word.as_str()), Some(*word));
        }
    }

    #[test]
    fn the_beta_members_are_new_words_the_tag_does_not_know() {
        assert_eq!(Point::parse("verify"), Some(Point::Verify));
        assert_eq!(
            Alternative::parse("not_confirmed"),
            Some(Alternative::NotConfirmed)
        );
        for point in Point::BETA {
            assert!(tag::Point::parse(point.as_str()).is_none());
            assert!(!super::super::vocab_gen::domain_plug::POINTS.contains(&point.as_str()));
            assert!(!Point::ALL.contains(point));
        }
        for word in Alternative::BETA {
            assert!(tag::Alternative::parse(word.as_str()).is_none());
            assert!(!super::super::vocab_gen::domain_plug::ANSWERS.contains(&word.as_str()));
            assert!(!Alternative::ALL.contains(word));
        }
        assert_eq!(Point::parse("Verify"), None);
        assert_eq!(Alternative::parse(""), None);
    }

    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use car_machine::json::{Map, Value};

    use super::super::{
        Answer, Guarded, Hook, HookFailed, PLUG_API, Plug, alternatives, hook_name,
    };

    /// A stub plug for P23: whether it wants the point, what `verify` answers, and how often it was asked.
    struct Stub {
        wants: Result<bool, HookFailed>,
        said: Option<Result<Answer<Alternative>, HookFailed>>,
        asked: Arc<AtomicUsize>,
    }

    impl Plug for Stub {
        fn wants(&self, point: Point) -> Result<bool, HookFailed> {
            if point == Point::Verify {
                self.wants
            } else {
                Ok(false)
            }
        }
        fn verify(&self, _record: &Value) -> Hook<Alternative> {
            self.asked.fetch_add(1, Ordering::Relaxed);
            match &self.said {
                Some(said) => said.clone(),
                None => panic!("the stub's verify panicked"),
            }
        }
    }

    fn stub(
        wants: Result<bool, HookFailed>,
        said: Option<Result<Answer<Alternative>, HookFailed>>,
    ) -> Stub {
        Stub {
            wants,
            said,
            asked: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn record() -> Value {
        Value::Object(Map::new())
    }

    #[test]
    fn p23_is_a_decision_point_of_one_answer() {
        assert_eq!(PLUG_API, 9);
        assert_eq!(hook_name(Point::Verify), "verify");
        assert_eq!(
            alternatives(Point::Verify),
            Some(vec![Alternative::NotConfirmed])
        );
        for point in Point::ALL {
            let accepted = alternatives(*point).unwrap_or_default();
            assert!(!accepted.contains(&Alternative::NotConfirmed), "{point:?}");
        }
    }

    #[test]
    fn null_is_never_asked_p23() {
        let guarded = Guarded::null();
        assert_eq!(guarded.verify(&record()), Answer::Defer);
        assert_eq!(guarded.failures(), 0);
    }

    #[test]
    fn a_plug_that_wants_p23_is_asked_and_its_word_taken() {
        let guarded = Guarded::new(Box::new(stub(
            Ok(true),
            Some(Ok(Answer::Is(Alternative::NotConfirmed))),
        )));
        assert_eq!(
            guarded.verify(&record()),
            Answer::Is(Alternative::NotConfirmed)
        );
        assert_eq!(guarded.failures(), 0);
        let guarded = Guarded::new(Box::new(stub(Ok(true), Some(Ok(Answer::Defer)))));
        assert_eq!(guarded.verify(&record()), Answer::Defer);
    }

    #[test]
    fn a_plug_that_does_not_want_p23_is_not_asked() {
        let plug = stub(Ok(false), Some(Ok(Answer::Is(Alternative::NotConfirmed))));
        let asked = Arc::clone(&plug.asked);
        let guarded = Guarded::new(Box::new(plug));
        assert_eq!(guarded.verify(&record()), Answer::Defer);
        assert_eq!(asked.load(Ordering::Relaxed), 0);
        assert_eq!(guarded.failures(), 0);
        let held = Guarded::new(Box::new(stub(
            Err(HookFailed),
            Some(Ok(Answer::Is(Alternative::NotConfirmed))),
        )));
        assert_eq!(held.verify(&record()), Answer::Defer);
        assert_eq!(held.failures(), 1);
    }

    #[test]
    fn a_word_outside_p23_or_a_failing_hook_is_defer() {
        for word in Alternative::ALL {
            let guarded = Guarded::new(Box::new(stub(Ok(true), Some(Ok(Answer::Is(*word))))));
            assert_eq!(guarded.verify(&record()), Answer::Defer, "{word:?}");
        }
        let raised = Guarded::new(Box::new(stub(Ok(true), Some(Err(HookFailed)))));
        assert_eq!(raised.verify(&record()), Answer::Defer);
        assert_eq!(raised.failures(), 1);
        let panicked = Guarded::new(Box::new(stub(Ok(true), None)));
        assert_eq!(panicked.verify(&record()), Answer::Defer);
        assert_eq!(panicked.failures(), 1);
    }
}
