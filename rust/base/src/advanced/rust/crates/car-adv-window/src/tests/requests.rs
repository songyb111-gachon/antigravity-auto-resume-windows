//! Run the page against synthetic listings supplied by the isolated Python bridge tests.
//! Only the resulting requests cross back. This unit test never opens the window.
use super::*;
use car_window::display::{object, yes};

#[test]
fn requests_for_the_bridge() {
    let Some(path) = std::env::var_os("CAR_TEST_PAGE_REQUESTS") else {
        let mut f = loaded();
        f.c.list.insert("global_hourly_default".into(), 10.into());
        let args = ceiling(&mut f);
        assert_eq!(int(&args, "global_hourly"), 5);
        return;
    };
    let file = std::fs::File::open(path).unwrap();
    use std::io::Read;
    let mut raw = String::new();
    file.take(4 * 1024 * 1024).read_to_string(&mut raw).unwrap();
    let job = map(&raw);
    let id = get(&job, "id");
    let mut f = Features::default();
    f.c.locale = "en".into();
    f.c.words = english();
    f.c.adopt(object(&job, "listing").unwrap().clone());
    f.c.select(id.into());
    for m in maps(&job, "statements") {
        f.c.read_statement(get(m, "capability"), m.clone());
    }
    let args = match get(&job, "action") {
        "arm" => {
            let arm = Arm::new(&f.c, "armed", yes(&job, "keep"));
            let q = arm.question(&f.c, &Data::default()).unwrap();
            for s in maps(&job, "statements") {
                if let Some(warnings) = object(s, "warnings") {
                    for item in maps(warnings, "items") {
                        assert!(q.body.contains(get(item, "text")));
                    }
                }
            }
            for s in maps(&job, "statements") {
                for field in maps(s, "fields") {
                    let text = get(field, "text");
                    if !text.is_empty() {
                        assert!(q.body.contains(get(field, "title")) && q.body.contains(text));
                    }
                }
            }
            let key = if yes(&job, "keep") { "keep" } else { "turn_on" };
            let tick = Some(yes(&job, "tick"));
            let mut answer = |outcome| {
                let asked = send(&mut f, Message::Press(key));
                assert!(matches!(asked.as_slice(), [Effect::Ask("arm", _)]));
                send(
                    &mut f,
                    Message::Answered("arm", ResultOf::Dialog(outcome, tick)),
                )
            };
            assert!(answer(Outcome::Cancel).is_empty());
            let sent = map(&one(answer(Outcome::Accept), "advanced-arm", true));
            assert_eq!(sent, q.accepted(tick));
            sent
        }
        "steer" | "schedule" => {
            let names = vec![(get(&job, "thread").into(), "Example".into())];
            let card = object(&job, "card").unwrap();
            let edit = object(&job, "edit");
            let mut draft = crate::editor::Draft::new(&f.c, card, names, edit).unwrap();
            draft.words = get(&job, "words").into();
            let expected = if get(&job, "action") == "steer" {
                draft.trigger = "steer".into();
                "advanced-steer"
            } else {
                draft.trigger = "at_time".into();
                draft.queue = false;
                if edit.is_some() {
                    "advanced-prompt-edit"
                } else {
                    "advanced-prompt-add"
                }
            };
            let (cmd, args) = draft
                .command(car_window::display::number(&job, "now"), f.c.generation())
                .unwrap();
            assert_eq!(cmd, expected);
            args
        }
        "hourly" => ceiling(&mut f),
        "wording" => {
            typed(&mut f, "wrap_custom_weekly", get(&job, "words"));
            f.c.cards.insert("advanced-wordings", Map::new());
            map(&one(
                send(&mut f, Message::Press("save.week")),
                "advanced-wording",
                true,
            ))
        }
        "option" => {
            crate::work_tests::draw(&mut f, &Data::default());
            let mut out = vec![];
            f.choose("choice.0", Some("4"), &mut out);
            map(&one(out, "advanced-option", true))
        }
        "reset" | "now" | "cancel" | "resume" => reset(&mut f, &job),
        "build" | "save" | "check" | "send" | "job" => report(&mut f, &job),
        "rule" => {
            f.pick_rule("rule.sampled", 0, get(&job, "tag"));
            if yes(&job, "range") {
                typed(&mut f, "rule.from", "502");
                typed(&mut f, "rule.to", "504");
                f.pick_rule("rule.kind", 1, "timeout");
            } else {
                f.pick_rule("rule.kind", 3, "server_5xx");
            }
            f.rule_args().unwrap()
        }
        "remove" => {
            f.c.cards
                .insert("advanced-rules", object(&job, "card").unwrap().clone());
            f.c.bind("remove.0", "1");
            let mut out = vec![];
            f.rule_action("remove.0", &mut out);
            map(&one(out, "advanced-rule-remove", true))
        }
        "watch" => f.c.capability(),
        "wake" => {
            let mut d = Data::default();
            d.snapshot = Some(car_surface::wire::Dashboard::read(job["snapshot"].clone()).unwrap());
            f.c.bind("send.now.0", get(&job, "target"));
            let mut out = vec![];
            f.kept_action("send.now.0", &d, &mut out);
            confirmed(&mut f, out, "advanced-send-now")
        }
        _ => panic!("unexpected test case"),
    };
    let answer = json::to_string(&Value::Object(args), &json::Options::wire()).unwrap();
    println!("PAGE_REQUEST {answer}");
}

