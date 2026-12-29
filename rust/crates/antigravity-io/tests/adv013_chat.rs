mod app;
mod world;
use app::*;
use app_antigravity::chat::{MOST, TAIL};

#[test]
fn retry_only_without_a_start_and_never_past_the_ceiling() {
    let app = App::new("chat-tail");
    let talk = Talk::stopped(1);
    app.write(&talk);
    let desktop = app.desktop();
    let c = talk.conversation();
    let get = || desktop.chat_view(&c).unwrap().turns.len();
    assert_eq!(get(), 2);
    app.append(&talk.id, &vec![b' '; TAIL as usize]);
    assert_eq!(get(), 2);
    app.append(&talk.id, &vec![b' '; (MOST - TAIL) as usize]);
    assert_eq!(get(), 0);
    app.append(&talk.id, b"\n{\"type\":\"USER_INPUT\"}\n");
    assert_eq!(get(), 1);
}

#[test]
fn a_missing_summary_or_killed_conversation_is_unreadable() {
    let app = App::new("chat-hidden");
    let mut talk = Talk::stopped(1);
    talk.over = serde_json::json!({"killed":1});
    let desktop = app.desktop();
    let c = talk.conversation();
    assert!(desktop.chat_view(&c).is_err());
    app.write(&talk);
    assert!(desktop.chat_view(&c).is_err());
}
