use crate::{arm::Arm, model::*, page::Features};
use car_machine::json::{self, Map, Value};
use car_surface::wire::Reply;
use car_ui::dialog::Outcome;
use car_window::page::Key;
use car_window::{
    bridge::Mode,
    data::Data,
    page::{Effect, Message, Page, ResultOf, Work},
};

pub fn map(raw: &str) -> Map {
    let Ok(m) = json::from_str(raw).unwrap().into_object() else {
        panic!()
    };
    m
}
pub fn english() -> Map {
    map(include_str!(
        "../../../../src/codex_auto_resume_advanced/locales/en.json"
    ))
}
pub fn listing() -> Map {
    map(
        r#"{"done":true,"generation":7,"capabilities":[{"id":"example_feature","state":"off","requires_off":["early_reset"]},{"id":"early_reset","state":"shadow","stored":"shadow"}]}"#,
    )
}
pub fn statement() -> Map {
    map(
        r#"{"done":true,"capability":"example_feature","revision":3,"engine_version":"1.2","warnings":{"items":[{"warning":"first","text":"A"},{"warning":"second","text":"B"}]},"fields":[{"title":"What","text":"Description"}]}"#,
    )
}
fn send(f: &mut Features, msg: Message) -> Vec<Effect> {
    let mut out = vec![];
    f.receive(msg, &Data::default(), &mut out);
    out
}
fn reply(f: &mut Features, k: Key, m: Map) -> Vec<Effect> {
    send(
        f,
        Message::Reply(k, Ok(Reply::Ok(fields([("result", m.into())])))),
    )
}
fn one(out: Vec<Effect>, command: Key, action: bool) -> String {
    let calls: Vec<_> = out
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Call(key, call, work) => {
                assert_eq!(key, command);
                assert_eq!(call.command, key);
                assert_eq!(call.mode, Mode::Edition { action });
                assert_eq!(work == Work::Action, action);
                Some(call.argument)
            }
            _ => None,
        })
        .collect();
    assert_eq!(calls.len(), 1, "{command}");
    calls.into_iter().next().unwrap()
}
pub fn loaded() -> Features {
    let mut f = Features::default();
    f.c.locale = "ko".into();
    assert_eq!(
        one(send(&mut f, Message::Shown), "advanced-words", false),
        r#"{"locale":"ko"}"#
    );
    assert_eq!(
        one(
            reply(
                &mut f,
                "advanced-words",
                fields([("done", true.into()), ("words", english().into())])
            ),
            "advanced-list",
            false
        ),
        "{}"
    );
    assert_eq!(
        one(
            reply(&mut f, "advanced-list", listing()),
            "advanced-statement",
            false
        ),
        r#"{"capability":"example_feature","locale":"ko"}"#
    );
    assert_eq!(
        one(
            reply(&mut f, "advanced-statement", statement()),
            "advanced-watch-log",
            false
        ),
        r#"{"capability":"example_feature"}"#
    );
    reply(&mut f, "advanced-watch-log", Map::new());
    f
}
#[test]
fn dependent_proofs_use_the_displayed_revision_and_reask_after_refusal() {
    let mut f = loaded();
    assert_eq!(
        one(
            send(&mut f, Message::Press("turn_on")),
            "advanced-statement",
            false
        ),
        r#"{"capability":"early_reset","locale":"ko"}"#
    );
    let proof = map(r#"{"done":true,"capability":"early_reset","revision":4}"#);
    let asks = reply(&mut f, "advanced-statement", proof);
    assert!(asks.iter().any(|e| matches!(e, Effect::Ask("arm", _))));
    let accept = || Message::Answered("arm", ResultOf::Dialog(Outcome::Accept, Some(true)));
    let arg = one(send(&mut f, accept()), "advanced-arm", true);
    assert_eq!(
        arg,
        r#"{"capability":"example_feature","state":"armed","revision":3,"generation":7,"engine_version":"1.2","warnings":["first","second"],"also":[{"capability":"early_reset","revision":4,"engine_version":null,"warnings":[]}],"keep_on":true}"#
    );
    assert!(send(&mut f, accept()).is_empty());
    assert_eq!(
        one(
            reply(
                &mut f,
                "advanced-arm",
                map(r#"{"refusal":"requirement_refused"}"#)
            ),
            "advanced-list",
            false
        ),
        "{}"
    );
    assert!(!f.c.statements.contains_key("early_reset"));
    assert_eq!(get(f.c.row().unwrap(), "state"), "off");
    reply(&mut f, "advanced-list", listing());
    reply(&mut f, "advanced-statement", statement());
    one(
        reply(&mut f, "advanced-watch-log", Map::new()),
        "advanced-statement",
        false,
    );
    let effects = reply(&mut f, "advanced-statement", Map::new());
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Ask("advanced.notice", _)))
    );
    assert!(!effects.iter().any(|e| matches!(e, Effect::Call(..))));
}
#[test]
fn forced_shadow_stored_off_and_mismatched_statement() {
    let mut f = loaded();
    f.c.list
        .insert("policy".into(), map(r#"{"force_shadow":true}"#).into());
    assert!(send(&mut f, Message::Press("turn_on")).is_empty());
    assert!(f.c.allowed("watch"));
    assert!(!f.c.allowed("turn_off"));
    f.c.list
        .insert("policy".into(), map(r#"{"allowed":[]}"#).into());
    assert!(!f.c.allowed("watch"));
    f.c.select("early_reset".into());
    f.c.read_statement("early_reset", statement());
    assert!(f.c.statement().is_none());
    assert!(f.c.allowed("turn_off"));
    one(
        send(&mut f, Message::Press("turn_off")),
        "advanced-disarm",
        true,
    );
}
#[test]
fn failed_here_does_not_accept_a_tick_and_watch_has_no_dependencies() {
    let mut f = loaded();
    let mut s = statement();
    s.insert(
        "warnings".into(),
        map(r#"{"items":[{"warning":"failed_here"}]}"#).into(),
    );
    f.c.read_statement("example_feature", s);
    f.c.read_statement(
        "early_reset",
        map(r#"{"done":true,"capability":"early_reset"}"#),
    );
    for state in ["armed", "shadow"] {
        let q = Arm::new(&f.c, state, false)
            .question(&f.c, &Data::default())
            .unwrap();
        assert!(!q.accepted(Some(true)).contains_key("keep_on"));
        assert_eq!(q.args.contains_key("also"), state == "armed");
        assert!(q.body.contains("Description"));
    }
}

#[test]
fn a_changing_statement_can_only_be_confirmed_three_times() {
    let mut f = loaded();
    for i in 0..3 {
        if i == 0 {
            send(&mut f, Message::Press("watch"));
        }
        let a = one(
            send(
                &mut f,
                Message::Answered("arm", ResultOf::Dialog(Outcome::Accept, None)),
            ),
            "advanced-arm",
            true,
        );
        assert_eq!(int(&map(&a), "revision"), 3 + i);
        assert!(!a.contains("keep_on"));
        one(
            reply(
                &mut f,
                "advanced-arm",
                map(r#"{"done":false,"refusal":"stale_revision"}"#),
            ),
            "advanced-list",
            false,
        );
        reply(&mut f, "advanced-list", listing());
        let mut s = statement();
        s.insert("revision".into(), (4 + i).into());
        reply(&mut f, "advanced-statement", s);
        let more = reply(&mut f, "advanced-watch-log", Map::new());
        assert_eq!(
            more.iter().any(|e| matches!(e, Effect::Ask("arm", _))),
            i < 2
        );
    }
    assert!(f.note.is_empty());
}
#[test]
fn changing_selection_during_a_read_never_shows_the_previous_rows_answer() {
    let mut f = loaded();
    let mut out = vec![];
    f.refresh(&mut out);
    reply(&mut f, "advanced-list", listing());
    f.open("early_reset".into(), &mut out);
    one(
        reply(&mut f, "advanced-statement", statement()),
        "advanced-list",
        false,
    );
    assert!(f.c.statement().is_none());
    let args = one(
        reply(&mut f, "advanced-list", listing()),
        "advanced-statement",
        false,
    );
    assert_eq!(get(&map(&args), "capability"), "early_reset");
}
#[test]
fn rules_samples_then_watch_and_actions_skip_watch() {
    for kind in ["action", "feature"] {
        let mut f = loaded();
        let mut out = vec![];
        f.refresh(&mut out);
        let mut l = listing();
        let Some(Value::Array(rows)) = l.get_mut("capabilities") else {
            panic!()
        };
        let Value::Object(m) = &mut rows[0] else {
            panic!()
        };
        m.insert("kind".into(), kind.into());
        m.insert("samples".into(), true.into());
        m.insert("rules_editor".into(), true.into());
        reply(&mut f, "advanced-list", l);
        one(
            reply(&mut f, "advanced-statement", statement()),
            "advanced-rules",
            false,
        );
        one(
            reply(&mut f, "advanced-rules", Map::new()),
            "advanced-samples",
            false,
        );
        let last = reply(&mut f, "advanced-samples", Map::new());
        if kind == "action" {
            assert!(!last.iter().any(|e| matches!(e, Effect::Call(..))))
        } else {
            one(last, "advanced-watch-log", false);
        }
    }
}

#[test]
fn option_refusal_leaves_the_accepted_choice() {
    let mut f = loaded();
    let row = map(
        r#"{"id":"window_anchor","state":"off","options":[{"key":"anchor_after_reset"},{"key":"attempts","choices":[1,3],"value":1}]}"#,
    );
    let mut l = listing();
    l.insert("capabilities".into(), vec![Value::from(row.clone())].into());
    f.c.adopt(l);
    let mut out = vec![];
    crate::work_tests::draw(&mut f, &Data::default());
    f.choose("choice.0", None, &mut out);
    assert_eq!(
        one(out, "advanced-option", true),
        r#"{"capability":"window_anchor","key":"anchor_after_reset","value":2,"generation":7}"#
    );
    let result = reply(
        &mut f,
        "advanced-option",
        map(r#"{"refusal":"option_invalid"}"#),
    );
    assert!(
        result
            .iter()
            .any(|e| matches!(e, Effect::Ask("advanced.notice", _)))
    );
    assert_eq!(f.c.row(), Some(&row));
}
#[test]
fn ceiling_debounce_and_rule_shape() {
    let mut f = loaded();
    f.c.list.insert("global_hourly_default".into(), 10.into());
    f.fields.hourly = Some((3, 0.7));
    let mut out = vec![];
    f.hourly(0.69, &mut out);
    assert!(out.is_empty());
    f.hourly(0.7, &mut out);
    assert_eq!(
        one(out, "advanced-ceiling", true),
        r#"{"global_hourly":3,"generation":7}"#
    );
    assert_eq!(f.rule_args().unwrap_err(), "refused.rule_shape");
    for (k, s) in [
        ("rule.tag", "Test2"),
        ("rule.from", "100"),
        ("rule.to", "599"),
    ] {
        let e = f.fields.field(k, k, car_ui::edit::Kind::Line, 64, s);
        f.fields.edits.insert(k, e);
    }
    assert_eq!(int(&f.rule_args().unwrap(), "status_to"), 599);
    f.fields.edits.remove("rule.from");
    assert_eq!(f.rule_args().unwrap_err(), "refused.rule_range");
}

fn special(id: &str) -> Features {
    let mut f = loaded();
    let mut out = vec![];
    f.open(id.into(), &mut out);
    let row = fields([("id", id.into()), ("state", "armed".into())]);
    let list = fields([
        ("done", true.into()),
        ("generation", 6.into()),
        ("capabilities", vec![row.into()].into()),
    ]);
    one(
        reply(&mut f, "advanced-list", list),
        "advanced-statement",
        false,
    );
    let s = fields([("done", true.into()), ("capability", id.into())]);
    one(
        reply(&mut f, "advanced-statement", s),
        "advanced-watch-log",
        false,
    );
    f
}
fn accept(f: &mut Features) -> Vec<Effect> {
    send(
        f,
        Message::Answered("advanced.confirm", ResultOf::Dialog(Outcome::Accept, None)),
    )
}
#[test]
fn saved_first_then_current_and_delete_stops_on_first_refusal() {
    let mut f = special("account_switch");
    one(
        reply(&mut f, "advanced-watch-log", Map::new()),
        "advanced-accounts",
        false,
    );
    let profiles =
        map(r#"{"done":true,"store":"usable","profiles":[{"id":"first"},{"id":"second"}]}"#);
    one(
        reply(&mut f, "advanced-accounts", profiles),
        "advanced-account",
        false,
    );
    reply(
        &mut f,
        "advanced-account",
        map(r#"{"done":true,"button":true,"restart":"ask","busy":["hold"]}"#),
    );
    assert!(send(&mut f, Message::Press("restart.now")).is_empty());
    crate::work_tests::draw(&mut f, &Data::default());
    for key in ["profile.0", "profile.1", "accounts.delete"] {
        send(&mut f, Message::Press(key));
    }
    assert_eq!(
        one(accept(&mut f), "advanced-accounts-delete", true),
        r#"{"id":"first"}"#
    );
    one(
        reply(
            &mut f,
            "advanced-accounts-delete",
            map(r#"{"refusal":"account_in_use"}"#),
        ),
        "advanced-accounts",
        false,
    );
    assert!(f.accounts.deletes.is_empty());
}
#[test]
fn wordings_follow_the_log_and_blank_is_json_null() {
    let mut f = special("usage_wrap_up");
    assert_eq!(
        one(
            reply(&mut f, "advanced-watch-log", Map::new()),
            "advanced-wordings",
            false
        ),
        r#"{"capability":"usage_wrap_up"}"#
    );
    reply(
        &mut f,
        "advanced-wordings",
        map(r#"{"done":true,"limit":100}"#),
    );
    assert_eq!(
        one(
            send(&mut f, Message::Press("save.five")),
            "advanced-wording",
            true
        ),
        r#"{"capability":"usage_wrap_up","key":"wrap_custom_five_hour","words":null,"generation":6}"#
    );
}

#[test]
fn report_repeats_the_checked_writes_once_and_only_after_the_exact_word() {
    use car_ui::edit::{Kind, TextField};
    let mut f = Features::default();
    f.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"compat_report","state":"shadow","kind":"action"}]}"#,
    ));
    let mut login = f.fields.field("report.login", "", Kind::Line, 64, "");
    login.load(" ExampleUser ");
    f.fields.edits.insert("report.login", login);
    assert_eq!(
        one(
            send(&mut f, Message::Press("report.write")),
            "advanced-report-build",
            true
        ),
        r#"{"login":"ExampleUser"}"#
    );
    fn job(f: &mut Features, k: Key, m: Map) {
        reply(f, k, map(r#"{"done":true,"job":"1"}"#));
        let mut out = vec![];
        f.poll_report(0., &mut out);
        assert!(out.is_empty());
        f.poll_report(1., &mut out);
        f.poll_report(2., &mut out);
        assert_eq!(one(out, "advanced-report-job", false), r#"{"job":"1"}"#);
        reply(f, "advanced-report-job", m);
    }
    job(
        &mut f,
        "advanced-report-build",
        map(r#"{"status":"built","sha256":"digest"}"#),
    );
    assert!(send(&mut f, Message::Press("report.check")).is_empty());
    f.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"compat_report","state":"armed","kind":"action"}]}"#,
    ));
    assert_eq!(
        one(
            send(&mut f, Message::Press("report.check")),
            "advanced-report-check",
            true
        ),
        r#"{"sha256":"digest"}"#
    );
    job(
        &mut f,
        "advanced-report-check",
        map(r#"{"status":"checked","writes":[{"kind":"file","name":"example"}]}"#),
    );
    for word in ["Send", "send ", " send", "send"] {
        let mut e = f.fields.field("report.word", "", Kind::Line, 64, "");
        e.load(word);
        f.fields.edits.insert("report.word", e);
        let out = send(&mut f, Message::Press("report.send"));
        if word != "send" {
            assert!(out.is_empty());
            continue;
        }
        assert_eq!(
            one(out, "advanced-report-send", true),
            r#"{"sha256":"digest","writes":[{"kind":"file","name":"example"}],"word":"send"}"#
        );
    }
    job(
        &mut f,
        "advanced-report-send",
        map(r#"{"status":"partial","written":[{"kind":"file"}]}"#),
    );
    assert!(f.report.checked.is_none());
    assert_eq!(f.fields.value("report.word"), "");
    assert_eq!(get(f.report.last.as_ref().unwrap(), "status"), "partial");
}

#[test]
fn kept_reads_follow_the_log_with_the_exact_commands_and_arguments() {
    for (id, cmd) in [
        ("push_notices", "advanced-courier"),
        ("usage_analytics", "advanced-analytics"),
        ("account_auto_switch", "advanced-accounts"),
        ("fleet_view", "advanced-fleet"),
        ("local_api", "advanced-api"),
        ("telegram_remote", "advanced-remote-pair-state"),
    ] {
        let mut f = special(id);
        assert_eq!(
            one(reply(&mut f, "advanced-watch-log", Map::new()), cmd, false),
            "{}"
        );
        let kept = map(include_str!("audit.json"));
        let answer = car_window::display::object(&kept, cmd)
            .cloned()
            .unwrap_or_else(|| map(r#"{"done":true}"#));
        assert!(
            reply(&mut f, cmd, answer)
                .iter()
                .all(|e| !matches!(e, Effect::Call(..)))
        );
        assert!(f.c.cards.contains_key(cmd));
    }
}
#[test]
fn feed_is_read_once_even_if_two_pages_adopt_the_listing() {
    let shared = std::rc::Rc::default();
    let mut calls = vec![];
    for state in ["shadow", "armed", "armed"] {
        let mut f = loaded();
        f.feed = std::rc::Rc::clone(&shared);
        f.refresh(&mut vec![]);
        let listing = map(&format!(
            r#"{{"done":true,"capabilities":[{{"id":"status_feed","state":"{state}"}}]}}"#
        ));
        for effect in reply(&mut f, "advanced-list", listing) {
            if let Effect::Call(k, c, Work::Read) = effect {
                calls.push((k, c.argument))
            }
        }
    }
    let commands: Vec<_> = calls.iter().map(|item| item.0).collect();
    assert_eq!(
        commands,
        [
            "advanced-statement",
            "advanced-feed-refresh",
            "advanced-statement",
            "advanced-statement"
        ]
    );
    assert_eq!(calls[1].1, "{}");
    for (answer, key) in [
        (
            r#"{"word":"degraded","codex_word":"outage"}"#,
            Some("feed.outage"),
        ),
        (
            r#"{"reached":false,"word":"outage"}"#,
            Some("accounts.unread"),
        ),
        (r#"{"codex_word":"degraded"}"#, Some("feed.degraded")),
        (r#"{"word":"operational"}"#, None),
    ] {
        assert_eq!(crate::courier::feed_status(&map(answer)), key)
    }
}
#[test]
fn refused_courier_save_reads_only_the_channel_status_and_leaves_empty_boxes() {
    let mut f = special("push_notices");
    reply(&mut f, "advanced-watch-log", Map::new());
    reply(
        &mut f,
        "advanced-courier",
        map(r#"{"done":true,"channels":[{"channel":"telegram","saved":false}]}"#),
    );
    let e = f.fields.field(
        "telegram.token",
        "",
        car_ui::edit::Kind::Password,
        512,
        "  example  ",
    );
    f.fields.edits.insert("telegram.token", e);
    let request = one(
        send(&mut f, Message::Press("save.telegram")),
        "advanced-courier-save",
        true,
    );
    let sent = map(&request);
    assert!(
        get(&sent, "token") == "example" && get(&sent, "channel") == "telegram" && sent.len() == 2
    );
    let refusal = map(r#"{"done":false,"refusal":"secret_unavailable"}"#);
    assert_eq!(
        one(
            reply(&mut f, "advanced-courier-save", refusal),
            "advanced-courier",
            false
        ),
        "{}"
    );
    assert!(f.fields.edits.is_empty());
}

#[test]
fn regression_hidden_channel_drops_its_credentials() {
    use car_ui::edit::Kind;
    for lost in [
        "off",
        "missing",
        "failed",
        "hidden",
        "advanced-disarm",
        "advanced-disarm-all",
    ] {
        let mut f = special("push_notices");
        reply(&mut f, "advanced-watch-log", Map::new());
        reply(
            &mut f,
            "advanced-courier",
            map(r#"{"done":true,"channels":[{"channel":"telegram"},{"channel":"webhook"}]}"#),
        );
        for key in [
            "telegram.token",
            "webhook.url",
            "webhook.token",
            "email.password",
            "ntfy.url",
        ] {
            let e = f.fields.field(key, "", Kind::Password, 512, "example");
            f.fields.edits.insert(key, e);
        }
        f.courier.code = Some("example".into());
        if lost == "hidden" {
            f.hidden()
        } else if lost.starts_with("advanced-") {
            f.act(lost, f.c.capability(), &mut vec![]);
            reply(&mut f, lost, map(r#"{"done":true}"#));
        } else if lost == "off" {
            f.refresh(&mut vec![]);
            reply(
                &mut f,
                "advanced-list",
                map(r#"{"done":true,"capabilities":[{"id":"push_notices","state":"off"}]}"#),
            );
        } else {
            f.card_read("advanced-courier", Map::new(), &mut vec![]);
            reply(
                &mut f,
                "advanced-courier",
                if lost == "missing" {
                    map(r#"{"done":true,"channels":[]}"#)
                } else {
                    Map::new()
                },
            );
        }
        assert!(
            f.fields.edits.is_empty() && f.courier.code.is_none(),
            "{lost}"
        );
    }
}

mod requests;
