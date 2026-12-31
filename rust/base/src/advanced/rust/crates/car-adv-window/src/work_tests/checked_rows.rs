use super::*;

#[test]
fn checked_rows_survive_refresh_by_identity() {
    use car_ui::{chrome::Spoken, controls::check::Check};
    let d = Data::default();
    let check = |f: &mut Features, keys: &[&str], want: &[Option<bool>]| {
        view(&d, &Advanced::default(), |v| {
            f.build(v);
            let got: Vec<_> = keys
                .iter()
                .map(|key| {
                    v.nodes
                        .id(key)
                        .map(|id| v.tree.get::<Spoken<Check>>(id).unwrap().0.is_on())
                })
                .collect();
            assert_eq!(got, want);
        });
    };
    let tasks = ["task.pick.0", "task.pick.1", "task.pick.2"];
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"running":[{"thread_id":"a","turn_id":"1"},{"thread_id":"b","turn_id":"2"},{"thread_id":"c","turn_id":"3"}]}"#,
    );
    draw(&mut f, &d);
    for k in [tasks[0], tasks[2]] {
        send(&mut f, &d, Message::Press(k));
    }
    check(&mut f, &tasks, &[Some(true), Some(false), Some(true)]);
    f.card_read("advanced-power-tasks", Map::new(), &mut vec![]);
    send(
        &mut f,
        &d,
        ok(
            "advanced-power-tasks",
            r#"{"done":true,"running":[{"thread_id":"b","turn_id":"2"},{"thread_id":"c","turn_id":"3"}]}"#,
        ),
    );
    check(&mut f, &tasks, &[None, Some(false), Some(true)]);

    let rows = ["profile.0", "profile.1", "profile.2"];
    let mut f = feature(
        "account_switch",
        "advanced-accounts",
        r#"{"profiles":[{"id":"one"},{"id":"two"}]}"#,
    );
    draw(&mut f, &d);
    send(&mut f, &d, Message::Press(rows[1]));
    check(&mut f, &rows, &[Some(false), Some(true), None]);
    f.card_read("advanced-accounts", Map::new(), &mut vec![]);
    send(
        &mut f,
        &d,
        ok(
            "advanced-accounts",
            r#"{"done":true,"profiles":[{"id":"one"},{"id":"two"},{"id":"three"}]}"#,
        ),
    );
    check(&mut f, &rows, &[Some(false), Some(true), Some(false)]);
}