fn ceiling(f: &mut Features) -> Map {
    f.fields.hourly = Some((5, 0.7));
    let mut out = vec![];
    f.hourly(0.7, &mut out);
    map(&one(out, "advanced-ceiling", true))
}

fn typed(f: &mut Features, k: Key, value: &str) {
    use car_ui::edit::{Kind, TextField};
    let mut field = f.fields.field(k, "", Kind::Line, 512, "");
    field.load(value);
    f.fields.edits.insert(k, field);
}

fn confirmed(f: &mut Features, out: Vec<Effect>, command: Key) -> Map {
    assert!(
        out.iter()
            .any(|e| matches!(e, Effect::Ask("advanced.confirm", _)))
    );
    let answer = Message::Answered("advanced.confirm", ResultOf::Dialog(Outcome::Accept, None));
    map(&one(send(f, answer), command, true))
}

fn reset(f: &mut Features, job: &Map) -> Map {
    let mut out = vec![];
    f.c.cards
        .insert("advanced-resets", object(job, "card").unwrap().clone());
    match get(job, "action") {
        "cancel" | "resume" => {
            let (key, cmd) = if get(job, "action") == "cancel" {
                ("rule.cancel.0", "advanced-reset-cancel")
            } else {
                ("rule.go.0", "advanced-reset-go-on")
            };
            f.c.bind(key, get(job, "rule"));
            f.reset_action(key, &mut out);
            map(&one(out, cmd, true))
        }
        "now" => {
            f.c.bind("family.now.0", "codex 300");
            f.reset_action("family.now.0", &mut out);
            confirmed(f, out, "advanced-credit-now")
        }
        _ => {
            for (k, v) in [
                ("credit.family", "codex 10080"),
                ("credit.ordinal", "1"),
                ("credit.repeat", "every"),
                ("credit.ask", "ask"),
                ("message.family", "codex 300"),
                ("message.ordinal", "3"),
                ("message.conversation", get(job, "thread")),
            ] {
                f.draft.select(k, (v.into(), v.into()));
            }
            typed(f, "message.words", get(job, "words"));
            f.reset_action("reset.add", &mut out);
            confirmed(f, out, "advanced-reset-add")
        }
    }
}

fn report(f: &mut Features, job: &Map) -> Map {
    use car_platform::ui::desktop::Picked;
    let mut out = vec![];
    f.report.built = Some(object(job, "built").unwrap().clone());
    let cmd = match get(job, "action") {
        "build" => {
            typed(f, "report.login", " ExampleUser ");
            f.report_action("report.write", &mut out);
            "advanced-report-build"
        }
        "save" => {
            f.report_action("report.save", &mut out);
            assert!(matches!(out.as_slice(), [Effect::Ask("report.save", _)]));
            f.save_report(
                ResultOf::Windows(Picked::File(get(job, "file").into())),
                &mut out,
            );
            "advanced-report-save"
        }
        "check" => {
            f.report_action("report.check", &mut out);
            "advanced-report-check"
        }
        "job" => {
            f.report.report_started_for_audit("check");
            f.poll_report(2., &mut out);
            return map(&one(out, "advanced-report-job", false));
        }
        _ => {
            f.report.checked = Some(object(job, "checked").unwrap().clone());
            typed(f, "report.word", "send");
            f.report_action("report.send", &mut out);
            "advanced-report-send"
        }
    };
    map(&one(out, cmd, true))
}
