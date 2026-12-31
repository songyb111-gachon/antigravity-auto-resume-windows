//! The person's line for a particular running turn; the app's delivery setting is read only.
use crate::{settings::QueuedDelivery, step_id::is_uuid, turns::End};

pub const EXPIRES: f64 = 120.0;
pub const PER_CONVERSATION: usize = 60;
pub const PER_DAY: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Tool,
    Answer,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timing {
    AfterCurrentTool,
    AfterAnswer,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    TurnedOff,
    Expired,
    ConversationOff,
    NoTurn,
    NotHeld,
    Held,
    QueuedSetting,
    Superseded,
    InvalidText,
    Full,
    AlreadyWaiting,
    NeverStarted,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Requested,
    Claimed(Timing),
    Seen,
    Unconfirmed,
    Refused(Refusal),
}

pub struct Request<'a> {
    pub conversation: &'a str,
    pub turn: u64,
    pub written_at: f64,
    pub state: State,
}

pub struct Facts<'a> {
    pub conversation: &'a str,
    pub now: f64,
    pub enabled: Option<bool>,
    pub queue_enabled: Option<bool>,
    pub conversation_enabled: Option<bool>,
    pub app_holds: Option<bool>,
    pub end: End,
    pub turn: Option<u64>,
    pub started_at: Option<f64>,
    pub phase: Phase,
    pub setting: QueuedDelivery,
    /// The editor has told the person that an answer in progress must finish first.
    pub wait_acknowledged: Option<bool>,
    pub newer_input: Option<bool>,
    pub valid_words: Option<bool>,
    /// Includes the last consent, credit, quota and same-conversation claim checks.
    pub clear: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Unknown,
    ExplainWait,
    Refuse(Refusal),
    Submit(Timing),
    Watch,
    Finished,
}

/// Admission to the editor. Counts are earlier requested steers in the past 24 hours.
pub fn request_limit(
    conversation: Option<usize>,
    daily: Option<usize>,
    another_waits: Option<bool>,
) -> Option<Result<(), Refusal>> {
    match (conversation, daily, another_waits) {
        (_, _, Some(true)) => Some(Err(Refusal::AlreadyWaiting)),
        (Some(c), Some(d), Some(false)) if c >= PER_CONVERSATION || d >= PER_DAY => {
            Some(Err(Refusal::Full))
        }
        (Some(_), Some(_), Some(false)) => Some(Ok(())),
        _ => None,
    }
}

fn answer(request: &Request<'_>, f: &Facts<'_>) -> Decision {
    use Decision::*;
    match request.state {
        State::Claimed(_) | State::Unconfirmed => return Watch,
        State::Seen | State::Refused(_) => return Finished,
        State::Requested => {}
    }
    if request.conversation != f.conversation || !is_uuid(f.conversation) {
        return Unknown;
    }
    if f.enabled == Some(false) || f.queue_enabled == Some(false) {
        return Refuse(Refusal::TurnedOff);
    }
    if !request.written_at.is_finite() || !f.now.is_finite() {
        return Unknown;
    }
    if !(0.0..=EXPIRES).contains(&(f.now - request.written_at)) {
        return Refuse(Refusal::Expired);
    }
    if f.conversation_enabled == Some(false) {
        return Refuse(Refusal::ConversationOff);
    }
    if f.newer_input == Some(true) {
        return Refuse(Refusal::Superseded);
    }
    if f.valid_words == Some(false) {
        return Refuse(Refusal::InvalidText);
    }
    if [
        f.enabled,
        f.queue_enabled,
        f.conversation_enabled,
        f.valid_words,
    ]
    .contains(&None)
        || f.newer_input != Some(false)
    {
        return Unknown;
    }
    if f.end == End::Unknown {
        return Unknown;
    }
    if f.end != End::Running {
        return Refuse(Refusal::NoTurn);
    }
    let (Some(turn), Some(start)) = (f.turn, f.started_at) else {
        return Unknown;
    };
    if !start.is_finite() {
        return Unknown;
    }
    if turn != request.turn || start > request.written_at {
        return Refuse(Refusal::NoTurn);
    }
    match f.app_holds {
        Some(false) => return Refuse(Refusal::NotHeld),
        None => return Unknown,
        Some(true) => {}
    }
    match f.clear {
        Some(false) => return Refuse(Refusal::Held),
        None => return Unknown,
        Some(true) => {}
    }
    match f.setting {
        QueuedDelivery::Unknown => return Unknown,
        QueuedDelivery::WhenIdle => return Refuse(Refusal::QueuedSetting),
        QueuedDelivery::NextInvocation => {}
    }
    match f.phase {
        Phase::Tool => Submit(Timing::AfterCurrentTool),
        Phase::Answer if f.wait_acknowledged == Some(true) => Submit(Timing::AfterAnswer),
        Phase::Answer => ExplainWait,
        Phase::Unknown => Unknown,
    }
}

