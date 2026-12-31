use super::*;
mod deferred;
struct Draft(bool);
impl Page for Draft {
    fn build(&mut self, _: &mut crate::page::View<'_>) {}
    fn draft_write(&self, tag: Key) -> bool {
        tag == "save"
    }
    fn dirty(&self) -> bool {
        self.0
    }
    fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<Effect>) {
        match m {
            Message::Press("undo") => self.0 = false,
            Message::Press("edit") => self.0 = true,
            Message::Press("disarm") => out.push(Effect::Call(
                "power-disarm",
                crate::bridge::Call::read("power-disarm"),
                crate::page::Work::Action,
            )),
            Message::Press("write") => out.push(Effect::Call(
                "save",
                crate::bridge::Call::read("conversation-message"),
                crate::page::Work::Beside,
            )),
            Message::Press("save") => out.push(Effect::Call(
                "save",
                crate::bridge::Call::read("enabled"),
                crate::page::Work::Action,
            )),
            Message::Reply("save", Ok(_)) => self.0 = false,
            _ => {}
        }
    }
}
#[derive(Default)]
struct Pump {
    host: Host,
    book: Book,
    data: Data,
}
impl Pump {
    fn draft(name: Key) -> Self {
        let mut p = Self::default();
        p.book.page(PageSpec {
            name,
            tab: "",
            create: || Box::new(Draft(true)),
        });
        p
    }
    fn close(&mut self) {
        let stop = self
            .host
            .exit(&Event::Close, &mut self.book, &self.data, false);
        assert!(!stop);
        self.turn();
    }
    fn turn(&mut self) {
        self.book.flush(&mut self.data, 0);
        self.host.review(&mut self.book, false);
    }
    fn press(&mut self, k: Key) {
        self.book.deliver("settings", Message::Press(k), &self.data);
        self.turn();
    }
}
#[test]
fn settings_without_bridge() {
    let mut p = Pump::draft("settings");
    p.close();
    assert!(!p.book.closes());
}
#[test]
fn tools_save_waits() {
    for reverted in [false, true] {
        let mut p = Pump::draft("tools");
        p.book.deliver("tools", Message::Press("write"), &p.data);
        if reverted {
            p.book.deliver("tools", Message::Press("undo"), &p.data);
        }
        p.close();
        assert_eq!(p.host.exit, Exit::Waiting);
        let Read::Page(id) = p.data.drain().pop().unwrap().0 else {
            panic!()
        };
        p.book.reply(
            id,
            Ok(car_surface::wire::Reply::Ok(Default::default())),
            &mut p.data,
        );
        p.turn();
        assert!(p.book.close);
        assert_eq!(p.host.exit, Exit::Idle);
    }
}
#[test]
fn tools() {
    let mut p = Pump::draft("tools");
    p.close();
    assert!(!p.book.closes());
}
#[test]
fn scheduled() {
    let mut p = Pump::draft("advanced");
    p.close();
    assert!(!p.book.closes());
}
#[test]
fn repeated_close() {
    let mut p = Pump::draft("settings");
    p.close();
    p.close();
    assert!(!p.book.closes());
}
#[test]
fn installer_takes_over() {
    let mut p = Pump::draft("settings");
    p.close();
    assert!(!p.book.closes());
    p.host.exit = Exit::Asking("settings");
    p.host.review(&mut p.book, true);
    assert_eq!(p.host.exit, Exit::Idle);
    assert!(!p.book.close && p.book.dirty());
}
#[test]
fn composition_first() {
    assert!(super::super::super::editing::finishes(&Event::Close));
}
#[test]
fn save_lost() {
    let mut p = Pump::draft("settings");
    p.press("save");
    p.close();
    assert!(p.book.saving());
    assert!(!p.book.close);
    let crate::data::Read::Page(id) = p.data.drain().pop().unwrap().0 else {
        panic!()
    };
    p.book
        .reply(id, Err(crate::bridge::Error::Lost), &mut p.data);
    p.turn();
    assert!(!p.book.closes());
    assert_eq!(p.host.exit, Exit::Ready);
}
#[test]
fn dialog_failure() {
    let mut p = Pump::draft("settings");
    p.close();
    assert!(!p.book.closes());
    p.host.exit = Exit::Asking("settings");
    p.host.answered(ResultOf::Unavailable, &mut p.book, &p.data);
    assert!(!p.book.closes());
    assert!(!p.host.drawing());
    p.close();
    assert!(!p.book.closes());
    assert_eq!(p.host.exit, Exit::Ready);
    p.host.exit = Exit::Asking("settings");
    p.host.answered(ResultOf::Unavailable, &mut p.book, &p.data);
    assert!(p.book.close);
    assert!(!p.host.drawing());
}
#[test]
fn edited_after_save() {
    let mut p = Pump::draft("settings");
    p.press("save");
    p.close();
    p.book.page(PageSpec {
        name: "tools",
        tab: "",
        create: || Box::new(Draft(true)),
    });
    let Read::Page(id) = p.data.drain().pop().unwrap().0 else {
        panic!()
    };
    p.book.reply(
        id,
        Ok(car_surface::wire::Reply::Ok(Default::default())),
        &mut p.data,
    );
    p.turn();
    assert!(!p.book.closes());
    assert_eq!(p.host.exit, Exit::Ready);
}
#[test]
#[ignore = "gui_lock.sh, unshown owner and dialogs"]
fn closeask_keys() {
    asking(|b, v, s| {
        v.book.page(PageSpec {
            name: "settings",
            tab: "",
            create: || Box::new(Draft(true)),
        });
        for code in [27, 13, 0] {
            b.host.exit(&Event::Close, &mut v.book, &b.data, false);
            b.step(v, s);
            assert_eq!(b.host.live.len(), 1);
            if code == 0 {
                let session = &b.own(0).session;
                session.press(session.with_dialog(|d| d.close).unwrap())
            } else {
                b.press(0, code)
            }
            b.step(v, s);
            assert!(!v.book.closes() && !b.host.active() && v.book.dirty());
        }
    });
}
#[test]
#[ignore = "gui_lock.sh, unshown owner and dialogs"]
fn closeask_owner_notification_keeps_the_editor() {
    use ui::window::modal::{Observer, Signal};
    asking(|b, v, s| {
        send(b, v, "low");
        b.step(v, s);
        let editor = b.own(0).session.clone();
        let focus = editor.with_dialog(|d| d.focus).flatten().unwrap();
        let Some(ui::ime::Target::Field(inbox)) =
            editor.with_dialog(|d| d.tree.get::<Editor>(focus).unwrap().ime_target())
        else {
            panic!()
        };
        inbox.post(ui::ime::Message::Change(ui::ime::Update {
            preedit: Some("Z".into()),
            ..Default::default()
        }));
        b.step(v, s);
        editor.notify(true, Signal::Close);
        b.step(v, s);
        assert!(
            b.host.active(),
            "the owner receives Close after this notification"
        );
        v.book.page(PageSpec {
            name: "tools",
            tab: "",
            create: || Box::new(Draft(true)),
        });
        b.host.exit(&Event::Close, &mut v.book, &b.data, false);
        b.step(v, s);
        assert_eq!(b.host.live.len(), 2);
        assert!(READ.take().contains('Z'));
        b.press(1, 27);
        b.step(v, s);
        assert_eq!(b.host.live.len(), 1);
        assert_eq!(editor.with_dialog(|d| d.focus), Some(Some(focus)));
        assert_eq!(
            editor
                .with_dialog(|d| d.tree.get::<Editor>(focus).unwrap().value().to_owned())
                .unwrap(),
            "Zas typed"
        );
    });
}
#[test]
#[ignore = "gui_lock.sh, unshown owner and dialogs"]
fn closeask_while_open() {
    for action in ["again", "install", "undo", "discard", "open"] {
        asking(|b, v, s| {
            v.book.page(PageSpec {
                name: "settings",
                tab: "",
                create: || Box::new(Draft(true)),
            });
            b.host.exit(&Event::Close, &mut v.book, &b.data, false);
            b.step(v, s);
            b.step(v, s);
            assert_eq!(b.host.live.len(), 1);
            match action {
                "again" => {
                    b.host.exit(&Event::Close, &mut v.book, &b.data, false);
                }
                "install" => b.host.review(&mut v.book, true),
                "undo" => v.book.deliver("settings", Message::Press("undo"), &b.data),
                "discard" => {
                    let q = &b.own(0).session;
                    q.press(q.with_dialog(|d| d.accept.unwrap()).unwrap())
                }
                _ => {
                    assert!(b.host.foreground_question(|_| {}));
                    assert_eq!(b.host.live.len(), 1);
                    b.press(0, 27);
                }
            }
            b.step(v, s);
            b.step(v, s);
            assert!(!b.host.active(), "{action}");
            assert_eq!(
                v.book.close,
                matches!(action, "undo" | "discard"),
                "{action}"
            );
            assert_eq!(v.book.dirty(), action != "undo");
            if matches!(action, "again" | "open") {
                assert_eq!(b.data.page, "settings")
            }
        });
    }
}
#[test]
fn own_setup() {
    let mut p = Pump::draft("settings");
    assert!(!p.host.exit(&Event::Close, &mut p.book, &p.data, true));
    p.turn();
    assert!(!p.book.close);
    assert_eq!(p.host.exit, Exit::Idle);
}
#[test]
fn save_whole() {
    let mut p = Pump::draft("settings");
    p.press("save");
    p.close();
    assert_eq!(p.host.exit, Exit::Waiting);
    let Read::Page(id) = p.data.drain().pop().unwrap().0 else {
        panic!()
    };
    p.book.reply(
        id,
        Ok(car_surface::wire::Reply::Ok(Default::default())),
        &mut p.data,
    );
    p.turn();
    assert!(p.book.close);
    assert_eq!(p.host.exit, Exit::Idle);
}
#[test]
fn session_end() {
    let mut p = Pump::draft("settings");
    assert!(p.host.exit(&Event::EndSession, &mut p.book, &p.data, false));
    assert_eq!(p.host.exit, Exit::Idle);
}
#[test]
fn saved_page() {
    let mut p = Pump::draft("settings");
    p.press("undo");
    p.close();
    assert!(p.book.close);
    assert_eq!(p.host.exit, Exit::Idle);
}

