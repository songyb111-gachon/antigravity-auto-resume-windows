//! Button labels and immediate keyboard outcomes on the real, unshown dialogs.
use super::*;
use crate::pages::statistics::audit::matrix_one;
use car_platform::ui::window::Key as Press;
use car_ui::tree::Widget;

pub(crate) fn check(mut effects: Vec<Effect>, action: &str, away: &str, safe: bool) {
    assert_eq!(effects.len(), 1);
    let Effect::Ask(_, Ask::Dialog(make)) = effects.pop().unwrap() else {
        panic!()
    };
    matrix_one("en", |layout, skin, setter| {
        let mut dialog = make(setter, layout.measure, layout.room, skin).unwrap();
        let label = |id| dialog.tree.get::<dialog::AnswerButton>(id).unwrap().name();
        assert_eq!(label(dialog.accept.unwrap()), action);
        assert_eq!(label(dialog.cancel.unwrap()), away);
        let start = if safe { dialog.cancel } else { dialog.accept };
        assert_eq!(dialog.focus, start);
        assert_eq!(dialog.default, start);
        for code in [13, 27] {
            let key = Press {
                code,
                down: true,
                again: false,
                held: Default::default(),
            };
            let expected = if safe || code == 27 {
                Outcome::Cancel
            } else {
                Outcome::Accept
            };
            assert_eq!(
                dialog.key(layout.clock, key),
                Some(expected),
                "{action} {code}"
            );
        }
    });
}

