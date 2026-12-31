//! Continue a context-window stop once after the person's own completed `/compact`.
use crate::{step_id::is_uuid, turns::End};

pub const GIVE_UP: f64 = 86_400.0;
pub const COMPACT_FOR: f64 = 600.0;
pub const PER_CONVERSATION: usize = 4;
pub const PER_DAY: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    ContextWindow,
    Other,
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    TurnedOff,
    ConversationOff,
    WrongFailure,
    Superseded,
    Expired,
    CompactionFailed,
    TooSlow,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State<'a> {
    pub conversation: &'a str,
    pub failure: u64,
    pub cause: Cause,
    pub taken_at: Option<f64>,
    pub claimed_compaction: Option<u64>,
    pub ended: Option<Reason>,
}

/// From the whole ordered history and the current list row. The latest checkpoint and latest step must agree.
#[derive(Clone, Copy, Debug)]
pub struct Compaction {
    pub user_step: Option<u64>,
    pub previous_failure: Option<u64>,
    pub checkpoint: Option<u64>,
    pub checkpoint_type: Option<u64>,
    pub latest_step: Option<u64>,
    pub latest_user: Option<u64>,
    pub only_compacted: Option<bool>,
    pub person_compacted: Option<bool>,
    pub end: End,
    pub idle: Option<bool>,
    pub termination_reason: Option<u64>,
    pub started_at: Option<f64>,
}

#[derive(Clone, Copy, Debug)]
pub enum Look {
    None,
    Unknown,
    Found(Compaction),
}

pub struct Facts<'a> {
    pub conversation: &'a str,
    pub enabled: Option<bool>,
    pub conversation_enabled: Option<bool>,
    /// Excludes the one `/compact` input; any other person input supersedes the failure.
    pub person_wrote: Option<bool>,
    pub now: f64,
    pub look: Look,
    /// The ordinary continuation's last consent, idle, pool, capability ceilings and claim checks.
    pub clear: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Unknown,
    WaitForCompact,
    WaitForEnd,
    Held,
    AlreadyClaimed,
    End(Reason),
    Continue(u64),
}

fn answer(state: &State<'_>, f: &Facts<'_>) -> Decision {
    use Decision::{AlreadyClaimed, Continue, Held, Unknown, WaitForCompact, WaitForEnd};
    if state.conversation != f.conversation || !is_uuid(f.conversation) {
        return Unknown;
    }
    if state.claimed_compaction.is_some() {
        return AlreadyClaimed;
    }
    if let Some(reason) = state.ended {
        return Decision::End(reason);
    }
    if f.enabled == Some(false) {
        return Decision::End(Reason::TurnedOff);
    }
    if f.conversation_enabled == Some(false) {
        return Decision::End(Reason::ConversationOff);
    }
    if f.person_wrote == Some(true) {
        return Decision::End(Reason::Superseded);
    }
    if state.cause == Cause::Other {
        return Decision::End(Reason::WrongFailure);
    }
    if state.cause != Cause::ContextWindow
        || f.enabled != Some(true)
        || f.conversation_enabled != Some(true)
        || f.person_wrote != Some(false)
    {
        return Unknown;
    }
    let Some(taken) = state.taken_at else {
        return Unknown;
    };
    if !taken.is_finite() || !f.now.is_finite() || f.now < taken {
        return Unknown;
    }
    if f.now - taken >= GIVE_UP {
        return Decision::End(Reason::Expired);
    }
    let c = match f.look {
        Look::None => return WaitForCompact,
        Look::Unknown => return Unknown,
        Look::Found(c) => c,
    };
    let (Some(user), Some(previous)) = (c.user_step, c.previous_failure) else {
        return Unknown;
    };
    // What the person did before the stop answers nothing: their `/compact` is still to come.
    if user <= state.failure {
        return WaitForCompact;
    }
    if previous != state.failure {
        return if previous > state.failure {
            Decision::End(Reason::Superseded)
        } else {
            Unknown
        };
    }
    match c.person_compacted {
        Some(false) => return WaitForCompact,
        None => return Unknown,
        Some(true) => {}
    }
    match c.end {
        End::Failed => return Decision::End(Reason::CompactionFailed),
        End::Interrupted => return WaitForCompact,
        End::Running => {
            let Some(start) = c.started_at else {
                return Unknown;
            };
            if !start.is_finite() || start > f.now {
                return Unknown;
            }
            return if f.now - start >= COMPACT_FOR {
                Decision::End(Reason::TooSlow)
            } else {
                WaitForEnd
            };
        }
        End::Unknown => return Unknown,
        End::Completed => {}
    }
    let (Some(checkpoint), Some(kind), Some(latest), Some(latest_user), Some(reason)) = (
        c.checkpoint,
        c.checkpoint_type,
        c.latest_step,
        c.latest_user,
        c.termination_reason,
    ) else {
        return Unknown;
    };
    if latest_user > user {
        return Decision::End(Reason::Superseded);
    }
    // Two readings of different moments.
    if latest_user < user || checkpoint <= user || latest < checkpoint {
        return Unknown;
    }
    if kind != 23 || reason != 9 || latest != checkpoint || c.only_compacted == Some(false) {
        return WaitForCompact;
    }
    if c.only_compacted != Some(true) || c.idle.is_none() {
        return Unknown;
    }
    if c.idle != Some(true) {
        return WaitForEnd;
    }
    match f.clear {
        Some(true) => Continue(checkpoint),
        Some(false) => Held,
        None => Unknown,
    }
}

