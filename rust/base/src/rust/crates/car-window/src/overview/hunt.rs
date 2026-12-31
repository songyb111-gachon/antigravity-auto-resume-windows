use super::*;

#[test]
fn hunt_recent_follows_outcome_order_not_detection_order() {
    let mut d = Data::new();
    d.now = 1800000000.;
    d.complete(
        Read::Dashboard,
        reply(&FULL.replace(
            r#""Fifth","outcome_at":1799900000"#,
            r#""Fifth","outcome_at":1799999999"#,
        )),
        0,
    );
    assert_eq!(Model::read("en", &d).recent[0].0, "Fifth");
    d.complete(
        Read::Dashboard,
        reply(&FULL.replace(
            r#""history":"#,
            r#""recent":[{"name":"Earlier","outcome_at":1799999999}],"history":"#,
        )),
        1,
    );
    assert_eq!(Model::read("en", &d).recent[0].0, "Earlier");
}

#[test]
fn hunt_running_requires_a_started_turn() {
    let mut d = Data::new();
    d.complete(Read::Dashboard, reply(r#"{"ok":true,"status":{},"pending":[{"code":"submitted"},{"code":"submission_claimed"},{"code":"turn_running"},{"code":"withdrawing"},{"code":"turn_finishing"}],"history":[],"week":{}}"#), 0);
    assert_eq!(d.counts().unwrap().running, 1);
}

#[test]
fn hunt_resume_can_be_paused_before_the_reread() {
    let (mut b, mut d) = drive();
    d.enabled = Some(false);
    action(&mut b, &mut d, Message::Press("overview.toggle"));
    assert_eq!(b.dialogs.pop_front().unwrap().1, "resume");
    action(
        &mut b,
        &mut d,
        Message::Answered("resume", ResultOf::Dialog(Outcome::Accept, None)),
    );
    let (id, _) = one(&mut d, "enabled");
    b.reply(
        id,
        reply(r#"{"ok":true,"result":{"enabled":true}}"#),
        &mut d,
    );
    b.flush(&mut d, 0);
    d.drain();
    assert_eq!(d.enabled, Some(true));
    action(&mut b, &mut d, Message::Press("overview.toggle"));
    assert_eq!(one(&mut d, "enabled").1.argument, r#"{"enabled":false}"#);
}
