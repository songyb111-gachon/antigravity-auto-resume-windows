//! What the reader says of conversations on disk: each answer that holds something back beside the ordinary case that goes
//! through.
mod app;
mod world;
use antigravity_io::reader::Desktop;
use antigravity_io::relay::worker::Asked;
use app::*;
use app_antigravity::relay::name::{HomeKind, home_key};
use app_contract::error::{Coverage, FaultKind, Read};
use app_contract::evidence::*;
use app_contract::ids::{Sequence, Time, TurnId};
use app_contract::traits::{CheckRequest, HistoryRequest, Reader};
use serde_json::json;
use std::fs;

fn time(at: f64) -> Time {
    Time::new(at).unwrap()
}
fn scan(desktop: &Desktop<'_>) -> Vec<Seen> {
    let found = desktop
        .scan(&scope(), time(EVENING - 60.0))
        .expect("a scan");
    assert_eq!(found.coverage, Coverage::Whole);
    found.items
}
fn look(app: &App, talk: &Talk) -> Option<Look> {
    let mut mine = scan(&app.desktop());
    mine.retain(|one| one.conversation == talk.conversation());
    assert!(mine.len() <= 1);
    mine.pop().map(|one| one.look)
}
fn check(app: &App, talk: &Talk) -> Check {
    one(app, &talk.request(NOW)).expect("a look")
}
fn one(app: &App, request: &CheckRequest) -> Read<Check> {
    app.desktop().check(std::slice::from_ref(request)).remove(0)
}
fn history(app: &App, talk: &Talk) -> Read<History> {
    app.desktop().history(&HistoryRequest {
        proof: None,
        conversation: talk.conversation(),
        after: anchor(&talk.id, talk.stop()),
        outcome_of: None,
    })
}
fn passed(look: Option<Look>) -> &'static str {
    match look {
        Some(Look::PassedOver(over)) => over.reason.as_str(),
        other => panic!("{other:?}"),
    }
}
fn unread(look: Option<Look>) -> &'static str {
    match look {
        Some(Look::Unread(fault)) => fault.reason.as_str(),
        other => panic!("{other:?}"),
    }
}
fn ready(check: &Check) -> bool {
    check.still_stopped().holds(|yes| *yes) && check.open_to(Ownership::Exact).holds(|yes| *yes)
}

#[test]
fn a_stop_is_told_with_its_names_and_times_and_stands() {
    let app = App::new("stop");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let Some(Look::Failure(failure)) = look(&app, &talk) else {
        panic!("no stop");
    };
    let stop = &failure.occurrence;
    assert_eq!(stop.anchor(), anchor(&talk.id, 3));
    assert!(
        stop.initiated_by()
            .holds(|turn| turn.as_str() == event(&talk.id, 2).as_str())
    );
    assert_eq!(stop.identity_at(), time(EVENING));
    assert!(stop.stopped_at().holds(|at| *at == time(EVENING + 2.0)));
    assert_eq!(failure.category.as_str(), "usage_limit");
    assert!(
        failure
            .reset
            .holds(|reset| *reset == Reset::At(time(EVENING + 3600.0)))
    );
    assert!(failure.blocked_pool.holds(|pool| pool.as_str() == "gemini"));
    assert!(
        failure
            .conversation_pool
            .holds(|pool| pool.as_str() == "gemini")
    );
    let check = check(&app, &talk);
    assert!(ready(&check), "{check:?}");
    assert!(check.later.holds(|later| *later == Later::Nothing));
    assert!(check.app_continues.holds(|goes| !goes));
    // Two lines of the first turn, one of the second.
    assert!(check.task.context_tokens.holds(|tokens| *tokens == 15));
    assert_eq!(check.observed_at, time(NOW));
    // The first message of a conversation is step 0, which the app's list calls -1.
    let first = Talk::new(2, &[(EVENING, Some(Error::Server(CLAUDE)))]);
    app.write(&first);
    assert!(matches!(look(&app, &first), Some(Look::Failure(_))));
    assert!(ready(&self::check(&app, &first)));
}

