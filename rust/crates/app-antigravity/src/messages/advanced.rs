//! Interactions of the additional continuation routes with the existing message order.
//!
//! The caller first asks the ordinary gates (including the reset and chat/queue order), then uses this table for
//! competing feasible answers. A held claim keeps its conversation closed to all new sends. `usage_pause` and a power
//! task send nothing themselves: they reach this table through `clear`.
use crate::step_id::is_uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Feature {
    KeepGoing,
    Subagent,
    Parallel,
    LongText,
    Steer,
    CompactDone,
    Recovery,
    WrapUp,
    Queue,
    Chat,
    PoolSwitch,
    Capacity,
    Reset,
}

impl Feature {
    fn modifier(self) -> bool {
        matches!(self, Self::Parallel | Self::LongText)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The preferred route has one claim. The other is asked again only for a later event.
    First(Feature),
    /// The child's lines go with the primary continuation (`subagent::Facts::carrier`), with one claim for both.
    Merge(Feature),
    /// A modifier acts on the selected send; it never generates one of its own.
    Apply(Feature),
    /// Two modifiers may operate together.
    Together,
    /// The long-text capability leaves the other route's validation in force.
    Unaffected,
    /// Two routes require different causes or moments. Both ready for the same picture is contradictory.
    Split,
    /// The original message or limit order already decides this pair.
    Existing,
}

/// One row for each pair touching the six additional capabilities, independent of registry order.
pub fn rule(a: Feature, b: Feature) -> Rule {
    use Feature::*;
    use Rule::*;
    let (a, b) = if a <= b { (a, b) } else { (b, a) };
    match (a, b) {
        (KeepGoing, Subagent) => Merge(KeepGoing),
        (KeepGoing, Parallel) => Apply(Parallel),
        (KeepGoing, LongText) => Unaffected,
        (KeepGoing, Steer) => Split,
        (KeepGoing, CompactDone) => First(CompactDone),
        (KeepGoing, Recovery) => First(Recovery),
        (KeepGoing, WrapUp) => First(WrapUp),
        (KeepGoing, Queue) => First(Queue),
        (KeepGoing, Chat) => First(Chat),
        (KeepGoing, PoolSwitch) => First(PoolSwitch),
        (KeepGoing, Capacity) => First(Capacity),
        (KeepGoing, Reset) => First(Reset),
        (Subagent, Parallel) => Apply(Parallel),
        (Subagent, LongText) => Unaffected,
        (Subagent, Steer) => Split,
        (Subagent, CompactDone) => Merge(CompactDone),
        (Subagent, Recovery) => Merge(Recovery),
        (Subagent, WrapUp) => Merge(WrapUp),
        (Subagent, Queue) => First(Queue),
        (Subagent, Chat) => First(Chat),
        (Subagent, PoolSwitch) => Merge(PoolSwitch),
        (Subagent, Capacity) => Merge(Capacity),
        (Subagent, Reset) => First(Reset),
        (Parallel, LongText) => Together,
        (
            Parallel,
            Steer | CompactDone | Recovery | WrapUp | Queue | Chat | PoolSwitch | Capacity | Reset,
        ) => Apply(Parallel),
        (LongText, Steer | Queue | Reset) => Apply(LongText),
        (LongText, CompactDone | Recovery | WrapUp | Chat | PoolSwitch | Capacity) => Unaffected,
        (Steer, CompactDone | Recovery | Queue | Chat | PoolSwitch | Capacity | Reset) => Split,
        (Steer, WrapUp) => First(Steer),
        (CompactDone, Recovery | WrapUp | Queue | Chat) => First(CompactDone),
        // `resets::messages::recovery_gate` holds every recovery of the conversation while its message is due.
        (CompactDone, Reset) => First(Reset),
        (CompactDone, PoolSwitch | Capacity) => Split,
        _ => Existing,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Offer<'a> {
    pub feature: Feature,
    pub conversation: &'a str,
    /// False is a known stand-aside, including a proposal that fails its own validation.
    pub ready: Option<bool>,
}

#[derive(Clone, Copy, Debug)]
pub struct Facts {
    /// The common safety gates establish that neither route already occupies this conversation.
    pub clear: Option<bool>,
    pub same_event: Option<bool>,
    /// The combined text passed every check; a failed composition leaves the primary offer available.
    pub merged_words_valid: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Unknown,
    NoSend,
    Held,
    Separate,
    One(Feature),
    Merged { primary: Feature },
    Modified { send: Feature, by: Feature },
    Together,
    Conflict,
    Existing,
}

fn alone(feature: Feature) -> Choice {
    if feature.modifier() {
        Choice::NoSend
    } else {
        Choice::One(feature)
    }
}

/// `ready` goes where the other one, which cannot be read, could only have come after it or gone with it.
fn beside_unknown(ready: Feature, other: Feature) -> Choice {
    let goes = match rule(ready, other) {
        Rule::First(first) | Rule::Merge(first) => first == ready,
        // Without it the send is an ordinary one, on its own.
        Rule::Apply(by) => by == Feature::Parallel && other == by,
        Rule::Unaffected => other == Feature::LongText,
        Rule::Together | Rule::Split | Rule::Existing => false,
    };
    if goes {
        Choice::One(ready)
    } else {
        Choice::Unknown
    }
}

/// The disposition of two offers. `Separate` leaves the original order to the parallel partition. An unavailable
/// offer is told to stand aside; an existing scope hold is supplied through `clear` before either can be chosen.
pub fn choose(a: Offer<'_>, b: Offer<'_>, facts: Facts) -> Choice {
    use Choice::*;
    if !is_uuid(a.conversation) || !is_uuid(b.conversation) {
        return Unknown;
    }
    if a.conversation != b.conversation {
        return Separate;
    }
    match facts.clear {
        None => return Unknown,
        Some(false) => return Held,
        Some(true) => {}
    }
    match (a.ready, b.ready) {
        (Some(true), Some(true)) => {}
        (Some(true), Some(false)) => return alone(a.feature),
        (Some(false), Some(true)) => return alone(b.feature),
        (Some(false), Some(false)) => return NoSend,
        (Some(true), None) => return beside_unknown(a.feature, b.feature),
        (None, Some(true)) => return beside_unknown(b.feature, a.feature),
        _ => return Unknown,
    }
    let other = |feature| {
        if feature == a.feature {
            b.feature
        } else {
            a.feature
        }
    };
    match rule(a.feature, b.feature) {
        Rule::First(primary) => One(primary),
        Rule::Merge(primary) => match (facts.same_event, facts.merged_words_valid) {
            (Some(true), Some(true)) => Merged { primary },
            (Some(true), Some(false)) => One(primary),
            (Some(false), _) => Conflict,
            _ => Unknown,
        },
        Rule::Apply(by) => Modified {
            send: other(by),
            by,
        },
        Rule::Together => Together,
        Rule::Unaffected => One(other(Feature::LongText)),
        Rule::Split => Conflict,
        Rule::Existing => Existing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Feature::*;
    const C: &str = "00000000-0000-4000-8000-000000000001";
    const OTHER: &str = "00000000-0000-4000-8000-000000000002";
    fn offer(feature: Feature) -> Offer<'static> {
        Offer {
            feature,
            conversation: C,
            ready: Some(true),
        }
    }
    fn facts() -> Facts {
        Facts {
            clear: Some(true),
            same_event: Some(true),
            merged_words_valid: Some(true),
        }
    }
    macro_rules! pairs {
        ($($name:ident: $a:ident, $b:ident => $rule:expr, $choice:expr;)*) => {$ (
            #[test]
            fn $name() {
                let (a,b) = (offer($a),offer($b));
                assert_eq!(rule($a,$b),$rule);
                assert_eq!(rule($b,$a),$rule);
                assert_eq!(choose(a,b,facts()),$choice);
                assert_eq!(choose(b,a,facts()),$choice);
                assert_eq!(choose(a,Offer { conversation: OTHER,..b },facts()),Choice::Separate);
                assert_eq!(choose(a,b,Facts { clear: Some(false),..facts() }),Choice::Held);
                assert_eq!(choose(a,Offer { ready: Some(false),..b },facts()),alone($a));
                assert_eq!(choose(Offer { ready: Some(false),..a },b,facts()),alone($b));
            }
        )*};
    }
    use Choice::{Conflict, Merged, Modified, One};
    use Rule::{Apply, First, Merge, Split, Unaffected};
    pairs! {
        keep_subagent: KeepGoing, Subagent => Merge(KeepGoing), Merged { primary: KeepGoing };
        keep_parallel: KeepGoing, Parallel => Apply(Parallel), Modified { send: KeepGoing, by: Parallel };
        keep_longtext: KeepGoing, LongText => Unaffected, One(KeepGoing);
        keep_steer: KeepGoing, Steer => Split, Conflict;
        keep_compact: KeepGoing, CompactDone => First(CompactDone), One(CompactDone);
        keep_recovery: KeepGoing, Recovery => First(Recovery), One(Recovery);
        keep_wrapup: KeepGoing, WrapUp => First(WrapUp), One(WrapUp);
        keep_queue: KeepGoing, Queue => First(Queue), One(Queue);
        keep_chat: KeepGoing, Chat => First(Chat), One(Chat);
        keep_switch: KeepGoing, PoolSwitch => First(PoolSwitch), One(PoolSwitch);
        keep_capacity: KeepGoing, Capacity => First(Capacity), One(Capacity);
        keep_reset: KeepGoing, Reset => First(Reset), One(Reset);
        subagent_parallel: Subagent, Parallel => Apply(Parallel), Modified { send: Subagent, by: Parallel };
        subagent_longtext: Subagent, LongText => Unaffected, One(Subagent);
        subagent_steer: Subagent, Steer => Split, Conflict;
        subagent_compact: Subagent, CompactDone => Merge(CompactDone), Merged { primary: CompactDone };
        subagent_recovery: Subagent, Recovery => Merge(Recovery), Merged { primary: Recovery };
        subagent_wrapup: Subagent, WrapUp => Merge(WrapUp), Merged { primary: WrapUp };
        subagent_queue: Subagent, Queue => First(Queue), One(Queue);
        subagent_chat: Subagent, Chat => First(Chat), One(Chat);
        subagent_switch: Subagent, PoolSwitch => Merge(PoolSwitch), Merged { primary: PoolSwitch };
        subagent_capacity: Subagent, Capacity => Merge(Capacity), Merged { primary: Capacity };
        subagent_reset: Subagent, Reset => First(Reset), One(Reset);
        parallel_longtext: Parallel, LongText => Rule::Together, Choice::Together;
        parallel_steer: Parallel, Steer => Apply(Parallel), Modified { send: Steer, by: Parallel };
        parallel_compact: Parallel, CompactDone => Apply(Parallel), Modified { send: CompactDone, by: Parallel };
        parallel_recovery: Parallel, Recovery => Apply(Parallel), Modified { send: Recovery, by: Parallel };
        parallel_wrapup: Parallel, WrapUp => Apply(Parallel), Modified { send: WrapUp, by: Parallel };
        parallel_queue: Parallel, Queue => Apply(Parallel), Modified { send: Queue, by: Parallel };
        parallel_chat: Parallel, Chat => Apply(Parallel), Modified { send: Chat, by: Parallel };
        parallel_switch: Parallel, PoolSwitch => Apply(Parallel), Modified { send: PoolSwitch, by: Parallel };
        parallel_capacity: Parallel, Capacity => Apply(Parallel), Modified { send: Capacity, by: Parallel };
        parallel_reset: Parallel, Reset => Apply(Parallel), Modified { send: Reset, by: Parallel };
        longtext_steer: LongText, Steer => Apply(LongText), Modified { send: Steer, by: LongText };
        longtext_compact: LongText, CompactDone => Unaffected, One(CompactDone);
        longtext_recovery: LongText, Recovery => Unaffected, One(Recovery);
        longtext_wrapup: LongText, WrapUp => Unaffected, One(WrapUp);
        longtext_queue: LongText, Queue => Apply(LongText), Modified { send: Queue, by: LongText };
        longtext_chat: LongText, Chat => Unaffected, One(Chat);
        longtext_switch: LongText, PoolSwitch => Unaffected, One(PoolSwitch);
        longtext_capacity: LongText, Capacity => Unaffected, One(Capacity);
        longtext_reset: LongText, Reset => Apply(LongText), Modified { send: Reset, by: LongText };
        steer_compact: Steer, CompactDone => Split, Conflict;
        steer_recovery: Steer, Recovery => Split, Conflict;
        steer_wrapup: Steer, WrapUp => First(Steer), One(Steer);
        steer_queue: Steer, Queue => Split, Conflict;
        steer_chat: Steer, Chat => Split, Conflict;
        steer_switch: Steer, PoolSwitch => Split, Conflict;
        steer_capacity: Steer, Capacity => Split, Conflict;
        steer_reset: Steer, Reset => Split, Conflict;
        compact_recovery: CompactDone, Recovery => First(CompactDone), One(CompactDone);
        compact_wrapup: CompactDone, WrapUp => First(CompactDone), One(CompactDone);
        compact_queue: CompactDone, Queue => First(CompactDone), One(CompactDone);
        compact_chat: CompactDone, Chat => First(CompactDone), One(CompactDone);
        compact_switch: CompactDone, PoolSwitch => Split, Conflict;
        compact_capacity: CompactDone, Capacity => Split, Conflict;
        compact_reset: CompactDone, Reset => First(Reset), One(Reset);
    }
    #[test]
    fn a_failed_merge_leaves_the_primary() {
        let (a, b) = (offer(KeepGoing), offer(Subagent));
        assert_eq!(
            choose(
                a,
                b,
                Facts {
                    merged_words_valid: Some(false),
                    ..facts()
                }
            ),
            One(KeepGoing)
        );
        let apart = Facts {
            same_event: Some(false),
            ..facts()
        };
        assert_eq!(choose(a, b, apart), Conflict);
        for unread in [
            Facts {
                same_event: None,
                ..facts()
            },
            Facts {
                merged_words_valid: None,
                ..facts()
            },
            Facts {
                clear: None,
                ..facts()
            },
        ] {
            assert_eq!(choose(a, b, unread), Choice::Unknown);
        }
    }
    #[test]
    fn an_unread_offer_holds_what_it_could_have_gone_before() {
        for (ready, unread, goes) in [
            (KeepGoing, Recovery, false),
            (KeepGoing, Queue, false),
            (KeepGoing, Steer, false),
            (KeepGoing, Subagent, true),
            (Subagent, KeepGoing, false),
            (Recovery, KeepGoing, true),
            (Recovery, Parallel, true),
            (Queue, LongText, false),
            (Recovery, LongText, true),
            (CompactDone, Reset, false),
            (Parallel, Queue, false),
            (LongText, Recovery, false),
        ] {
            let b = Offer {
                ready: None,
                ..offer(unread)
            };
            let expected = if goes { One(ready) } else { Choice::Unknown };
            assert_eq!(
                choose(offer(ready), b, facts()),
                expected,
                "{ready:?} {unread:?}"
            );
            assert_eq!(
                choose(b, offer(ready), facts()),
                expected,
                "{ready:?} {unread:?}"
            );
        }
    }
    #[test]
    fn all_additional_pairs_have_a_rule() {
        let all = [
            KeepGoing,
            Subagent,
            Parallel,
            LongText,
            Steer,
            CompactDone,
            Recovery,
            WrapUp,
            Queue,
            Chat,
            PoolSwitch,
            Capacity,
            Reset,
        ];
        let mut count = 0;
        for (i, a) in all.iter().copied().enumerate().take(6) {
            for b in all.iter().copied().skip(i + 1) {
                assert_ne!(rule(a, b), Rule::Existing);
                count += 1;
            }
        }
        assert_eq!(count, 57);
    }
}
