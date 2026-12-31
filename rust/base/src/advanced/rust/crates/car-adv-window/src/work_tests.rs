use crate::{
    Advanced,
    lists::State,
    model::*,
    page::Features,
    tests::{english, map},
};
use car_machine::json::Map;
use car_machine::json::{self, Value};
use car_surface::wire::{Dashboard, PendingRow, Reply};
use car_ui::dialog::Outcome;
use car_ui::edit::TextField;
use car_window::{
    data::Data,
    page::{Effect, Message, Page, ResultOf},
    plug::{ListKind, WindowPlug},
};

fn data(raw: &str) -> Data {
    let mut d = Data::default();
    d.snapshot = Some(Dashboard::read(json::from_str(raw).unwrap()).unwrap());
    d
}
fn send(p: &mut dyn Page, d: &Data, m: Message) -> Vec<Effect> {
    let mut out = vec![];
    p.receive(m, d, &mut out);
    out
}
fn ok(k: &'static str, s: &str) -> Message {
    Message::Reply(k, Ok(Reply::Ok(fields([("result", map(s).into())]))))
}
fn calls(out: Vec<Effect>) -> Vec<(String, String)> {
    out.into_iter()
        .filter_map(|e| {
            if let Effect::Call(_, c, _) = e {
                Some((c.command, c.argument))
            } else {
                None
            }
        })
        .collect()
}
fn catalog() -> Catalog {
    Catalog {
        words: english(),
        locale: "en".into(),
        ..Default::default()
    }
}
fn ready() -> State {
    let mut s = State {
        c: catalog(),
        ..Default::default()
    };
    s.c.adopt(map(
        r#"{"done":true,"generation":3,"capabilities":[{"id":"prompt_queue","state":"armed"}]}"#,
    ));
    s.prompts = map(
        r#"{"generation":4,"prompts":[{"state":"held","prompt_id":6,"reason":"withdraw_refused","images":[{}]},{"state":"waiting","prompt_id":2,"trigger":"after_turn"},{"completed":true,"reason":"delivered","finished_at":7,"prompt_id":5}],"steers":[{"steer_id":8,"created_at":9,"state":"unconfirmed","words":"abc\ndef"}]}"#,
    );
    s.resets = map(
        r#"{"rules":[{"rule_id":1,"state":"counting","ordinal":3,"minutes":300,"counted":2},{"rule_id":2,"state":"cancelled"}]}"#,
    );
    s.rebuild(&Data::default());
    s
}
#[test]
fn joined_keys_states_and_history_order() {
    let a = Advanced::default();
    a.lists.shared.replace(ready());
    for (kind, keys) in [
        (ListKind::Pending, vec!["rule 1", "prompt 6", "prompt 2"]),
        (ListKind::History, vec!["steer 8", "done 5"]),
    ] {
        let ext = a.list_ext(kind).unwrap();
        let mut rows = vec![];
        ext.join(&mut rows);
        assert_eq!(rows.len(), keys.len());
        for (row, key) in rows.iter().zip(keys) {
            let m = row.record().to_row();
            assert_eq!(get(m, "row_key"), key);
            assert!(!m.contains_key("interruption_id"));
            let mut cells = vec![String::new(); 6];
            ext.cells(row, &mut cells);
            assert!(!cells[1].is_empty() && !cells[2].is_empty());
            match key {
                "rule 1" => assert!(cells[1].contains("2 of 3")),
                "prompt 6" => assert!(get(m, "row_said").contains("Pictures: 1")),
                "prompt 2" => assert!(ext.open(row)),
                "steer 8" => assert!(get(m, "row_said").contains("abc def")),
                _ => assert_eq!(get(m, "code"), "recovered"),
            }
        }
    }
}
#[test]
fn cells_use_snapshot_priority_and_timeline_only_overrides_withdraw() {
    let a = Advanced::default();
    a.adopt_catalog("en", &english());
    let mut state = a.lists.shared.borrow_mut();
    state.status = map(
        r#"{"kinds":{"x":"ide"},"compacting":["x"],"vscode_required":["x"],"agent_host_wait":["x"],"silent":["x"],"prompts":1}"#,
    );
    assert!(state.counts_changed());
    assert!(!state.counts_changed());
    drop(state);
    let mut cells = vec!["A".into(), "B".into()];
    let row = PendingRow::read(
        map(r#"{"interruption_id":"x","reason":"channel_not_taken","code":"withdraw"}"#).into(),
    )
    .unwrap();
    a.list_ext(ListKind::Pending)
        .unwrap()
        .cells(&row, &mut cells);
    assert_eq!(cells[0], "A · VS Code");
    assert!(
        cells[1].starts_with(&catalog().w("row.agent_host_wait")) && cells[1].contains("/compact")
    );
    let mut line = String::new();
    a.timeline_line(&row, &mut line);
    assert!(line.starts_with("Taken back"));
    a.timeline_line(
        &PendingRow::read(map(r#"{"reason":"channel_not_taken"}"#).into()).unwrap(),
        &mut cells[0],
    );
    assert_eq!(cells[0], "A · VS Code")
}
#[test]
fn goal_lines_and_stop_request_use_the_run_id() {
    let d = data(
        r#"{"ok":true,"status":{"advanced":{"runs":[{"capability":"headless_run","interruption_id":"x"}]}},"pending":[],"history":[],"week":{}}"#,
    );
    let mut f = Features::default();
    f.c = catalog();
    f.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"headless_run","stored":"armed"}]}"#,
    ));
    draw(&mut f, &d);
    let lines=f.c.goals(&d,&map(r#"{"unreadable":true,"engines":[{"engine":"A","last":"unknown","worked":3},{"last":"other"}]}"#));
    assert_eq!(lines.len(), 2);
    assert!(lines[1].contains("worked 3"));
    assert!(matches!(
        send(&mut f, &d, Message::Press("run.stop.0")).as_slice(),
        [Effect::Ask(..)]
    ));
    assert_eq!(
        calls(send(
            &mut f,
            &d,
            Message::Answered("advanced.confirm", ResultOf::Dialog(Outcome::Accept, None))
        )),
        [(
            "advanced-headless-stop".into(),
            r#"{"interruption_id":"x"}"#.into()
        )]
    )
}
#[test]
fn mixed_clear_freezes_only_completed_ids_at_confirmation() {
    let d = data(r#"{"ok":true,"status":{},"pending":[],"history":[{"outcome_at":2}],"week":{}}"#);
    let mut bar = crate::schedule::Bar::new(false);
    bar.shared.replace(ready());
    bar.shared.borrow_mut().clear = true;
    assert!(matches!(
        send(&mut bar, &d, Message::Shown).as_slice(),
        [Effect::Ask(..)]
    ));
    bar.shared
        .borrow_mut()
        .prompts
        .insert("generation".into(), Value::from(99));
    assert_eq!(
        calls(send(
            &mut bar,
            &d,
            Message::Answered("schedule.clear", ResultOf::Dialog(Outcome::Accept, None))
        )),
        [("clear-history".into(), String::new())]
    );
    assert_eq!(
        calls(send(&mut bar, &d, ok("clear-history", "{}"))),
        [(
            "advanced-prompts-clear-done".into(),
            r#"{"prompts":[5],"generation":4}"#.into()
        )]
    )
}

fn feature(id: &str, cmd: &'static str, raw: &str) -> Features {
    let mut f = Features::default();
    f.c = catalog();
    f.c.adopt(map(&format!(r#"{{"done":true,"generation":8,"capabilities":[{{"id":"{id}","state":"armed","stored":"armed"}}]}}"#)));
    f.c.cards.insert(cmd, map(raw));
    f
}
fn confirm(f: &mut Features, k: &'static str) -> Vec<(String, String)> {
    let d = Data::default();
    assert!(matches!(
        send(f, &d, Message::Press(k)).as_slice(),
        [Effect::Ask(..)]
    ));
    calls(send(
        f,
        &d,
        Message::Answered("advanced.confirm", ResultOf::Dialog(Outcome::Accept, None)),
    ))
}
#[test]
fn reset_credit_refuses_a_weekly_ordinal_then_binds_the_generation() {
    let mut f = feature(
        "reset_credit",
        "advanced-resets",
        r#"{"families":[{"minutes":10080,"open_full":true}]}"#,
    );
    for (k, v) in [
        ("credit.family", "codex 10080"),
        ("credit.ordinal", "2"),
        ("credit.ask", "ask"),
        ("credit.repeat", "every"),
    ] {
        f.draft.select(k, (v.into(), v.into()))
    }
    assert!(send(&mut f, &Data::default(), Message::Press("reset.add")).is_empty());
    f.draft.select("credit.ordinal", ("1".into(), "1".into()));
    assert_eq!(confirm(&mut f,"reset.add"),[("advanced-reset-add".into(),r#"{"kind":"credit","bucket":"codex","minutes":10080,"ordinal":1,"repeat":true,"ask_first":true,"generation":8}"#.into())]);
}
#[test]
fn keep_and_power_commit_only_the_selection_shown() {
    let mut f = feature("keep_going", "advanced-keep-going", "{}");
    f.draft
        .select("keep.conversation", ("abc".into(), "A".into()));
    f.draft.select("keep.count", ("3".into(), "3".into()));
    assert_eq!(
        confirm(&mut f, "keep.add"),
        [(
            "advanced-keep-going-set".into(),
            r#"{"thread_id":"abc","count":3,"generation":8}"#.into()
        )]
    );
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"running":[{"thread_id":"x","turn_id":"first"},{"thread_id":"y","turn_id":"second"}]}"#,
    );
    f.draft
        .select("powertasks.action", ("shut_down".into(), "S".into()));
    f.draft.select("powertasks.grace", ("5".into(), "5".into()));
    assert!(send(&mut f, &Data::default(), Message::Press("tasks.arm")).is_empty());
    draw(&mut f, &Data::default());
    send(&mut f, &Data::default(), Message::Press("task.pick.1"));
    assert_eq!(confirm(&mut f,"tasks.arm"),[("advanced-power-tasks-arm".into(),r#"{"threads":[{"thread_id":"y","turn_id":"second"}],"action":"shut_down","grace_minutes":5,"failed":false,"interrupted":false,"generation":8}"#.into())]);
}
#[test]
fn find_disambiguates_names_and_follow_preserves_uncertainty() {
    let c = catalog();
    let f = crate::find::Sheet::find(
        &c,
        &map(
            r#"{"done":true,"conversations":[{"name":"One","thread_id":"123456789"},{"name":"One","thread_id":"abcdefghijk"},{"name":"Two","thread_id":"x"}]}"#,
        ),
    );
    let rows = f.filtered(" ONE ");
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].cells[0], "One (abcdefgh)");
    assert!(f.filtered("abcdefgh").is_empty());
    let sheet=c.follow(&Data::default(),&map(r#"{"done":true,"why":"ambiguous","occurrences":3,"occurrence":2,"steps":[{"limit_type":"300m,10080m","stage":"waiting","reset_at":3}],"end":"waiting"}"#),"A");
    assert_eq!(sheet.rows.len(), 6);
    assert!(sheet.rows[2].cells[1].contains("weekly"));
    assert!(sheet.note.contains("2 of 3") && sheet.note.contains(&c.w("follow.link.ambiguous")))
}
#[test]
fn resets_read_also_reads_prompts_after_failure() {
    let mut f = feature("reset_message", "advanced-resets", "{}");
    let d = Data::default();
    send(&mut f, &d, Message::Shown);
    let list = f.c.list.clone();
    send(
        &mut f,
        &d,
        Message::Reply(
            "advanced-list",
            Ok(Reply::Ok(fields([("result", list.into())]))),
        ),
    );
    send(
        &mut f,
        &d,
        ok(
            "advanced-statement",
            r#"{"done":true,"capability":"reset_message"}"#,
        ),
    );
    assert_eq!(
        calls(send(&mut f, &d, ok("advanced-watch-log", "{}")))[0].0,
        "advanced-resets"
    );
    assert_eq!(
        calls(send(&mut f, &d, ok("advanced-resets", "{}")))[0].0,
        "advanced-prompts"
    )
}

#[test]
fn edit_keeps_image_ids_and_removing_the_last_is_explicit() {
    let s = ready();
    let row = map(
        r#"{"state":"waiting","thread_id":"example","words":"a\nb","trigger":"after_turn","prompt_id":7,"images":[{"id":"copy","path":"ignored"}]}"#,
    );
    let mut draft = crate::editor::Draft::new(&s.c, &s.prompts, vec![], Some(&row)).unwrap();
    assert_eq!(draft.words, "a\r\nb");
    let (cmd, args) = draft.command(1., Value::from(3)).unwrap();
    assert_eq!(cmd, "advanced-prompt-edit");
    assert_eq!(
        args,
        map(
            r#"{"prompt":7,"words":"a\nb","trigger":"after_turn","while_running":"queue","depends":false,"images":[{"id":"copy"}],"generation":3}"#
        )
    );
    draft.images.clear();
    assert_eq!(
        draft.command(1., Value::from(3)).unwrap().1["images"],
        Value::Array(vec![])
    );
    draft.trigger = "steer".into();
    assert!(draft.command(1., Value::from(3)).is_none());
}
#[test]
fn steer_only_on_new_and_armed_and_after_a_person_accepts() {
    let mut s = ready();
    s.c.adopt(map(
        r#"{"done":true,"capabilities":[{"id":"steer_send","state":"armed"}],"generation":11}"#,
    ));
    let mut out = vec![];
    let mut ed = crate::editor::Editor::open(
        &s.c,
        &s.prompts,
        vec![("t".into(), "A".into())],
        None,
        &mut out,
    )
    .unwrap();
    assert!(matches!(out.as_slice(), [Effect::Ask("compose", _)]));
    ed.draft.borrow_mut().words = "hello".into();
    ed.draft.borrow_mut().trigger = "steer".into();
    let d = Data::default();
    ed.asked = true;
    ed.receive(
        Message::Answered("compose", ResultOf::Called),
        &s.c,
        None,
        &d,
        &mut out,
    );
    assert_eq!(
        calls(out),
        [(
            "advanced-steer".into(),
            r#"{"thread_id":"t","words":"hello","generation":11}"#.into()
        )]
    );
    let mut out = vec![];
    ed.receive(
        ok("advanced-steer", r#"{"done":false,"refusal":"being_sent"}"#),
        &s.c,
        None,
        &d,
        &mut out,
    );
    assert!(out.is_empty(), "it is said in the dialog, which stays");
    assert_eq!(ed.draft.borrow().error, s.c.w("refused.steer_waiting"));
    assert_eq!(ed.draft.borrow().words, "hello");
}
#[test]
fn recurring_uses_local_hour_and_preserves_wait() {
    let s = ready();
    let mut draft =
        crate::editor::Draft::new(&s.c, &s.prompts, vec![("t".into(), "T".into())], None).unwrap();
    draft.trigger = "week".into();
    draft.times = 12;
    draft.words = "x".into();
    let now = 1800000000.;
    let (cmd, args) = draft.command(now, Value::from(3)).unwrap();
    assert_eq!(cmd, "advanced-prompt-add");
    assert_eq!(get(&args, "trigger"), "recurring");
    assert_eq!(get(&args, "every"), "week");
    assert_eq!(int(&args, "occurrences"), 12);
    assert_eq!(get(&args, "while_running"), "wait");
    assert!(car_window::display::number(&args, "at") > now + 60.)
}

fn chat() -> crate::chat::Chat {
    let mut p = crate::chat::Chat::default();
    p.warm = feature("codex_chat", "unused", "{}");
    p.thread = Some("A".into());
    p.view = Some(map(
        r#"{"done":true,"words_limit":200,"messages":[{"state":"waiting","chat_id":41}]}"#,
    ));
    let mut e = p
        .warm
        .fields
        .field("chat.words", "Message", car_ui::edit::Kind::Multi, 200, "");
    e.load("draft");
    p.warm.fields.edits.insert("chat.words", e);
    p
}
#[test]
fn chat_waits_for_consent_and_rejects_an_old_consent() {
    let mut p = chat();
    let d = Data::default();
    let press = Message::Press("chat.send");
    assert!(matches!(
        send(&mut p, &d, press).as_slice(),
        [Effect::Ask("chat.confirm", _)]
    ));
    let yes = || Message::Answered("chat.confirm", ResultOf::Dialog(Outcome::Accept, None));
    p.warm.c.list.insert("generation".into(), Value::from(12));
    assert!(send(&mut p, &d, yes()).is_empty());
    send(&mut p, &d, Message::Press("chat.send"));
    assert_eq!(
        calls(send(&mut p, &d, yes())),
        [(
            "advanced-chat-send".into(),
            r#"{"thread_id":"A","words":"draft","generation":12}"#.into()
        )]
    );
    assert!(send(&mut p, &d, yes()).is_empty());
    send(&mut p, &d, ok("advanced-chat-send", r#"{"done":true}"#));
    assert!(p.warm.fields.value("chat.words").is_empty());
}
#[test]
fn chat_serialises_reads_keeps_draft_on_transport_loss_and_drops_stale_turns() {
    use crate::chat::READ;
    let mut p = chat();
    let mut d = Data::default();
    d.page = "chat".into();
    let tick = || Message::Tick;
    assert_eq!(
        calls(send(&mut p, &d, tick())),
        [(READ.into(), r#"{"thread_id":"A"}"#.into())]
    );
    d.now = 4.;
    assert!(calls(send(&mut p, &d, tick())).is_empty());
    send(&mut p, &d, Message::Reply(READ, Ok(Reply::Ok(Map::new()))));
    assert!(p.view.is_some());
    d.now = 5.;
    assert!(calls(send(&mut p, &d, tick())).is_empty());
    d.now = 6.;
    assert_eq!(calls(send(&mut p, &d, tick())).len(), 1);
    let mut effects = vec![];
    p.select("B".into(), &mut effects);
    assert!(calls(effects).is_empty());
    assert_eq!(
        calls(send(&mut p, &d, ok(READ, r#"{"done":true,"turns":[{}]}"#))),
        [(READ.into(), r#"{"thread_id":"B"}"#.into())]
    );
    assert!(p.view.is_none());
    send(&mut p, &d, ok(READ, r#"{"done":false}"#));
    assert!(p.view.is_none());
    assert_eq!(p.warm.fields.value("chat.words"), "draft");
}
#[test]
fn chat_limit_counts_hero_and_tab_use_only_the_listing_and_view() {
    use car_ui::light::State as Light;
    let a = Advanced::default();
    assert_eq!(
        a.held_tabs().iter().map(|p| p.name).collect::<Vec<_>>(),
        ["chat"]
    );
    assert_eq!(
        a.pages().iter().map(|p| p.name).collect::<Vec<_>>(),
        ["advanced"]
    );
    let mut p = chat();
    p.shared = a.lists.shared.clone();
    a.adopt_catalog("en", &p.warm.c.words);
    p.shared
        .borrow_mut()
        .adopt("advanced-list", &p.warm.c.list, &Data::default());
    assert!(a.held_tabs().is_empty());
    assert_eq!(
        a.pages().iter().map(|p| p.name).collect::<Vec<_>>(),
        ["advanced", "chat"]
    );
    let full = map(
        r#"{"done":true,"limit":{"full":true},"turns":[{"status":"inProgress","messages":[{"from":"you","words":"example"}],"counts":{"files":4}}],"messages":[{"state":"waiting"}]}"#,
    );
    assert!(crate::chat::saying(&full).is_none() && crate::chat::ongoing(&full));
    let lines = p.warm.c.transcript(&full);
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[3].0, p.warm.c.w("chat.limit"));
    p.update_saying();
    let mut h = car_window::hero::Hero::read("en", &Data::default(), 0.);
    for state in [Light::Idle, Light::Attention, Light::Waiting] {
        h.light = state;
        a.hero(&mut h);
        assert_eq!(
            h.light,
            if state == Light::Waiting {
                Light::Checking
            } else {
                state
            }
        )
    }
    assert_eq!(h.headline, p.warm.c.w("chat.sending"));
}
#[test]
fn chat_cancel_and_notice_change_do_not_send_words() {
    let mut p = chat();
    let d = Data::default();
    let mut out = vec![];
    p.pick("chat.click", 2, &d, &mut out);
    assert_eq!(
        calls(out),
        [("update".into(), r#"{"notice_click":"codex"}"#.into())]
    );
    assert_eq!(
        calls(send(&mut p, &d, Message::Press("chat.cancel"))),
        [(
            "advanced-chat-cancel".into(),
            r#"{"thread_id":"A","chat_id":41,"generation":8}"#.into()
        )]
    )
}

#[test]
fn mounted_standard_lists_keep_the_edition_keys_and_never_offer_thread_switches() {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        clock::{Clock, Motion},
        layout::{Flow, Style},
        list::List,
        theme::{Appearance, Design, Theme},
        tree::{Room, Tree},
    };
    use car_window::{
        page::{Book, Nodes, View, measure},
        pages::STANDARD,
    };
    let drawing = Drawing::new().unwrap();
    let plug = Advanced::default();
    plug.lists.shared.replace(ready());
    let mut d = data(r#"{"ok":true,"status":{},"pending":[],"history":[],"week":{}}"#);
    plug.snapshot(d.snapshot.as_ref());
    let clock = Clock::new(Motion::Nothing);
    let theme = Theme::new(Appearance::Light, Design::ALL[0], None);
    let mut book = Book::default();
    for (spec, expected, button) in [
        (
            STANDARD[1],
            vec!["rule 1", "prompt 6", "prompt 2"],
            "schedule.add",
        ),
        (STANDARD[2], vec!["steer 8", "done 5"], "message.follow"),
    ] {
        d.page = spec.name.into();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let room = Room {
            width: 960,
            height: 484,
            scale: 1.,
            flow: Flow::of("en"),
        };
        let m = measure(&setter, room);
        let mut tree = Tree::new(Style::default(), None);
        let host = tree.root();
        let mut nodes = Nodes::default();
        let mut view = View {
            tree: &mut tree,
            host,
            nodes: &mut nodes,
            data: &d,
            locale: "en",
            theme: &theme,
            clock: &clock,
            room,
            measure: m,
            plug: &plug,
        };
        book.mount(spec, &mut view);
        book.send(Message::Tick, &d);
        book.update(&mut view);
        tree.arrange(room, m);
        assert!(nodes.id(button).is_some());
        let rows = tree
            .get::<List>(nodes.id("records").unwrap())
            .unwrap()
            .rows();
        assert_eq!(
            rows.iter().map(|row| row.key.as_str()).collect::<Vec<_>>(),
            expected
        );
        assert!(rows.iter().all(|row| row.switch.is_none()));
    }
}

#[test]
fn failed_core_actions_report_before_the_next_read() {
    let d = Data::default();
    let mut f = feature(
        "power_after_tasks",
        "advanced-power-tasks",
        r#"{"armed":{}}"#,
    );
    let lost = |k| Message::Reply(k, Err(car_window::bridge::Error::Lost));
    let effects = send(&mut f, &d, lost("power-disarm"));
    assert!(matches!(
        effects.as_slice(),
        [
            Effect::Ask("report", _),
            Effect::Call("advanced-power-tasks", ..)
        ]
    ));
    let mut bar = crate::schedule::Bar::new(false);
    bar.shared.replace(ready());
    assert!(matches!(
        send(&mut bar, &d, lost("clear-history")).as_slice(),
        [Effect::Ask("report", _), Effect::AfterChange]
    ));
}

pub(crate) fn build_dialog(effect: Effect) -> car_ui::dialog::Dialog {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        layout::Flow,
        theme::{Appearance, Design, Theme},
        tree::Room,
    };
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let room = Room {
        width: 960,
        height: 720,
        scale: 1.,
        flow: Flow::of("en"),
    };
    let skin = car_ui::paint::Skin::new(
        &drawing,
        Theme::new(Appearance::Light, Design::ALL[0], None),
    );
    let Effect::Ask(_, car_window::page::Ask::Dialog(make)) = effect else {
        panic!()
    };
    make(
        &setter,
        car_window::page::measure(&setter, room),
        room,
        &skin,
    )
    .unwrap()
}
pub(crate) fn key(code: u16) -> car_platform::ui::window::Key {
    car_platform::ui::window::Key {
        code,
        down: true,
        again: false,
        held: Default::default(),
    }
}

mod behavior;
mod controls;
mod opening;
mod slot;
mod snapshot;
mod sorting;
mod waits;
mod writing;
pub(crate) use behavior::{draw, view};

mod checked_rows;
mod recent;
