use app_antigravity::wire::{Field, MAX_BYTES, decode};
use serde_json::{Value, json};

#[test]
fn golden_wire() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("golden/wire.json")).expect("fixtures");
    for case in cases {
        let data: Vec<u8> = serde_json::from_value(case["data"].clone()).expect("bytes");
        let depth = case["depth"].as_u64().expect("depth") as usize;
        let actual = decode(&data, depth).map(|m| {
            Value::Object(
                m.fields
                    .into_iter()
                    .map(|(key, fields)| {
                        let values = fields
                            .into_iter()
                            .map(|field| match field {
                                Field::Integer(n) => json!(n),
                                Field::Bytes(b) => {
                                    json!(b.iter().map(|v| format!("{v:02x}")).collect::<String>())
                                }
                            })
                            .collect();
                        (key.to_string(), Value::Array(values))
                    })
                    .collect(),
            )
        });
        assert_eq!(
            actual,
            (!case["expected"].is_null()).then(|| case["expected"].clone()),
            "{case}"
        );
    }
}

#[test]
fn bounds_and_access() {
    let data = [8, 0].repeat(MAX_BYTES / 2);
    assert!(decode(&data, 0).is_some());
    assert!(decode(&[data, vec![0]].concat(), 0).is_none());
    let msg = decode(b"\x08\x01\x08\x02\x12\x01\xff", 8).expect("message");
    assert!(msg.integer(1).is_err());
    assert!(msg.text(2).is_err());
    assert!(msg.child(b"").is_err());
    assert_eq!(msg.integer(3), Ok(None));
}