/// The new state is written with the claim before the relay starts. A failure consumed by another claim stays consumed.
pub fn decide<'a>(mut state: State<'a>, f: &Facts<'_>) -> (Decision, State<'a>) {
    let decision = answer(&state, f);
    match decision {
        Decision::Continue(index) => state.claimed_compaction = Some(index),
        Decision::End(reason) => state.ended = Some(reason),
        _ => {}
    }
    (decision, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: &str = "00000000-0000-4000-8000-000000000001";
    fn state() -> State<'static> {
        State {
            conversation: C,
            failure: 10,
            cause: Cause::ContextWindow,
            taken_at: Some(100.0),
            claimed_compaction: None,
            ended: None,
        }
    }
    fn compact() -> Compaction {
        Compaction {
            user_step: Some(11),
            previous_failure: Some(10),
            checkpoint: Some(12),
            checkpoint_type: Some(23),
            latest_step: Some(12),
            latest_user: Some(11),
            only_compacted: Some(true),
            person_compacted: Some(true),
            end: End::Completed,
            idle: Some(true),
            termination_reason: Some(9),
            started_at: Some(101.0),
        }
    }
    fn facts(look: Look) -> Facts<'static> {
        Facts {
            conversation: C,
            enabled: Some(true),
            conversation_enabled: Some(true),
            person_wrote: Some(false),
            now: 200.0,
            look,
            clear: Some(true),
        }
    }
    #[test]
    fn exact_step_and_reason() {
        for c in [
            Compaction {
                checkpoint_type: Some(15),
                ..compact()
            },
            Compaction {
                termination_reason: Some(4),
                ..compact()
            },
            Compaction {
                only_compacted: Some(false),
                ..compact()
            },
        ] {
            assert_eq!(
                decide(state(), &facts(Look::Found(c))).0,
                Decision::WaitForCompact
            );
        }
        assert_eq!(
            decide(state(), &facts(Look::Found(compact()))).0,
            Decision::Continue(12)
        );
    }
    #[test]
    fn only_after_the_failure() {
        for (previous, expected) in [
            (12, Decision::End(Reason::Superseded)),
            (9, Decision::Unknown),
        ] {
            let c = Compaction {
                previous_failure: Some(previous),
                user_step: Some(13),
                ..compact()
            };
            assert_eq!(decide(state(), &facts(Look::Found(c))).0, expected);
        }
        // An older `/compact`, then the one after the stop.
        let older = Compaction {
            user_step: Some(5),
            previous_failure: Some(4),
            ..compact()
        };
        let (answer, waiting) = decide(state(), &facts(Look::Found(older)));
        assert_eq!(answer, Decision::WaitForCompact);
        assert_eq!(
            decide(waiting, &facts(Look::Found(compact()))).0,
            Decision::Continue(12)
        );
        let mut s = state();
        s.cause = Cause::Other;
        assert_eq!(
            decide(s, &facts(Look::Found(compact()))).0,
            Decision::End(Reason::WrongFailure)
        );
        s.cause = Cause::Unknown;
        assert_eq!(
            decide(s, &facts(Look::Found(compact()))).0,
            Decision::Unknown
        );
    }
    #[test]
    fn nothing_after_it() {
        let c = Compaction {
            latest_step: Some(13),
            ..compact()
        };
        assert_eq!(
            decide(state(), &facts(Look::Found(c))).0,
            Decision::WaitForCompact
        );
        let c = Compaction {
            latest_user: Some(13),
            ..compact()
        };
        assert_eq!(
            decide(state(), &facts(Look::Found(c))).0,
            Decision::End(Reason::Superseded)
        );
        let mut f = facts(Look::Found(compact()));
        f.person_wrote = Some(true);
        assert_eq!(decide(state(), &f).0, Decision::End(Reason::Superseded));
    }
    #[test]
    fn one_compaction_one_claim() {
        let f = facts(Look::Found(compact()));
        let (answer, claimed) = decide(state(), &f);
        assert_eq!(answer, Decision::Continue(12));
        assert_eq!(claimed.claimed_compaction, Some(12));
        assert_eq!(decide(claimed, &f).0, Decision::AlreadyClaimed);
    }
    #[test]
    fn end_and_timeout() {
        let mut f = facts(Look::Found(Compaction {
            end: End::Running,
            ..compact()
        }));
        f.now = 700.0;
        assert_eq!(decide(state(), &f).0, Decision::WaitForEnd);
        f.now = 701.0;
        assert_eq!(decide(state(), &f).0, Decision::End(Reason::TooSlow));
        f.look = Look::Found(Compaction {
            end: End::Failed,
            ..compact()
        });
        assert_eq!(
            decide(state(), &f).0,
            Decision::End(Reason::CompactionFailed)
        );
        f.look = Look::Found(Compaction {
            end: End::Interrupted,
            ..compact()
        });
        let (answer, waiting) = decide(state(), &f);
        assert_eq!(answer, Decision::WaitForCompact);
        let again = facts(Look::Found(compact()));
        assert_eq!(decide(waiting, &again).0, Decision::Continue(12));
        f.look = Look::None;
        f.now = 100.0 + GIVE_UP;
        assert_eq!(decide(state(), &f).0, Decision::End(Reason::Expired));
    }
    #[test]
    fn unknown_and_idle() {
        for c in [
            Compaction {
                user_step: None,
                ..compact()
            },
            Compaction {
                checkpoint: None,
                ..compact()
            },
            Compaction {
                person_compacted: None,
                ..compact()
            },
            Compaction {
                idle: None,
                ..compact()
            },
            Compaction {
                only_compacted: None,
                ..compact()
            },
            Compaction {
                termination_reason: None,
                ..compact()
            },
            Compaction {
                latest_user: Some(9),
                ..compact()
            },
            Compaction {
                checkpoint: Some(11),
                latest_step: Some(11),
                ..compact()
            },
            Compaction {
                latest_step: Some(11),
                ..compact()
            },
        ] {
            assert_eq!(decide(state(), &facts(Look::Found(c))).0, Decision::Unknown);
        }
        assert_eq!(
            decide(
                state(),
                &facts(Look::Found(Compaction {
                    idle: Some(false),
                    ..compact()
                }))
            )
            .0,
            Decision::WaitForEnd
        );
        assert_eq!(
            decide(state(), &facts(Look::None)).0,
            Decision::WaitForCompact
        );
        assert_eq!(decide(state(), &facts(Look::Unknown)).0, Decision::Unknown);
    }
    #[test]
    fn reference_completed_only() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/compactdone.json")).unwrap();
        for row in rows.as_array().unwrap() {
            let n = row["ordinal"].as_u64();
            let kinds = row["kinds"].as_object().unwrap();
            let end = match row["status"].as_str() {
                Some("inProgress") => End::Running,
                Some("completed") => End::Completed,
                Some("failed") => End::Failed,
                Some("interrupted") => End::Interrupted,
                _ => End::Unknown,
            };
            let only = kinds.len() == 1 && kinds.contains_key("contextCompaction");
            let look = match n {
                None => Look::Unknown,
                Some(n) => Look::Found(Compaction {
                    end,
                    user_step: Some(n),
                    checkpoint: Some(n + 1),
                    latest_step: Some(n + 1),
                    latest_user: Some(n),
                    person_compacted: Some(only),
                    ..compact()
                }),
            };
            let result = decide(state(), &facts(look)).0;
            let expected = match (&row["expected"], n) {
                (serde_json::Value::Null, None) => Decision::Unknown,
                // Codex counts a turn with other work beside the compaction; here nothing else may be in it.
                _ if !only => Decision::WaitForCompact,
                (serde_json::Value::Bool(true), Some(n)) => Decision::Continue(n + 1),
                (serde_json::Value::Bool(false), _) => Decision::WaitForCompact,
                (serde_json::Value::String(_), _) => Decision::End(Reason::CompactionFailed),
                _ if end == End::Running => Decision::WaitForEnd,
                _ => Decision::Unknown,
            };
            assert_eq!(result, expected, "{row}");
        }
    }
}
