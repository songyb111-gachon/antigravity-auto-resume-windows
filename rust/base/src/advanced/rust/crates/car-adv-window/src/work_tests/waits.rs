//! Poll the five in-flight states through the same page receiver as the host.
use super::*;

fn tick(p: &mut dyn Page, d: &mut Data, now: f64) -> Vec<String> {
    d.now = now;
    calls(send(p, d, Message::Tick))
        .into_iter()
        .map(|(cmd, _)| cmd)
        .collect()
}
fn round() {
    let mut d = Data::default();
    for (id, key, state) in [
        (
            "account_auto_switch",
            "advanced-accounts",
            r#"{"done":true,"read_state":"reading"}"#,
        ),
        (
            "account_switch",
            "advanced-account",
            r#"{"done":true,"switch":"waiting"}"#,
        ),
    ] {
        let mut f = feature(id, key, state);
        f.c.open = id.into();
        assert_eq!(tick(&mut f, &mut d, 3.), [key]);
        assert!(tick(&mut f, &mut d, 6.).is_empty());
        assert!(calls(send(&mut f, &d, ok(key, r#"{"done":true}"#))).is_empty());
        assert!(tick(&mut f, &mut d, 9.).is_empty());
        assert!(tick(&mut f, &mut d, 60.).is_empty());
    }
    let mut f = feature("example_feature", "unused", "{}");
    f.report_started(
        "advanced-report-build",
        &map(r#"{"done":true,"job":"1"}"#),
        0.,
    );
    assert_eq!(tick(&mut f, &mut d, 1.), ["advanced-report-job"]);
    assert!(tick(&mut f, &mut d, 2.).is_empty());
    send(
        &mut f,
        &d,
        ok("advanced-report-job", r#"{"status":"built"}"#),
    );
    assert!(tick(&mut f, &mut d, 3.).is_empty());
    f.c.list.insert("global_hourly_default".into(), 10.into());
    f.fields.hourly = Some((3, 4.));
    assert!(tick(&mut f, &mut d, 3.9).is_empty());
    assert_eq!(tick(&mut f, &mut d, 4.), ["advanced-ceiling"]);
    send(&mut f, &d, ok("advanced-ceiling", r#"{"done":true}"#));
    assert!(tick(&mut f, &mut d, 10.).is_empty());
    assert!(tick(&mut f, &mut d, 60.).is_empty());

    let mut p = chat();
    d.page = "pending".into();
    p.update_saying();
    p.hidden();
    assert!(p.working());
    assert_eq!(tick(&mut p, &mut d, 63.), ["advanced-chat-read"]);
    assert!(tick(&mut p, &mut d, 66.).is_empty());
    send(
        &mut p,
        &d,
        ok(
            "advanced-chat-read",
            r#"{"done":true,"words_limit":200,"messages":[]}"#,
        ),
    );
    assert!(!p.working());
    assert!(p.shared.borrow().saying.is_none());
}

#[test]
fn five_waits_finish_without_retaining_a_round() {
    use crate::ledger_tests::window::{ALONE, alone};
    if std::env::var_os(ALONE).is_none() {
        let ran = alone(std::thread::current().name().unwrap(), &[]);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        assert!(String::from_utf8_lossy(&ran.stdout).contains("measured both"));
        return;
    }
    let mut held = Vec::with_capacity(120);
    for _ in 0..12 {
        round();
    }
    let bytes = || car_platform::ownnumbers::heap().unwrap().0;
    let before = bytes();
    for _ in 0..120 {
        round();
    }
    let after = bytes();
    assert!(after < before + 60_000, "{before} -> {after}");
    for i in 0..120 {
        round();
        held.push(vec![i as u8; 683]);
    }
    std::hint::black_box(&held);
    let planted = bytes();
    assert!(planted >= after + 60_000, "{after} -> {planted}");
    println!("measured both");
}
