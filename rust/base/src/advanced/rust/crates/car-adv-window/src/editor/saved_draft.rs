use super::*;

#[test]
fn saved_destination_ignores_find_and_refuses_a_mismatched_edit() {
    for case in 0..3 {
        let (mut ed, mut c) = open(None);
        c.words = crate::tests::english();
        submit(&mut ed, &c);
        ed.draft.borrow_mut().words = "B".into();
        answer(&mut ed, &c, SAVE[1], true);
        let mut out = vec![];
        let data = Data::default();
        match case {
            0 => {
                ed.draft.borrow_mut().next = Some(Step::Find);
                ed.called(&c, &data, &mut out);
            }
            1 => {
                ed.finding = true;
                ed.receive(
                    Message::Reply(FIND, Ok(Reply::Ok(Map::new()))),
                    &c,
                    None,
                    &data,
                    &mut out,
                );
                assert!(!ed.finding);
            }
            _ => {
                ed.draft.borrow_mut().thread = "u".into();
                ed.save(&c, &data, &mut out);
                assert!(!ed.draft.borrow().error.is_empty());
            }
        }
        assert!(out.is_empty(), "{case}");
    }
}

#[test]
fn committed_id_survives_missing_row_and_failed_reread() {
    let (mut ed, c) = open(None);
    let data = Data::default();
    let mut out = vec![];
    let reply =
        |tag, raw| Message::Reply(tag, Ok(Reply::Ok(fields([("result", map(raw).into())]))));
    submit(&mut ed, &c);
    ed.draft.borrow_mut().words = "B".into();
    ed.receive(
        reply(
            SAVE[1],
            r#"{"done":true,"prompt":5,"refusal":"state_unavailable"}"#,
        ),
        &c,
        None,
        &data,
        &mut out,
    );
    assert_eq!(ed.draft.borrow().id, Some(5));
    assert!(ed.draft.borrow().request.is_none());
    for raw in [
        r#"{"done":false}"#,
        r#"{"done":true,"prompts":[{"prompt_id":5,"thread_id":"u","sent_count":0}]}"#,
        r#"{"done":true,"prompts":[{"prompt_id":5,"thread_id":"t","state":"waiting","words":"A","sent_count":0}]}"#,
    ] {
        assert!(ed.draft.borrow().command(0., 1.into()).is_none());
        ed.save(&c, &data, &mut out);
        ed.save(&c, &data, &mut out);
        let [Effect::Call(tag, call, _)] = out.as_slice() else {
            panic!()
        };
        assert_eq!(call.command, "advanced-prompts");
        let m = reply(*tag, raw);
        out.clear();
        ed.receive(m, &c, None, &data, &mut out);
        assert!(out.is_empty());
    }
    let next = submit(&mut ed, &c);
    assert_eq!(next["prompt"], 5.into());
    assert_eq!(next["words"], "B".into());
    assert!(!next.contains_key("request_id"));
    assert_eq!(object(&next, "revision").unwrap()["words"], "A".into());
}

#[test]
fn missing_row_never_renews_the_token_even_if_the_destination_changed() {
    for switch_thread in [false, true] {
        let (mut ed, c) = open(None);
        submit(&mut ed, &c);
        if switch_thread {
            ed.draft.borrow_mut().thread = "u".into();
        } else {
            ed.draft.borrow_mut().trigger = "steer".into();
        }
        let result = map(r#"{"done":true,"prompt":5}"#);
        let m = Message::Reply(SAVE[1], Ok(Reply::Ok(fields([("result", result.into())]))));
        ed.receive(m, &c, None, &Data::default(), &mut vec![]);
        let draft = ed.draft.borrow();
        assert_eq!(draft.id, Some(5));
        assert!(draft.request.is_none());
        assert!(draft.command(0., 1.into()).is_none());
    }
}

#[test]
fn lost_answer_reuses_the_add_token() {
    let (mut ed, c) = open(None);
    let first = submit(&mut ed, &c);
    ed.receive(
        Message::Reply(SAVE[1], Ok(Reply::Ok(Map::new()))),
        &c,
        None,
        &Data::default(),
        &mut vec![],
    );
    assert_eq!(first, submit(&mut ed, &c));
}

#[test]
fn a_reread_adopts_only_what_was_saved_here() {
    let changes = [
        ("", Value::Null),
        ("words", "C".into()),
        ("trigger", "recurring".into()),
        ("at", 9.into()),
        ("every", "day".into()),
        ("occurrences", 2.into()),
        ("while_running", "queue".into()),
        ("depends", true.into()),
        (
            "images",
            Value::Array(vec![fields([("id", "other".into())]).into()]),
        ),
    ];
    for (field, value) in changes {
        let (mut ed, mut c) = open(None);
        c.words = crate::tests::english();
        {
            let mut b = ed.draft.borrow_mut();
            b.trigger = "at_time".into();
            b.hour = 11;
            b.images = vec![Image::kept(&fields([("id", "own".into())])).unwrap()];
        }
        let sent = submit(&mut ed, &c);
        ed.draft.borrow_mut().words = "B".into();
        let (data, mut out) = (Data::default(), vec![]);
        let mut tell = |ed: &mut Editor, tag, r: Map| {
            let m = Message::Reply(tag, Ok(Reply::Ok(fields([("result", r.into())]))));
            ed.receive(m, &c, None, &data, &mut out);
        };
        let saved = fields([("done", true.into()), ("prompt", 5.into())]);
        tell(&mut ed, SAVE[1], saved);
        let mut row = sent.clone();
        for (k, v) in [
            ("prompt_id", 5.into()),
            ("sent_count", 0.into()),
            ("every", Value::Null),
            ("occurrences", 1.into()),
            ("at", Value::Float(number(&sent, "at"))),
        ] {
            row.insert(k.into(), v);
        }
        if !field.is_empty() {
            row.insert(field.into(), value);
        }
        row.insert("due_at".into(), row["at"].clone());
        let rows = Value::Array(vec![row.into()]);
        tell(
            &mut ed,
            REFRESH,
            fields([("done", true.into()), ("prompts", rows)]),
        );
        let b = ed.draft.borrow();
        assert_eq!(b.words, "B", "{field}");
        let next = b.command(0., 1.into());
        if field.is_empty() {
            assert_eq!(b.error, "");
            let next = next.unwrap().1;
            assert_eq!(number(&next, "at"), number(&sent, "at"));
        } else {
            assert_eq!(b.error, c.w("refused.choice"), "{field}");
            assert!(next.is_none(), "{field}");
        }
    }
}