#[test]
fn destructive_row_questions_dismiss_without_sending_and_resume_starts_on_accept() {
    let d = tests::data("pending");
    let w = Words {
        locale: "en",
        data: &d,
    };
    let row = tests::map(r#"{"interruption_id":"one","thread_id":"t","name":"example-project"}"#);
    for (action, label, away) in [
        (Clear, "Clear history", "Cancel"),
        (All, "Cancel all", "Cancel"),
        (Cancel, "Cancel", "Close"),
    ] {
        let mut actions = Actions::default();
        let mut out = vec![];
        actions.start(action, Some(&row), true, &w, &mut out);
        check(out, label, away, true);
        let mut sent = vec![];
        actions.receive(
            crate::page::Message::Answered("question", ResultOf::Dialog(Outcome::Cancel, None)),
            &w,
            &mut sent,
        );
        assert!(sent.is_empty());
    }
    check(
        vec![prompts::say(
            "en",
            "resume",
            w.s("confirm.resume"),
            Some(&w.s("action.resume")),
        )],
        "Resume recovery",
        "Cancel",
        false,
    );
}

#[test]
fn korean_prompts_wrap_between_words_at_both_scales() {
    use car_platform::ui::text::Setting;
    use car_ui::{theme::Role, tree::Label};
    matrix_one("ko", |layout, skin, setter| {
        for scale in [1., 1.5] {
            setter.set_scale(scale);
            let room = car_ui::tree::Room {
                width: (1000. * scale) as i32,
                height: (618. * scale) as i32,
                scale,
                ..layout.room
            };
            let m = crate::page::measure(setter, room);
            let style = Role::Body.style(m.text);
            for key in [
                "confirm.clear",
                "confirm.cancel_all",
                "confirm.cancel",
                "confirm.stop_watcher",
                "power.confirm",
            ] {
                let text = crate::hero::word("ko", key).replace("{name}", "example-project");
                assert!(text.chars().any(|c| ('가'..='힣').contains(&c)));
                let Effect::Ask(_, Ask::Dialog(make)) =
                    prompts::say("ko", "question", text.clone(), Some("확인"))
                else {
                    panic!()
                };
                let dialog = make(setter, m, room, skin).unwrap();
                let label = dialog.tree.get::<Label>(dialog.body).unwrap();
                assert_eq!(label.name(), text);
                let width = dialog.tree.rect(dialog.body).w;
                let line = setter.paragraph(&text, &Setting::line(style)).unwrap();
                let (before, after) = car_ui::measure::padding(line.extent().line(), scale);
                let words = setter
                    .paragraph(&text, &Setting::words(style, width - before - after + 0.02))
                    .unwrap();
                let lines = words.lines();
                assert!(lines.len() > 1, "{key} {scale}");
                for line in &lines[..lines.len() - 1] {
                    let end = line.range.end;
                    let prev = words.slice(end.saturating_sub(1)..end);
                    let next = words.slice(end..end + 1);
                    assert!(
                        prev.trim().is_empty() || next.trim().is_empty(),
                        "{key} {scale} {prev}|{next}"
                    );
                }
            }
        }
    });
}

#[test]
fn a_new_dialog_hides_rings_until_keyboard_navigation() {
    use car_ui::controls::{By, Control};
    matrix_one("en", |layout, skin, setter| {
        let Effect::Ask(_, Ask::Dialog(make)) =
            prompts::say("en", "resume", "Resume?".into(), Some("Resume"))
        else {
            panic!()
        };
        let mut d = make(setter, layout.measure, layout.room, skin).unwrap();
        let ring = |d: &Dialog, id| {
            d.tree
                .get::<dialog::AnswerButton>(id)
                .unwrap()
                .touch()
                .shows_ring(layout.clock)
        };
        let yes = d.accept.unwrap();
        let no = d.cancel.unwrap();
        assert_eq!(d.focus, Some(yes));
        assert!(!ring(&d, yes) && !ring(&d, no));
        d.focus(layout.clock, yes, By::Keyboard);
        assert!(ring(&d, yes));
        d.focus(layout.clock, no, By::Pointer);
        assert_eq!(d.focus, Some(no));
        assert!(!ring(&d, yes) && !ring(&d, no));
        let tab = Press {
            code: 9,
            down: true,
            again: false,
            held: Default::default(),
        };
        assert_eq!(d.key(layout.clock, tab), None);
        assert_eq!(d.focus, Some(yes));
        assert!(ring(&d, yes) && !ring(&d, no));
    });
}

#[test]
fn the_longest_question_and_action_fit_in_every_catalog() {
    use car_ui::layout::Flow;
    use car_words::l10n;
    let actions = [
        "action.cancel",
        "action.cancel_all",
        "action.reset_budget",
        "action.thread_off",
        "action.install_prerelease",
        "action.thread_on",
        "action.resume",
        "action.clear_history",
        "action.stop_watcher",
        "action.repair",
        "action.install",
        "action.restore",
        "action.rescan",
    ];
    for &locale in l10n::LOCALES {
        let words = l10n::catalog(locale);
        let body = words
            .iter()
            .filter(|(k, _)| k.starts_with("confirm.") || k.as_str() == "settings.confirm_restore")
            .map(|(_, v)| v)
            .max_by_key(|s| s.chars().count())
            .unwrap()
            .replace("{name}", "example-project")
            .replace("{latest}", "0.6.7");
        let action = actions
            .iter()
            .filter_map(|&key| words.get(key))
            .max_by_key(|s| s.chars().count())
            .unwrap();
        matrix_one(locale, |layout, skin, setter| {
            for label in [action, &words["action.cancel"]] {
                let Effect::Ask(_, Ask::Dialog(make)) =
                    prompts::say(locale, "question", body.clone(), Some(label))
                else {
                    panic!()
                };
                let d = make(setter, layout.measure, layout.room, skin).unwrap();
                let button = |id| d.tree.get::<dialog::AnswerButton>(id).unwrap().name();
                let yes = d.accept.unwrap();
                let no = d.cancel.unwrap();
                assert_eq!(button(yes), label, "{locale}");
                let away = if label == &words["action.cancel"] {
                    "action.close"
                } else {
                    "action.cancel"
                };
                assert_eq!(button(no), words[away], "{locale}");
                let a = d.tree.pixels(yes);
                let b = d.tree.pixels(no);
                let card = d.tree.pixels(d.card);
                assert_eq!(a.y, b.y, "{locale}");
                assert!(
                    if d.room.flow == Flow::LeftToRight {
                        a.x > b.x + b.w
                    } else {
                        b.x > a.x + a.w
                    },
                    "{locale}: {a:?} {b:?}"
                );
                for at in [a, b] {
                    assert!(
                        at.x >= card.x
                            && at.x + at.w <= card.x + card.w
                            && at.y + at.h <= card.y + card.h,
                        "{locale}: {at:?} {card:?}"
                    );
                }
                let issues =
                    car_ui::audit::audit("question", &d.tree, skin, layout.measure, d.room.flow);
                assert!(issues.is_empty(), "{locale}: {issues:?}");
            }
        });
    }
}
