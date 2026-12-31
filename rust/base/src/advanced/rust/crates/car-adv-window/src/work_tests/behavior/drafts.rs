use super::*;

#[test]
fn a_chat_reply_keeps_the_next_draft() {
    let mut p = chat();
    let d = Data::default();
    send(&mut p, &d, Message::Press("chat.send"));
    send(
        &mut p,
        &d,
        Message::Answered("chat.confirm", ResultOf::Dialog(Outcome::Accept, None)),
    );
    p.warm
        .fields
        .edits
        .get_mut("chat.words")
        .unwrap()
        .load("next");
    send(
        &mut p,
        &d,
        ok(
            "advanced-chat-send",
            r#"{"done":true,"words_limit":200,"messages":[]}"#,
        ),
    );
    assert_eq!(p.warm.fields.value("chat.words"), "next");
}

#[test]
fn an_accepted_chat_with_no_view_is_read_again_without_resending() {
    let mut p = chat();
    let mut d = Data::default();
    d.page = "chat".into();
    p.pending = Some(crate::chat::SEND);
    let before = p.view.clone();
    let answer = ok(
        "advanced-chat-send",
        r#"{"done":true,"refusal":"state_unavailable"}"#,
    );
    let mut asked = calls(send(&mut p, &d, answer));
    assert_eq!(p.view, before);
    d.now += 3.;
    asked.extend(calls(send(&mut p, &d, Message::Tick)));
    assert_eq!(
        asked
            .iter()
            .filter(|(k, _)| k == "advanced-chat-read")
            .count(),
        1
    );
    assert!(!asked.iter().any(|(k, _)| k == "advanced-chat-send"));
}

#[test]
fn hidden_chat_polls_only_until_the_sending_notice_ends() {
    use car_window::page::Page;
    let mut p = chat();
    let mut d = Data::default();
    d.page = "pending".into();
    p.update_saying();
    p.hidden();
    assert!(p.working());
    d.now += 3.;
    assert!(
        calls(send(&mut p, &d, Message::Tick))
            .iter()
            .any(|(k, _)| k == "advanced-chat-read")
    );
    send(
        &mut p,
        &d,
        ok(
            "advanced-chat-read",
            r#"{"done":true,"words_limit":200,"messages":[]}"#,
        ),
    );
    assert!(!p.working());
    assert!(p.shared.borrow().saying.is_none());
}

/// A conversation that cannot be read is asked for again while the page is shown, and by nobody once it is left.
#[test]
fn a_hidden_chat_that_cannot_be_read_asks_no_more() {
    use car_window::page::Page;
    let mut p = chat();
    let mut d = Data::default();
    d.page = "chat".into();
    p.view = None;
    p.reading = p.thread.clone();
    let unread = || {
        ok(
            "advanced-chat-read",
            r#"{"done":false,"refusal":"state_unavailable"}"#,
        )
    };
    send(&mut p, &d, unread());
    d.now += 3.;
    let reads = |found: Vec<(String, String)>| {
        found
            .iter()
            .filter(|(k, _)| k == "advanced-chat-read")
            .count()
    };
    assert_eq!(reads(calls(send(&mut p, &d, Message::Tick))), 1);
    send(&mut p, &d, unread());
    d.page = "pending".into();
    p.hidden();
    assert!(!p.working());
    d.now += 3.;
    assert_eq!(reads(calls(send(&mut p, &d, Message::Tick))), 0);
}

#[test]
fn credit_success_leaves_the_message_draft_alone() {
    let mut f = feature("reset_credit", "advanced-resets", "{}");
    let e = f
        .fields
        .field("message.words", "", car_ui::edit::Kind::Multi, 200, "next");
    f.fields.edits.insert("message.words", e);
    f.act(
        "advanced-reset-add",
        fields([("kind", "credit".into())]),
        &mut vec![],
    );
    send(
        &mut f,
        &Data::default(),
        ok("advanced-reset-add", r#"{"done":true}"#),
    );
    assert_eq!(f.fields.value("message.words"), "next");
}

#[test]
fn first_task_confirmation_gives_five_minutes() {
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"running":[{"thread_id":"x","turn_id":"first"}]}"#,
    );
    draw(&mut f, &Data::default());
    send(&mut f, &Data::default(), Message::Press("task.pick.0"));
    let sent = confirm(&mut f, "tasks.arm");
    assert!(sent[0].1.contains(r#""grace_minutes":5"#));
}

#[test]
fn a_different_turn_in_the_same_conversation_needs_a_new_pick() {
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"running":[{"thread_id":"x","turn_id":"first"}]}"#,
    );
    draw(&mut f, &Data::default());
    send(&mut f, &Data::default(), Message::Press("task.pick.0"));
    f.c.cards.insert(
        "advanced-power-tasks",
        map(r#"{"running":[{"thread_id":"x","turn_id":"next"}]}"#),
    );
    assert!(send(&mut f, &Data::default(), Message::Press("tasks.arm")).is_empty());
}
