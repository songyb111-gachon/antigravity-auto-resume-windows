use super::*;

fn launches(name: &str, first: Option<Value>, second: Option<Value>) -> usize {
    let home = scratch(name);
    let mut input = case(&home, "");
    let Some(Value::Array(steps)) = input.get_mut("steps") else {
        panic!()
    };
    steps[2] = entry(&["clock".into(), Value::Float((NOW + 30) as f64)]);
    let Some(Value::Object(script)) = input.get_mut("script") else {
        panic!()
    };
    let Some(Value::Array(replies)) = script.get_mut("call:account/rateLimits/read") else {
        panic!()
    };
    replies[1] = car_machine::compat::loads(&limits(0., NOW + 18030)).unwrap();
    for (reply, permission) in replies.iter_mut().zip([first, second]) {
        if let (Value::Object(fields), Some(value)) = (reply, permission) {
            fields.insert("ordinaryUsageAllowed".into(), value);
        }
    }
    let result = anchor_ops::answer("an", &input).unwrap().unwrap();
    std::fs::remove_dir_all(home).unwrap();
    let Value::Object(ref output) = result else {
        panic!()
    };
    let Value::Array(ref log) = output["log"] else {
        panic!()
    };
    began(log)
}

#[test]
fn unchanged_or_permitted_usage_starts_once() {
    for allowed in [None, Some(Value::Null), Some(Value::Bool(true))] {
        assert_eq!(launches("allowed", allowed.clone(), allowed), 1);
    }
}

#[test]
fn two_idle_windows_cannot_override_a_refusal() {
    assert_eq!(
        launches("refused", Some(false.into()), Some(false.into())),
        0
    );
}

#[test]
fn either_read_can_veto_the_start() {
    for veto in [Value::Bool(false), Value::from("false"), 1.into()] {
        assert_eq!(launches("veto1", Some(veto.clone()), Some(true.into())), 0);
        assert_eq!(launches("veto2", Some(true.into()), Some(veto)), 0);
    }
}