#[test]
fn what_stands_well_gives_nothing_and_what_runs_is_running() {
    let app = App::new("well");
    let well = Talk::new(1, &[(EVENING, None)]);
    app.write(&well);
    assert!(look(&app, &well).is_none());
    // Its transcript is not asked for: a scan would read every conversation there ever was.
    fs::write(app.transcript(&well.id), "no JSON").unwrap();
    assert!(look(&app, &well).is_none());
    let mut runs = Talk::new(2, &[(EVENING, None)]);
    runs.push(14, EVENING + 60.0, "And now?", None);
    runs.push(15, EVENING + 61.0, "", None);
    runs.steps[3].status = 8;
    runs.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING"});
    app.write(&runs);
    let Some(Look::Running(running)) = look(&app, &runs) else {
        panic!("it runs");
    };
    assert_eq!(running.turn.as_str(), event(&runs.id, 2).as_str());
    assert!(running.moved_at.holds(|at| *at == time(EVENING + 61.0)));
}

/// When a turn moved last is said only where a person may be told that it does not move (`source.stalled_turns`).
#[test]
fn a_turn_stands_still_only_while_the_open_app_moves_nothing() {
    let app = App::new("still");
    let made = |number, over: serde_json::Value| {
        let mut talk = Talk::new(number, &[(EVENING, None)]);
        talk.push(14, EVENING + 60.0, "And now?", None);
        talk.push(15, EVENING + 61.0, "", None);
        talk.steps[3].status = 2;
        talk.over = over;
        app.write(&talk);
        talk
    };
    let running = "CASCADE_RUN_STATUS_RUNNING";
    let moved = |talk: &Talk| match look(&app, talk) {
        Some(Look::Running(turn)) => turn.moved_at,
        other => panic!("{other:?}"),
    };
    let still = made(1, json!({"status": running}));
    assert!(moved(&still).holds(|at| *at == time(EVENING + 61.0)));
    // The list was written later than the newest step: something moves.
    let later = made(
        2,
        json!({"status": running, "last_modified_time": iso(EVENING + 90.0)}),
    );
    assert!(moved(&later).holds(|at| *at == time(EVENING + 90.0)));
    // The app takes these up again by itself, or they were ended.
    let cut = made(3, json!({"status": running, "killed": 1}));
    assert!(moved(&cut).why_unknown().is_some());
    // It is counted from the app's start at the earliest.
    let beat = app.scene.at("heartbeat.json");
    let began = |at: f64| {
        let said = fs::read_to_string(&beat).unwrap();
        let mut said: serde_json::Value = serde_json::from_str(&said).unwrap();
        said["started_at"] = json!(at);
        fs::write(&beat, said.to_string()).unwrap();
    };
    began(EVENING + 65.0);
    assert!(moved(&still).holds(|at| *at == time(EVENING + 65.0)));
    // A turn from before that start is the app's own to take up.
    began(EVENING + 67.0);
    assert!(moved(&still).why_unknown().is_some());
    fs::remove_file(&beat).unwrap();
    assert!(moved(&still).why_unknown().is_some(), "the app is closed");
}

