use super::*;
use crate::{header::Layout, hero::Hero, plug::WindowPlug};
use car_platform::ui::{Drawing, text::Reading};
use car_ui::{
    clock::Motion,
    dialog::{Outcome, Queue},
    layout::{Flow, Kind},
    theme::{Appearance, Design},
};
#[test]
fn lifecycle_close_waits_for_the_stop_behind_a_read() {
    for command in [
        "enabled",
        "cancel",
        "cancel-thread",
        "cancel-all",
        "power-disarm",
        "stop-watcher",
    ] {
        let mut book = Book::default();
        let mut d = Data::default();
        d.f5();
        book.effects.push_back((
            "pending",
            Effect::Call("record", Call::read(command), Work::Action),
        ));
        book.close = true;
        book.flush(&mut d, 0);
        assert!(!book.close, "{command}");
        let sent = d.drain();
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0].0, Read::Dashboard);
        let Read::Page(id) = sent[1].0 else { panic!() };
        assert_eq!(sent[1].1.command, command);
        d.complete(
            Read::Dashboard,
            crate::data::tests::golden("dashboard"),
            10_000,
        );
        book.flush(&mut d, 10_000);
        assert!(!book.close);
        book.reply(id, crate::data::tests::good(r#"{"ok":true}"#), &mut d);
        book.flush(&mut d, 10_001);
        assert!(book.close && d.drain().is_empty());
    }
}
#[test]
fn lifecycle_a_failed_pause_keeps_its_report_open() {
    let mut book = Book::default();
    let mut d = Data::default();
    book.pages
        .insert("overview", crate::pages::overview::create());
    book.deliver("overview", Message::Press("overview.toggle"), &d);
    book.close = true;
    book.flush(&mut d, 0);
    assert!(!book.close);
    book.reply(
        1,
        crate::data::tests::good(r#"{"ok":true,"status":{"enabled":true}}"#),
        &mut d,
    );
    book.flush(&mut d, 1);
    assert!(!book.close);
    book.reply(2, Err(crate::bridge::Error::Lost), &mut d);
    book.flush(&mut d, 2);
    assert!(book.asks() && !book.close);
}

#[test]
fn lifecycle_neither_install_starts_over_a_draft_or_closes_it() {
    struct Asks(std::rc::Rc<std::cell::RefCell<String>>);
    impl Page for Asks {
        fn build(&mut self, _: &mut View<'_>) {}
        fn receive(&mut self, m: Message, _: &Data, _: &mut Vec<Effect>) {
            if let Message::Answered(_, answer) = m {
                *self.0.borrow_mut() = answer.not_opened("en");
            }
        }
    }
    struct Edited;
    impl Page for Edited {
        fn build(&mut self, _: &mut View<'_>) {}
        fn dirty(&self) -> bool {
            true
        }
    }
    for (page, key, edited, title) in [
        ("tools", "versions", "settings", "Settings"),
        ("diagnostics", "install", "settings", "Settings"),
        ("diagnostics", "install", "tools", "Tools"),
        ("diagnostics", "install", "pending", "Pending"),
    ] {
        let mut book = Book::default();
        let mut d = Data::default();
        book.pages.insert(edited, Box::new(Edited));
        if edited == "pending" {
            book.pages.insert("settings", Box::new(Edited));
        }
        let said = std::rc::Rc::default();
        book.pages
            .insert(page, Box::new(Asks(std::rc::Rc::clone(&said))));
        let setup = Setup::new("".as_ref(), "2", None, |_| panic!());
        book.effects.push_back((page, Effect::Setup(key, setup)));
        book.flush(&mut d, 0);
        assert!(book.setup.is_none(), "{key}");
        assert_eq!(
            *said.borrow(),
            format!(
                "You have unsaved changes on the {title} page. Save or discard them, then try again."
            ),
            "{key}"
        );
        book.effects.push_back((page, Effect::Close));
        book.flush(&mut d, 1);
        assert!(!book.close && book.dirty());
    }
}

struct Sample {
    draft: String,
    selection: usize,
}
impl Page for Sample {
    fn build(&mut self, v: &mut View<'_>) {
        v.tree.set_style(v.host, Style::of(Kind::Page));
        v.nodes.scroll = Some(v.host);
        let panel = v
            .tree
            .add(
                v.host,
                Style::of(Kind::Column {
                    gap: 0.,
                    place: Default::default(),
                })
                .least(1., 1300.),
                None,
            )
            .unwrap();
        v.button(panel, "open", "Open", Weight::Plain);
        let id = v
            .tree
            .add(
                panel,
                Style::default(),
                Some(Box::new(Label::new(
                    "",
                    car_ui::theme::Role::Body,
                    car_ui::theme::Token::Ink,
                ))),
            )
            .unwrap();
        v.nodes.name("draft", id);
    }
    fn update(&mut self, v: &mut View<'_>) {
        let text = format!("{} {} {}", self.selection, self.draft, v.data.active);
        v.tree
            .change::<Label>(v.nodes.id("draft").unwrap(), |l| l.set_text(&text));
    }
    fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<Effect>) {
        match m {
            Message::Press("open") => {
                self.selection = 3;
                self.draft = "unfinished".into();
                out.push(Effect::Ask(
                    "question",
                    Ask::Windows(Native::Message {
                        title: "test".into(),
                        text: "test".into(),
                        question: true,
                    }),
                ))
            }
            Message::Answered("question", ResultOf::Dialog(Outcome::Accept, _)) => {
                out.push(Effect::Call("store", Call::read("enabled"), Work::Action))
            }
            Message::Reply("store", _) => out.push(Effect::AfterChange),
            _ => {}
        }
    }
}
struct Plug;
impl WindowPlug for Plug {
    fn pages(&self) -> &[PageSpec] {
        &[PageSpec {
            name: "test",
            tab: "nav.pending",
            create: || {
                Box::new(Sample {
                    draft: String::new(),
                    selection: 0,
                })
            },
        }]
    }
}
#[test]
fn content_survives_reads_and_remount_and_a_question_answers_once() {
    use car_ui::tree::Widget;
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let layout = Layout {
        locale: "en",
        room,
        measure: measure(&setter, room),
        theme: &theme,
        clock: &clock,
        commands: Default::default(),
        dirty: false,
        note: false,
    };
    let mut data = Data::new();
    data.drain();
    data.page = "test".into();
    let mut book = Book::default();
    let hero = Hero::read("en", &data, 0.);
    let mut shell = layout.mount(&data, &hero, &Plug, &mut book);
    let focus = shell.nodes.id("open").unwrap();
    book.send(Message::Press("open"), &data);
    book.flush(&mut data, 0);
    let (page, key, ask) = book.dialogs.pop_front().unwrap();
    let mut fake = Queue::default();
    let ticket = fake.ask(ask, Some(focus)).unwrap();
    fake.minimise(true);
    assert!(!fake.visible());
    assert_eq!(fake.restore(&shell.tree), None);
    data.active = true;
    shell.tree.scroll(shell.page, |p| p.jump(100));
    book.update(&mut View {
        tree: &mut shell.tree,
        host: shell.page,
        nodes: &mut shell.nodes,
        data: &data,
        locale: "en",
        theme: &theme,
        clock: &clock,
        room,
        measure: layout.measure,
        plug: &Plug,
    });
    fake.minimise(false);
    assert!(fake.visible());
    assert!(fake.finish(ticket));
    assert!(!fake.finish(ticket));
    assert_eq!(fake.restore(&shell.tree), Some(focus));
    book.remember(&shell, Some(focus));
    let shell = layout.mount(&data, &hero, &Plug, &mut book);
    assert_eq!(book.focus, Some("open"));
    assert_eq!(shell.tree.page(shell.page).unwrap().target(), 100);
    assert_eq!(
        shell
            .tree
            .get::<Label>(shell.nodes.id("draft").unwrap())
            .unwrap()
            .name(),
        "3 unfinished true"
    );
    book.deliver(
        page,
        Message::Answered(key, ResultOf::Dialog(Outcome::Accept, None)),
        &data,
    );
    book.flush(&mut data, 0);
    assert!(data.busy.waiting());
    let (Read::Page(id), call) = data.drain().pop().unwrap() else {
        panic!()
    };
    assert_eq!(call.command, "enabled");
    book.reply(id, Err(crate::bridge::Error::Closed), &mut data);
    book.flush(&mut data, 0);
    assert!(!data.busy.waiting());
    assert_eq!(data.drain()[0].0, Read::Dashboard);
}

struct Cards;
struct Extra;
impl WindowPlug for Cards {
    fn overview_cards(&self) -> Option<PageSpec> {
        Some(PageSpec {
            name: "cards",
            tab: "",
            create: || Box::new(Extra),
        })
    }
}
impl Page for Extra {
    fn input(
        &mut self,
        event: &Event,
        key: Option<Key>,
        v: &mut View<'_>,
        e: &mut Vec<Effect>,
    ) -> bool {
        assert_eq!(Some(v.host), v.nodes.extension);
        match event {
            Event::Pointer(_) if key == Some("extra.press") => {
                e.push(Effect::Capture(true));
                e.push(Effect::Focus("extra.press"));
            }
            Event::Uncaptured => e.push(Effect::Rebuild),
            _ => return false,
        }
        true
    }
    fn build(&mut self, v: &mut View<'_>) {
        v.button(
            v.host,
            "extra.press",
            &v.word("action.resume"),
            Weight::Plain,
        );
    }
    fn receive(&mut self, m: Message, _: &Data, e: &mut Vec<Effect>) {
        match m {
            Message::Press("extra.press") => e.push(crate::prompts::say(
                "en",
                "extra.ask",
                crate::hero::word("en", "confirm.resume"),
                Some(&crate::hero::word("en", "action.resume")),
            )),
            Message::Answered("extra.ask", ResultOf::Dialog(Outcome::Accept, _)) => {
                e.push(Effect::Call("extra.read", Call::read("status"), Work::Card))
            }
            Message::Reply("extra.read", _) => e.push(Effect::Show("history")),
            _ => {}
        }
    }
}
#[test]
fn edition_cards_own_their_controls_question_and_late_reply() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let clock = Clock::new(Motion::Nothing);
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let layout = Layout {
        locale: "en",
        room,
        measure: measure(&setter, room),
        theme: skin.theme(),
        clock: &clock,
        commands: Default::default(),
        dirty: false,
        note: false,
    };
    let mut data = Data::new();
    data.drain();
    let mut book = Book::default();
    let hero = Hero::read("en", &data, 0.);
    let mut shell = layout.mount(&data, &hero, &Cards, &mut book);
    let extra = shell.nodes.id("extra.press").unwrap();
    assert_eq!(shell.tree.holder(extra), shell.nodes.extension);
    let mut v = View {
        tree: &mut shell.tree,
        nodes: &mut shell.nodes,
        host: shell.page,
        data: &data,
        locale: "en",
        theme: skin.theme(),
        clock: &clock,
        room,
        measure: layout.measure,
        plug: &Cards,
    };
    let moved = Event::Pointer(car_platform::ui::window::Pointer::Moved(
        car_platform::ui::Point::new(1., 1.),
    ));
    assert!(book.input(&moved, Some("extra.press"), &mut v));
    assert_eq!(book.capture.take(), Some(true));
    assert!(book.input(&Event::Uncaptured, None, &mut v));
    assert_eq!(book.capture.take(), Some(false));
    assert!(!book.input(&Event::Uncaptured, None, &mut v));
    book.flush(&mut data, 0);
    assert_eq!(book.focus.take(), Some("extra.press"));
    assert!(std::mem::take(&mut book.rebuild));
    book.send(Message::Press("extra.press"), &data);
    book.flush(&mut data, 0);
    let Some((owner, key, Ask::Dialog(make))) = book.dialogs.pop_front() else {
        panic!()
    };
    assert_eq!(owner, "cards");
    let dialog = make(&setter, layout.measure, room, &skin).unwrap();
    assert!(dialog.accept.is_some() && dialog.cancel.is_some());
    assert_eq!(dialog.focus, dialog.accept);
    book.deliver(
        owner,
        Message::Answered(key, ResultOf::Dialog(Outcome::Accept, None)),
        &data,
    );
    book.flush(&mut data, 0);
    let (Read::Page(id), call) = data.drain().pop().unwrap() else {
        panic!()
    };
    assert_eq!(call, Call::read("status"));
    assert!(data.busy.reading_card() && !data.busy.waiting());
    data.page = "pending".into();
    let _other = layout.mount(&data, &hero, &Cards, &mut book);
    assert_eq!(book.current(), Some("pending"));
    book.reply(id, crate::data::tests::golden("status"), &mut data);
    book.flush(&mut data, 0);
    assert!(!data.busy.reading_card());
    assert_eq!(data.page, "history")
}

#[test]
fn hidden_worker_holds_busy_and_ticks_until_its_completion() {
    struct Worker(bool);
    impl Page for Worker {
        fn build(&mut self, _: &mut View<'_>) {}
        fn working(&self) -> bool {
            self.0
        }
        fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<Effect>) {
            if matches!(m, Message::Tick) && self.0 {
                self.0 = false;
                out.push(Effect::Supplements)
            }
        }
    }
    let mut book = Book::default();
    let mut d = Data::default();
    book.pages.insert("diagnostics", Box::new(Worker(true)));
    book.current = Some("overview");
    book.flush(&mut d, 0);
    book.flush(&mut d, 1);
    assert!(d.busy.waiting());
    book.send(Message::Tick, &d);
    book.flush(&mut d, 2);
    assert!(!d.busy.waiting());
    assert_eq!(d.drain().len(), 4);
    assert!(d.loading(Read::Compatibility));
}
#[test]
fn update_supplies_the_look_before_another_poll_without_replacing_the_editors() {
    let mut book = Book::default();
    let mut d = Data::default();
    let sent = |book: &mut Book, d: &mut Data, tag| {
        book.effects.push_back((
            "settings",
            Effect::Call(tag, Call::read("update"), Work::Action),
        ));
        book.flush(d, 0);
        let (Read::Page(id), _) = d.drain().pop().unwrap() else {
            panic!()
        };
        id
    };
    assert_eq!(sent(&mut book, &mut d, "save"), 1);
    book.reply(1, crate::data::tests::golden("update"), &mut d);
    assert!(
        book.look_changed
            && d.observed
                .as_ref()
                .unwrap()
                .contains_key("interface_language")
    );
    assert!(d.settings.is_none() && d.drain().is_empty());
    book.look_changed = false;
    assert_eq!(sent(&mut book, &mut d, "save"), 2);
    book.reply(2, Err(crate::bridge::Error::Lost), &mut d);
    assert!(!book.look_changed);
    for tag in ["homes.write", "homes.toggle"] {
        let id = sent(&mut book, &mut d, tag);
        book.reply(id, crate::data::tests::golden("update"), &mut d);
        assert!(std::mem::take(&mut book.look_changed));
    }
}

#[test]
fn ledger_page_editor_returns_only_to_the_asked_field() {
    use car_ui::edit::{Action, Editor, Field, Kind, TextField};
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let room = Room {
        width: 600,
        height: 450,
        scale: 1.,
        flow: Flow::LeftToRight,
    };
    let mut editor = Editor::new(Field::new(Kind::Line, ""));
    editor.load("abc");
    let mut tree = Tree::new(Style::default(), Some(Box::new(editor.clone())));
    let id = tree.root();
    let other = tree
        .add(id, Style::default(), Some(Box::new(editor)))
        .unwrap();
    let mut v = View {
        tree: &mut tree,
        host: id,
        nodes: &mut Nodes::default(),
        data: &Data::default(),
        locale: "en",
        theme: &Theme::new(Appearance::Light, Design::Soft, None),
        clock: &Clock::new(Motion::Nothing),
        room,
        measure: measure(&setter, room),
        plug: &Plug,
    };
    for mouse in [None, Some(car_platform::ui::Point::new(10., 12.))] {
        let event = Event::Menu(mouse);
        assert_eq!(v.edit_menu(id, &event), car_ui::edit::Reply::Menu);
        assert_eq!(v.nodes.menu_request.take().unwrap().0, id);
        for target in [other, id] {
            v.nodes.menu_choice = Some((id, Action::All));
            assert_eq!(
                v.edit_menu(target, &event),
                if target == id {
                    car_ui::edit::Reply::Taken
                } else {
                    car_ui::edit::Reply::Menu
                }
            );
        }
        assert_eq!(v.tree.get::<Editor>(id).unwrap().selection().range(), 0..3);
        assert!(
            v.tree
                .get::<Editor>(other)
                .unwrap()
                .selection()
                .range()
                .is_empty()
        );
    }
}

/// UiFaults: what a page fails at ends there. What it had asked for by then is done, and the pages beside it go on.
#[test]
fn a_page_that_fails_leaves_the_rest_of_the_window_alive() {
    use crate::faults::{self, tests::Home};
    struct Fails;
    impl Page for Fails {
        fn build(&mut self, _: &mut View<'_>) {
            panic!("built")
        }
        fn update(&mut self, _: &mut View<'_>) {
            panic!("updated")
        }
        fn receive(&mut self, _: Message, _: &Data, out: &mut Vec<Effect>) {
            out.push(Effect::Enabled(true));
            panic!("received")
        }
    }
    struct Lives;
    impl Page for Lives {
        fn build(&mut self, _: &mut View<'_>) {}
        fn receive(&mut self, _: Message, _: &Data, out: &mut Vec<Effect>) {
            out.push(Effect::Show("history"));
        }
    }
    let home = Home::new();
    faults::watch();
    faults::follow(&home.0);
    let spec = |name, create| PageSpec {
        name,
        tab: "",
        create,
    };
    let mut book = Book::default();
    let mut data = crate::actions::tests::data("overview");
    book.page(spec("fails", || Box::new(Fails)));
    book.page(spec("lives", || Box::new(Lives)));
    book.deliver("fails", Message::Tick, &data);
    book.deliver("lives", Message::Tick, &data);
    book.flush(&mut data, 0);
    assert_eq!(data.enabled, Some(true));
    assert_eq!(data.page, "history");
    // A whole window with a page that cannot even be built: its header and its tabs stand all the same.
    crate::actions::tests::matrix(false, |layout, _, _| {
        let mut book = Book::default();
        book.pages.insert("overview", Box::new(Fails));
        let data = crate::actions::tests::data("overview");
        let hero = crate::hero::Hero::read("en", &data, data.now);
        let shell = layout.mount(&data, &hero, &crate::plug::NoPlug, &mut book);
        assert_eq!(shell.tabs.len(), 6);
        assert!(shell.tree.pixels(shell.tabs[5]).w > 0);
    });
    let written = home.written();
    let said: Vec<_> = written
        .lines()
        .filter(|line| !line.starts_with("the window") && !line.starts_with(' '))
        .collect();
    assert_eq!(said, ["received", "built"]);
}

#[test]
fn busy_light_follows_pending_calls_across_ticks_until_reply() {
    use crate::data::tests::golden;
    use car_surface::wire::Reply;
    for (command, running, row, before, during) in [
        (
            "retry-now",
            true,
            r#"{"code":"turn_running"}"#,
            "recovering",
            "checking",
        ),
        (
            "rescan",
            true,
            r#"{"code":"turn_running"}"#,
            "recovering",
            "checking",
        ),
        (
            "retry-now",
            false,
            r#"{"code":"turn_running"}"#,
            "idle",
            "idle",
        ),
        (
            "rescan",
            true,
            r#"{"overlays":["held"]}"#,
            "attention",
            "attention",
        ),
    ] {
        let mut d = Data::new();
        let answer = format!(
            r#"{{"ok":true,"status":{{"watcher_running":{running},"enabled":true}},"pending":[{row}],"history":[],"week":{{}}}}"#
        );
        let value = car_machine::json::from_str(&answer).unwrap();
        d.complete(Read::Dashboard, Ok(Reply::read(value).unwrap()), 0);
        d.drain();
        let mut book = Book::default();
        let original = Hero::read("en", &d, 0.);
        assert_eq!(original.light.name(), before);
        book.effects.push_back((
            "pending",
            Effect::Call("record", Call::read(command), Work::Action),
        ));
        book.flush(&mut d, 0);
        let sent = d.drain();
        let [(Read::Page(id), call)] = sent.as_slice() else {
            panic!()
        };
        assert_eq!(call.command, command);
        for tick in [0, 1000] {
            book.flush(&mut d, tick);
            assert!(d.busy.waiting());
            let held = Hero::read("en", &d, tick as f64 / 1000.);
            assert_eq!(held.light.name(), during);
            assert_eq!(held.headline, original.headline);
        }
        book.reply(*id, golden(command), &mut d);
        book.flush(&mut d, 1001);
        assert!(!d.busy.waiting());
        assert_eq!(Hero::read("en", &d, 1.001).light.name(), before);
    }
}
