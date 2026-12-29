mod app;
mod world;
use app::*;
use app_antigravity::turns::End;

#[test]
fn a_recoverable_error_waits_even_before_the_store_knows_it() {
    let app = App::new("task-turn");
    let talk = Talk::stopped(1);
    let desktop = app.desktop();
    let conversation = talk.conversation();
    assert!(desktop.turns(&conversation).is_err());
    app.write(&talk);
    assert_eq!(
        desktop
            .turns(&conversation)
            .unwrap()
            .latest()
            .unwrap()
            .status,
        End::Unknown
    );
    app.append(&talk.id, b"{\"step_index\":3,\"type\":\"ERROR_MESSAGE\"}\n");
    let turns = desktop.turns(&conversation).unwrap();
    let user = turns.latest().unwrap();
    assert_eq!(user.ordinal, 2);
    assert_eq!(user.status, End::Failed);
    let stop = turns.latest_taken_up().unwrap();
    assert_eq!(stop.ordinal, 3);
    assert!(
        turns
            .error_turns(&user.turn_id)
            .unwrap()
            .contains(&stop.turn_id)
    );
    assert!(turns.pending_failure(&user.turn_id));
    assert_eq!(turns.end_of(&user.turn_id, &[]), End::Running);
    assert!(!desktop.at_capacity(&conversation, 3).unwrap());
}
