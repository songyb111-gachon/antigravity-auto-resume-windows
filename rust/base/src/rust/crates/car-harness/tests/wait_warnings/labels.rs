use super::*;

fn unfamiliar(word: &str) -> Json {
    json!({"thread_id":"0a1b2c3d-0001-7000-8000-000000000099","reason":"other_kind",
        "kind":format!("thread_source {word}"),"changed_history":false,"completed_at":NOW-1})
}
fn events(calls: &[Json]) -> Vec<&str> {
    calls
        .iter()
        .filter(|c| c[0] == "notice")
        .map(|c| c[1].as_str().unwrap())
        .collect()
}

#[test]
fn a_first_label_in_an_extra_home_is_both_visible_and_told_once() {
    let home = Home::new("extra-label");
    let other = home.0.join("second");
    std::fs::create_dir(&other).unwrap();
    let script = json!({
        "values":{(car_policy::settings::homes::FIELD):[{"path":other,"alias":"Second"}]},
        "extra_passed":[unfamiliar("future")]
    });
    let (calls, note) = home.run(&[60, 60], script);
    assert!(calls.iter().any(|c| c[0] == "passed_over"));
    assert_eq!(events(&calls), ["unknown_label"]);
    assert_eq!(note["unknown_label"]["word"], "future");
    assert!(note["all_wait"].is_null());
}

#[test]
fn label_admission_retries_only_on_minute_looks() {
    for answer in [json!(false), json!({"raise":"OSError"})] {
        let home = Home::new("refused-label");
        let (calls, _) = home.run(
            &[5; 26],
            json!({"passed":[unfamiliar("future")],"notices":[answer]}),
        );
        let mut looks = 0;
        let mut attempts = vec![];
        for c in &calls {
            if c[0] == "passed_over" {
                looks += 1;
            }
            if c[0] == "notice" {
                attempts.push(looks);
            }
        }
        assert_eq!(attempts, [1, 2]);
    }
}
#[test]
fn a_disabled_label_notice_does_not_enter_the_queue() {
    let (calls, note) = Home::new("off-label").run(
        &[60, 60],
        json!({
            "values":{"notifications":true,"notify_needs_you":false},
            "passed":[unfamiliar("future")]
        }),
    );
    assert_eq!(note["unknown_label"]["word"], "future");
    assert!(events(&calls).is_empty());
}
#[test]
fn a_switched_off_conversation_is_only_in_diagnostics() {
    let home = Home::new("off-thread");
    let mut row = unfamiliar("future");
    row["changed_history"] = json!(true);
    home.store()
        .set_thread_enabled(
            row["thread_id"].as_str().unwrap(),
            false,
            "user",
            Some(NOW as f64),
        )
        .unwrap();
    let (calls, note) = home.run(&[60, 60], json!({"passed":[row]}));
    assert_eq!(note["unknown_label"]["word"], "future");
    assert!(events(&calls).is_empty());
}

#[test]
fn an_accepted_last_surface_warning_survives_stop_before_the_next_tick() {
    let home = Home::new("clean-stop");
    let script = json!({"restart":true,"writes":[],
        "surface":{"meter":{"notices":[{"key":"window-1","at":1799999990.0}]}}});
    let (calls, _) = home.run(&[], script.clone());
    assert_eq!(events(&calls), ["near_limit"]);
    let (again, _) = home.run(&[5; 12], script);
    assert!(events(&again).is_empty());
    assert_eq!(again.iter().filter(|c| c[0] == "write").count(), 1);
}
#[test]
fn accepted_labels_survive_stop_but_rejected_ones_do_not() {
    for accepted in [true, false] {
        let home = Home::new("label-restart");
        let (calls, _) = home.run(
            &[],
            json!({"restart":true,"passed":[unfamiliar("future")],"notices":[accepted]}),
        );
        assert_eq!(events(&calls), ["unknown_label"]);
        let (again, _) = home.run(
            &[60],
            json!({"restart":true,"passed":[unfamiliar("future")]}),
        );
        assert_eq!(events(&again).len(), usize::from(!accepted));
    }
}

#[test]
fn two_homes_share_one_memory_and_the_newest_diagnostic_slot() {
    let home = Home::new("two-labels");
    let other = home.0.join("second");
    std::fs::create_dir(&other).unwrap();
    let mut older = unfamiliar("older");
    older["completed_at"] = json!(NOW - 50);
    let script = json!({
        "values":{(car_policy::settings::homes::FIELD):[{"path":other,"alias":"Second"}]},
        "passed":[older],"extra_passed":[unfamiliar("future")]
    });
    let (calls, note) = home.run(&[60, 60], script);
    assert_eq!(events(&calls), ["unknown_label", "unknown_label"]);
    assert_eq!(note["unknown_label"]["word"], "future");
}

#[test]
fn stop_retries_a_failed_receipt_write_and_clean_idle_ticks_write_nothing() {
    let home = Home::new("stop-note");
    let script =
        json!({"restart":true,"writes":[{"raise":"OSError"}],"passed":[unfamiliar("future")]});
    let (calls, _) = home.run(&[], script);
    assert_eq!(events(&calls), ["unknown_label"]);
    assert_eq!(calls.iter().filter(|c| c[0] == "write").count(), 2);
    let (calls, _) = home.run(
        &[5; 25],
        json!({"restart":true,"writes":[],"passed":[unfamiliar("future")]}),
    );
    assert!(events(&calls).is_empty());
    assert_eq!(calls.iter().filter(|c| c[0] == "write").count(), 1);
}
