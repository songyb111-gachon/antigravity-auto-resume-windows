use car_machine::domain::record::Record;
use car_machine::domain::states::RecordState;
use car_machine::json::{Int, Map, Options, Str, Value, to_string};
use car_machine::lax::Lax;

#[test]
fn five_thousand_odd_rows_round_trip_in_order() {
    let odd = [
        Value::Null,
        Value::Bool(true),
        Value::from(3),
        Value::Float(-0.0),
        Value::Int(Int::parse("123456789012345678901234567890").unwrap()),
        Value::Str(Str::from_code_points([0xd800]).unwrap()),
        Value::Array(vec![Value::Null]),
        Value::Object(Map::new()),
        Value::lit("WAITING_RESET"),
    ];
    for index in 0..5000usize {
        let state = if index % 3 == 0 {
            Value::lit(RecordState::ALL[index % RecordState::ALL.len()].as_str())
        } else {
            odd[index % odd.len()].clone()
        };
        let mut row = Map::new();
        let mut put = |key, value| {
            row.insert(Str::lit(key), value);
        };
        put("later_column", odd[(index + 1) % odd.len()].clone());
        put("turn_id", odd[(index + 2) % odd.len()].clone());
        put("state", state.clone());
        put("thread_id", Value::lit("thread"));
        put("interruption_id", Value::lit("record"));
        put("attempt_count", odd[(index + 3) % odd.len()].clone());
        put("odd_number", odd[(index + 4) % odd.len()].clone());
        if index % 2 == 0 {
            row.reverse();
        }
        let original = to_string(&Value::Object(row.clone()), &Options::new()).unwrap();
        let record = Record::from_row(row.clone());
        assert_eq!(
            record.to_row().iter().collect::<Vec<_>>(),
            row.iter().collect::<Vec<_>>()
        );
        assert_eq!(record.id().to_value(), row["interruption_id"]);
        assert_eq!(record.thread_id().to_value(), row["thread_id"]);
        assert_eq!(record.turn_id().to_value(), row["turn_id"]);
        assert_eq!(record.attempts().to_value(), row["attempt_count"]);
        assert_eq!(record.number("odd_number").to_value(), row["odd_number"]);
        assert_eq!(record.text("later_column").to_value(), row["later_column"]);
        let expected = match &state {
            Value::Str(word) => word.as_str().and_then(RecordState::parse),
            _ => None,
        };
        assert_eq!(record.state().typed().copied(), expected);
        assert_eq!(record.state().to_value(), state);
        assert_eq!(
            to_string(&Value::Object(record.into_row()), &Options::new()).unwrap(),
            original
        );
    }
}

#[test]
fn missing_and_wrong_kind_ids_are_visible() {
    let mut row = Map::new();
    row.insert(Str::lit("interruption_id"), Value::from(12));
    let record = Record::from_row(row);
    assert_eq!(record.id(), Lax::Odd(Value::from(12)));
    assert_eq!(record.thread_id(), Lax::Odd(Value::Null));
    assert_eq!(record.turn_id(), Lax::Typed(None));
    assert_eq!(record.attempts(), Lax::Odd(Value::Null));
}
