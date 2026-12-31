//! Tell a parent about its stopped children, with no child's transcript in the words.
use crate::{
    errors::Category,
    parent::{Obstacle, Telling},
    step_id::is_uuid,
    turns::End,
    turns::is_taken,
};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_LINES: usize = 5;
pub const WORDS_LIMIT: usize = 2000;
pub const PER_CONVERSATION: usize = 5;
pub const PER_DAY: usize = 24;
const SECOND_LOOK: f64 = 30.0;
const RECENT: f64 = 3600.0;
const SEEN_LIMIT: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    UsageLimit,
    Temporary,
    Interrupted,
    Error,
}

pub fn kind_of(end: End, category: Option<Category>) -> Option<Kind> {
    match end {
        End::Failed => {}
        End::Interrupted => return Some(Kind::Interrupted),
        End::Completed | End::Running | End::Unknown => return None,
    }
    Some(match category {
        Some(Category::UsageLimit) => Kind::UsageLimit,
        Some(c) if c.transient() => Kind::Temporary,
        _ => Kind::Error,
    })
}

pub fn line(child: &str, kind: Kind) -> Option<String> {
    if !is_uuid(child) {
        return None;
    }
    let why = match kind {
        Kind::UsageLimit => "usage limit",
        Kind::Temporary => "temporary error",
        Kind::Interrupted => "interrupted",
        Kind::Error => "error",
    };
    Some(format!(
        "Subagent {child} stopped: {why}. Resume or respawn it only if it is still needed."
    ))
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Stop {
    pub child: String,
    pub ordinal: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub parent: String,
    pub told: BTreeSet<Stop>,
    /// The last followed turn and when it ended.
    pub followed_through: Option<(u64, f64)>,
    /// A missing look or restart breaks the chain of sightings.
    pub first_seen: BTreeMap<Stop, f64>,
}

pub struct Child<'a> {
    pub id: &'a str,
    pub parent: Option<&'a str>,
    pub ordinal: Option<u64>,
    pub end: End,
    pub category: Option<Category>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measurement {
    Passed,
    Failed,
    Unsettled,
    Unknown,
}

pub struct Facts<'a> {
    pub parent: &'a str,
    pub telling: Telling,
    pub enabled: Option<bool>,
    pub conversation_enabled: Option<bool>,
    pub clear: Option<bool>,
    /// The parent's latest turn.
    pub parent_end: End,
    pub parent_ordinal: Option<u64>,
    pub parent_ended_at: Option<f64>,
    pub now: f64,
    /// The words of an automatic continuation that has an eligible claim already and takes the lines along
    /// (`messages::advanced::rule` says `Merge`). Never a person's own message.
    pub carrier: Option<&'a str>,
    pub measured: Measurement,
    pub children: Option<&'a [Child<'a>]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Proposal {
    pub parent: String,
    pub ordinal: u64,
    pub ended_at: Option<f64>,
    pub words: String,
    pub stops: Vec<Stop>,
    pub followup: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Decision {
    Unknown,
    Disabled,
    Held(Obstacle),
    Wait,
    NoFailures,
    TooLong,
    Offer(Proposal),
}

fn known(child: &Child<'_>, parent: &str) -> bool {
    child.parent == Some(parent)
        && is_uuid(child.id)
        && child.id != parent
        && child.end != End::Unknown
        && (child.end == End::Completed || child.ordinal.is_some())
}

/// The first sightings are returned even while the follow-up waits for a second look.
pub fn decide(state: &mut State, facts: &Facts<'_>) -> Decision {
    use Decision::*;
    if state.parent != facts.parent || !is_uuid(facts.parent) {
        return Unknown;
    }
    let followup = facts.carrier.is_none();
    // Lines that go with another continuation leave the sightings alone.
    let before = if followup {
        std::mem::take(&mut state.first_seen)
    } else {
        BTreeMap::new()
    };
    if facts.enabled == Some(false) || facts.conversation_enabled == Some(false) {
        return Disabled;
    }
    if facts.enabled != Some(true) || facts.conversation_enabled != Some(true) {
        return Unknown;
    }
    match facts.telling {
        Telling::No(why) => return Held(why),
        Telling::Unknown(_) => return Unknown,
        Telling::Now => {}
    }
    let (Some(ordinal), Some(children)) = (facts.parent_ordinal, facts.children) else {
        return Unknown;
    };
    match facts.parent_end {
        End::Unknown => return Unknown,
        End::Running => return Wait,
        End::Completed | End::Failed | End::Interrupted => {}
    }
    if followup {
        if facts.measured == Measurement::Unknown {
            return Unknown;
        }
        if facts.measured == Measurement::Failed || facts.parent_end != End::Completed {
            return Wait;
        }
        let Some(at) = facts.parent_ended_at else {
            return Unknown;
        };
        if !facts.now.is_finite() || !at.is_finite() || facts.now < at {
            return Unknown;
        }
        if facts.now - at > RECENT || is_taken(state.followed_through, ordinal, at) {
            return Wait;
        }
    }
    let checking = followup && facts.measured == Measurement::Unsettled;
    let mut ids = BTreeSet::new();
    if children
        .iter()
        .any(|child| !ids.insert(child.id) || child.end == End::Running)
    {
        return Unknown;
    }
    if checking
        && children
            .iter()
            .any(|child| !known(child, facts.parent) || !facts.now.is_finite())
    {
        return Unknown;
    }
    let mut stops = Vec::new();
    let mut words = Vec::new();
    for child in children {
        if !known(child, facts.parent) {
            continue;
        }
        let (Some(kind), Some(ordinal)) = (kind_of(child.end, child.category), child.ordinal)
        else {
            continue;
        };
        let key = Stop {
            child: child.id.to_owned(),
            ordinal,
        };
        if state.told.contains(&key) {
            continue;
        }
        if checking {
            let first = before
                .get(&key)
                .copied()
                .filter(|at| at.is_finite() && *at <= facts.now)
                .unwrap_or(facts.now);
            state.first_seen.insert(key.clone(), first);
            if facts.now - first < SECOND_LOOK {
                continue;
            }
        }
        if stops.len() < MAX_LINES
            && let Some(text) = line(child.id, kind)
        {
            stops.push(key);
            words.push(text);
        }
    }
    if state.first_seen.len() > SEEN_LIMIT {
        state.first_seen.clear();
        return Wait;
    }
    if stops.is_empty() {
        return if !state.first_seen.is_empty() {
            Wait
        } else if children.iter().any(|c| !known(c, facts.parent)) {
            Unknown
        } else {
            NoFailures
        };
    }
    let lines = words.join("\n");
    let words = facts
        .carrier
        .map_or_else(|| lines.clone(), |base| format!("{base}\n\n{lines}"));
    if words.chars().count() > WORDS_LIMIT {
        return TooLong;
    }
    match facts.clear {
        Some(true) => Offer(Proposal {
            parent: facts.parent.to_owned(),
            ordinal,
            ended_at: facts.parent_ended_at,
            words,
            stops,
            followup,
        }),
        Some(false) => Wait,
        None => Unknown,
    }
}

/// Keep mentions only when the parent's committed claim carries these very words. The caller writes this with the claim.
pub fn committed(
    state: &mut State,
    offered: &Proposal,
    parent: &str,
    ordinal: u64,
    words: Option<&str>,
) -> bool {
    if !is_uuid(parent)
        || state.parent != parent
        || offered.parent != parent
        || offered.ordinal != ordinal
        || words != Some(offered.words.as_str())
        || offered.stops.is_empty()
        || offered.stops.len() > MAX_LINES
        || offered.stops.iter().any(|key| state.told.contains(key))
    {
        return false;
    }
    if offered.followup {
        let Some(at) = offered.ended_at else {
            return false;
        };
        if is_taken(state.followed_through, ordinal, at) {
            return false;
        }
        state.followed_through = Some((ordinal, at));
    }
    state.told.extend(offered.stops.iter().cloned());
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    const P: &str = "00000000-0000-4000-8000-000000000001";
    const C: &str = "00000000-0000-4000-8000-000000000002";
    const OTHER: &str = "00000000-0000-4000-8000-000000000003";
    fn state() -> State {
        State {
            parent: P.to_owned(),
            ..State::default()
        }
    }
    fn child(id: &str) -> Child<'_> {
        Child {
            id,
            parent: Some(P),
            ordinal: Some(1),
            end: End::Failed,
            category: Some(Category::UsageLimit),
        }
    }
    fn facts<'a>(children: &'a [Child<'a>]) -> Facts<'a> {
        Facts {
            parent: P,
            telling: Telling::Now,
            enabled: Some(true),
            conversation_enabled: Some(true),
            clear: Some(true),
            parent_end: End::Completed,
            parent_ordinal: Some(10),
            parent_ended_at: Some(100.0),
            now: 160.0,
            carrier: None,
            measured: Measurement::Passed,
            children: Some(children),
        }
    }
    fn offer(state: &mut State, f: &Facts<'_>) -> Proposal {
        match decide(state, f) {
            Decision::Offer(p) => p,
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn unknown_and_finished_child() {
        for end in [End::Unknown, End::Completed] {
            let children = [Child { end, ..child(C) }];
            assert!(!matches!(
                decide(&mut state(), &facts(&children)),
                Decision::Offer(_)
            ));
        }
        assert_eq!(
            kind_of(End::Failed, Some(Category::Timeout)),
            Some(Kind::Temporary)
        );
        for end in [End::Failed, End::Interrupted] {
            let children = [Child {
                ordinal: None,
                end,
                ..child(C)
            }];
            assert_eq!(decide(&mut state(), &facts(&children)), Decision::Unknown);
        }
        let children = [Child {
            end: End::Interrupted,
            category: None,
            ..child(C)
        }];
        let words = offer(&mut state(), &facts(&children)).words;
        assert!(words.contains("stopped: interrupted."), "{words}");
    }
    #[test]
    fn parent_obstacles() {
        let children = [child(C)];
        let mut f = facts(&children);
        for why in [
            Obstacle::AtWork,
            Obstacle::ChildAtWork,
            Obstacle::NotListed,
            Obstacle::NotAPersons,
        ] {
            f.telling = Telling::No(why);
            assert_eq!(decide(&mut state(), &f), Decision::Held(why));
            f.telling = Telling::Unknown(why);
            assert_eq!(decide(&mut state(), &f), Decision::Unknown);
        }
    }
    #[test]
    fn committed_only_with_exact_claim() {
        let children = [child(C), child(OTHER)];
        let f = facts(&children);
        let mut s = state();
        let p = offer(&mut s, &f);
        assert_eq!(p.stops.len(), 2);
        assert_eq!(p.words.lines().count(), 2);
        assert!(!committed(&mut s, &p, P, 10, Some("other words")));
        assert_eq!(offer(&mut s, &f), p);
        assert!(committed(&mut s, &p, P, 10, Some(&p.words)));
        assert_ne!(decide(&mut s, &f), Decision::Offer(p.clone()));
        assert!(!committed(&mut s, &p, P, 10, Some(&p.words)));
    }

    #[test]
    fn a_claim_with_no_children_marks_nothing() {
        let children = [child(C)];
        let mut s = state();
        let p = offer(&mut s, &facts(&children));
        let p = Proposal { stops: vec![], ..p };
        assert!(!committed(&mut s, &p, P, 10, Some(&p.words)));
        assert_eq!(s, state());
    }
    #[test]
    fn second_look_boundary() {
        let children = [child(C)];
        let mut f = facts(&children);
        f.measured = Measurement::Unsettled;
        let mut s = state();
        assert_eq!(decide(&mut s, &f), Decision::Wait);
        f.now += 29.0;
        assert_eq!(decide(&mut s, &f), Decision::Wait);
        let before = s.clone();
        f.parent = OTHER;
        assert_eq!(decide(&mut s, &f), Decision::Unknown);
        assert_eq!(s, before);
        f.parent = P;
        f.now += 1.0;
        assert!(matches!(decide(&mut s, &f), Decision::Offer(_)));
        f.children = None;
        assert_eq!(decide(&mut s, &f), Decision::Unknown);
        f.children = Some(&children);
        assert_eq!(decide(&mut s, &f), Decision::Wait);
    }
    #[test]
    fn recovery_joins_and_words_limit() {
        let children = [child(C)];
        let mut f = facts(&children);
        f.carrier = Some("Continue.");
        f.measured = Measurement::Failed;
        let p = offer(&mut state(), &f);
        assert!(!p.followup);
        assert!(p.words.starts_with("Continue.\n\nSubagent "));
        // A continuation of its own has an hour and a measured route to keep to; lines with another one do not.
        f.now += RECENT;
        for (end, expected) in [
            (End::Completed, true),
            (End::Failed, true),
            (End::Running, false),
            (End::Unknown, false),
        ] {
            f.parent_end = end;
            let answer = decide(&mut state(), &f);
            assert_eq!(matches!(answer, Decision::Offer(_)), expected, "{end:?}");
        }
        f.parent_end = End::Completed;
        let long = "x".repeat(2000);
        f.carrier = Some(&long);
        assert_eq!(decide(&mut state(), &f), Decision::TooLong);
    }
    #[test]
    fn lines_with_another_continuation_keep_the_sightings() {
        let children = [child(C)];
        let mut own = facts(&children);
        own.measured = Measurement::Unsettled;
        let mut s = state();
        assert_eq!(decide(&mut s, &own), Decision::Wait);
        let mut with = facts(&children);
        with.carrier = Some("Continue.");
        with.now += 15.0;
        assert!(matches!(decide(&mut s, &with), Decision::Offer(_)));
        own.now += SECOND_LOOK;
        assert!(matches!(decide(&mut s, &own), Decision::Offer(_)));
    }
    #[test]
    fn an_edited_message_gives_a_new_turn() {
        let children = [child(C)];
        let mut s = State {
            followed_through: Some((10, 100.0)),
            ..state()
        };
        let mut f = facts(&children);
        assert_eq!(decide(&mut s, &f), Decision::Wait);
        f.parent_ordinal = Some(8);
        assert_eq!(decide(&mut s, &f), Decision::Wait);
        f.parent_ended_at = Some(150.0);
        let p = offer(&mut s, &f);
        assert!(committed(&mut s, &p, P, 8, Some(&p.words)));
        assert_eq!(s.followed_through, Some((8, 150.0)));
    }
    #[test]
    fn no_more_than_five_in_one_message() {
        let ids: Vec<String> = (2..9)
            .map(|n| format!("00000000-0000-4000-8000-{n:012}"))
            .collect();
        let children: Vec<_> = ids.iter().map(|id| child(id)).collect();
        assert_eq!(offer(&mut state(), &facts(&children)).stops.len(), 5);
    }
    #[test]
    fn reference_words() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/subagent.json")).unwrap();
        for row in rows.as_array().unwrap() {
            let end = match row["status"].as_str() {
                Some("failed") => End::Failed,
                Some("completed") => End::Completed,
                Some("inProgress") => End::Running,
                Some("interrupted") => End::Interrupted,
                _ => End::Unknown,
            };
            let category = match row["category"].as_str() {
                Some("usage_limit") => Some(Category::UsageLimit),
                Some("server_5xx") => Some(Category::Server5xx),
                Some("timeout") => Some(Category::Timeout),
                Some("rate_limit_transient") => Some(Category::RateLimitTransient),
                Some("terminal_failure") => Some(Category::TerminalFailure),
                _ => None,
            };
            let kind = kind_of(end, category);
            let name = kind.map(|k| match k {
                Kind::UsageLimit => "usage_limit",
                Kind::Temporary => "temporary",
                Kind::Interrupted => "interrupted",
                Kind::Error => "error",
            });
            assert_eq!(name, row["kind"].as_str(), "{row}");
            assert_eq!(
                kind.and_then(|k| line(row["child"].as_str().unwrap(), k))
                    .as_deref(),
                row["line"].as_str(),
                "{row}"
            );
        }
    }
}