/// The returned claim must be persisted before any relay submission. Unknown delivery never becomes another request.
pub fn decide(request: &Request<'_>, facts: &Facts<'_>) -> (Decision, State) {
    let decision = answer(request, facts);
    let state = match decision {
        Decision::Submit(timing) => State::Claimed(timing),
        Decision::Refuse(why) => State::Refused(why),
        _ => request.state,
    };
    (decision, state)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Evidence {
    MarkerSeen,
    NeverStarted,
    EndedWithoutMarker,
    Unknown,
}

/// A relay exit is not a receipt. A later exact marker can still settle an unconfirmed line.
pub fn settled(state: State, evidence: Evidence) -> State {
    match (state, evidence) {
        (State::Claimed(_) | State::Unconfirmed, Evidence::MarkerSeen) => State::Seen,
        (State::Claimed(_), Evidence::NeverStarted) => State::Refused(Refusal::NeverStarted),
        (State::Claimed(_), _) => State::Unconfirmed,
        _ => state,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: &str = "00000000-0000-4000-8000-000000000001";
    fn request() -> Request<'static> {
        Request {
            conversation: C,
            turn: 7,
            written_at: 100.0,
            state: State::Requested,
        }
    }
    fn facts() -> Facts<'static> {
        Facts {
            conversation: C,
            now: 120.0,
            enabled: Some(true),
            queue_enabled: Some(true),
            conversation_enabled: Some(true),
            app_holds: Some(true),
            end: End::Running,
            turn: Some(7),
            started_at: Some(99.0),
            phase: Phase::Tool,
            setting: QueuedDelivery::NextInvocation,
            wait_acknowledged: None,
            newer_input: Some(false),
            valid_words: Some(true),
            clear: Some(true),
        }
    }
    #[test]
    fn setting_is_required() {
        let mut f = facts();
        f.setting = QueuedDelivery::WhenIdle;
        assert_eq!(
            decide(&request(), &f).0,
            Decision::Refuse(Refusal::QueuedSetting)
        );
        f.setting = QueuedDelivery::Unknown;
        assert_eq!(decide(&request(), &f).0, Decision::Unknown);
    }
    #[test]
    fn tool_and_answer_have_different_timing() {
        let mut f = facts();
        assert_eq!(
            decide(&request(), &f).0,
            Decision::Submit(Timing::AfterCurrentTool)
        );
        f.phase = Phase::Answer;
        assert_eq!(decide(&request(), &f).0, Decision::ExplainWait);
        f.wait_acknowledged = Some(true);
        assert_eq!(
            decide(&request(), &f).0,
            Decision::Submit(Timing::AfterAnswer)
        );
        f.phase = Phase::Unknown;
        assert_eq!(decide(&request(), &f).0, Decision::Unknown);
    }
    #[test]
    fn never_a_later_turn() {
        let mut f = facts();
        f.turn = Some(8);
        assert_eq!(decide(&request(), &f).0, Decision::Refuse(Refusal::NoTurn));
        f.turn = Some(7);
        f.started_at = Some(101.0);
        assert_eq!(decide(&request(), &f).0, Decision::Refuse(Refusal::NoTurn));
        f.started_at = None;
        assert_eq!(decide(&request(), &f).0, Decision::Unknown);
        f.started_at = Some(99.0);
        f.end = End::Unknown;
        assert_eq!(decide(&request(), &f).0, Decision::Unknown);
    }
    #[test]
    fn expiry_includes_boundary() {
        let mut f = facts();
        f.now = 220.0;
        assert!(matches!(decide(&request(), &f).0, Decision::Submit(_)));
        f.now = 220.01;
        assert_eq!(decide(&request(), &f).0, Decision::Refuse(Refusal::Expired));
    }
    #[test]
    fn claim_never_submits_twice_and_only_marker_proves() {
        let mut r = request();
        let f = facts();
        let (_, state) = decide(&r, &f);
        r.state = state;
        assert_eq!(r.state, State::Claimed(Timing::AfterCurrentTool));
        assert_eq!(decide(&r, &f).0, Decision::Watch);
        r.state = settled(r.state, Evidence::EndedWithoutMarker);
        assert_eq!(r.state, State::Unconfirmed);
        assert_eq!(decide(&r, &f).0, Decision::Watch);
        assert_eq!(settled(r.state, Evidence::MarkerSeen), State::Seen);
    }
    #[test]
    fn person_and_guards() {
        let mut f = facts();
        f.newer_input = Some(true);
        assert_eq!(
            decide(&request(), &f).0,
            Decision::Refuse(Refusal::Superseded)
        );
        f.newer_input = Some(false);
        f.clear = Some(false);
        assert_eq!(decide(&request(), &f).0, Decision::Refuse(Refusal::Held));
        f.clear = None;
        assert_eq!(decide(&request(), &f).0, Decision::Unknown);
        f.clear = Some(true);
        f.app_holds = None;
        assert_eq!(decide(&request(), &f).0, Decision::Unknown);
        f.app_holds = Some(false);
        assert_eq!(decide(&request(), &f).0, Decision::Refuse(Refusal::NotHeld));
    }
    #[test]
    fn request_limits() {
        assert_eq!(
            request_limit(Some(59), Some(119), Some(false)),
            Some(Ok(()))
        );
        assert_eq!(
            request_limit(Some(60), Some(119), Some(false)),
            Some(Err(Refusal::Full))
        );
        assert_eq!(
            request_limit(Some(59), Some(120), Some(false)),
            Some(Err(Refusal::Full))
        );
        assert_eq!(request_limit(Some(0), None, Some(false)), None);
        assert_eq!(
            request_limit(Some(0), Some(0), Some(true)),
            Some(Err(Refusal::AlreadyWaiting))
        );
    }
    #[test]
    fn reference_refusals() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/steer.json")).unwrap();
        for row in rows.as_array().unwrap() {
            let mut f = facts();
            f.enabled = row["on"].as_bool();
            f.now = row["age"].as_f64().map_or(f64::NAN, |n| n + 100.0);
            f.conversation_enabled = row["enabled"].as_bool();
            f.end = match row["status"].as_str() {
                Some("inProgress") => End::Running,
                Some("completed") => End::Completed,
                Some("failed") => End::Failed,
                Some("interrupted") => End::Interrupted,
                _ => End::Unknown,
            };
            f.started_at = row["started"].as_f64();
            f.app_holds = row["holders"]
                .as_u64()
                .zip(row["held"].as_bool())
                .map(|(n, held)| n != 0 && held);
            let observed = match decide(&request(), &f).0 {
                Decision::Submit(_) => "submit",
                Decision::Unknown => "unknown",
                Decision::Refuse(Refusal::TurnedOff) => "turned_off",
                Decision::Refuse(Refusal::Expired) => "expired",
                Decision::Refuse(Refusal::ConversationOff) => "conversation_off",
                Decision::Refuse(Refusal::NoTurn) => "no_turn",
                Decision::Refuse(Refusal::NotHeld) => "not_held",
                other => panic!("{other:?}"),
            };
            let expected = if row["on"].is_null()
                || row["enabled"].is_null()
                || f.end == End::Unknown
                || f.started_at.is_none()
                || f.app_holds.is_none()
            {
                "unknown"
            } else {
                row["expected"].as_str().unwrap()
            };
            assert_eq!(observed, expected, "{row}");
        }
    }
}
