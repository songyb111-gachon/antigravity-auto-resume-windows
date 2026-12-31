use super::*;
mod drafts;

#[test]
fn regression_enter_dismisses_both_kinds_of_question() {
    use car_ui::clock::{Clock, Motion};
    let mut f = Features::default();
    f.c = catalog();
    let mut effects = vec![];
    f.ask(
        "advanced-send-now",
        Map::new(),
        f.c.w("confirm.send_now"),
        "Send".into(),
        &mut effects,
    );
    let mut c = f.c;
    c.adopt(crate::tests::listing());
    c.read_statement("example_feature", crate::tests::statement());
    c.read_statement(
        "early_reset",
        map(r#"{"done":true,"capability":"early_reset"}"#),
    );
    let mut q = crate::arm::Arm::new(&c, "armed", false)
        .question(&c, &Data::default())
        .unwrap();
    for choice in [None, Some((true, "Keep".into()))] {
        q.choice = choice;
        effects.push(q.ask(&c));
    }
    let clock = Clock::new(Motion::Nothing);
    let answers: Vec<_> = effects
        .into_iter()
        .map(|effect| {
            let mut d = build_dialog(effect);
            (d.focus == d.cancel, d.key(&clock, key(13)))
        })
        .collect();
    assert_eq!(answers, vec![(true, Some(Outcome::Cancel)); 3]);
}

pub(crate) fn view(d: &Data, plug: &Advanced, run: impl FnOnce(&mut car_window::page::View<'_>)) {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        clock::{Clock, Motion},
        layout::{Flow, Style},
        theme::{Appearance, Design, Theme},
        tree::{Room, Tree},
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let room = Room {
        width: 960,
        height: 600,
        scale: 1.,
        flow: Flow::of("en"),
    };
    let mut tree = Tree::new(Style::default(), None);
    let host = tree.root();
    let mut nodes = car_window::page::Nodes::default();
    run(&mut car_window::page::View {
        tree: &mut tree,
        host,
        nodes: &mut nodes,
        data: d,
        locale: "en",
        theme: &Theme::new(Appearance::Light, Design::ALL[0], None),
        clock: &clock,
        room,
        measure: car_window::page::measure(&setter, room),
        plug,
    })
}
pub(crate) fn draw(f: &mut Features, d: &Data) {
    view(d, &Advanced::default(), |v| f.build(v))
}
fn dashboard(ids: &[&str]) -> Data {
    let rows=ids.iter().map(|s|format!(r#"{{"interruption_id":"{s}","code":"failed_retryable","capability":"headless_run"}}"#)).collect::<Vec<_>>().join(",");
    data(&format!(
        r#"{{"ok":true,"status":{{"advanced":{{"runs":[{rows}]}}}},"pending":[{rows}],"history":[],"week":{{}}}}"#
    ))
}
#[test]
fn regression_send_only_for_the_displayed_recovery() {
    row_press("send_now", "send.now.0")
}
#[test]
fn regression_stop_only_for_the_displayed_run() {
    row_press("headless_run", "run.stop.0")
}
fn row_press(id: &str, k: &'static str) {
    for latest in [&["b", "a"][..], &["b"][..]] {
        let mut f = feature(id, "unused", "{}");
        draw(&mut f, &dashboard(&["a", "b"]));
        let out = send(&mut f, &dashboard(latest), Message::Press(k));
        if latest.len() == 2 {
            assert_eq!(get(&f.question.unwrap().1, "interruption_id"), "a");
        } else {
            assert!(
                f.question.is_none()
                    && matches!(out.as_slice(), [Effect::Ask("advanced.notice", _)])
            );
        }
    }
}
/// The question before Send now says which conversation it sends to, in every language, as the question before Cancel does:
/// its name, its project where it has none, the start of its id where it has neither; one run in a sentence read from
/// right to left.
#[test]
fn the_question_before_send_now_names_the_conversation() {
    let rows = r#"[{"interruption_id":"a","thread_id":"0a1b2c3d-0001-7000-8000-000000000001","code":"scheduled","name":"Fix the parser"},{"interruption_id":"b","thread_id":"0a1b2c3d-0002-7000-8000-000000000002","code":"scheduled","project":"site"},{"interruption_id":"c","thread_id":"0a1b2c3d-0003-7000-8000-000000000003","code":"scheduled"}]"#;
    let d = data(&format!(
        r#"{{"ok":true,"status":{{}},"pending":{rows},"history":[],"week":{{}}}}"#
    ));
    for locale in car_words::l10n::LOCALES {
        for (at, name) in [
            ("send.now.0", "Fix the parser"),
            ("send.now.1", "site"),
            ("send.now.2", "0a1b2c3d"),
        ] {
            let mut f = feature("send_now", "unused", "{}");
            f.c.words = crate::held_tests::words(locale);
            draw(&mut f, &d);
            f.c.locale = (*locale).into(); // the page took the drawing's
            let mut out = send(&mut f, &d, Message::Press(at));
            let asked = build_dialog(out.remove(0));
            let said = match asked.tree.get::<car_ui::tree::Label>(asked.body) {
                Some(label) => car_ui::tree::Widget::name(label).to_owned(),
                None => asked
                    .tree
                    .get::<car_ui::edit::Editor>(asked.body)
                    .unwrap()
                    .value()
                    .to_owned(),
            };
            let shown = car_words::l10n::embedded(&Value::from(name.to_owned()), locale);
            assert_eq!(said.matches(shown.as_str()).count(), 1, "{locale}: {said}");
            assert!(!said.contains('{'), "{locale}: {said}");
            assert_eq!(
                shown != name,
                ["ar", "fa", "he"].contains(locale),
                "{locale}"
            );
        }
    }
}
#[test]
fn regression_reordered_tasks_profiles_and_rules_keep_identity() {
    let d = Data::default();
    for (cap, cmd, key, raw) in [
        (
            "power_after_tasks",
            "advanced-power-tasks",
            "task.pick.0",
            r#"{"running":[{"thread_id":"a","turn_id":"one"},{"thread_id":"b","turn_id":"two"}]}"#,
        ),
        (
            "account_switch",
            "advanced-accounts",
            "profile.0",
            r#"{"profiles":[{"id":"a"},{"id":"b"}]}"#,
        ),
        (
            "reset_credit",
            "advanced-resets",
            "rule.cancel.0",
            r#"{"rules":[{"rule_id":1,"capability":"reset_credit","state":"held"},{"rule_id":2,"capability":"reset_credit","state":"held"}]}"#,
        ),
        (
            "keep_going",
            "advanced-keep-going",
            "keep.stop.0",
            r#"{"rows":[{"thread_id":"a","state":"on"},{"thread_id":"b","state":"on"}]}"#,
        ),
    ] {
        let mut f = feature(cap, cmd, raw);
        draw(&mut f, &d);
        for (_, v) in f.c.cards.get_mut(cmd).unwrap().iter_mut() {
            if let Value::Array(a) = v {
                a.reverse()
            }
        }
        let actions = calls(send(&mut f, &d, Message::Press(key)));
        match cap {
            "account_switch" => assert!(f.accounts.ticked.contains("a")),
            "power_after_tasks" => assert!(f.draft.ticks.contains("a/one")),
            "reset_credit" => assert_eq!(int(&map(&actions[0].1), "rule"), 1),
            _ => assert_eq!(get(&map(&actions[0].1), "thread_id"), "a"),
        }
    }
}
#[test]
fn regression_saved_selection_updates_standard_actions() {
    use car_ui::{
        access::Act,
        list::{List, providers::Part},
    };
    let plug = Advanced::default();
    plug.lists.shared.replace(ready());
    let mut d = dashboard(&["a"]);
    d.page = "pending".into();
    plug.snapshot(d.snapshot.as_ref());
    let mut book = car_window::page::Book::default();
    view(&d, &plug, |v| {
        book.mount(car_window::pages::STANDARD[1], v);
        book.perform(
            Message::Virtual("records", Act::Choose, Part::Row("a".into())),
            v,
        );
        book.update(v);
        let retry = v.nodes.id("pending.retry").unwrap();
        assert!(v.nodes.stops.contains(&retry));
        plug.lists.shared.borrow_mut().saved = Some("prompt 2".into());
        book.update(v);
        assert_eq!(
            v.tree
                .get::<List>(v.nodes.id("records").unwrap())
                .unwrap()
                .selected()
                .unwrap()
                .key,
            "prompt 2"
        );
        assert!(!v.nodes.stops.contains(&retry));
    });
}
#[test]
fn regression_unbounded_waiting_rows() {
    let ids: Vec<_> = (0..205).map(|n| n.to_string()).collect();
    let d = dashboard(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    let mut f = feature("send_now", "unused", "{}");
    view(&d, &Advanced::default(), |v| {
        f.build(v);
        assert!(v.nodes.id("send.now.204").is_some());
    });
    send(&mut f, &d, Message::Press("send.now.204"));
    assert_eq!(get(&f.question.unwrap().1, "interruption_id"), "204");
}

#[test]
fn regression_power_conditions_belong_to_one_arm() {
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"running":[{"thread_id":"a"}]}"#,
    );
    let d = Data::default();
    f.draft.failed = true;
    f.draft.interrupted = true;
    f.draft.ticks.insert("a".into());
    f.card_read("advanced-power-tasks", Map::new(), &mut vec![]);
    send(
        &mut f,
        &d,
        ok("advanced-power-tasks", r#"{"done":true,"armed":{}}"#),
    );
    assert!(f.draft.ticks.is_empty() && !f.draft.failed && !f.draft.interrupted);
}
#[test]
fn regression_ceiling_does_not_swallow_cancel() {
    let mut f = crate::tests::loaded();
    f.c.list.insert("global_hourly_default".into(), 10.into());
    f.fields.hourly = Some((3, 0.));
    let d = Data::default();
    assert!(matches!(
        send(&mut f, &d, Message::Press("watch")).as_slice(),
        [Effect::Ask("arm", _)]
    ));
    let timer = calls(send(&mut f, &d, Message::Tick));
    send(
        &mut f,
        &d,
        Message::Answered("arm", ResultOf::Dialog(Outcome::Cancel, None)),
    );
    assert!(timer.is_empty());
    assert!(matches!(
        send(&mut f, &d, Message::Press("watch")).as_slice(),
        [Effect::Ask("arm", _)]
    ));
}
#[test]
fn regression_power_phase_rebuilds_on_snapshot() {
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"armed":{}}"#,
    );
    let mut d = data(
        r#"{"ok":true,"pending":[],"history":[],"week":{},"status":{"power_action":{"shown":{"phase":"grace","grace_until":12}}}}"#,
    );
    d.snapshot_revision = 2;
    assert!(
        send(&mut f, &d, Message::Tick)
            .iter()
            .any(|e| matches!(e, Effect::Rebuild))
    );
}
fn draft_editor(s: &State) -> crate::editor::Editor {
    let ed = crate::editor::Editor::open(
        &s.c,
        &s.prompts,
        vec![("aaaaaaaa".into(), "Example".into())],
        None,
        &mut vec![],
    )
    .unwrap();
    ed.draft.borrow_mut().words = "draft".into();
    ed
}
/// Save, as the open dialog hands it to its page.
fn save(ed: &mut crate::editor::Editor, c: &Catalog, d: &Data, out: &mut Vec<Effect>) {
    ed.asked = true;
    let called = Message::Answered("compose", ResultOf::Called);
    let finish = ed.receive(called, c, None, d, out);
    assert!(matches!(finish, crate::editor::Finish::Open));
}
#[test]
fn regression_retry_uses_latest_generation() {
    let mut s = ready();
    let mut ed = draft_editor(&s);
    let d = Data::default();
    let mut out = vec![];
    save(&mut ed, &s.c, &d, &mut out);
    ed.receive(
        ok("advanced-prompt-add", r#"{"refusal":"stale_generation"}"#),
        &s.c,
        None,
        &d,
        &mut out,
    );
    s.c.list.insert("generation".into(), 9.into());
    save(&mut ed, &s.c, &d, &mut out);
    assert_eq!(
        calls(out)
            .iter()
            .map(|a| int(&map(&a.1), "generation"))
            .collect::<Vec<_>>(),
        [3, 9]
    );
}
#[test]
fn regression_unread_listing_keeps_editor() {
    let mut s = ready();
    let mut ed = draft_editor(&s);
    s.c.list.clear();
    let mut out = vec![];
    save(&mut ed, &s.c, &Data::default(), &mut out);
    assert!(out.is_empty(), "the dialog stays, and nothing is asked for");
    assert_eq!(ed.draft.borrow().words, "draft");
}
#[test]
fn regression_schedule_cannot_replace_an_editor_waiting_for_find() {
    let mut bar = crate::schedule::Bar::new(true);
    bar.shared.replace(ready());
    let d = Data::default();
    send(&mut bar, &d, Message::Press("schedule.add"));
    assert!(send(&mut bar, &d, Message::Press("schedule.add")).is_empty());
    let mut f = feature("prompt_queue", "advanced-prompts", r#"{"done":true}"#);
    send(&mut f, &d, Message::Press("queue.add"));
    let draft = f.editor.as_ref().unwrap().draft.clone();
    draft.borrow_mut().next = Some(crate::editor::Step::Find);
    draft.borrow_mut().words = "draft".into();
    send(&mut f, &d, Message::Answered("compose", ResultOf::Called));
    assert!(send(&mut f, &d, Message::Press("queue.add")).is_empty());
    assert_eq!(f.editor.unwrap().draft.borrow().words, "draft");
}
#[test]
fn regression_find_distinguishes_same_names() {
    let mut s = ready();
    s.names.push(("aaaaaaaa".into(), "Example".into()));
    s.remember(("bbbbbbbb2".into(), "Example".into()));
    assert_eq!(s.name("bbbbbbbb2"), "Example (bbbbbbbb)");
}
#[test]
fn regression_pending_reads_badge_changes_once() {
    let mut bar = crate::schedule::Bar::new(true);
    bar.shared.replace(ready());
    let mut d =
        data(r#"{"ok":true,"pending":[],"history":[],"week":{},"status":{"advanced":{"on":1}}}"#);
    d.snapshot_revision = 1;
    assert_eq!(
        calls(send(&mut bar, &d, Message::Tick)),
        [("advanced-list".into(), "{}".into())]
    );
    send(
        &mut bar,
        &d,
        ok(
            "advanced-list",
            r#"{"done":true,"generation":7,"capabilities":[{"id":"prompt_queue","state":"armed"}]}"#,
        ),
    );
    d.snapshot_revision = 2;
    assert!(calls(send(&mut bar, &d, Message::Tick)).is_empty());
    assert_eq!(bar.shared.borrow().c.generation(), Value::from(7));
}

#[test]
fn scheduled_weekly_edit_preserves_the_next_date_and_version() {
    let s = ready();
    let row = map(
        r#"{"state":"waiting","prompt_id":3,"thread_id":"t","trigger":"recurring","every":"week","words":"old","occurrences":4,"due_at":1800604800,"sent_count":1}"#,
    );
    let mut draft = crate::editor::Draft::new(&s.c, &s.prompts, vec![], Some(&row)).unwrap();
    draft.words = "new".into();
    let (_, args) = draft.command(1800000000., Value::from(7)).unwrap();
    assert_eq!(car_window::display::number(&args, "at"), 1800604800.);
    assert_eq!(args["revision"], Value::Object(row));
    draft.hour = (draft.hour + 1) % 24;
    let (_, args) = draft.command(1800000000., Value::from(7)).unwrap();
    assert!(car_window::display::number(&args, "at") < 1800200000.);
}

#[test]
fn scheduled_pending_notices_changes_with_the_same_count() {
    let mut s = ready();
    s.status = map(r#"{"prompts":1,"prompt_revision":1}"#);
    assert!(s.counts_changed());
    assert!(!s.counts_changed());
    s.status.insert("prompt_revision".into(), Value::from(2));
    assert!(s.counts_changed());
}

#[test]
fn scheduled_add_retries_use_one_request_id() {
    let s = ready();
    let new = || {
        let mut draft =
            crate::editor::Draft::new(&s.c, &s.prompts, vec![("t".into(), "T".into())], None)
                .unwrap();
        draft.words = "save".into();
        draft
    };
    let id = |d: &crate::editor::Draft| {
        get(
            &d.command(1800000000., Value::from(7)).unwrap().1,
            "request_id",
        )
        .to_owned()
    };
    let draft = new();
    assert_eq!(id(&draft).len(), 32);
    assert_eq!(id(&draft), id(&draft));
    assert_ne!(id(&draft), id(&new()));
}
#[test]
fn regression_chat_survives_an_unread_listing() {
    let mut p = chat();
    let mut d = Data::default();
    d.page = "chat".into();
    p.warm.refresh(&mut vec![]);
    send(&mut p, &d, ok("advanced-list", "{}"));
    assert!(!p.ready());
    p.warm.refresh(&mut vec![]);
    send(
        &mut p,
        &d,
        ok(
            "advanced-list",
            r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"armed"}]}"#,
        ),
    );
    assert!(p.ready() && p.view.is_some());
}
#[test]
fn regression_late_chat_off_leaves_pending_alone() {
    let mut p = chat();
    let mut d = Data::default();
    d.page = "pending".into();
    p.warm.refresh(&mut vec![]);
    let off = r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"off"}]}"#;
    assert!(
        !send(&mut p, &d, ok("advanced-list", off))
            .iter()
            .any(|e| matches!(e, Effect::Show(_)))
    );
}

