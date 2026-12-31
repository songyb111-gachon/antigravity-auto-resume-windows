use super::*;
fn count(calls: &[Json], name: &str) -> usize {
    calls.iter().filter(|c| c[0] == name).count()
}
fn failures(n: usize) -> Json {
    Json::Array(vec![json!({"raise":"AdapterError"}); n])
}
#[test]
fn three_attempts_not_three_polls() {
    let (calls, _) =
        Home::new("attempts").run(&[5; 36], json!({"builds":failures(4),"app_runs":true}));
    assert_eq!(warnings(&calls)[0]["now"], NOW + 180);
    assert_eq!(count(&calls, "build"), 3);
}
#[test]
fn wake_after_nine_hundred() {
    let (calls,_)=Home::new("early").run(&[],json!({"builds":failures(5),"waits":[{"after":60},{"after":120},{"after":240},{"after":480},{"fired":"wake","after":5},"stop"]}));
    assert_eq!(count(&calls, "tick"), 1);
}
#[test]
fn desktop_started() {
    let (calls, _) = Home::new("desktop").run(
        &[5, 5],
        json!({"builds":failures(1),"running":[false,true]}),
    );
    assert_eq!(count(&calls, "tick"), 2);
}
fn pair(home: &Home) -> Json {
    let folders = [home.0.join("left"), home.0.join("right")];
    for path in &folders {
        std::fs::create_dir(path).unwrap();
        std::fs::write(path.join("state_5.sqlite"), []).unwrap();
    }
    json!({(car_policy::settings::homes::FIELD):[{"path":folders[0],"alias":"Left"},{"path":folders[1],"alias":"Right"}],"notifications":true})
}
#[test]
fn a_day_with_two_neighbors() {
    let home = Home::new("day");
    let (calls,_)=home.run(&[30;2879],json!({"poll":30,"values":pair(&home),"neighbors":true,"builds":failures(110),"app_runs":true}));
    assert_eq!(count(&calls, "tick"), 5760);
    assert_eq!(count(&calls, "neighbor"), 2);
    // Five through t=900, then t=1800 through t=85500. Midnight belongs to tomorrow.
    assert_eq!(
        count(&calls, "build"),
        5 + (1800..86400).step_by(900).count()
    );
    assert_eq!(warnings(&calls).len(), 1);
}
#[test]
fn ordinary_hour() {
    let (calls, _) = Home::new("ordinary").run(&[30; 119], json!({"poll":30}));
    let mut totals = std::collections::BTreeMap::new();
    for c in calls {
        *totals.entry(c[0].as_str().unwrap().to_owned()).or_insert(0) += 1;
    }
    assert_eq!(
        json!(totals),
        json!({"baseline":121,"build":1,"compat":120,"enter":4,"exit":4,"facts":60,"failure":1,"latest_failures":60,"moved":119,"open":1,"refresh":119,"sweep":1,"tick":120,"wait":120})
    );
}

#[test]
fn stamp_or_settings_end_a_wait() {
    for key in ["stamp", "edit"] {
        let (calls, _) = Home::new(key).run(&[5, 5], json!({"builds":failures(1),(key):NOW+5}));
        assert_eq!(count(&calls, "tick"), 2);
    }
}
fn replacement(change: &str) {
    let home = Home::new(change);
    let (calls, _) = home.run(
        &[5, 5, 50, 5],
        json!({"values":pair(&home),"neighbors":true,"fault":NOW+5,"fixed":NOW+65,(change):NOW+5}),
    );
    let attempts = |side: &str| {
        calls
            .iter()
            .filter(|c| c[0] == "neighbor" && c[1].as_str().unwrap().ends_with(side))
            .count()
    };
    assert_eq!(attempts("right"), 2);
    assert_eq!(attempts("left"), 3);
    assert_eq!(count(&calls, "tick"), 12);
    if change == "common" {
        let mut pending = false;
        for c in &calls {
            if c[0] == "neighbor" && c[1].as_str().unwrap().ends_with("left") && c[2] == "new.exe" {
                pending = !pending;
            }
            if c[0] == "paired" && c[1].as_str().unwrap().ends_with("left") && c[2] == "new.exe" {
                assert!(!pending);
            }
        }
    }
}
#[test]
fn changed_file() {
    replacement("replace")
}
#[test]
fn changed_common_path() {
    replacement("common")
}

#[test]
fn neighbors_in_the_same_round() {
    let home = Home::new("round");
    let (calls, _) = home.run(
        &[5],
        json!({"values":pair(&home),"neighbors":true,"builds":failures(2)}),
    );
    assert_eq!(count(&calls, "tick"), 4, "{calls:?}");
}

#[test]
fn two_missing_builds_do_not_supply_two_history_proofs() {
    let (calls, _) = Home::new("two").run(
        &[60, 120, 5, 5],
        json!({"builds":failures(2),"detection_failed":true,"app_runs":true}),
    );
    let notices = warnings(&calls);
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["now"], NOW + 190);
}
#[test]
fn a_cause_can_return_after_ten_awake_minutes() {
    for (name, gap, sleep, expected) in [
        ("short", 599, 0, 1),
        ("sleep", 4200, 3601, 1),
        ("later", 600, 0, 2),
    ] {
        let(calls,_)=Home::new(name).run(&[5,5,5,gap,5,5,5],json!({"detection_failed":true,"running":[true,true,true,false,false,true,true,true],"sleep":sleep}));
        assert_eq!(warnings(&calls).len(), expected, "{name}");
    }
}
#[test]
fn restart_during_an_outage_is_not_a_clear_look() {
    let home = Home::new("restart-rollback");
    let script = json!({"detection_failed":true,"app_runs":true,"restart":true});
    let (calls, _) = home.run(&[5, 5], script.clone());
    assert_eq!(warnings(&calls).len(), 1);
    let mut back = script;
    back["clock"] = json!(NOW - 3600);
    let (calls, _) = home.run(&[60; 15], back);
    assert!(warnings(&calls).is_empty());
}
