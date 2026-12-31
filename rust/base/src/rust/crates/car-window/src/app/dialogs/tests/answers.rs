use super::*;
use car_ui::dialog::Sizing;

#[test]
#[ignore = "gui_lock.sh, unshown owner and dialogs"]
fn enter_and_escape_answer_once_or_leave_the_page_open() {
    asking(|bench, surface, s| {
        for kind in ["notice", "page", "yes", "no", "careful"] {
            for code in [13, 27] {
                let answer = match kind {
                    "notice" => Buttons::Notice,
                    "page" => Buttons::Page {
                        width: 400.,
                        height: 300.,
                        sizing: Sizing::Fixed,
                        maximise: None,
                    },
                    _ => Buttons::Question {
                        accept: "Yes",
                        cancel: "No",
                        weight: if kind == "careful" {
                            Weight::Plain
                        } else {
                            Weight::Primary
                        },
                        start_on_cancel: kind == "no",
                    },
                };
                let d = Dialog::build(
                    Prompt {
                        title: "Example",
                        close: "Close",
                        body: "Example",
                        answer,
                    },
                    &surface.setter,
                    measure(&surface.setter, surface.room),
                    surface.room.flow,
                    &surface.skin,
                )
                .unwrap();
                let mail = Rc::new(RefCell::new(Mail::default()));
                let session = Session::ask(
                    &bench.owner,
                    &mail,
                    d,
                    Pixels::new(-3000, 0, 3000, 1500),
                    surface.skin.theme(),
                    s.clock.clone(),
                    None,
                )
                .unwrap();
                let press = |code| {
                    session.key(Stroke {
                        code,
                        down: true,
                        again: false,
                        held: Default::default(),
                    })
                };
                press(code);
                if code == 13 && matches!(kind, "notice" | "page") {
                    assert_eq!(session.take(session.ticket), None);
                    assert_eq!(session.with_window(Window::visible), Some(false));
                    press(27);
                }
                let expected = if code == 13 && kind == "yes" {
                    Outcome::Accept
                } else {
                    Outcome::Cancel
                };
                assert_eq!(
                    session.take(session.ticket),
                    Some(expected),
                    "{kind} {code}"
                );
                assert!(session.with_window(Window::visible).is_none());
                press(13);
                press(27);
                assert_eq!(session.take(session.ticket), None);
            }
        }
    });
}