/// History with completed messages and no finished recovery: the button is on, asks with their count and deletes them.
#[test]
fn clear_with_completed_messages_alone_asks_and_clears_them() {
    use car_ui::{
        controls::{Ability, Control, button::Button},
        tree::Widget,
    };
    let plug = Advanced::default();
    plug.lists.shared.replace(ready());
    let mut d = data(r#"{"ok":true,"status":{},"pending":[],"history":[],"week":{}}"#);
    d.page = "history".into();
    plug.snapshot(d.snapshot.as_ref());
    let mut book = car_window::page::Book::default();
    view(&d, &plug, |v| {
        book.mount(car_window::pages::STANDARD[2], v);
        book.update(v);
        let id = v.nodes.id("history.clear").unwrap();
        let button = v.tree.get::<car_ui::chrome::Spoken<Button>>(id).unwrap();
        assert_eq!(button.0.touch().ability(), Ability::Ready);
        book.send(Message::Press("history.clear"), v.data);
        book.update(v);
        book.send(Message::Tick, v.data);
    });
    book.flush(&mut d, 0);
    let (page, key, ask) = book.dialogs.pop_front().expect("it asks");
    assert_eq!(key, "schedule.clear");
    let q = build_dialog(Effect::Ask(key, ask));
    assert_eq!(
        q.tree.get::<car_ui::tree::Label>(q.body).unwrap().name(),
        catalog().fill("confirm.clear", "n", 1)
    );
    d.drain();
    book.deliver(
        page,
        Message::Answered(key, ResultOf::Dialog(Outcome::Accept, None)),
        &d,
    );
    book.flush(&mut d, 0);
    let sent: Vec<_> = d
        .drain()
        .into_iter()
        .map(|(_, c)| (c.command, c.argument))
        .collect();
    assert_eq!(
        sent,
        [(
            "advanced-prompts-clear-done".to_owned(),
            r#"{"prompts":[5],"generation":4}"#.to_owned()
        )]
    );
}
#[test]
fn a_find_that_is_out_leaves_the_page_its_reads() {
    let d = Data::default();
    let mut f = feature("reset_message", "advanced-resets", "{}");
    f.shared = Some(Default::default());
    // The composer's own Find is out, asked for from the other card.
    f.editor = Some(draft_editor(&ready()));
    f.editor.as_ref().unwrap().draft.borrow_mut().next = Some(crate::editor::Step::Find);
    send(&mut f, &d, Message::Answered("compose", ResultOf::Called));
    let tag = |out: &[Effect]| -> Vec<&str> {
        let tags = out.iter().filter_map(|e| match e {
            Effect::Call(tag, ..) => Some(*tag),
            _ => None,
        });
        tags.collect()
    };
    let out = send(&mut f, &d, Message::Press("reset.find"));
    assert_eq!(tag(&out), [crate::page::FIND]);
    // The page reads on, and a second press asks for nothing more.
    assert!(send(&mut f, &d, Message::Press("reset.find")).is_empty());
    let mut next = vec![];
    f.refresh(&mut next);
    assert_eq!(calls(next)[0].0, "advanced-list");
    // Each answer goes to the one that asked.
    let found = r#"{"done":true,"conversations":[{"name":"One","thread_id":"a"}]}"#;
    let asked = |out: Vec<Effect>| -> Vec<&str> {
        let keys = out.iter().filter_map(|e| match e {
            Effect::Ask(key, _) | Effect::Over(key, _) => Some(*key),
            _ => None,
        });
        keys.collect()
    };
    let own = send(&mut f, &d, ok(crate::editor::FIND, found));
    assert_eq!(asked(own), ["compose.find"]);
    let page = send(&mut f, &d, ok(crate::page::FIND, found));
    assert_eq!(asked(page), ["reset.find"]);
    assert!(!send(&mut f, &d, Message::Press("reset.find")).is_empty());
}
#[test]
fn an_action_the_window_never_took_does_not_hold_the_page() {
    let d = Data::default();
    let mut f = feature("send_now", "unused", "{}");
    let off = send(&mut f, &d, Message::Press("turn_off"));
    assert_eq!(calls(off)[0].0, "advanced-disarm");
    // One tick may come in the turn it was asked for in.
    assert!(
        send(&mut f, &d, Message::Tick)
            .iter()
            .all(|e| !matches!(e, Effect::Rebuild))
    );
    assert!(calls(send(&mut f, &d, Message::Press("turn_off"))).is_empty());
    send(&mut f, &d, Message::Tick);
    let again = send(&mut f, &d, Message::Press("turn_off"));
    assert_eq!(calls(again)[0].0, "advanced-disarm");
}
#[test]
fn a_message_due_today_has_no_date_after_a_snapshot_or_a_listing() {
    let now = crate::figures::today().now;
    let plug = Advanced::default();
    let mut s = ready();
    s.resets = Map::new();
    s.prompts = fields([(
        "prompts",
        Value::Array(vec![
            fields([
                ("state", "waiting".into()),
                ("prompt_id", 2.into()),
                ("trigger", "at_time".into()),
                ("due_at", now.into()),
            ])
            .into(),
        ]),
    )]);
    let mut d = Data::default();
    d.now = now;
    s.rebuild(&d);
    let due = s.pending[0]["row_cells"].clone();
    assert_eq!(s.pending[0].get("eligible_at"), Some(&Value::from(now)));
    plug.lists.shared.replace(s);
    plug.snapshot(None);
    assert_eq!(plug.lists.shared.borrow().pending[0]["row_cells"], due);
    plug.adopt_listing(&map(
        r#"{"done":true,"capabilities":[{"id":"prompt_queue","state":"armed"}]}"#,
    ));
    assert_eq!(plug.lists.shared.borrow().pending[0]["row_cells"], due);
}
#[test]
fn a_chat_answer_is_kept_while_the_features_cannot_be_read() {
    let list = r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"armed"}]}"#;
    let answer = r#"{"done":true,"words_limit":100}"#;
    let mut d = Data::default();
    d.page = "chat".into();
    let start = || {
        let mut p = chat();
        p.view = None;
        p.reading = p.thread.clone();
        p.warm.refresh(&mut vec![]);
        p
    };
    // Answered while the features are away.
    let mut p = start();
    send(&mut p, &d, ok("advanced-list", "{}"));
    send(&mut p, &d, ok("advanced-chat-read", answer));
    p.warm.refresh(&mut vec![]);
    send(&mut p, &d, ok("advanced-list", list));
    assert!(p.view.is_some());
    // Lost with them: asked for again when they are back.
    let mut p = start();
    send(&mut p, &d, ok("advanced-list", "{}"));
    send(&mut p, &d, ok("advanced-chat-read", "{}"));
    p.warm.refresh(&mut vec![]);
    let out = calls(send(&mut p, &d, ok("advanced-list", list)));
    assert!(out.iter().any(|(k, _)| k == "advanced-chat-read"));
    // Off, it is dropped.
    let mut p = start();
    let off = r#"{"done":true,"capabilities":[{"id":"codex_chat","state":"off"}]}"#;
    send(&mut p, &d, ok("advanced-list", off));
    send(&mut p, &d, ok("advanced-chat-read", answer));
    assert!(p.view.is_none());
}

#[test]
fn scheduled_picture_keeps_the_selection_when_the_source_changes() {
    let s = ready();
    let mut draft = crate::editor::Draft::new(&s.c, &s.prompts, vec![], None).unwrap();
    let folder = crate::pictures::tests::Folder::new("selected");
    let path = folder.file("picked.gif", b"GIF89a-original");
    draft.add(&s.c, std::slice::from_ref(&path));
    std::fs::write(&path, b"GIF89a-different").unwrap();
    let copy = get(&draft.images[0].said, "path");
    assert_eq!(std::fs::read(copy).unwrap(), b"GIF89a-original");
}
