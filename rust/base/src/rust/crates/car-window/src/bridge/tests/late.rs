use super::*;

#[test]
fn repeated_late_answers_serve_only_the_matching_question_without_more_starts() {
    let mut p = pipe();
    for id in 1..=3 {
        let start = (id - 1) * 100;
        let mut call = Call::read("dashboard");
        call.argument = format!(r#"{{"mark":{id}}}"#);
        let original = ask(&mut p, start * 1000, call.clone());
        tick(&mut p, start, start + 90);
        assert_eq!(original.try_recv().unwrap().unwrap_err(), Error::Timeout);
        let again = ask(&mut p, (start + 90) * 1000, call);
        p.hear(
            (start + 95) * 1000,
            Ok(format!(
                r#"{{"id":{id},"reply":{{"ok":true,"mark":{id}}}}}"#
            )),
        );
        let value = again.try_recv().unwrap().unwrap().into_value();
        assert_eq!(
            value,
            json::from_str(&format!(r#"{{"ok":true,"mark":{id}}}"#)).unwrap()
        );
    }
    assert_eq!(p.io.starts, 1);
    assert_eq!(p.io.writes.len(), 3);
    assert!(p.io.once.is_empty());
    assert_eq!(p.io.notes, [("late", 90000), ("answered", 95000)].repeat(3));
}

#[test]
fn a_late_edition_read_survives_a_refused_click() {
    let mut p = pipe();
    let mut call = Call::read("list");
    call.mode = Mode::Edition { action: false };
    let first = ask(&mut p, 0, call.clone());
    tick(&mut p, 0, 90);
    let mut click = Call::read("change");
    click.mode = Mode::Edition { action: true };
    let action = ask(&mut p, 90001, click);
    for result in [first, action] {
        let Reply::Refused(refusal) = result.try_recv().unwrap().unwrap() else {
            panic!()
        };
        assert_eq!(refusal.error_code.as_str(), Some("reconnecting"));
    }
    let retry = ask(&mut p, 90002, call);
    reply(&mut p, 91000, 1);
    assert!(retry.try_recv().unwrap().is_ok());
    assert_eq!(p.io.writes.len(), 1);
    assert_eq!(p.io.starts, 1);
    assert!(p.io.once.is_empty());
}

#[test]
fn a_bad_read_falls_back_once_and_the_next_read_has_a_new_connection() {
    for error in [Err(Error::Lost), Ok("garbage".into()), Ok(ok(2))] {
        let mut p = pipe();
        let a = ask(&mut p, 0, Call::read("status"));
        p.hear(100, error);
        assert!(a.try_recv().unwrap().is_ok());
        let b = ask(&mut p, 101, Call::read("status"));
        p.step(102, 0, Some(Event::Heard(1, Ok(ok(2)))));
        assert!(b.try_recv().is_err());
        reply(&mut p, 103, 2);
        assert!(b.try_recv().unwrap().is_ok());
        assert_eq!(p.io.starts, 2);
        assert_eq!(p.io.writes.len(), 2);
        assert_eq!(p.io.once, [("status".into(), 60)]);
    }
}