#[test]
fn failure_is_forgotten_after_input_another_page_or_a_shown_question() {
    for change in 0..4 {
        let mut p = Pump::draft("settings");
        p.close();
        p.host.exit = Exit::Asking("settings");
        p.host.answered(ResultOf::Unavailable, &mut p.book, &p.data);
        match change {
            0 => p.press("edit"),
            1 => {
                p.book.page(PageSpec {
                    name: "pending",
                    tab: "",
                    create: || Box::new(Draft(true)),
                });
            }
            2 => {
                p.close();
                assert!(!p.book.closes());
                p.host.exit = Exit::Asking("settings");
                p.host.answered(
                    ResultOf::Dialog(Outcome::Cancel, None),
                    &mut p.book,
                    &p.data,
                );
            }
            _ => {
                p.book.composing = true;
                p.close();
                assert!(!p.host.drawing());
                p.book.composing = false;
                p.turn();
            }
        }
        if change != 3 {
            p.close();
        }
        assert!(!p.book.closes());
        assert_eq!(p.host.exit, Exit::Ready);
        p.host.exit = Exit::Asking("settings");
        p.host.answered(ResultOf::Unavailable, &mut p.book, &p.data);
        assert!(!p.book.closes() && !p.host.drawing(), "{change}");
    }
}

