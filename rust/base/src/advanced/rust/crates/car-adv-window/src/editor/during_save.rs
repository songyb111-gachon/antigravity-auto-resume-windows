use super::*;
use crate::tests::map;
use car_surface::wire::Reply;

fn open(edit: Option<&Map>) -> (Editor, Catalog) {
    let c = Catalog {
        list: map(r#"{"done":true,"generation":1}"#),
        ..Default::default()
    };
    let ed = Editor::open(
        &c,
        &c.list,
        vec![("t".into(), "A".into()), ("u".into(), "B".into())],
        edit,
        &mut vec![],
    )
    .unwrap();
    ed.draft.borrow_mut().words = "A".into();
    (ed, c)
}
fn submit(ed: &mut Editor, c: &Catalog) -> Map {
    let mut out = vec![];
    ed.save(c, &Data::default(), &mut out);
    let [Effect::Call(_, call, _)] = out.as_slice() else {
        panic!()
    };
    assert!(ed.draft.borrow().saving);
    map(&call.argument)
}
fn answer(ed: &mut Editor, c: &Catalog, k: Key, done: bool) {
    let raw = if done {
        r#"{"done":true,"prompt":5,"prompts":[{"prompt_id":5,"thread_id":"t","state":"waiting","words":"A","sent_count":0}]}"#
    } else {
        r#"{"done":false}"#
    };
    let m = Message::Reply(k, Ok(Reply::Ok(fields([("result", map(raw).into())]))));
    assert!(matches!(
        ed.receive(m, c, None, &Data::default(), &mut vec![]),
        Finish::Open
    ));
    assert!(!ed.draft.borrow().saving);
}
#[path = "saved_draft.rs"]
mod saved_draft;

#[test]
fn unchanged_closes_and_refusal_keeps_later_text() {
    for done in [true, false] {
        let (mut ed, c) = open(None);
        submit(&mut ed, &c);
        if !done {
            ed.draft.borrow_mut().words = "B".into();
        }
        answer(&mut ed, &c, SAVE[1], done);
        assert_eq!(ed.settled, Some(done));
        assert_eq!(ed.settle(false), Some(done));
        assert_eq!(ed.saved.is_some(), done);
        if !done {
            assert_eq!(ed.draft.borrow().words, "B");
            assert_eq!(submit(&mut ed, &c)["words"], Value::from("B"));
        }
    }
}
#[test]
fn saved_a_keeps_b_and_saves_again() {
    for existing in [false, true] {
        let old =
            map(r#"{"prompt_id":5,"thread_id":"t","state":"waiting","words":"B","sent_count":0}"#);
        let (mut ed, c) = open(existing.then_some(&old));
        assert_eq!(submit(&mut ed, &c)["words"], Value::from("A"));
        ed.draft.borrow_mut().words = "B".into();
        answer(&mut ed, &c, if existing { SAVE[0] } else { SAVE[1] }, true);
        assert_eq!(ed.settled, Some(false));
        assert!(ed.dirty());
        assert_eq!(ed.draft.borrow().words, "B");
        ed.draft.borrow_mut().words = "A".into();
        assert!(!ed.dirty());
        ed.draft.borrow_mut().words = "B".into();
        let next = submit(&mut ed, &c);
        assert_eq!(next["words"], Value::from("B"));
        assert_eq!(next["prompt"], Value::from(5));
        assert_eq!(
            object(&next, "revision").unwrap()["words"],
            Value::from("A")
        );
    }
}
#[test]
fn each_edit_counts_including_picture_order() {
    for field in 0..9 {
        let (mut ed, c) = open(None);
        let pic = |id: &str| Image::kept(&fields([("id", id.into())])).unwrap();
        ed.draft.borrow_mut().images = vec![pic("one"), pic("two")];
        let first = submit(&mut ed, &c);
        {
            let mut b = ed.draft.borrow_mut();
            match field {
                0 => b.thread = "u".into(),
                1 => b.trigger = "day".into(),
                2 => b.hour += 1,
                3 => b.times += 1,
                4 => b.depends = !b.depends,
                5 => b.queue = !b.queue,
                6 => b.images.swap(0, 1),
                7 => b.images[0] = pic("three"),
                _ => b.images.clear(),
            }
        }
        answer(&mut ed, &c, SAVE[1], true);
        assert_eq!(ed.settled, Some(false), "{field}");
        assert!(ed.dirty(), "{field}");
        if field == 0 {
            let next = submit(&mut ed, &c);
            assert_eq!(next["thread_id"], Value::from("u"));
            assert_ne!(first["request_id"], next["request_id"]);
        }
    }
}

#[test]
fn composition_or_queued_input_prevents_acceptance() {
    for composing in [false, true] {
        let (mut ed, c) = open(None);
        submit(&mut ed, &c);
        answer(&mut ed, &c, SAVE[1], true);
        if !composing {
            ed.draft.borrow_mut().words = "B".into();
        }
        assert_eq!(ed.settle(composing), Some(false));
        assert_eq!(ed.settle(false), None);
    }
}

#[test]
fn both_pages_wait_for_writes_even_when_reverted() {
    use car_window::page::Page;
    let pages: [&dyn Page; 2] = [
        &crate::schedule::Bar::new(true),
        &crate::page::Features::default(),
    ];
    for page in pages {
        assert!(!page.dirty());
        for tag in SAVE {
            assert!(page.draft_write(tag));
        }
        assert!(!page.draft_write(FIND));
    }
}
