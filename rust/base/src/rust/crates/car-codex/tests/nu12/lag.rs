use super::*;

fn row(id: &str, turns: i64, ended: bool, items: i64) -> Option<Head> {
    Some(Head {
        id: id.into(),
        ended,
        items,
        turns,
    })
}

#[test]
fn a_fresh_but_incomplete_answer_counts_even_if_the_head_id_matches() {
    let first = row("a", 1, true, 1);
    let next = row("b", 2, false, 1);
    assert!(more(&next, &first));
    assert!(more(&row("b", 2, true, 1), &next));
    assert!(more(&row("b", 2, false, 2), &next));
    assert!(!more(&first, &next));
    assert!(!more(&first, &first));
}

#[test]
fn independent_start_and_end_clocks_never_take_the_last_poll() {
    let origin = SystemTime::UNIX_EPOCH;
    let mut race = Race {
        origin,
        expected: 2,
        previous: Some("a".into()),
        current: None,
    };
    let mut result = Delay::default();
    for (file, end, at) in [
        (true, false, 43),
        (false, false, 102),
        (false, false, 210),
        (true, true, 271),
        (false, true, 365),
    ] {
        race.note(
            &mut result,
            &row("b", 2, end, 1),
            file,
            origin + Duration::from_millis(at),
        )
        .unwrap();
    }
    assert_eq!(
        [
            result.file_start_ms,
            result.list_start_ms,
            result.file_end_ms,
            result.list_end_ms
        ],
        [Some(43), Some(102), Some(271), Some(365)]
    );
    assert!(
        race.note(&mut result, &row("c", 3, false, 1), true, origin)
            .is_err()
    );
}

#[test]
fn a_skipped_turn_is_not_the_latency_of_the_first_send() {
    let origin = SystemTime::UNIX_EPOCH;
    let mut race = Race {
        origin,
        expected: 1,
        previous: None,
        current: None,
    };
    let mut result = Delay::default();
    assert_eq!(
        race.note(&mut result, &row("second", 2, true, 0), false, origin),
        Err("overlap")
    );
    assert!(result.list_start_ms.is_none());
}
