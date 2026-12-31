//! What a queued message's end tells of After this turn (v0.6.27 beta.2, seat nt-c; PQ's F-cases).
use super::after_turn_outcome;
use crate::proof::Outcome;
use crate::state::sql::{Row, key, string};

fn row(trigger: &str, while_running: Option<&str>) -> Row {
    let mut row = Row::new();
    row.insert(key("trigger"), string(trigger));
    row.insert(
        key("while_running"),
        while_running.map_or(car_machine::json::Value::Null, string),
    );
    row
}

#[test]
fn delivered_worked_unknown_unknown_and_every_other_end_counts_nothing() {
    let after = row("after_turn", None);
    let queued = row("at_time", Some("queue"));
    let waited = row("at_time", Some("wait"));
    let series = row("recurring", Some("wait"));
    for shown in [&after, &queued] {
        assert_eq!(
            after_turn_outcome(shown, "delivered"),
            Some(Outcome::Verified)
        );
        assert_eq!(
            after_turn_outcome(shown, "unproven"),
            Some(Outcome::Unknown)
        );
        for other in [
            "sent",
            "superseded",
            "handed_over",
            "withdrawn",
            "withdraw_refused",
            "released",
            "not_started",
            "waiting",
            "expired",
            "cancelled",
            "",
        ] {
            assert_eq!(after_turn_outcome(shown, other), None, "{other}");
        }
    }
    // A message that waits for the running turn to end is not MT's route.
    for shown in [&waited, &series] {
        assert_eq!(after_turn_outcome(shown, "delivered"), None);
        assert_eq!(after_turn_outcome(shown, "unproven"), None);
    }
    assert_eq!(after_turn_outcome(&Row::new(), "delivered"), None);
}
