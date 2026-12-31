//! Seat goalback (v0.6.27 beta.3; beta.2's live check L2, finding A): m2b-try's release looks at the throwaway's
//! history as core's does. Over seat GF5's scratch fake Codex only (its `history` the latest turn the home keeps).

#![cfg(test)]

use super::*;

/// L2 as it was measured: the try not taken, taken back at 150 s, and Codex ran the goal the try set active by itself
/// inside core's delivery window. The goal carried the work on: no ordinary continuation on top of it, and the try is
/// unknown, as core's settle ends it (`later_turn`: `submission_unknown`).
#[test]
fn a_goal_that_ran_after_the_take_back_gets_no_ordinary_continuation_on_top() {
    let case = case("goalback-l2", Some(("goal-one", "paused")));
    lock(&case.codex).history = vec![(305.0, Some("goal-turn-1")), (330.0, Some("goal-turn-2"))];
    let seen = case.run();
    assert!(yes(&seen, "taken_back") && yes(&seen, "window_passed"));
    assert_eq!(word(&seen, "deletes"), Some(Value::from(1i64)));
    assert!(yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "turn_after_try"));
    assert!(!yes(&seen, "ordinary_sent"));
    assert_eq!(word(&seen, "ordinary_taken"), None);
    assert!(yes(&seen, "came_unknown") && !yes(&seen, "came_did_not"));
    assert!(
        yes(&seen, "goal_active_after"),
        "the try's goal is left active"
    );
    assert_eq!(
        case.calls("thread/queue/add").len(),
        1,
        "the try's add alone: the stopped work is continued once, by the goal"
    );
    case.record_is_content_free(&["goal-one", "goal-turn-1", "goal-turn-2"]);
    assert!(case.complete(Verdict::Pass).is_err());
    assert!(case.complete(Verdict::Fail).is_ok());
}

/// The race: Codex starts the goal at the very moment core's window ends, just before the look that would release it.
#[test]
fn a_goal_turn_at_the_end_of_the_window_is_seen_before_the_release() {
    let case = case("goalback-race", Some(("goal-one", "paused")));
    lock(&case.codex).history = vec![(450.0, Some("goal-turn-1"))];
    let seen = case.run();
    assert!(yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "turn_after_try"));
    assert!(!yes(&seen, "ordinary_sent"));
    assert_eq!(case.calls("thread/queue/add").len(), 1);
}

/// A history that cannot be read at the release cannot show that nothing ran: nothing is sent, as core's settle keeps a
/// take-back unknown where the history is not fresh.
#[test]
fn a_history_that_cannot_be_read_at_the_release_sends_nothing() {
    let case = case("goalback-unread", Some(("goal-one", "paused")));
    lock(&case.codex).history = vec![(151.0, None)];
    let seen = case.run();
    assert!(yes(&seen, "withdrawal_confirmed"));
    assert!(yes(&seen, "turn_after_try"));
    assert!(!yes(&seen, "ordinary_sent"));
    assert!(yes(&seen, "came_unknown"));
    assert_eq!(case.calls("thread/queue/add").len(), 1);
}

/// Nothing ran since the try: the ordinary continuation goes once, as before (and the look is recorded false).
#[test]
fn with_no_turn_since_the_try_the_ordinary_continuation_still_goes_once() {
    let case = case("goalback-none", Some(("goal-one", "paused")));
    let seen = case.run();
    assert_eq!(word(&seen, "turn_after_try"), Some(Value::Bool(false)));
    assert!(yes(&seen, "ordinary_sent") && yes(&seen, "came_did_not"));
    assert_eq!(case.calls("thread/queue/add").len(), 2);
    // Taken in time: no take-back, so no look and no word of it.
    let taken = super::case("goalback-taken", Some(("goal-one", "paused")));
    lock(&taken.codex).take_after = Some(5.0);
    lock(&taken.codex).history = vec![(6.0, Some("try-turn"))];
    let seen = taken.run();
    assert_eq!(word(&seen, "turn_after_try"), None);
    assert!(yes(&seen, "came_worked"));
}

#[test]
fn the_same_turn_only_where_both_looks_read_one_and_the_same() {
    use super::super::looks::same_turn;
    let turn = |id: &str| Some(Some(id.to_owned()));
    assert!(same_turn(&turn("a"), &turn("a")));
    assert!(!same_turn(&turn("a"), &turn("b")));
    assert!(!same_turn(&turn("a"), &None), "unreadable after");
    assert!(!same_turn(&None, &turn("a")), "unreadable before");
    assert!(!same_turn(&Some(None), &Some(None)), "no turn at all");
    assert!(!same_turn(&Some(None), &turn("a")));
}
