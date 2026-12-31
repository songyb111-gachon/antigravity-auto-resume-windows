//! Continue an idle turn of a conversation the person chose to keep going.
use crate::{plan::Plan, step_id::is_uuid, turns::End};

pub const WORDS: &str = "Carry on with the next step of the plan.";
pub const IDLE_FOR: f64 = 60.0;
pub const PER_CONVERSATION: usize = 5;
pub const PER_DAY: usize = 48;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measurement {
    Passed,
    Failed,
    Unsettled { verified_plans: u8 },
    Unknown,
}

/// A clean plan adds one verified reading on an unsettled engine. A damaged plan breaks the run of readings.
/// The caller supplies each qualifying new turn's plan once, and keeps this state per engine version.
pub fn observe_plan(measured: Measurement, plan: &Plan) -> Measurement {
    match (measured, plan) {
        (Measurement::Unsettled { verified_plans }, Plan::Steps(steps)) if !steps.is_empty() => {
            Measurement::Unsettled {
                verified_plans: verified_plans.saturating_add(1).min(3),
            }
        }
        (Measurement::Unsettled { .. }, Plan::Unreadable | Plan::Steps(_)) => {
            Measurement::Unsettled { verified_plans: 0 }
        }
        _ => measured,
    }
}

/// The caller keeps this per conversation and per engine version.
pub fn allowed(count: u8, measured: Measurement, plan: &Plan) -> Option<u8> {
    if !(1..=10).contains(&count) {
        return None;
    }
    match measured {
        Measurement::Passed => Some(count),
        Measurement::Failed => Some(count.min(3)),
        Measurement::Unsettled { verified_plans } => match plan {
            Plan::Steps(steps) if !steps.is_empty() => Some(count),
            Plan::Absent if verified_plans >= 3 => Some(count),
            _ => Some(count.min(3)),
        },
        Measurement::Unknown => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deadline {
    None,
    At(f64),
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    TurnedOff,
    ConversationOff,
    ByPerson,
    Failed,
    NoProgress,
    PlanDone,
    PlanUnreadable,
    CountSpent,
    EndTime,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State<'a> {
    pub conversation: &'a str,
    pub count: u8,
    pub used: u8,
    pub claimed_through: Option<u64>,
    pub deadline: Deadline,
    pub stopped: Option<Stop>,
}

pub struct Facts<'a> {
    pub conversation: &'a str,
    pub enabled: Option<bool>,
    pub conversation_enabled: Option<bool>,
    pub person_wrote: Option<bool>,
    pub end: End,
    pub ordinal: Option<u64>,
    pub ended_at: Option<f64>,
    pub now: f64,
    pub progress: Option<bool>,
    pub plan: &'a Plan,
    pub measured: Measurement,
    /// The common admission, capability ceilings and priority gates on the conversation's current pool.
    pub clear: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Unknown,
    Wait,
    Stop(Stop),
    /// Reserve this turn's ordinal once, with the state returned by `decide`.
    Continue(u64),
}

fn answer(state: &State<'_>, f: &Facts<'_>) -> Decision {
    use Decision::{Continue, Unknown, Wait};
    if !is_uuid(state.conversation) || state.conversation != f.conversation {
        return Unknown;
    }
    if let Some(reason) = state.stopped {
        return Decision::Stop(reason);
    }
    match (f.enabled, f.conversation_enabled, f.person_wrote) {
        (Some(false), _, _) => return Decision::Stop(Stop::TurnedOff),
        (_, Some(false), _) => return Decision::Stop(Stop::ConversationOff),
        (_, _, Some(true)) => return Decision::Stop(Stop::ByPerson),
        (Some(true), Some(true), Some(false)) => {}
        _ => return Unknown,
    }
    match state.deadline {
        Deadline::At(at) if at.is_finite() && f.now >= at => {
            return Decision::Stop(Stop::EndTime);
        }
        Deadline::None => {}
        Deadline::At(at) if at.is_finite() => {}
        _ => return Unknown,
    }
    match f.end {
        End::Interrupted => return Decision::Stop(Stop::ByPerson),
        End::Failed => return Decision::Stop(Stop::Failed),
        End::Running => return Wait,
        End::Unknown => return Unknown,
        End::Completed => {}
    }
    let (Some(ordinal), Some(ended_at)) = (f.ordinal, f.ended_at) else {
        return Unknown;
    };
    if !f.now.is_finite() || !ended_at.is_finite() || ended_at > f.now {
        return Unknown;
    }
    if f.now - ended_at < IDLE_FOR || state.claimed_through.is_some_and(|n| ordinal <= n) {
        return Wait;
    }
    match f.progress {
        Some(false) => return Decision::Stop(Stop::NoProgress),
        None => return Unknown,
        Some(true) => {}
    }
    match f.plan.is_done() {
        Some(true) => return Decision::Stop(Stop::PlanDone),
        None => return Decision::Stop(Stop::PlanUnreadable),
        Some(false) => {}
    }
    if matches!(f.plan, Plan::Steps(steps) if steps.is_empty()) {
        return Decision::Stop(Stop::PlanUnreadable);
    }
    let Some(limit) = allowed(state.count, f.measured, f.plan) else {
        return Unknown;
    };
    if state.used >= limit {
        return Decision::Stop(Stop::CountSpent);
    }
    match f.clear {
        Some(true) => Continue(ordinal),
        Some(false) => Wait,
        None => Unknown,
    }
}

/// Persist the returned reservation with the ordinary claim before launching. Even an unconfirmed launch consumes it.
pub fn decide<'a>(mut state: State<'a>, facts: &Facts<'_>) -> (Decision, State<'a>) {
    let decision = answer(&state, facts);
    match decision {
        Decision::Continue(ordinal) => {
            state.claimed_through = Some(ordinal);
            state.used = state.used.saturating_add(1);
        }
        Decision::Stop(reason) => state.stopped = Some(reason),
        _ => {}
    }
    (decision, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::Status;
    const C: &str = "00000000-0000-4000-8000-000000000001";

    fn state() -> State<'static> {
        State {
            conversation: C,
            count: 5,
            used: 0,
            claimed_through: None,
            deadline: Deadline::None,
            stopped: None,
        }
    }
    fn facts(plan: &Plan) -> Facts<'_> {
        Facts {
            conversation: C,
            enabled: Some(true),
            conversation_enabled: Some(true),
            person_wrote: Some(false),
            end: End::Completed,
            ordinal: Some(10),
            ended_at: Some(100.0),
            now: 160.0,
            progress: Some(true),
            plan,
            measured: Measurement::Passed,
            clear: Some(true),
        }
    }
    #[test]
    fn idle_border_and_once() {
        let plan = Plan::Steps(vec![Status::Pending]);
        let mut f = facts(&plan);
        f.now = 159.0;
        assert_eq!(decide(state(), &f).0, Decision::Wait);
        f.now = 160.0;
        let (decision, next) = decide(state(), &f);
        assert_eq!(decision, Decision::Continue(10));
        assert_eq!(next.used, 1);
        assert_eq!(decide(next.clone(), &f).0, Decision::Wait);
        f.ordinal = Some(9);
        assert_eq!(decide(next, &f).0, Decision::Wait);
    }
    #[test]
    fn no_progress() {
        let mut f = facts(&Plan::Absent);
        f.progress = Some(false);
        assert_eq!(decide(state(), &f).0, Decision::Stop(Stop::NoProgress));
        f.progress = None;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
    }
    #[test]
    fn plans_stop() {
        assert_eq!(
            decide(state(), &facts(&Plan::Steps(vec![Status::Done]))).0,
            Decision::Stop(Stop::PlanDone)
        );
        assert_eq!(
            decide(state(), &facts(&Plan::Unreadable)).0,
            Decision::Stop(Stop::PlanUnreadable)
        );
    }
    #[test]
    fn stops_and_unknowns() {
        let mut f = facts(&Plan::Absent);
        for (end, expected) in [
            (End::Running, Decision::Wait),
            (End::Unknown, Decision::Unknown),
            (End::Failed, Decision::Stop(Stop::Failed)),
            (End::Interrupted, Decision::Stop(Stop::ByPerson)),
        ] {
            f.end = end;
            assert_eq!(decide(state(), &f).0, expected);
        }
        f.end = End::Completed;
        f.person_wrote = Some(true);
        assert_eq!(decide(state(), &f).0, Decision::Stop(Stop::ByPerson));
        f.person_wrote = None;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
        f.person_wrote = Some(false);
        f.conversation_enabled = Some(false);
        assert_eq!(decide(state(), &f).0, Decision::Stop(Stop::ConversationOff));
        f.conversation_enabled = Some(true);
        f.enabled = Some(false);
        assert_eq!(decide(state(), &f).0, Decision::Stop(Stop::TurnedOff));
    }
    #[test]
    fn count_and_deadline() {
        let mut s = state();
        let mut f = facts(&Plan::Absent);
        s.used = 3;
        f.measured = Measurement::Failed;
        assert_eq!(decide(s.clone(), &f).0, Decision::Stop(Stop::CountSpent));
        f.measured = Measurement::Passed;
        assert_eq!(decide(s.clone(), &f).0, Decision::Continue(10));
        s.deadline = Deadline::At(160.0);
        assert_eq!(decide(s, &f).0, Decision::Stop(Stop::EndTime));
    }
    #[test]
    fn unknown_or_held_does_not_reserve() {
        let mut f = facts(&Plan::Absent);
        f.clear = None;
        assert_eq!(decide(state(), &f), (Decision::Unknown, state()));
        f.clear = Some(false);
        assert_eq!(decide(state(), &f), (Decision::Wait, state()));
        f.clear = Some(true);
        f.conversation = "another";
        assert_eq!(decide(state(), &f), (Decision::Unknown, state()));
    }

    #[test]
    fn unknown_facts_and_measurement() {
        let mut f = facts(&Plan::Absent);
        f.enabled = None;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
        f.enabled = Some(true);
        f.conversation_enabled = None;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
        f.conversation_enabled = Some(true);
        f.ordinal = None;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
        f.ordinal = Some(10);
        f.ended_at = None;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
        f.ended_at = Some(100.0);
        f.measured = Measurement::Unknown;
        assert_eq!(decide(state(), &f).0, Decision::Unknown);
        for (n, cap) in [(0, 3), (2, 3), (3, 5)] {
            let m = Measurement::Unsettled { verified_plans: n };
            assert_eq!(allowed(5, m, &Plan::Absent), Some(cap));
            assert_eq!(allowed(5, m, &Plan::Steps(vec![Status::Pending])), Some(5));
            assert_eq!(allowed(0, m, &Plan::Absent), None);
            assert_eq!(allowed(11, m, &Plan::Absent), None);
        }
    }

    #[test]
    fn verified_plans_are_consecutive() {
        let mut measurement = Measurement::Unsettled { verified_plans: 0 };
        let plan = Plan::Steps(vec![Status::Pending]);
        for n in 1..=3 {
            measurement = observe_plan(measurement, &plan);
            assert_eq!(measurement, Measurement::Unsettled { verified_plans: n });
        }
        assert_eq!(observe_plan(measurement, &Plan::Absent), measurement);
        assert_eq!(observe_plan(measurement, &plan), measurement);
        assert_eq!(
            observe_plan(measurement, &Plan::Unreadable),
            Measurement::Unsettled { verified_plans: 0 }
        );
    }

    #[test]
    fn invalid_conversation_is_unknown() {
        let mut s = state();
        let mut f = facts(&Plan::Absent);
        s.conversation = "invalid";
        f.conversation = "invalid";
        assert_eq!(decide(s, &f).0, Decision::Unknown);
    }

    #[test]
    fn reference_decisions() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/keepgoing.json")).unwrap();
        for row in rows.as_array().unwrap() {
            let plan = row["plan"].as_array().map_or(Plan::Absent, |steps| {
                Plan::Steps(
                    steps
                        .iter()
                        .map(|step| match step.as_str().unwrap() {
                            "completed" => Status::Done,
                            "inProgress" => Status::InProgress,
                            "pending" => Status::Pending,
                            other => panic!("unexpected status {other}"),
                        })
                        .collect(),
                )
            });
            let mut s = state();
            s.count = row["count"].as_u64().unwrap() as u8;
            s.used = row["used"].as_u64().unwrap() as u8;
            s.claimed_through = row["already"].as_bool().unwrap().then_some(10);
            let mut f = facts(&plan);
            f.conversation_enabled = row["enabled"].as_bool();
            f.progress = row["progress"].as_bool();
            f.ended_at = row["age"].as_f64().map(|age| f.now - age);
            f.measured = if row["measured"].as_bool().unwrap() {
                Measurement::Passed
            } else {
                Measurement::Failed
            };
            f.end = match row["end"].as_str().unwrap() {
                "completed" => End::Completed,
                "inProgress" => End::Running,
                "other" => End::Unknown,
                "failed" => End::Failed,
                "interrupted" => End::Interrupted,
                other => panic!("unexpected end {other}"),
            };
            let observed = match decide(s, &f).0 {
                Decision::Continue(_) => "continue",
                Decision::Wait => "wait",
                Decision::Unknown => "wait",
                Decision::Stop(Stop::ByPerson) => "by_person",
                Decision::Stop(Stop::Failed) => "failed",
                Decision::Stop(Stop::NoProgress) => "no_progress",
                Decision::Stop(Stop::PlanDone) => "plan_done",
                Decision::Stop(Stop::CountSpent) => "count_spent",
                Decision::Stop(Stop::ConversationOff) => "conversation_off",
                other => panic!("unexpected answer {other:?}"),
            };
            assert_eq!(Some(observed), row["expected"].as_str(), "{row}");
        }
    }
}
