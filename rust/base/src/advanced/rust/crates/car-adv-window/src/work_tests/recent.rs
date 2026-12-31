use super::*;

#[test]
fn schedule_uses_only_default_home_names() {
    let d = data(
        r#"{"ok":true,"status":{},"pending":[
        {"interruption_id":"1","thread_id":"a","home":"Extra","name":"Blue"},
        {"interruption_id":"2","thread_id":"b","home":"Extra","name":"Other"}],
        "history":[{"interruption_id":"3","thread_id":"a","home":null,"name":"Local"}],"week":{}}"#,
    );
    let mut s = ready();
    s.snapshot(d.snapshot.as_ref());
    assert_eq!(s.schedule_choices(), [("a".into(), "Local".into())]);
    let saved =
        map(r#"{"state":"waiting","prompt_id":7,"thread_id":"b","words":"saved","sent_count":0}"#);
    let draft =
        crate::editor::Draft::new(&s.c, &s.prompts, s.schedule_choices(), Some(&saved)).unwrap();
    assert_eq!(draft.thread, "b");
    assert_eq!(draft.names.last().unwrap(), &("b".into(), "b".into()));
    let (_, args) = draft.command(1800000000., Value::from(7)).unwrap();
    assert_eq!(args["prompt"], Value::from(7));
    assert_eq!(args["revision"], Value::Object(saved));
    assert!(!args.contains_key("thread_id"));

    s.recent.push(("c".into(), "Recent".into()));
    assert_eq!(
        s.schedule_choices(),
        [("c".into(), "Recent".into()), ("a".into(), "Local".into())]
    );
}

