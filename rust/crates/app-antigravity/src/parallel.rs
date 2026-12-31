//! The order and reservations of sends whose receipt waits may overlap.
use crate::step_id::is_uuid;
use std::collections::BTreeSet;

pub const MAX_WORKERS: usize = 2;
pub const PER_CONVERSATION: usize = 5;
pub const PER_DAY: usize = 96;

/// Antigravity has only been measured with two concurrent sends, so every choice (`chosen`: 2 to 8, 2 where it is
/// none of them) comes to two. What cannot be read leaves the ordinary one at a time.
pub fn workers(enabled: Option<bool>, chosen: Option<usize>, due: usize) -> usize {
    if enabled == Some(true) && chosen.is_some() && due >= 2 {
        MAX_WORKERS
    } else {
        1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    Waiting,
    DeliveryUnknown,
}

#[derive(Clone, Copy, Debug)]
pub struct Open<'a> {
    pub id: &'a str,
    pub conversation: &'a str,
    pub receipt: Receipt,
    pub pooled: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Waiting<'a> {
    pub id: &'a str,
    pub conversation: &'a str,
    /// Includes consent, idle state, paid-use prevention, and the priority of this send.
    pub clear: Option<bool>,
    pub pace: Option<bool>,
    pub conversation_left: Option<usize>,
}

