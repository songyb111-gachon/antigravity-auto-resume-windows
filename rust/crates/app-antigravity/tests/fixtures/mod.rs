//! Inverse of golden/compact.py. Each object names a field list, a string or a byte array.
use serde_json::Value;

pub fn read(text: &str) -> Value {
    let mut root: Value = serde_json::from_str(text).expect("fixtures");
    if root.get("shapes").is_some() {
        let data = root["data"].take();
        root = expand(data, &root);
    }
    root
}

fn expand(value: Value, table: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.into_iter().map(|v| expand(v, table)).collect()),
        Value::Object(object) => {
            assert_eq!(object.len(), 1);
            let (key, item) = object.into_iter().next().unwrap();
            match key.as_str() {
                "s" => {
                    table["strings"].as_array().unwrap()[item.as_u64().unwrap() as usize].clone()
                }
                "bytes" => {
                    let hex = item.as_str().unwrap();
                    assert_eq!(hex.len() % 2, 0);
                    Value::Array(
                        (0..hex.len())
                            .step_by(2)
                            .map(|i| Value::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()))
                            .collect(),
                    )
                }
                _ => {
                    let shape = &table["shapes"][key.parse::<usize>().unwrap()];
                    let Value::Array(values) = item else {
                        panic!("missing fields")
                    };
                    let names = shape.as_array().unwrap();
                    assert_eq!(names.len(), values.len());
                    Value::Object(
                        names
                            .iter()
                            .zip(values)
                            .map(|(k, v)| (k.as_str().unwrap().to_owned(), expand(v, table)))
                            .collect(),
                    )
                }
            }
        }
        other => other,
    }
}
