use super::*;

#[test]
fn codes_and_reports_keep_the_actual_reason() {
    let package = &parse::listing(LISTED, 0).unwrap().rows[0].package;
    for (end, line, code, key) in [
        (End::Done(12), "pick: unavailable", 12, "pick.could_not_ask"),
        (
            End::Done(15),
            "pick: refused watcher-running",
            15,
            "pick.refused.watcher_running",
        ),
        (
            End::Running,
            "",
            car_installer::STILL_RUNNING,
            "diag.update_running",
        ),
        (
            End::Incomplete,
            "",
            car_installer::NOT_STARTED,
            "diag.update_incomplete",
        ),
        (End::Done(3), "", 3, "installer.done.failed"),
        (End::Done(0), "", 1, "installer.done.failed"),
    ] {
        let mut h = Harness::default();
        let mut p = Fake::default().prepared(&mut h);
        let output = done(end, line);
        let pick = judge(&output, package);
        assert_eq!(pick.code, code);
        let w = Words {
            locale: "en",
            data: &h.data,
        };
        let why = w.field(key, "code", code);
        let expected = if key == "installer.done.failed" {
            assert_eq!(
                words::failure(&w, &pick, "", "", "first\nsecond\nthird\nlast"),
                format!("{}\r\n\r\nsecond\r\nthird\r\nlast", w.s("pick.failed"))
            );
            format!("{}\r\n\r\n{why}", w.s("pick.failed"))
        } else {
            why
        };
        p.result = Some((pick, output));
        p.report(Ended::default(), &h.data, &mut h.out);
        assert!(matches!(h.out.pop(), Some(Effect::AfterChange)));
        let body = prompts::body(h.out.pop().unwrap());
        assert_eq!(body.replace('\r', ""), expected.replace('\r', ""), "{key}");
    }
}

#[test]
fn installed_and_converted_report_the_version_and_watcher() {
    let mut h = Harness::default();
    let mut p = Fake::default().prepared(&mut h);
    let output = done(
        End::Done(0),
        "pick: offered older\npick: state converted 4 1 0 0 1\npick: installed 0.6.22-beta standard",
    );
    let pick = judge(&output, &p.selected().unwrap().package);
    assert_eq!(pick.code, 0);
    p.result = Some((pick, output));
    p.report(Ended::default(), &h.data, &mut h.out);
    let w = Words {
        locale: "en",
        data: &h.data,
    };
    let text = p
        .after
        .take()
        .unwrap()
        .said(&w, &Err(crate::bridge::Error::Lost));
    for key in [
        "diag.update_done",
        "diag.update_watcher_unknown",
        "pick.done_converted",
        "pick.converted.observe_paused",
        "pick.reopen",
    ] {
        assert!(
            text.contains(&w.field(key, "version", "0.6.22-beta")),
            "{key}: {text}"
        );
    }
}

#[test]
fn install_without_a_result_reports_its_state() {
    // The window gone before its run ended says that it goes on; one that never opened says that nothing was started.
    for (answer, said) in [
        (ResultOf::Setup(Ended::default()), "diag.update_running"),
        (ResultOf::Unavailable, "installer.done.not_started"),
        (
            ResultOf::Unsaved("Settings".into()),
            "installer.done.unsaved",
        ),
    ] {
        let refresh = said == "diag.update_running";
        let mut h = Harness::default();
        let mut p = Fake::default().prepared(&mut h);
        p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
        let _setup = p.setup().unwrap();
        p.finish(answer, &h.data, &mut h.out);
        assert_eq!(matches!(h.out.last(), Some(Effect::AfterChange)), refresh);
        assert!(matches!(h.out[0], Effect::Ask("report", _)));
        assert_eq!(h.out.len(), 1 + usize::from(refresh));
        assert_eq!(
            prompts::body(h.out.remove(0)),
            word("en", said).replace("{page}", "Settings")
        );
        assert!(!p.reopen() && !take_close());
    }
}

#[test]
fn worker_start_failure_in_versions() {
    let mut h = Harness::default();
    let mut p = Fake::default().prepared(&mut h);
    p.finish(ResultOf::Dialog(Action::Accept, None), &h.data, &mut h.out);
    drop(p.setup().unwrap());
    let ended = Ended {
        code: Some(car_installer::NOT_STARTED),
        ..Default::default()
    };
    p.finish(ResultOf::Setup(ended), &h.data, &mut h.out);
    assert_eq!(
        prompts::body(h.out.remove(0)),
        word("en", "installer.done.not_started")
    );
    assert!(h.out.is_empty() && !p.reopen() && !take_close());
}