#[derive(Clone, Copy, Debug)]
pub struct Budget {
    pub daily_left: Option<usize>,
    /// Remaining starts permitted by the shared pace gate.
    pub pace_left: Option<usize>,
    pub parallel_left: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gate {
    Unknown,
    Held,
    Conversation,
    Capacity,
    Daily,
    Pace,
    Start { pooled: bool },
}

#[derive(Debug, PartialEq, Eq)]
pub struct Partition<'a> {
    pub workers: Option<usize>,
    /// Persist the tripwire before taking any later serial claim.
    pub turn_off: bool,
    pub records: Vec<(&'a str, Gate)>,
}

/// In order, reserve capacity, pace and both daily ceilings before any launch. The caller performs each
/// last look and commits the ordinary claim before proceeding to the next candidate.
pub fn partition<'a>(
    enabled: Option<bool>,
    chosen: Option<usize>,
    open: Option<&[Open<'_>]>,
    waiting: &[Waiting<'a>],
    budget: Budget,
) -> Partition<'a> {
    let unknown = || Partition {
        workers: None,
        turn_off: false,
        records: waiting.iter().map(|r| (r.id, Gate::Unknown)).collect(),
    };
    let Some(open) = open else {
        return unknown();
    };
    let turn_off = open
        .iter()
        .any(|r| r.pooled && r.receipt == Receipt::DeliveryUnknown);
    let unknown = || Partition {
        turn_off,
        ..unknown()
    };
    let mut ids = BTreeSet::new();
    let mut conversations = BTreeSet::new();
    if open.iter().any(|r| {
        r.id.is_empty()
            || !is_uuid(r.conversation)
            || !ids.insert(r.id)
            || !conversations.insert(r.conversation)
    }) {
        return unknown();
    }
    let busy = open
        .iter()
        .filter(|r| r.receipt == Receipt::Waiting)
        .count();
    let (Some(mut daily), Some(mut pace)) = (budget.daily_left, budget.pace_left) else {
        return unknown();
    };
    let mut parallel = budget.parallel_left.unwrap_or(0);
    let mut workers = if turn_off || parallel == 0 {
        1
    } else {
        workers(enabled, chosen, waiting.len().saturating_add(busy))
    };
    let mut slots = workers.saturating_sub(busy);
    let mut records = Vec::with_capacity(waiting.len());
    let mut started = 0_usize;
    for r in waiting {
        let gate = if r.id.is_empty()
            || !is_uuid(r.conversation)
            || r.clear.is_none()
            || r.pace.is_none()
            || r.conversation_left.is_none()
        {
            // What waits behind it in the same conversation does not go first.
            conversations.insert(r.conversation);
            Gate::Unknown
        } else if ids.contains(r.id) || conversations.contains(r.conversation) {
            Gate::Conversation
        } else if r.clear != Some(true) {
            Gate::Held
        } else if daily == 0 || r.conversation_left == Some(0) {
            Gate::Daily
        } else if pace == 0 || r.pace != Some(true) {
            Gate::Pace
        } else if slots == 0 || (workers > 1 && parallel == 0) {
            Gate::Capacity
        } else {
            let pooled = workers > 1;
            ids.insert(r.id);
            conversations.insert(r.conversation);
            started += 1;
            slots = slots.saturating_sub(1);
            daily = daily.saturating_sub(1);
            pace = pace.saturating_sub(1);
            if pooled {
                parallel = parallel.saturating_sub(1);
            }
            Gate::Start { pooled }
        };
        records.push((r.id, gate));
    }
    // One send alone is an ordinary one: it spends none of the capability's own count.
    if busy == 0 && started == 1 {
        workers = 1;
        for (_, gate) in &mut records {
            if matches!(gate, Gate::Start { .. }) {
                *gate = Gate::Start { pooled: false };
            }
        }
    }
    Partition {
        workers: Some(workers),
        turn_off,
        records,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "00000000-0000-4000-8000-000000000001";
    const B: &str = "00000000-0000-4000-8000-000000000002";
    const C: &str = "00000000-0000-4000-8000-000000000003";
    const START: Gate = Gate::Start { pooled: true };
    const ALONE: Gate = Gate::Start { pooled: false };
    fn row<'a>(id: &'a str, conversation: &'a str) -> Waiting<'a> {
        Waiting {
            id,
            conversation,
            clear: Some(true),
            pace: Some(true),
            conversation_left: Some(5),
        }
    }
    fn budget() -> Budget {
        Budget {
            daily_left: Some(10),
            pace_left: Some(10),
            parallel_left: Some(10),
        }
    }
    #[test]
    fn only_two_in_order() {
        for n in 2..=8 {
            let rows = [row("b", B), row("a", A), row("c", C)];
            let result = partition(Some(true), Some(n), Some(&[]), &rows, budget());
            assert_eq!(result.workers, Some(2));
            assert_eq!(
                result.records,
                [("b", START), ("a", START), ("c", Gate::Capacity)]
            );
        }
    }
    #[test]
    fn distinct_conversations() {
        let rows = [row("a", A), row("a2", A), row("b", B)];
        assert_eq!(
            partition(Some(true), Some(2), Some(&[]), &rows, budget()).records,
            [("a", START), ("a2", Gate::Conversation), ("b", START)]
        );
        let open = [Open {
            id: "a",
            conversation: A,
            receipt: Receipt::Waiting,
            pooled: true,
        }];
        assert_eq!(
            partition(Some(true), Some(2), Some(&open), &rows, budget()).records,
            [
                ("a", Gate::Conversation),
                ("a2", Gate::Conversation),
                ("b", START)
            ]
        );
    }
    #[test]
    fn unknown_delivery_trips_and_blocks_its_conversation() {
        let open = [Open {
            id: "a",
            conversation: A,
            receipt: Receipt::DeliveryUnknown,
            pooled: true,
        }];
        let rows = [row("a2", A), row("b", B), row("c", C)];
        let result = partition(Some(true), Some(2), Some(&open), &rows, budget());
        assert!(result.turn_off);
        assert_eq!(
            result.records,
            [
                ("a2", Gate::Conversation),
                ("b", Gate::Start { pooled: false }),
                ("c", Gate::Capacity)
            ]
        );
    }
    #[test]
    fn daily_is_reserved_before_each_start() {
        let rows = [row("a", A), row("b", B)];
        let b = Budget {
            daily_left: Some(1),
            ..budget()
        };
        assert_eq!(
            partition(Some(true), Some(2), Some(&[]), &rows, b).records,
            [("a", ALONE), ("b", Gate::Daily)]
        );
    }
    #[test]
    fn pace_is_reserved_before_each_start() {
        let rows = [row("a", A), row("b", B)];
        let b = Budget {
            pace_left: Some(1),
            ..budget()
        };
        assert_eq!(
            partition(Some(true), Some(2), Some(&[]), &rows, b).records,
            [("a", ALONE), ("b", Gate::Pace)]
        );
    }
    #[test]
    fn no_parallel_units_leaves_serial_and_an_unknown_census_does_not() {
        let rows = [row("a", A), row("b", B)];
        for (enabled, chosen, parallel_left) in [
            (Some(true), Some(2), Some(0)),
            (Some(true), Some(2), None),
            (Some(true), None, Some(10)),
            (None, Some(2), Some(10)),
        ] {
            let b = Budget {
                parallel_left,
                ..budget()
            };
            let result = partition(enabled, chosen, Some(&[]), &rows, b);
            assert_eq!(result.workers, Some(1));
            assert_eq!(result.records, [("a", ALONE), ("b", Gate::Capacity)]);
        }
        let b = budget();
        let unknown = partition(Some(true), Some(2), None, &rows, b);
        assert_eq!(
            unknown.records,
            [("a", Gate::Unknown), ("b", Gate::Unknown)]
        );
    }
    #[test]
    fn one_send_alone_is_not_pooled() {
        let held = Waiting {
            clear: Some(false),
            ..row("a", A)
        };
        for (rows, b, expected) in [
            (
                [row("a", A), row("a2", A)],
                budget(),
                [("a", ALONE), ("a2", Gate::Conversation)],
            ),
            (
                [held, row("b", B)],
                budget(),
                [("a", Gate::Held), ("b", ALONE)],
            ),
            (
                [row("a", A), row("b", B)],
                Budget {
                    parallel_left: Some(1),
                    ..budget()
                },
                [("a", ALONE), ("b", Gate::Capacity)],
            ),
        ] {
            let result = partition(Some(true), Some(2), Some(&[]), &rows, b);
            assert_eq!(result.records, expected);
            assert_eq!(result.workers, Some(1));
        }
    }
    #[test]
    fn a_damaged_census_still_turns_it_off() {
        let lost = Open {
            id: "a",
            conversation: A,
            receipt: Receipt::DeliveryUnknown,
            pooled: true,
        };
        let open = [lost, Open { id: "a2", ..lost }];
        let result = partition(Some(true), Some(2), Some(&open), &[row("b", B)], budget());
        assert!(result.turn_off);
        assert_eq!(result.records, [("b", Gate::Unknown)]);
    }
    #[test]
    fn unknown_candidate_does_not_hide_another() {
        let rows = [
            Waiting {
                clear: None,
                ..row("a", A)
            },
            row("a2", A),
            row("b", B),
        ];
        assert_eq!(
            partition(Some(true), Some(2), Some(&[]), &rows, budget()).records,
            [
                ("a", Gate::Unknown),
                ("a2", Gate::Conversation),
                ("b", ALONE)
            ]
        );
    }
    #[test]
    fn reference_workers() {
        let rows: serde_json::Value =
            serde_json::from_str(include_str!("../tests/golden/parallel.json")).unwrap();
        for row in rows.as_array().unwrap() {
            let chosen = Some(row["chosen"].as_u64().map_or(0, |n| n as usize));
            let due = row["due"].as_u64().unwrap() as usize;
            let expected = row["expected"].as_u64().unwrap() as usize;
            assert_eq!(
                workers(Some(true), chosen, due),
                expected.min(MAX_WORKERS),
                "{row}"
            );
        }
    }
}