#[test]
fn all_pages_before_discard() {
    for choice in ["keep", "discard", "clean"] {
        let mut p = Pump::draft("settings");
        p.book.page(PageSpec {
            name: "pending",
            tab: "",
            create: || Box::new(Draft(true)),
        });
        p.close();
        assert_eq!(p.book.unsaved(&p.data).unwrap().0, "pending");
        p.host.exit = Exit::Asking("pending");
        if choice == "clean" {
            p.press("undo");
        }
        p.host.answered(
            ResultOf::Dialog(Outcome::Accept, None),
            &mut p.book,
            &p.data,
        );
        p.turn();
        if choice == "clean" {
            assert!(p.book.close);
            continue;
        }
        assert!(!p.book.closes());
        assert_eq!(p.host.exit, Exit::Ready);
        assert_eq!(
            p.book.next_unsaved(&p.data, &p.host.reviewed).unwrap().0,
            "settings"
        );
        p.host.exit = Exit::Asking("settings");
        let result = if choice == "keep" {
            Outcome::Cancel
        } else {
            Outcome::Accept
        };
        p.host
            .answered(ResultOf::Dialog(result, None), &mut p.book, &p.data);
        p.turn();
        assert_eq!(p.book.close, choice == "discard");
        if choice == "keep" {
            assert_eq!(p.data.page, "settings");
            assert_eq!(p.book.unsaved(&p.data).unwrap().0, "pending");
            p.book.deliver("pending", Message::Press("undo"), &p.data);
            assert!(p.book.dirty());
        }
    }
}
