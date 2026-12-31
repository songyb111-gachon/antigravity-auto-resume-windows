use super::*;

#[test]
fn made_numbers_are_never_storable_integers() {
    assert_eq!(ordinal(None, 1, 0).unwrap(), Cell::Real(1.));
    let failed = After {
        turn_id: "failed".into(),
        ordinal: 4001,
    };
    assert_eq!(ordinal(Some(&failed), 2, 2).unwrap(), Cell::Integer(4001));
    assert_eq!(ordinal(Some(&failed), 1, 2).unwrap(), Cell::Real(4000.));
    assert_eq!(ordinal(Some(&failed), 3, 2).unwrap(), Cell::Real(4002.));
}

#[test]
fn a_split_slot_is_not_an_anchor() {
    let wrong = After {
        turn_id: "failed".into(),
        ordinal: crate::rollout::SPAN as i64,
    };
    assert!(ordinal(Some(&wrong), 1, 1).is_err());
}