#[test]
fn schedule_card_also_reads_recent_once_and_caps_the_picker() {
    let mut f = feature("prompt_queue", "advanced-prompts", "{}");
    let shared = crate::lists::Shared::default();
    f.shared = Some(shared.clone());
    let d = Data::default();
    for visit in [true, false] {
        if visit {
            send(&mut f, &d, Message::Shown);
        } else {
            f.refresh(&mut vec![]);
        }
        let list = f.c.list.clone();
        send(
            &mut f,
            &d,
            Message::Reply(
                "advanced-list",
                Ok(Reply::Ok(fields([("result", list.into())]))),
            ),
        );
        send(
            &mut f,
            &d,
            ok(
                "advanced-statement",
                r#"{"done":true,"capability":"prompt_queue"}"#,
            ),
        );
        send(&mut f, &d, ok("advanced-watch-log", "{}"));
        let reads = calls(send(&mut f, &d, ok("advanced-prompts", r#"{"done":true}"#)));
        if visit {
            assert_eq!(reads, [("advanced-conversations".into(), "{}".into())]);
            send(
                &mut f,
                &d,
                ok(
                    "advanced-conversations",
                    r#"{"done":true,"conversations":[{"thread_id":"a","name":"A"}]}"#,
                ),
            );
            assert_eq!(
                shared.borrow().schedule_choices(),
                [("a".into(), "A".into())]
            );
        } else {
            assert!(reads.is_empty());
        }
    }
    let mut s = shared.borrow_mut();
    s.recent = (0..200).map(|i| (i.to_string(), i.to_string())).collect();
    s.names.push(("older".into(), "Older".into()));
    assert_eq!(s.schedule_choices(), s.recent);
}

#[test]
fn schedule_reads_recent_conversations_once_per_visit() {
    let mut bar = crate::schedule::Bar::new(true);
    bar.shared.replace(ready());
    let mut d = Data::default();
    let read = || [("advanced-conversations".to_string(), "{}".to_string())];
    assert_eq!(calls(send(&mut bar, &d, Message::Shown)), read());
    let reply = r#"{"done":true,"conversations":[{"thread_id":"new","name":"New"},{"thread_id":"old","name":"Old"}]}"#;
    send(&mut bar, &d, ok("advanced-conversations", reply));
    d.snapshot_revision += 1;
    assert!(calls(send(&mut bar, &d, Message::Tick)).is_empty());
    send(&mut bar, &d, Message::Press("schedule.add"));
    let draft = bar.shared.borrow().composing.borrow().upgrade().unwrap();
    assert_eq!(
        draft.borrow().names,
        [("new".into(), "New".into()), ("old".into(), "Old".into())]
    );
    assert!(
        bar.shared.borrow().names.is_empty(),
        "other pickers stay unchanged"
    );
    assert_eq!(calls(send(&mut bar, &d, Message::Shown)), read());
    send(
        &mut bar,
        &d,
        ok(
            "advanced-conversations",
            r#"{"done":true,"conversations":[]}"#,
        ),
    );
    assert!(bar.shared.borrow().recent.is_empty());
}

#[test]
fn conversations_of_one_name_and_one_minute_are_told_apart() {
    let ids = [
        "019abcde-0001-7000-8000-000000000001",
        "019abcde-0002-7000-8000-000000000002",
        "019abcff-0002-7000-8000-000000000003",
    ];
    let mut s = crate::lists::State {
        recent: ids.map(|id| (id.into(), "Review".into())).to_vec(),
        ..Default::default()
    };
    let labels = |names: Vec<(String, String)>| -> Vec<String> {
        names.into_iter().map(|(_, label)| label).collect()
    };
    assert_eq!(
        labels(s.schedule_choices()),
        [
            "Review (019abcde-0001)",
            "Review (019abcde-0002)",
            "Review (019abcff)"
        ]
    );
    s.recent.remove(0);
    assert_eq!(
        labels(s.schedule_choices()),
        ["Review (019abcde)", "Review (019abcff)"],
        "eight characters where they are enough, as before"
    );
    let mut names = vec![(ids[0].to_owned(), "Review".to_owned())];
    for id in &ids[1..] {
        crate::lists::add_conversation(&mut names, ((*id).into(), "Review".into()));
    }
    assert_eq!(
        labels(names),
        ["Review", "Review (019abcde-0002)", "Review (019abcff)"]
    );
    let found: Map = fields([
        ("done", true.into()),
        (
            "conversations",
            car_machine::json::Value::Array(
                ids[..2]
                    .iter()
                    .map(|id| {
                        fields([("thread_id", (*id).into()), ("name", "Review".into())]).into()
                    })
                    .collect(),
            ),
        ),
    ]);
    let sheet = crate::find::Sheet::find(&Default::default(), &found);
    assert_eq!(sheet.rows[0].cells[0], "Review (019abcde-0001)");
    assert_eq!(sheet.rows[1].cells[0], "Review (019abcde-0002)");
}

#[test]
fn literal_labels_cannot_mask_a_destination() {
    let found = map(r#"{"done":true,"conversations":[
        {"thread_id":"abc","name":"Review"},
        {"thread_id":"xyz","name":"Review"},
        {"thread_id":"lit","name":"Review (abc)"}]}"#);
    let mut s = crate::lists::State::default();
    s.adopt("advanced-conversations", &found, &Data::default());
    let sheet = crate::find::Sheet::find(&Default::default(), &found);
    let mut added = s.recent[1..].to_vec();
    crate::lists::add_conversation(&mut added, s.recent[0].clone());
    for list in [s.schedule_choices(), added] {
        assert_eq!(
            list.iter()
                .map(|p| &p.1)
                .collect::<std::collections::HashSet<_>>()
                .len(),
            3
        );
    }
    assert_ne!(sheet.rows[0].cells, sheet.rows[2].cells);
}

#[test]
fn scheduled_draft_holds_install_only_while_changed() {
    let mut bar = crate::schedule::Bar::new(true);
    bar.shared.replace(ready());
    send(&mut bar, &Data::default(), Message::Press("schedule.add"));
    let draft = bar.shared.borrow().composing.borrow().upgrade().unwrap();
    assert!(!bar.dirty());
    draft.borrow_mut().words = "edited".into();
    assert!(bar.dirty());
    assert_eq!(bar.draft_tab().unwrap().1, "Pending");
    draft.borrow_mut().words.clear();
    assert!(!bar.dirty());
    draft.borrow_mut().queue = true;
    assert!(bar.dirty());
}

#[test]
fn scheduled_draft_on_feature_page_holds_install() {
    let mut f = feature("prompt_queue", "advanced-prompts", r#"{"done":true}"#);
    send(&mut f, &Data::default(), Message::Press("queue.add"));
    let draft = f.editor.as_ref().unwrap().draft.clone();
    assert!(!f.dirty());
    draft.borrow_mut().words = "edited".into();
    assert!(f.dirty());
    assert_eq!(f.draft_tab().unwrap().1, f.c.w("nav"));
}
