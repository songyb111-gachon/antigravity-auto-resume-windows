mod fixtures;
use app_antigravity::steps::{
    is_idle_status, names_user_step, step_times, stop_refusal, summary_facts,
};
use serde_json::{Value, json};

#[test]
fn golden_steps() {
    let cases: Vec<Value> =
        serde_json::from_value(fixtures::read(include_str!("golden/steps.json"))["rows"].take())
            .unwrap();
    for c in cases {
        let blob: Vec<u8> = serde_json::from_value(c["blob"].clone()).expect("bytes");
        let s = summary_facts(c["kind"].as_str().expect("kind"), Some(&blob));
        assert_eq!(
            json!({"cut_off":s.cut_off,"summary_status":s.summary_status,"summary_not_fully_idle":s.summary_not_fully_idle,"termination_reason":s.termination_reason,"background_task_count":s.background_task_count,"has_running_subagents":s.has_running_subagents,"summary_last_modified_at":s.summary_last_modified_at,"summary_unreadable":s.summary_unreadable}),
            c["summary"]
        );
        assert_eq!(
            json!(stop_refusal(c["idle"] == true, &s).map(|v| v.as_str())),
            c["refusal"]
        );
        let meta: Option<Vec<u8>> = serde_json::from_value(c["meta"].clone()).expect("bytes");
        let payload: Vec<u8> = serde_json::from_value(c["payload"].clone()).expect("bytes");
        let t = step_times(meta.as_deref(), Some(&payload));
        assert_eq!(
            json!({"created_at":t.created_at,"started_at":t.started_at,"completed_at":t.completed_at}),
            c["times"]
        );
        assert_eq!(json!(names_user_step(&c["last"], &c["user"])), c["names"]);
        assert_eq!(json!(is_idle_status(&c["status"])), c["is_idle"]);
    }
}

#[test]
fn differs_unknown_status_and_step() {
    assert_eq!(is_idle_status(&json!(null)), None);
    assert_eq!(names_user_step(&json!(false), &json!(0)), None);
}

#[test]
fn differs_missing_stop_time_is_unknown() {
    use app_antigravity::steps::{StepTimes, occurrence_times};
    let user = Some(1_700_000_000.0);
    let times = occurrence_times(user, &StepTimes::default(), 1_700_000_100.0);
    assert_eq!(times.identity_at, user);
    assert_eq!(times.stopped_at, None);
    let times = occurrence_times(
        user,
        &StepTimes {
            created_at: Some(1_700_000_010.0),
            started_at: None,
            completed_at: Some(1_700_000_020.0),
        },
        1_700_000_100.0,
    );
    assert_eq!(times.identity_at, user);
    assert_eq!(times.stopped_at, Some(1_700_000_020.0));
}

#[test]
fn visibility_and_step_end_in_012() {
    let cases: serde_json::Value = fixtures::read(include_str!("golden/steps.json"));
    for c in cases["visibility"].as_array().unwrap() {
        let raw: Vec<u8> = serde_json::from_value(c[0].clone()).unwrap();
        let facts = app_antigravity::steps::summary_facts("blob", Some(&raw));
        assert_eq!(facts.kept_out_of_sight, c[1].as_bool());
    }
    for c in cases["times"].as_array().unwrap() {
        let raw: Vec<u8> = serde_json::from_value(c[0].clone()).unwrap();
        assert_eq!(
            app_antigravity::steps::step_times(Some(&raw), None).stop_epoch(),
            c[1].as_f64()
        );
    }
}
