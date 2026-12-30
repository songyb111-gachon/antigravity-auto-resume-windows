mod fixtures;
use app_antigravity::errors::{
    Category, Classification, ErrorRow, ErrorShape, Form, classify_error, error_shape,
};
use serde_json::{Value, json};

fn told(a: &Classification) -> Value {
    let mut result = json!({"recoverable":a.recoverable,"category":a.category.map(Category::as_str),"reason":a.reason.as_str(),"conversation_model":a.conversation_model,"conversation_pool":a.conversation_pool.as_str(),"blocked_pool":a.blocked_pool.as_str(),"awaits":if a.awaits {vec!["A-M2"]}else{vec![]}});
    if a.category == Some(Category::UsageLimit) {
        result["reset_at"] = json!(a.reset_at);
        result["stopped_at"] = json!(a.stopped_at);
        result["limit_type"] = json!(a.limit_type.map(|v| v.as_str()));
        result["blocked_model"] = json!(a.blocked_model);
    }
    if a.category.is_some_and(Category::transient) {
        result["retry_after"] = json!(a.retry_after);
        result["blocked_model"] = json!(a.blocked_model);
    }
    if let Some(v) = a.uncertain {
        result["uncertain"] = json!(v);
    }
    if let Some(v) = &a.unknown_code {
        result["unknown_code"] = json!(v);
    }
    result
}
fn shaped(shape: &ErrorShape) -> Value {
    json!({"code":shape.code,"status":shape.status,"form":match shape.form{Form::Tagged=>"tagged",Form::StatusOnly=>"status_only",Form::MessageOnly=>"message_only",Form::Absent=>"absent"},"has_message":shape.has_message,"capacity_reason":shape.capacity_reason,"antigravity":shape.antigravity})
}

#[test]
fn golden_errors() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("golden/errors.json")).expect("fixtures");
    let mut private_number_differences = 0;
    let mut oversized_model_differences = 0;
    for c in cases {
        let payload: Vec<u8> = serde_json::from_value(c["data"].clone()).expect("payload");
        let row = ErrorRow {
            payload: Some(&payload),
            step_index: &c["step"],
            step_status: &c["status"],
            summary_cut_off: c["cut"] == true,
            summary_refusal: c["refusal"].as_str(),
        };
        let a = classify_error(Some(&row), c["model"].as_str(), true);
        let result = told(&a);
        if c["private_number"] == true {
            assert_eq!(
                result,
                json!({"recoverable":false,"category":null,"reason":"damaged_payload","conversation_model":c["model"],"conversation_pool":"gemini","blocked_pool":"unknown","awaits":[]})
            );
            assert_ne!(result, c["expected"]);
            private_number_differences += 1;
        } else if c["oversized_model"] == true {
            assert_eq!(c["expected"]["blocked_pool"], "claude_gpt");
            let mut expected = c["expected"].clone();
            expected["blocked_pool"] = json!("unknown");
            expected["blocked_model"] = json!(null);
            assert_eq!(result, expected);
            oversized_model_differences += 1;
        } else {
            assert_eq!(result, c["expected"], "{c}");
        }
        let shape = error_shape(Some(&payload), true);
        let result = shaped(&shape);
        if c["private_number"] == true {
            assert_eq!(
                result,
                json!({"code":null,"status":null,"form":"absent","has_message":false,"capacity_reason":null,"antigravity":true})
            );
        } else {
            assert_eq!(result, c["shape"], "{c}");
        }
    }
    println!("private_number: {private_number_differences}");
    assert_eq!(private_number_differences, 2);
    println!("oversized_model: {oversized_model_differences}");
    assert_eq!(oversized_model_differences, 1);
}

/// The answers the drawn cases above never ask for (`golden/export_reads.py`).
#[test]
fn golden_rarer_errors() {
    let all = fixtures::read(include_str!("golden/reads.json"));
    let cases = all["errors"].as_array().expect("cases");
    for c in cases {
        let payload: Vec<u8> = serde_json::from_value(c["data"].clone()).expect("payload");
        let row = ErrorRow {
            payload: Some(&payload),
            step_index: &c["step"],
            step_status: &c["status"],
            summary_cut_off: false,
            summary_refusal: None,
        };
        let text = String::from_utf8_lossy(&payload);
        let ours = told(&classify_error(Some(&row), c["model"].as_str(), true));
        assert_eq!(ours, c["expected"], "{text}");
        assert_eq!(
            shaped(&error_shape(Some(&payload), true)),
            c["shape"],
            "{text}"
        );
    }
    assert_eq!(cases.len(), 222);
}
