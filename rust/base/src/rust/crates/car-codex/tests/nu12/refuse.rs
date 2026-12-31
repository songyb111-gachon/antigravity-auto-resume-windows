use super::*;
use crate::{appserver::READ_METHODS, paths::kind, system::object};
use car_machine::{compat::loads, json::Value, pyval};

const THREAD: &str = "90000000-0000-7000-8000-000000000001";
const OTHER: &str = "90000000-0000-7000-8000-000000000002";
const MARK: &str = "[codex-auto-resume:0123456789abcdef]";
const PLANT: &str = "planted-private-text";

fn scope() -> Scope {
    Scope {
        threads: vec![THREAD.into()],
        after: None,
        newest: None,
    }
}

fn queue(page: &str) -> Result<Connection> {
    ask::read(kind("queue").unwrap(), &scope(), |method, _| {
        assert_eq!(method, READ_METHODS[2]);
        Ok(loads(page).unwrap())
    })
}

#[test]
fn no_cursor_field_is_not_the_last_page() {
    assert!(queue(r#"{"data":[]}"#).is_err());
}

#[test]
fn no_data_is_not_an_empty_queue() {
    assert!(queue(r#"{"nextCursor":null}"#).is_err());
}

#[test]
fn a_cursor_of_the_wrong_type_is_not_the_end() {
    assert!(queue(r#"{"data":[],"nextCursor":false}"#).is_err());
}

#[test]
fn refuses_the_wrong_conversation() {
    assert!(
        queue(&format!(
            r#"{{"threadId":"{OTHER}","data":[],"nextCursor":null}}"#
        ))
        .is_err()
    );
}

#[test]
fn missing_input_text_is_not_an_unmarked_message() {
    assert!(queue(&format!(r#"{{"data":[{{"id":"{OTHER}","input":[{{"type":"text"}}],"clientUserMessageId":null}}],"nextCursor":null}}"#)).is_err());
}

#[test]
fn partial_list_cannot_say_zero_when_the_helper_dies() {
    let mut pages = 0;
    let got = ask::read(kind("queue").unwrap(), &scope(), |_, _| {
        pages += 1;
        if pages == 1 {
            Ok(loads(r#"{"data":[],"nextCursor":"next"}"#).unwrap())
        } else {
            Err(Error::Os)
        }
    });
    assert!(got.is_err());
    assert_eq!(pages, 2);
}

#[test]
fn a_repeating_cursor_stops_at_the_repeat() {
    let mut pages = 0;
    let got = ask::read(kind("queue").unwrap(), &scope(), |_, _| {
        pages += 1;
        assert!(pages <= 2);
        Ok(loads(r#"{"data":[],"nextCursor":"same"}"#).unwrap())
    });
    assert!(got.is_err());
    assert_eq!(pages, 2);
}

#[test]
fn distinct_cursors_cannot_run_forever() {
    let mut pages = 0;
    let got = ask::read(kind("queue").unwrap(), &scope(), |_, _| {
        pages += 1;
        assert!(pages <= 512);
        Ok(object(vec![
            ("data", Value::Array(vec![])),
            ("nextCursor", Value::from(pages.to_string().as_str())),
        ]))
    });
    assert!(got.is_err());
    assert_eq!(pages, 512);
}

#[test]
fn a_page_cannot_repeat_a_queue_id() {
    let row = format!(r#"{{"id":"{OTHER}","input":[],"clientUserMessageId":null}}"#);
    assert!(queue(&format!(r#"{{"data":[{row},{row}],"nextCursor":null}}"#)).is_err());
}

#[test]
fn split_chain_never_asks_either_id() {
    let mut both = scope();
    both.threads.push(OTHER.into());
    assert!(ask::read(kind("queue").unwrap(), &both, |_, _| panic!()).is_err());
}

#[test]
fn the_words_hash_cannot_be_reconstructed_from_a_marker() {
    let db=queue(&format!(r#"{{"data":[{{"id":"{OTHER}","input":[{{"type":"text","text":"{PLANT} {MARK}"}}],"clientUserMessageId":null}}],"nextCursor":null}}"#)).unwrap();
    assert!(require(&db, Need::QueueFingerprint).is_err());
}

#[test]
fn an_edited_queue_row_does_not_mean_the_id_is_gone() {
    let db=queue(&format!(r#"{{"data":[{{"id":"{OTHER}","input":[{{"type":"text","text":"{PLANT}"}}],"clientUserMessageId":null}}],"nextCursor":null}}"#)).unwrap();
    assert!(require(&db, Need::QueueId(OTHER)).is_err());
    assert!(require(&db, Need::Marker(OTHER)).is_err());
}

fn history(after: Option<After>) -> Result<Connection> {
    ask::read(
        kind("history").unwrap(),
        &Scope { after, ..scope() },
        |method, _| {
            let row = if method == READ_METHODS[0] {
                format!(
                    r#"{{"id":"{OTHER}","status":"completed","startedAt":1780000000,"completedAt":1780000001,"error":null}}"#
                )
            } else {
                String::new()
            };
            Ok(loads(&format!(r#"{{"data":[{row}],"nextCursor":null}}"#)).unwrap())
        },
    )
}

#[test]
fn a_made_position_cannot_register_a_failure() {
    let db = history(None).unwrap();
    assert!(require(&db, Need::StoredOrdinals).is_err());
}

#[test]
fn the_anchor_must_match_both_the_turn_and_its_ordinal() {
    let mut after = After {
        turn_id: OTHER.to_owned(),
        ordinal: 5400,
    };
    let db = history(Some(after.clone())).unwrap();
    assert!(require(&db, Need::After(&after)).is_ok());
    after.ordinal += 1;
    assert!(require(&db, Need::After(&after)).is_err());
    after.turn_id = THREAD.into();
    assert!(history(Some(after)).is_err());
}

#[test]
fn a_page_naming_a_different_thread_is_an_error() {
    assert!(
        queue(&format!(
            r#"{{"thread":{{"id":"{OTHER}"}},"data":[],"nextCursor":null}}"#
        ))
        .is_err()
    );
}

#[test]
fn a_page_that_says_it_is_incomplete_is_an_error() {
    assert!(queue(r#"{"data":[],"nextCursor":null,"hasMore":true}"#).is_err());
}

#[test]
fn a_failed_turn_without_a_completion_cannot_disappear_from_detection() {
    let answer = ask::read(kind("history").unwrap(), &scope(), |method, _| {
        let row = if method == READ_METHODS[0] {
            format!(
                r#"{{"id":"{OTHER}","status":"failed","startedAt":1780000000,"completedAt":null,"error":{{"codexErrorInfo":"usageLimitExceeded","message":"{PLANT}"}}}}"#
            )
        } else {
            String::new()
        };
        Ok(loads(&format!(r#"{{"data":[{row}],"nextCursor":null}}"#)).unwrap())
    });
    assert!(answer.is_err());
}

#[test]
fn an_unread_tail_of_items_cannot_answer_marker_presence() {
    let mut calls = 0;
    let answer = ask::read(kind("history").unwrap(), &scope(), |method, _| {
        calls += 1;
        match calls {
            1=>Ok(loads(&format!(r#"{{"data":[{{"id":"{OTHER}","status":"failed","startedAt":1780000000,"completedAt":1780000002,"error":{{"message":"{PLANT}","codexErrorInfo":"usageLimitExceeded"}}}}],"nextCursor":null}}"#)).unwrap()),
            2=>{
                assert_eq!(method,READ_METHODS[1]);
                Ok(loads(&format!(r#"{{"data":[{{"id":"item-1","type":"userMessage","clientId":null,"content":[{{"type":"text","text":"{PLANT}"}}]}}],"nextCursor":"more"}}"#)).unwrap())
            }
            3=>Err(Error::unavailable()),
            _=>panic!(),
        }
    });
    assert_eq!(calls, 3);
    assert!(answer.is_err());
}

#[test]
fn duplicate_turn_ids_across_pages_are_an_error() {
    let mut pages = 0;
    assert!(ask::read(kind("history").unwrap(),&scope(),|method,_|{
        pages+=1;
        assert_eq!(method,READ_METHODS[0]);
        assert!(pages<=2);
        Ok(loads(&format!(r#"{{"data":[{{"id":"{OTHER}","status":"completed","startedAt":1780000000,"completedAt":1780000001,"error":null}}],"nextCursor":"{pages}"}}"#)).unwrap())
    }).is_err());
    assert_eq!(pages, 2);
}

#[test]
fn contamination_outside_the_text_is_unknown() {
    assert!(queue(&format!(r#"{{"data":[{{"id":"{OTHER}","input":[{{"type":"image","url":"{MARK}"}}],"clientUserMessageId":null}}],"nextCursor":null}}"#)).is_err());
}

#[test]
fn a_marker_on_a_later_page_is_not_missed() {
    let mut calls = 0;
    let db=ask::read(kind("queue").unwrap(),&scope(),|method,args|{
        calls+=1;
        assert_eq!(method,READ_METHODS[2]);
        let p=args.into_object().unwrap();
        if calls==1 {return Ok(loads(r#"{"data":[],"nextCursor":"more"}"#).unwrap());}
        assert!(pyval::is(&p["cursor"],"more"));
        Ok(loads(&format!(r#"{{"data":[{{"id":"{OTHER}","input":[{{"type":"text","text":"{PLANT} {MARK}"}}],"clientUserMessageId":"q-client"}}],"nextCursor":null}}"#)).unwrap())
    }).unwrap();
    assert_eq!(calls, 2);
    let raw = db
        .query_row(
            "SELECT payload_json FROM queued_items WHERE instr(payload_json,?)>0",
            [MARK],
            |row| row.get::<_, String>(0),
        )
        .unwrap();
    assert!(!raw.contains(PLANT));
    assert!(raw.contains("q-client"));
    assert!(crate::payload::queue_has_marker(
        &loads(&raw).unwrap(),
        MARK
    ));
}
#[test]
fn state_is_never_available_even_if_the_server_would_answer() {
    assert!(ask::read(kind("state").unwrap(), &scope(), |_, _| panic!()).is_err());
}

#[path = "races.rs"]
mod races;