#[test]
fn a_failure_a_person_has_to_see_to_is_told_with_its_kind() {
    let app = App::new("person");
    let made = |number, code| {
        let talk = Talk::new(
            number,
            &[(EVENING, None), (EVENING + 60.0, Some(Error::Code(code)))],
        );
        app.write(&talk);
        match look(&app, &talk) {
            Some(Look::Failure(failure)) => {
                assert_eq!(failure.occurrence.anchor(), anchor(&talk.id, 3));
                assert!(failure.occurrence.stopped_at().why_unknown().is_none());
                let code = failure.code.map(|code| code.as_str().to_owned());
                (failure.category.as_str().to_owned(), code)
            }
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(made(1, 401), ("terminal_auth".into(), None));
    assert_eq!(made(2, 7), ("terminal_permission".into(), None));
    let (kind, code) = made(3, 418);
    assert_eq!(kind, "unknown");
    assert!(code.is_some_and(|code| code.contains("418")));
}

#[test]
fn a_stop_that_is_over_is_passed_over() {
    let app = App::new("over");
    let mut went_on = Talk::stopped(1);
    went_on.turn(EVENING + 60.0, "Again.", None);
    app.write(&went_on);
    assert_eq!(passed(look(&app, &went_on)), "newer_turn");
    let said = check(&app, &went_on);
    assert!(said.later.holds(|later| *later == Later::Other));
    assert!(
        said.current
            .holds(|event| *event == self::event(&went_on.id, 5))
    );
    assert!(said.still_stopped().holds(|yes| !yes));
    // Ours.
    let mut ours = Talk::stopped(2);
    ours.turn(EVENING + 60.0, &format!("Go on. {MARK}"), None);
    app.write(&ours);
    assert!(
        check(&app, &ours)
            .later
            .holds(|later| *later == Later::Ours)
    );
    // The app went on by itself.
    let mut native = Talk::stopped(3);
    native.push(15, EVENING + 60.0, "Here I am.", None);
    app.write(&native);
    assert!(
        check(&app, &native)
            .later
            .holds(|later| *later == Later::Native)
    );
    // Older than the look back.
    let old = Talk::new(4, &[(EVENING - 7200.0, Some(Error::Server(GEMINI)))]);
    app.write(&old);
    assert_eq!(passed(look(&app, &old)), "before_window");
    assert!(ready(&check(&app, &old)));
}

#[test]
fn a_stop_nobody_can_read_leaves_the_model_and_its_quota_unknown() {
    let app = App::new("model-unread");
    let limit = Some(Error::Limit(CLAUDE, EVENING + 3600.0));
    let talk = Talk::new(1, &[(EVENING - 600.0, None), (EVENING, limit)]);
    app.write(&talk);
    assert_eq!(app.desktop().model_now(&talk.id).as_deref(), Some(CLAUDE));
    assert!(
        check(&app, &talk)
            .pool
            .holds(|pool| pool.as_str() == "claude_gpt")
    );
    // Not the model that answered last: the message may have gone to another one.
    let last = talk.steps.last().unwrap().index as i64;
    let cut = "UPDATE steps SET step_payload = substr(step_payload, 1, 40) WHERE idx = ?";
    assert_eq!(app.steps(&talk.id).execute(cut, [last]).unwrap(), 1);
    assert_eq!(app.desktop().model_now(&talk.id), None);
    assert!(check(&app, &talk).pool.why_unknown().is_some());
}

#[test]
fn a_step_that_took_the_place_of_the_stop_ends_it() {
    // The person took the history back and wrote again: the new message has the very number of the old stop.
    let app = App::new("place");
    let mut talk = Talk::stopped(1);
    let request = talk.request(NOW);
    talk.steps.truncate(3);
    talk.push(14, EVENING + 60.0, "Another way.", None);
    app.write(&talk);
    let said = one(&app, &request).unwrap();
    assert!(said.current.holds(|event| *event == request.stop.event));
    assert!(said.later.holds(|later| *later == Later::Other), "{said:?}");
}

#[test]
fn states_nobody_knows_hold_the_stop_back() {
    let app = App::new("states");
    for (number, over, summary) in [
        (1, json!({"status": "CASCADE_RUN_STATUS_PONDERING"}), None),
        (2, json!({"status": null}), None),
        (3, json!({"killed": null}), None),
        (4, json!({"not_fully_idle": 1}), None),
        (5, json!({"killed": 1}), None),
        (6, json!({}), Some([Some(1), Some(1), Some(1), None])),
        (7, json!({}), Some([Some(1), None, Some(1), Some(2)])),
        (8, json!({"status": "CASCADE_RUN_STATUS_RUNNING"}), None),
    ] {
        let mut talk = Talk::stopped(number);
        talk.over = over;
        talk.summary = summary.unwrap_or(talk.summary);
        app.write(&talk);
        let seen = look(&app, &talk);
        assert!(
            matches!(seen, Some(Look::PassedOver(_) | Look::Unread(_))),
            "{number} {seen:?}"
        );
        let said = check(&app, &talk);
        assert!(!ready(&said), "{number} {said:?}");
        // Something that is known to run is told as such, and what is not known never as rest.
        let runs = said.running;
        assert_eq!(
            runs.holds(|runs| *runs),
            matches!(number, 4 | 6 | 7 | 8),
            "{number}"
        );
        assert!(!runs.holds(|runs| !runs), "{number}");
        assert_eq!(said.app_continues.holds(|goes| *goes), number == 5);
    }
}

#[test]
fn a_list_and_a_transcript_that_tell_two_things_hold_the_stop_back() {
    let app = App::new("projection");
    // The list lags: it does not know the newest message yet.
    let mut talk = Talk::stopped(1);
    talk.over = json!({"last_user_input_step_index": 0});
    app.write(&talk);
    assert_eq!(unread(look(&app, &talk)), "projection_stale");
    let said = check(&app, &talk);
    assert_eq!(
        said.later.why_unknown().unwrap().as_str(),
        "projection_stale"
    );
    // It is ahead: a message it knows of is in no other file.
    talk.over = json!({"last_user_input_step_index": 4});
    app.put_summary(&app.summaries(), &talk);
    assert!(!ready(&check(&app, &talk)));
    talk.over = json!({});
    app.put_summary(&app.summaries(), &talk);
    assert!(ready(&check(&app, &talk)));
}

#[test]
fn a_subagents_stop_is_told_with_its_kind() {
    let app = App::new("subagent");
    let mut talk = Talk::stopped(1);
    talk.over = json!({"parent_conversation_id": id(9).as_str(), "nesting_depth": 1});
    app.write(&talk);
    let seen = scan(&app.desktop());
    assert!(matches!(seen[0].look, Look::Failure(_)));
    assert!(seen[0].kind.holds(|kind| kind.as_str() == "subagents"));
    // Its parent works for it; the part never calls it idle.
    assert!(!ready(&check(&app, &talk)));
    // A parent that is too long to be read is still one.
    talk.over = json!({"parent_conversation_id": "x".repeat(70_000)});
    app.put_summary(&app.summaries(), &talk);
    assert!(
        scan(&app.desktop())[0]
            .kind
            .holds(|kind| kind.as_str() == "subagents")
    );
}

#[test]
fn the_owner_is_what_the_relay_shows() {
    let app = App::new("owner");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let relay = |desktop: &Desktop<'_>| {
        let instance = desktop.discover().unwrap().items.remove(0);
        let route = app_contract::ids::RouteId::lit("relay");
        desktop
            .probe(&instance, &route)
            .unwrap()
            .evidence
            .remove(0)
            .1
    };
    assert!(
        check(&app, &talk)
            .owner
            .holds(|owner| *owner == Ownership::Exact)
    );
    assert!(relay(&app.desktop()).holds(|there| *there));
    // A heartbeat that grew old: it may be a slow PC, or a relay that is gone.
    app.beat(NOW - 20.0);
    let said = check(&app, &talk).owner;
    assert!(!said.holds(|owner| *owner == Ownership::Exact), "{said:?}");
    assert!(!relay(&app.desktop()).holds(|there| *there));
    fs::remove_file(app.scene.at("heartbeat.json")).unwrap();
    assert!(
        check(&app, &talk)
            .owner
            .holds(|owner| *owner == Ownership::Closed)
    );
    // Listed by the desktop, and `agy`'s own.
    let mut cli = Talk::stopped(2);
    cli.over = json!({"source": "CORTEX_TRAJECTORY_SOURCE_CLI"});
    app.put_summary(&app.summaries(), &cli);
    let said = app
        .desktop()
        .beside_cli_engine()
        .check(&[cli.request(NOW)])
        .remove(0)
        .unwrap();
    assert!(said.owner.holds(|owner| *owner == Ownership::Elsewhere));
    assert!(look(&app, &cli).is_none());
}

#[test]
fn a_conversation_is_gone_only_where_none_of_its_files_is_left() {
    let app = App::new("gone");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let gone = |app: &App| {
        check(app, &talk)
            .owner
            .holds(|owner| *owner == Ownership::Gone)
    };
    let summaries = app.summaries();
    summaries
        .execute("DELETE FROM conversation_summaries", [])
        .unwrap();
    assert!(!gone(&app));
    fs::remove_file(app.transcript(&talk.id)).unwrap();
    assert!(!gone(&app));
    fs::remove_file(app.database(&talk.id)).unwrap();
    assert!(gone(&app));
    // Without the folder nothing can be said of what was in it.
    fs::remove_dir_all(app.home().join("conversations")).unwrap();
    assert!(!gone(&app));
}

#[test]
fn the_list_names_every_conversation() {
    let app = App::new("list");
    app.write(&Talk::stopped(1));
    let mut odd = Talk::stopped(2);
    odd.over = json!({"nesting_depth": "deep", "title": "a\u{7}b"});
    app.write(&odd);
    let mut killed = Talk::stopped(3);
    killed.over = json!({"killed": 1, "title": null});
    app.write(&killed);
    let mut elsewhere = Talk::stopped(4);
    elsewhere.over = json!({"title": "x".repeat(70_000)});
    app.put_summary(&app.summaries(), &elsewhere);
    let found = app.desktop().list(&scope()).unwrap();
    assert_eq!(found.coverage, Coverage::Whole);
    let of = |number: u32| {
        let mut all = found.items.iter();
        all.find(|one| *one.conversation.id() == id(number))
            .expect("listed")
    };
    assert_eq!(of(1).label.as_ref().unwrap().as_str(), "Sample");
    assert!(of(1).eligible.holds(|yes| *yes));
    assert!(of(2).kind.why_unknown().is_some());
    assert!(!of(2).eligible.holds(|yes| *yes));
    assert!(of(3).eligible.holds(|yes| !yes) && of(4).eligible.holds(|yes| !yes));
    assert!(of(3).label.is_none() && of(4).label.is_none());
    // The damaged row is told by name, and the others are read all the same.
    assert_eq!(unread(look(&app, &odd)), "damaged");
    assert!(matches!(
        look(&app, &Talk::stopped(1)),
        Some(Look::Failure(_))
    ));
}

#[test]
fn nothing_is_said_of_another_scope() {
    let app = App::new("scope");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let mut other = scope();
    other.surface = app_contract::ids::SurfaceId::lit("cli");
    let desktop = app.desktop();
    let away = Conversation::new(other.clone(), talk.id.clone()).unwrap();
    let request = CheckRequest {
        conversation: away,
        ..talk.request(NOW)
    };
    let fault = one(&app, &request).unwrap_err();
    assert_eq!(
        (fault.kind, fault.reason.as_str()),
        (FaultKind::Unavailable, "no_app")
    );
    assert!(desktop.scan(&other, time(0.0)).is_err() && desktop.list(&other).is_err());
}

#[test]
fn a_history_is_whole_only_where_the_files_agree() {
    let app = App::new("history");
    let mut talk = Talk::stopped(1);
    app.write(&talk);
    let nothing = history(&app, &talk).unwrap();
    assert!(nothing.messages.items.is_empty());
    assert_eq!(nothing.messages.coverage, Coverage::Whole);
    // A message the database has and the transcript does not show yet.
    let stop = talk.request(NOW);
    let before = talk.steps.len();
    talk.turn(EVENING + 60.0, &format!("Go on. {MARK}"), None);
    let new = talk.steps[before..].to_vec();
    app.put_steps(&app.steps(&talk.id), &new);
    let behind = history(&app, &talk).unwrap();
    assert_eq!(
        behind.messages.coverage,
        Coverage::Partial(app_contract::error::Reason::new("transcript_behind"))
    );
    let said = one(&app, &stop).unwrap();
    assert_eq!(
        said.later.why_unknown().unwrap().as_str(),
        "transcript_behind"
    );
    // Then it is there, with its marker.
    app.put_lines(&talk, &new);
    app.put_summary(&app.summaries(), &talk);
    let told = history(&app, &talk).unwrap();
    assert_eq!(told.messages.coverage, Coverage::Whole);
    let message = &told.messages.items[0];
    assert_eq!(message.markers[0].as_str(), MARK);
    assert!(
        message
            .position
            .holds(|place| place.index == Sequence::new(4).unwrap())
    );
    assert!(message.origin.holds(|origin| *origin == Origin::User));
}

#[test]
fn the_end_of_our_turn_is_told() {
    let app = App::new("outcome");
    let outcome = |talk: &Talk| {
        let turn = TurnId::read(P, event(&talk.id, talk.steps[4].index).as_str());
        let request = HistoryRequest {
            proof: None,
            conversation: talk.conversation(),
            after: anchor(&talk.id, talk.steps[3].index),
            outcome_of: turn,
        };
        app.desktop().history(&request).unwrap().outcome
    };
    let ours = format!("Go on. {MARK}");
    let mut done = Talk::stopped(1);
    done.turn(EVENING + 60.0, &ours, None);
    app.write(&done);
    let end = outcome(&done);
    assert!(
        end.holds(|end| end.outcome == TurnOutcome::Completed && end.progress.holds(|yes| *yes))
    );
    let stop = anchor(&done.id, 3);
    assert!(end.holds(|end| {
        end.position
            .holds(|place| place.index.get() > stop.index.get())
    }));
    // It stopped at the limit once more. Only the database says so.
    let mut again = Talk::stopped(2);
    again.turn(
        EVENING + 60.0,
        &ours,
        Some(Error::Limit(GEMINI, EVENING + 7200.0)),
    );
    app.write(&again);
    let end = outcome(&again);
    assert!(end.holds(|e| e.outcome == TurnOutcome::Failed && e.progress.holds(|y| !y)));
    let mut runs = Talk::stopped(3);
    runs.push(14, EVENING + 60.0, &ours, None);
    app.write(&runs);
    assert!(outcome(&runs).holds(|end| end.outcome == TurnOutcome::Running));
    // A turn of the person's is judged too (needed for `/compact` and foreign turns).
    let mut theirs = Talk::stopped(4);
    theirs.turn(EVENING + 60.0, "Go on.", None);
    app.write(&theirs);
    let end = outcome(&theirs);
    assert!(end.holds(|e| e.outcome == TurnOutcome::Completed && e.progress.holds(|y| *y)));
}

#[test]
fn the_relay_is_told_whether_the_conversation_rests() {
    let app = App::new("standing");
    let mut talk = Talk::stopped(1);
    app.write(&talk);
    let ask = |conversation: &str| {
        app.desktop().standing(&Asked {
            model: None,
            conversation: conversation.to_owned(),
            text: String::new(),
            created_at: NOW,
            record_claim: None,
        })
    };
    let said = ask(talk.id.as_str());
    let lower = app.home().display().to_string().to_lowercase();
    assert_eq!(said.home_key, Some(home_key(HomeKind::Relay, &lower)));
    assert_eq!(said.idle, Some(true));
    assert_eq!(ask(id(2).as_str()).idle, Some(false));
    assert_eq!(ask("no ID").idle, None);
    talk.over = json!({"status": "CASCADE_RUN_STATUS_RUNNING"});
    app.put_summary(&app.summaries(), &talk);
    assert_eq!(ask(talk.id.as_str()).idle, Some(false));
    let open = app.summaries();
    open.execute_batch("ALTER TABLE conversation_summaries DROP COLUMN killed")
        .unwrap();
    assert_eq!(ask(talk.id.as_str()).idle, None);
}
