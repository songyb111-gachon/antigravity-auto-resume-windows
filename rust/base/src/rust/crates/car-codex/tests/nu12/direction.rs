//! The server can accept sortDirection without honouring it.
use super::*;

pub(super) fn listed(ids: &[&str], more: bool, tie: bool) -> Value {
    let rows=ids.iter().map(|&id|{
        let start=1780000000 + if tie {0} else {match id { OLD=>0,OTHER=>2,NEW=>4,_=>6 }};
        loads(&format!(r#"{{"id":"{id}","status":"completed","startedAt":{start},"completedAt":{end},"error":null}}"#,end=start+1)).unwrap()
    }).collect();
    object(vec![
        ("data", Value::Array(rows)),
        (
            "nextCursor",
            if more {
                Value::lit("next")
            } else {
                Value::Null
            },
        ),
    ])
}

fn broken(order: &[&str], separate: bool, tie: bool, opposite: &str) -> Result<Connection> {
    read(&scope(), |next, p| {
        if let Some(id) = p.get("turnId") {
            return items(pyval::text(id).unwrap());
        }
        if pyval::is(&p["sortDirection"], "asc") {
            assert_eq!(p["limit"], Value::from(1));
            return listed(&[opposite], true, tie);
        }
        if next {
            return listed(&order[1..], false, tie);
        }
        if separate || p["limit"] == Value::from(1) {
            listed(&order[..1], true, tie)
        } else {
            listed(order, false, tie)
        }
    })
}
#[test]
fn always_newest_first_cannot_establish_both_ends() {
    assert!(broken(&[NEW, OLD], false, false, NEW).is_err());
}
#[test]
fn always_oldest_first_cannot_make_an_old_failure_latest() {
    assert!(broken(&[OLD, NEW], false, false, OLD).is_err());
}
#[test]
fn even_consistent_endpoints_do_not_prove_the_middle() {
    assert!(broken(&[THREAD, OTHER, NEW, OLD], false, false, OLD).is_err());
}
#[test]
fn backwards_starts_across_a_page_are_refused() {
    assert!(broken(&[OTHER, NEW, OLD], true, false, OLD).is_err());
}
#[test]
fn equal_start_seconds_are_ambiguous() {
    assert!(broken(&[NEW, OLD], true, true, OLD).is_err());
}
#[test]
fn a_different_oldest_turn_is_not_the_end_we_read() {
    assert!(broken(&[NEW, OTHER], false, false, OLD).is_err());
}
#[test]
fn a_one_row_scope_cannot_hide_an_ignored_direction() {
    let got = read(
        &Scope {
            newest: Some(1),
            ..scope()
        },
        |_, p| {
            if p.contains_key("turnId") {
                items(OLD)
            } else {
                listed(&[OLD], true, false)
            }
        },
    );
    assert!(got.is_err());
}
fn inspect_items(ignore: bool) -> (bool, usize) {
    let mut probes = 0;
    let got = read(&scope(), |_, p| {
        if let Some(id) = p.get("turnId") {
            let id = pyval::text(id).unwrap();
            let reversed = pyval::is(&p["sortDirection"], "desc");
            let (rows, next) = if reversed {
                probes += 1;
                assert_eq!(p["limit"], Value::from(1));
                (vec![if ignore { 0 } else { 1 }], Value::lit("more"))
            } else {
                (vec![0, 1], Value::Null)
            };
            let rows = rows
                .into_iter()
                .map(|i| {
                    loads(&format!(
                        r#"{{"type":"agentMessage","id":"item-{id}-{i}"}}"#
                    ))
                    .unwrap()
                })
                .collect();
            object(vec![("data", Value::Array(rows)), ("nextCursor", next)])
        } else if pyval::is(&p["sortDirection"], "asc") {
            listed(&[OLD], true, false)
        } else if p["limit"] == Value::from(1) {
            listed(&[NEW], true, false)
        } else {
            listed(&[NEW, OTHER, OLD], false, false)
        }
    });
    (got.is_ok(), probes)
}
#[test]
fn ignoring_item_direction_is_a_refusal() {
    assert_eq!(inspect_items(true), (false, 1));
}
#[test]
fn one_extra_item_query_checks_a_walk_of_three_turns() {
    assert_eq!(inspect_items(false), (true, 1));
}
#[test]
fn an_anchor_does_not_hide_a_reversal_in_its_own_page() {
    let result = read(&anchored(), |_, p| {
        if let Some(id) = p.get("turnId") {
            return items(pyval::text(id).unwrap());
        }
        if pyval::is(&p["sortDirection"], "asc") {
            listed(&[OLD], true, false)
        } else if p["limit"] == Value::from(1) {
            listed(&[NEW], true, false)
        } else {
            listed(&[NEW, OTHER, THREAD, OLD], false, false)
        }
    });
    assert!(result.is_err());
}

#[test]
fn oldest_must_match_the_returned_tail_even_after_an_anchor() {
    let result = read(
        &Scope {
            after: Some(After {
                turn_id: NEW.into(),
                ordinal: 77,
            }),
            ..scope()
        },
        |_, p| {
            if let Some(id) = p.get("turnId") {
                return items(pyval::text(id).unwrap());
            }
            if pyval::is(&p["sortDirection"], "asc") {
                listed(&[OLD], true, false)
            } else if p["limit"] == Value::from(1) {
                listed(&[NEW], true, false)
            } else {
                listed(&[NEW, OTHER], false, false)
            }
        },
    );
    assert!(result.is_err());
}

// The first answer is ordered. Only a later turn puts our marker first.
fn later_reversed(what: &str) -> Result<Connection> {
    read(&scope(), |_, p| {
        if let Some(v) = p.get("turnId") {
            let turn = pyval::text(v).unwrap();
            let reverse = pyval::is(&p["sortDirection"], "desc");
            let ignore = turn == NEW;
            let ids = if reverse {
                vec![usize::from(!ignore)]
            } else {
                vec![0, 1]
            };
            let rows=ids.into_iter().map(|n|{
                let typ=if n==0{what}else{"userMessage"};
                let mark=if n==0 && what=="userMessage" {MARK}else{""};
                loads(&format!(r#"{{"type":"{typ}","id":"item-{turn}-{n}","clientId":null,"content":[{{"type":"text","text":"{mark}"}}]}}"#)).unwrap()
            }).collect();
            object(vec![
                ("data", Value::Array(rows)),
                (
                    "nextCursor",
                    if reverse {
                        Value::lit("more")
                    } else {
                        Value::Null
                    },
                ),
            ])
        } else if pyval::is(&p["sortDirection"], "asc") {
            listed(&[OLD], true, false)
        } else if p["limit"] == Value::from(1) {
            listed(&[NEW], true, false)
        } else {
            listed(&[NEW, OLD], false, false)
        }
    })
}
#[test]
fn a_later_reversed_marker_cannot_be_the_initiating_message() {
    assert!(later_reversed("userMessage").is_err());
}
#[test]
fn progress_before_a_foreign_message_requires_its_own_proof() {
    assert!(later_reversed("agentMessage").is_err());
}
