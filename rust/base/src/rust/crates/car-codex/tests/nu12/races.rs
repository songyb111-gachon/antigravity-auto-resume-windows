use super::*;
#[path = "direction.rs"]
mod direction;

const NEW: &str = "90000000-0000-7000-8000-000000000003";
const OLD: &str = "90000000-0000-7000-8000-000000000004";

fn turns(ids: &[&str], more: bool) -> Value {
    direction::listed(ids, more, false)
}
fn items(id: &str) -> Value {
    loads(&format!(r#"{{"data":[{{"id":"item-{id}","type":"userMessage","clientId":null,"content":[{{"type":"text","text":"{MARK}"}}]}}],"nextCursor":null}}"#)).unwrap()
}
fn anchored() -> Scope {
    Scope {
        after: Some(After {
            turn_id: OTHER.into(),
            ordinal: 77,
        }),
        ..scope()
    }
}
fn read(
    scope: &Scope,
    mut reply: impl FnMut(bool, &car_machine::json::Map) -> Value,
) -> Result<Connection> {
    ask::read(kind("history").unwrap(), scope, |method, args| {
        let p = args.into_object().unwrap();
        Ok(reply(
            p.contains_key("cursor") && method == "thread/turns/list",
            &p,
        ))
    })
}
#[test]
fn newest_does_not_ask_old_items() {
    let db = read(
        &Scope {
            newest: Some(1),
            ..scope()
        },
        |_, p| {
            if let Some(id) = p.get("turnId") {
                assert!(pyval::is(id, NEW));
                items(NEW)
            } else if pyval::is(&p["sortDirection"], "asc") {
                turns(&[OLD], true)
            } else if p["limit"] == Value::from(1) {
                turns(&[NEW], true)
            } else {
                turns(&[NEW, OLD], false)
            }
        },
    )
    .unwrap();
    assert!(require(&db, Need::StoredOrdinals).is_err());
}
#[test]
fn anchor_on_next_page_includes_its_own_items_and_no_older_turns() {
    let mut asked = vec![];
    let db = read(&anchored(), |next, p| {
        if let Some(id) = p.get("turnId") {
            let id = pyval::text(id).unwrap();
            asked.push(id.to_string());
            items(id)
        } else if pyval::is(&p["sortDirection"], "asc") {
            turns(&[OLD], true)
        } else if next {
            turns(&[OTHER, OLD], false)
        } else {
            turns(&[NEW], true)
        }
    })
    .unwrap();
    assert_eq!(asked, [OTHER, NEW]);
    assert_eq!(
        db.query_row(
            "SELECT count(*) FROM thread_items WHERE turn_id=? AND instr(item_json,?)>0",
            [OTHER, MARK],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
}
#[test]
fn anchor_stops_even_when_many_more_pages_follow() {
    read(&anchored(), |next, p| {
        assert!(!next);
        if p.contains_key("turnId") {
            items(OTHER)
        } else if pyval::is(&p["sortDirection"], "asc") {
            turns(&[OLD], true)
        } else {
            turns(&[OTHER], true)
        }
    })
    .unwrap();
}
#[test]
fn item_pages_are_eight() {
    read(&anchored(), |_, p| {
        if p.contains_key("turnId") {
            assert_eq!(p["limit"], Value::from(8));
            items(OTHER)
        } else {
            turns(&[OTHER], false)
        }
    })
    .unwrap();
}
fn moving(add_between_pages: bool, offset: bool) {
    let mut added = false;
    let result = read(&anchored(), |next, p| {
        if let Some(id) = p.get("turnId") {
            added = true;
            items(pyval::text(id).unwrap())
        } else if pyval::is(&p["sortDirection"], "asc") {
            turns(&[OTHER], true)
        } else if next {
            added = add_between_pages;
            if offset {
                turns(&[NEW, OTHER], false)
            } else {
                turns(&[OTHER], false)
            }
        } else if added {
            turns(&[THREAD], true)
        } else {
            turns(&[NEW], true)
        }
    });
    assert!(result.is_err());
}
#[test]
fn insertion_between_pages_with_stable_cursor() {
    moving(true, false)
}
#[test]
fn insertion_between_pages_with_offset_cursor() {
    moving(true, true)
}
#[test]
fn insertion_between_turns_and_their_items() {
    moving(false, false)
}
#[test]
fn two_insertions_during_one_read_cannot_hide_a_new_turn() {
    let mut head = NEW;
    let got = read(&anchored(), |next, p| {
        if let Some(id) = p.get("turnId") {
            head = THREAD;
            items(pyval::text(id).unwrap())
        } else if pyval::is(&p["sortDirection"], "asc") {
            turns(&[OTHER], true)
        } else if next {
            head = OLD;
            turns(&[OTHER], false)
        } else {
            turns(&[head], true)
        }
    });
    assert!(got.is_err());
}

#[test]
fn a_marker_projected_after_the_turn_list_is_in_the_answer() {
    let mut turn_seen = false;
    let got = read(&anchored(), |_, p| {
        if p.contains_key("turnId") {
            assert!(turn_seen);
            items(OTHER)
        } else {
            turn_seen = true;
            turns(&[OTHER], false)
        }
    })
    .unwrap();
    let copies: i64 = got
        .query_row(
            "SELECT count(*) FROM thread_items WHERE instr(item_json,?)>0",
            [MARK],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(copies, 1);
}

#[test]
fn completion_during_projection_cannot_be_mixed_with_old_items() {
    let mut finished = false;
    let got = read(&anchored(), |_, p| {
        if p.contains_key("turnId") {
            finished = true;
            turns(&[], false)
        } else if finished {
            turns(&[OTHER], false)
        } else {
            loads(&format!(r#"{{"data":[{{"id":"{OTHER}","status":"inProgress","startedAt":1780000000,"completedAt":null,"error":null}}],"nextCursor":null}}"#)).unwrap()
        }
    });
    assert!(got.is_err());
}

#[test]
fn newest_across_two_pages_never_fetches_the_tail() {
    let mut count = 0;
    let db = read(
        &Scope {
            newest: Some(2),
            ..scope()
        },
        |next, p| {
            count += 1;
            if let Some(id) = p.get("turnId") {
                items(pyval::text(id).unwrap())
            } else if pyval::is(&p["sortDirection"], "asc") {
                turns(&[OLD], true)
            } else if next {
                let mut page = turns(&[NEW, OTHER], true).into_object().unwrap();
                page.insert("nextCursor".into(), Value::lit("older"));
                Value::Object(page)
            } else {
                turns(&[THREAD], true)
            }
        },
    )
    .unwrap();
    assert_eq!(count, 6);
    assert_eq!(
        db.query_row("SELECT count(*) FROM thread_turns", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        2
    );
}
#[test]
fn missing_anchor_reads_to_the_last_page_before_refusing() {
    let mut calls = 0;
    let got = read(&anchored(), |next, p| {
        calls += 1;
        assert!(!p.contains_key("turnId"));
        if next {
            turns(&[OLD], false)
        } else {
            turns(&[NEW], true)
        }
    });
    assert!(got.is_err());
    assert_eq!(calls, 2);
}
