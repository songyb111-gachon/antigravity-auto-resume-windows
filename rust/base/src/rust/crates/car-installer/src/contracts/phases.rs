use super::*;

#[test]
fn only_work_in_progress_lights_the_checking_lamp() {
    let c = Clock::at_moment(Duration::ZERO);
    let setup = || Flow::setup(Facts::default(), &[]);
    let remove = || Flow::setup(Facts::default(), &["-Uninstall"]);
    let update = || Flow::update(Facts::default(), false);
    let options = |installed| {
        let mut w = make(Flow::setup(
            Facts {
                installed,
                ..Default::default()
            },
            &[],
        ));
        w.press(Action::Forward, &c);
        w
    };
    let repair = Flow::setup(
        Facts {
            installed: Some(Edition::Standard),
            from: "1.2.3".into(),
            version: "1.2.3".into(),
            ..Default::default()
        },
        &[],
    );
    let mut notes = work::running(update(), &c);
    notes.ask(&c, Some("New release".into()));
    for (mut w, page, expected) in [
        (make(setup()), Page::Welcome, State::Idle),
        (options(None), Page::Options, State::Idle),
        (options(Some(Edition::Advanced)), Page::Options, State::Idle),
        (make(repair), Page::Maintain, State::Idle),
        (make(remove()), Page::Confirm, State::Idle),
        (notes, Page::Notes, State::Idle),
        (work::running(setup(), &c), Page::Progress, State::Checking),
        (work::running(update(), &c), Page::Progress, State::Checking),
        (work::running(remove(), &c), Page::Progress, State::Checking),
    ] {
        assert_eq!(w.page, page);
        sheets::header(&w, expected);
        for code in [None, Some(0)] {
            w.code = code;
            assert_eq!(w.state(), expected, "{page:?} {code:?}");
        }
    }
}
