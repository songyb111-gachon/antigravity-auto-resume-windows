use car_adv_control::control::follow;
use car_machine::json::{Map, Value};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";
const TURN: &str = "0a1b2c3d-0001-7000-8000-000000000002";

fn row(fields: &[(&str, Value)]) -> Map {
    fields
        .iter()
        .map(|(key, value)| ((*key).into(), value.clone()))
        .collect()
}

#[test]
fn simultaneous_interruptions_follow_the_lower_id_regardless_of_input_order() {
    let prompt = row(&[
        ("thread_id", THREAD.into()),
        ("record_id", "a".repeat(64).into()),
    ]);
    let found = [Value::Object(row(&[
        ("turn_id", TURN.into()),
        ("status", "interrupted".into()),
    ]))];
    let record = |id: char, state: &str| {
        row(&[
            ("interruption_id", id.to_string().repeat(64).into()),
            ("thread_id", THREAD.into()),
            ("turn_id", TURN.into()),
            ("detected_at", 1_800_000_000i64.into()),
            ("state", state.into()),
        ])
    };
    let first = record('a', "waiting_reset");
    let second = record('b', "failed");
    for records in [[first.clone(), second.clone()], [second, first]] {
        let answer = follow::follow(&prompt, Some(&found), &records);
        assert_eq!(answer.get("end"), Some(&"waiting".into()));
        let Some(Value::Array(steps)) = answer.get("steps") else {
            panic!("missing follow steps");
        };
        assert_eq!(steps.len(), 1);
        let Value::Object(step) = &steps[0] else {
            panic!("missing interruption");
        };
        assert_eq!(step.get("interruption_id"), Some(&"a".repeat(64).into()));
    }
}
