//! One real worker, the window's own queue and a Forward press. No installer runs.
use super::*;
use crate::{
    Facts, Page, Words,
    carrier::fixture,
    runner::{HEAR_BUDGET, HEAR_INTERVAL},
};
use car_ui::clock::{Clock, Motion};

#[test]
fn outside_marks_the_quoted_arguments_only_once() {
    let mut args = vec!["-PluginName".to_owned(), "Example Folder".to_owned()];
    let mut marked = vec![];
    assert!(relaunch(true, false, &args, |line| {
        assert_eq!(line, r#""-PluginName" "Example Folder" --outside"#);
        marked = cmdline::parse_command(line);
        true
    }));
    assert!(carrier::take_marker(&mut marked));
    assert_eq!(marked, args);
    args.push("-Silent".into());
    args.push("--outside".into());
    let outside = carrier::take_marker(&mut args);
    assert!(!relaunch(true, outside, &args, |_| panic!()));
}
fn setup() -> Window {
    Window::new(Flow::setup(Facts::default(), &[]), Words::new("en"))
}

#[test]
fn lost_drawing_during_unpack_waits_for_cleanup_and_returns_the_runs_code() {
    let (mut session, mut receive) = flood();
    let name = format!("car-setup-unpack-{}", std::process::id());
    let path = std::env::temp_dir().join(&name);
    session.task = Some(Box::new(move |_, updates| {
        let mut folder = crate::folder::Folder::fresh(&std::env::temp_dir(), &name).unwrap();
        let bytes: Vec<_> = fixture::ZIP
            .split_whitespace()
            .flat_map(|s| s.as_bytes().as_chunks::<2>().0)
            .map(|b| u8::from_str_radix(std::str::from_utf8(b).unwrap(), 16).unwrap())
            .collect();
        let archive = crate::archive::Verified::check(&bytes, bytes.len(), fixture::SHA)
            .unwrap()
            .archive()
            .unwrap();
        folder
            .unpack(&archive, |n, total| {
                if n == 1 && total > 1 {
                    updates.tell(Delivery::Unpacked(1. / total as f64));
                    assert!(!updates.ask(None));
                }
            })
            .unwrap();
        9
    }));
    session.start(setup().flow);
    assert!(matches!(
        receive.recv_timeout(Duration::from_secs(10)),
        Ok(Message::Tell(Delivery::Unpacked(_)))
    ));
    assert!(path.is_dir());
    let lost = || {
        Err(car_platform::ui::DrawError {
            step: "EndDraw",
            code: -1,
        })
    };
    let end = session.after_draw(&mut receive, lost());
    drop(receive);
    assert_eq!(end.unwrap().unwrap().code, Some(9));
    assert!(!path.exists());
}

pub(super) fn flood() -> (Session, mpsc::Receiver<Message>) {
    let (send, receive) = mpsc::channel();
    let task: Work = Box::new(|_, updates| {
        for n in 1..=20_000 {
            updates.tell(Delivery::Unpacked(f64::from(n) / 20_000.));
        }
        for n in 0..2_000 {
            updates.line(&format!("line {n}"));
        }
        9 // Finish without looking for a shortcut on the user's desktop.
    });
    (
        Session {
            worker: None,
            changing: None,
            task: Some(task),
            retry: None,
            send,
            answer: None,
            root: PathBuf::new(),
            observe: |_| panic!(),
            change: |_, _| panic!(),
            run: Run::default(),
        },
        receive,
    )
}

fn finish(w: &Window) {
    assert_eq!(w.page, Page::Finish);
    assert_eq!(w.code, Some(9));
    let mut lines = w.log.lines();
    for n in 0..2_000 {
        assert_eq!(lines.next().unwrap(), format!("line {n}"));
    }
    assert_eq!(lines.collect::<Vec<_>>(), ["Exit code: 9"]);
}

fn observed_desktop(root: &std::path::Path) -> bool {
    use car_platform::shortcut::{Ask, NoAnswer, SHORTCUT_NAME, Shell};
    struct Desktop;
    impl Shell for Desktop {
        fn ask(&self, ask: &Ask, _: Duration) -> Result<i32, NoAnswer> {
            let Ask::Read { link, root } = ask else {
                panic!("an observation must not write")
            };
            Ok(if std::fs::read_to_string(link).unwrap() == *root {
                0
            } else {
                3
            })
        }
    }
    look::ours(root, &root.join(SHORTCUT_NAME), &Desktop)
}

#[test]
fn both_removal_entries_observe_owned_links_and_saved_copies() {
    let dir = scratch();
    let root = &dir.path;
    let saved = root.join("accounts");
    std::fs::create_dir(&saved).unwrap();
    for accounts in [false, true] {
        if accounts {
            std::fs::write(saved.join("sample.dat"), b"").unwrap()
        }
        for owned in [true, false] {
            let link = root.join(car_platform::shortcut::SHORTCUT_NAME);
            let target = if owned {
                root.display().to_string()
            } else {
                "foreign".into()
            };
            std::fs::write(&link, &target).unwrap();
            let setup = look::interactive(
                root,
                crate::Edition::Standard,
                "1".into(),
                Some("ExampleApp".into()),
                &["-Uninstall"],
                observed_desktop,
            );
            assert_eq!(setup.facts.inside.as_deref(), Some("ExampleApp"));
            for w in [
                Window::new(setup, crate::Words::new("en")),
                crate::remove::observed_window(root, observed_desktop),
            ] {
                assert_eq!(w.page, crate::Page::Confirm);
                assert_eq!(
                    (w.flow.facts.shortcut, w.flow.facts.accounts),
                    (owned, accounts)
                );
                for (key, present) in [
                    ("desktop_shortcut", owned),
                    ("saved_accounts", accounts && car_brand::names::IS_CODEX),
                ] {
                    let warning = w.words.say(&format!("installer.uninstall.{key}"));
                    assert_eq!(w.rows(w.page).iter().any(|r| r.text == warning), present);
                }
            }
            assert_eq!(std::fs::read_to_string(link).unwrap(), target);
        }
    }
}

fn scratch() -> crate::folder::Folder {
    crate::folder::Folder::fresh(
        &crate::contracts::temp(),
        &format!(
            "car-setup-answers-{}",
            car_platform::random::token_hex(8).unwrap()
        ),
    )
    .unwrap()
}

#[test]
fn worker_reads_the_new_target_before_offering_add_or_keep() {
    for own in [true, false] {
        let folder = scratch();
        let root = folder.path.clone();
        let link = root.join(car_platform::shortcut::SHORTCUT_NAME);
        let ours = root.display().to_string();
        std::fs::write(&link, if own { "foreign" } else { &ours }).unwrap();
        let flow = look::interactive(
            &root,
            crate::Edition::Standard,
            "1".into(),
            None,
            &[],
            observed_desktop,
        );
        assert_eq!(flow.facts.shortcut, !own);
        let mut w = Window::new(flow, crate::Words::new("en"));
        let (mut session, rx) = flood();
        session.root = root;
        session.observe = observed_desktop;
        session.task = Some(Box::new(move |_, _| {
            std::fs::write(link, if own { &ours } else { "foreign" }).unwrap();
            0
        }));
        let c = Clock::at_moment(Duration::ZERO);
        w.press(Action::Forward, &c);
        assert_eq!(w.press(Action::Forward, &c), Effect::Start);
        session.start(w.flow.clone());
        assert_eq!(session.worker.take().unwrap().join().unwrap(), 0);
        let Message::Tell(Delivery::Ended { code, shortcut }) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert_eq!((code, shortcut), (0, own));
        session.run.tell(Delivery::Ended { code, shortcut });
        session.run.hear(&mut w, &c);
        assert_eq!(w.flow.answers.shortcut, own);
        let key = if own {
            "desktop_shortcut_keep"
        } else {
            "desktop_shortcut"
        };
        assert!(
            w.rows(w.page)
                .iter()
                .any(|r| r.text == w.words.say(&format!("installer.done.{key}")))
        );
    }
}
#[test]
fn forward_shows_progress_before_the_worker_and_hears_a_bounded_batch_at_a_time() {
    let mut w = setup();
    let c = Clock::new(Motion::Nothing);
    let (mut session, receive) = flood();
    w.press(Action::Forward, &c);
    assert_eq!(w.press(Action::Forward, &c), Effect::Start);
    assert_eq!(w.page, Page::Progress);
    assert_eq!(HEAR_INTERVAL, Duration::from_millis(30));
    assert_eq!(HEAR_BUDGET, Duration::from_millis(20));
    session.start(w.flow.clone());
    let start = Instant::now();
    let mut turns = 0;
    while w.running() {
        assert!(start.elapsed() < Duration::from_secs(15));
        let mut count = 0;
        for message in Session::batch(&receive) {
            let Message::Tell(d) = message else { panic!() };
            session.run.tell(d);
            count += 1;
        }
        assert!(count <= 1024);
        turns += usize::from(count > 0);
        session.run.hear(&mut w, &c);
        std::thread::yield_now();
    }
    assert!(turns >= 22);
    finish(&w);
}

#[test]
#[ignore = "opens a window that is never shown: run it through gui_lock.sh"]
fn the_hidden_setup_window_answers_within_a_hundred_ms_through_the_flood() {
    use car_ui::theme::{Appearance, Design, Theme};
    let mail = Rc::new(RefCell::new(Mail::default()));
    let mut native = Native::prepare(
        setup(),
        &mail,
        Theme::new(Appearance::Light, Design::Soft, None),
        1.,
        car_platform::ui::Pixels::new(-32000, -32000, 1000, 800),
        Motion::Nothing,
        None,
    )
    .unwrap();
    let (mut session, receive) = flood();
    native.deliver(|w, c| w.press(Action::Forward, c));
    let start = native.deliver(|w, c| w.press(Action::Forward, c));
    assert_eq!(native.scene.borrow().view.page, Page::Progress);
    native.paint().unwrap();
    let probe = native.handle.answer_probe();
    let (stop, finished) = mpsc::channel();
    let checking = car_machine::stack::spawn_deep(move || {
        let mut calls = 0;
        while finished.try_recv() == Err(mpsc::TryRecvError::Empty) {
            assert!(probe(), "WM_NULL timed out after {calls} answers");
            calls += 1;
            std::thread::sleep(Duration::from_millis(5));
        }
        calls
    });
    session.effect(&mut native, start);
    let began = Instant::now();
    while native.scene.borrow().window.running() {
        assert!(began.elapsed() < Duration::from_secs(30));
        assert!(!matches!(events::pump(), Going::Over(_)));
        session.turn(&mut native, &receive);
        native.paint().unwrap();
        events::rest(Until::Time(HEAR_INTERVAL));
    }
    let _ = stop.send(());
    while !checking.is_finished() {
        assert!(!matches!(events::pump(), Going::Over(_)));
        std::thread::yield_now();
    }
    assert!(checking.join().unwrap() > 0);
    assert!(!native.handle.seen());
    finish(&native.scene.borrow().window);
}
