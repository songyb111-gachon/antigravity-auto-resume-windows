use super::*;
use crate::page::measure;
use car_platform::ui::{Colour, Drawing, text::Reading};
use car_ui::{
    audit::Checks,
    dialog::{self, Outcome},
    layout::Flow,
    theme::{Appearance, Design, SystemColours, Theme},
};
use car_words::l10n;

#[test]
fn lifecycle_an_open_message_reports_only_real_edits() {
    use car_ui::edit::TextField;
    for key in ["message", "once_words"] {
        let mut tools = Tools::default();
        let mut h = Harness::default();
        let w = Words {
            locale: "en",
            data: &h.data,
        };
        let mut draft = Draft::new(&w, key, &row()).unwrap();
        draft.current = Some("saved\r\nwords".into());
        tools.open(key, draft, &mut vec![]);
        let pane = tools.active.as_ref().unwrap().pane.clone();
        let mut d = build(&mut *pane.borrow_mut());
        assert!(!tools.dirty());
        for value in ["saved\nwords", "edited", "", "saved\nwords"] {
            d.tree
                .change::<car_ui::edit::Editor>(d.focus.unwrap(), |e| {
                    e.load(value);
                    Some(car_ui::tree::Change::Look)
                });
            h.step(&mut *pane.borrow_mut(), &mut d, 0, None, None);
            assert_eq!(tools.dirty(), value != "saved\nwords", "{key} {value}");
        }
    }
}

pub(crate) fn golden(name: &str, i: usize) -> (Map, Answer) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../../tests/golden/bridge")
        .join(format!("{name}.json"));
    let file = json::from_slice(&std::fs::read(path).unwrap())
        .unwrap()
        .into_object()
        .unwrap();
    let Value::Array(cases) = &file["cases"] else {
        panic!()
    };
    let Value::Object(m) = &cases[i] else {
        panic!()
    };
    (
        object(m, "argument").cloned().unwrap_or_default(),
        Ok(Reply::read(m["reply"].clone()).unwrap()),
    )
}
pub(crate) fn args(c: &Call) -> Map {
    json::from_str(&c.argument).unwrap().into_object().unwrap()
}
pub(crate) fn row() -> Map {
    let mut row = golden("once-words", 1).0;
    row.insert("code".into(), "waiting_usage".into());
    row
}
pub(crate) fn checks(d: &Dialog, setter: &Typesetter, skin: &Skin) -> Vec<String> {
    let m = measure(setter, d.room);
    let mut c = Checks::new(d.room.scale, d.room.flow);
    c.track_limit(d.tree.pixels(d.tree.root()), (8192, 8192));
    c.dialog(d, setter, m.text);
    let stops = d.stops();
    for back in [false, true] {
        let mut order = vec![];
        let mut id = None;
        for _ in 0..=stops.len() {
            id = dialog::tab(&stops, id, back);
            if let Some(id) = id {
                order.push(id)
            }
        }
        c.walk(&d.tree, &order, back);
    }
    c.tree("tools", &d.tree, skin, m, d.room.flow);
    c.lines
}
pub(crate) fn matrix(mut test: impl FnMut(&str, &Typesetter, Room, &Skin) -> Vec<String>) {
    let drawing = Drawing::new().unwrap();
    let contrast = Appearance::Contrast(SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    });
    let mut count = 0;
    for &locale in l10n::LOCALES {
        let flow = Flow::of(locale);
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        for design in Design::ALL {
            for appearance in [Appearance::Light, Appearance::Dark, contrast] {
                let skin = Skin::new(&drawing, Theme::new(appearance, design, None));
                for dpi in [1f32, 1.25, 1.5, 1.75, 2.] {
                    for text in [1., 1.5] {
                        let scale = dpi * text;
                        let room = Room {
                            width: (1000. * scale).round() as i32,
                            height: (618. * scale).round() as i32,
                            scale,
                            flow,
                        };
                        let issues = test(locale, &setter, room, &skin);
                        assert!(
                            issues.is_empty(),
                            "{locale} {design:?} dpi={dpi} text={text} {issues:?}"
                        );
                        count += 1;
                    }
                }
            }
        }
    }
    assert_eq!(count, l10n::LOCALES.len() * 90)
}
pub(crate) fn build(p: &mut dyn Pane) -> Dialog {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: 1000,
        height: 618,
        scale: 1.,
        flow: Flow::default(),
    };
    p.build(&setter, measure(&setter, room), room, &skin)
        .unwrap()
}
#[test]
fn editing_dialogs_and_a_broken_close() {
    let data = Data::default();
    let row = row();
    let mut fault = true;
    matrix(|locale, setter, room, skin| {
        let mut issues = vec![];
        for (key, current) in [
            ("message", "Carry on with the plan, please. {reason}"),
            ("once_words", "Then run the tests, please. {reason}"),
        ] {
            let mut edit = Draft::new(
                &Words {
                    locale,
                    data: &data,
                },
                key,
                &row,
            )
            .unwrap();
            edit.current = Some(current.into());
            let m = measure(setter, room);
            let mut d = edit.build(setter, m, room, skin).unwrap();
            assert!(d.caption().maximise.is_none() && d.caption().minimise.is_none());
            issues.extend(checks(&d, setter, skin));
            assert!(
                d.tree
                    .get::<car_ui::edit::Editor>(d.focus.unwrap())
                    .is_some()
            );
            assert!(d.default.is_none());
            if fault {
                d.tree.remove(d.close);
                d.tree.arrange(room, m);
                assert!(!checks(&d, setter, skin).is_empty());
                fault = false;
            }
        }
        issues
    })
}
#[test]
fn only_the_requested_waiting_row() {
    let mut row = row();
    let asked = format!(
        "once_words:{}:{}",
        text(&row, "interruption_id").unwrap(),
        text(&row, "thread_id").unwrap()
    );
    assert!(requested(&asked, [&row], true).is_some());
    assert!(requested(&asked, [&row], false).is_none());
    assert!(requested(&asked.replace("1111", "2222"), [&row], true).is_none());
    row.insert("cancel_requested".into(), true.into());
    assert!(requested(&asked, [&row], true).is_none());
    let asked = asked.replace("once_words", "message");
    assert!(requested(&asked, [&row], true).is_some());
    row.insert("demo".into(), true.into());
    assert!(requested(&asked, [&row], true).is_none());
    let mut tools = Tools::default();
    let mut out = vec![];
    tools.request("message", row.into(), &Data::default(), &mut out);
    assert!(out.is_empty());
}
#[test]
fn once_read_precedes_open_and_cancel_has_no_write() {
    let mut tools = Tools::default();
    let mut out = vec![];
    let data = Data::default();
    tools.request("once_words", row().into(), &data, &mut out);
    let Effect::Call(tag, c, Work::Action) = out.pop().unwrap() else {
        panic!()
    };
    assert_eq!(c.command, "once-words");
    assert_eq!(args(&c), golden("once-words", 0).0);
    tools.reply(tag, golden("once-words", 2).1, &mut out);
    assert!(matches!(out.pop(), Some(Effect::Ask("once_words", _))));
    tools.receive(
        Message::Answered("once_words", ResultOf::Dialog(Outcome::Cancel, None)),
        &data,
        &mut out,
    );
    assert!(out.is_empty() && tools.active.is_none());
}

#[derive(Default)]
pub(crate) struct Harness {
    pub event: Option<Event>,
    pub clip: String,
    pub reads: std::collections::HashMap<Key, bool>,
    pub saved: bool,
    pub out: Vec<Effect>,
    pub input: Input,
    pub data: Data,
    /// The pointer's look the last step asked for.
    pub cursor: Option<car_platform::ui::window::Cursor>,
}
impl car_platform::ui::clipboard::Clipboard for CopySink<'_> {
    fn available(&self) -> bool {
        !self.0.is_empty()
    }
    fn put(&mut self, v: &str) -> bool {
        v.clone_into(self.0);
        true
    }
    fn get(&mut self) -> Option<String> {
        Some(self.0.clone())
    }
}
struct CopySink<'a>(&'a mut String);
impl Harness {
    pub fn step(
        &mut self,
        p: &mut dyn Pane,
        d: &mut Dialog,
        ms: u64,
        click: Option<form::Id>,
        answer: Option<(Key, Answer)>,
    ) -> bool {
        if let Some((k, _)) = answer {
            assert_eq!(self.reads.remove(k), Some(true));
            if k == "save" {
                self.saved = false
            }
        }
        let now = std::time::Duration::from_millis(ms);
        self.input.clock.tick(now);
        let event = self.event.take();
        let mut t = Turn {
            dialog: d,
            data: &self.data,
            out: &mut self.out,
            event: event.as_ref(),
            click,
            now,
            clip: &mut CopySink(&mut self.clip),
            input: &self.input,
            reply: answer,
            reading: &mut self.reads,
            saving: &mut self.saved,
            close: false,
            cursor: None,
        };
        p.turn(&mut t);
        self.cursor = t.cursor;
        t.close
    }
    pub fn one(&mut self, key: Key) -> Call {
        assert_eq!(self.out.len(), 1);
        let Effect::Call(tag, c, _) = self.out.pop().unwrap() else {
            panic!()
        };
        assert_eq!(key, tag);
        c
    }
}

#[test]
fn hunt_message_confirmation_reaches_the_selected_pending_row() {
    use crate::actions::tests::{data, matrix, mount, view};
    use car_surface::wire::{Part, PendingRow};
    use car_ui::tree::Widget;
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        let row = row();
        let id = text(&row, "interruption_id").unwrap().to_owned();
        d.snapshot.as_mut().unwrap().pending =
            Part::Got(vec![PendingRow::read(Value::Object(row)).unwrap()]);
        let mut book = crate::page::Book::default();
        let mut shell = mount(layout, &d, &mut book);
        NOTE.set(Some((Some(id), "conversation.set")));
        book.update(&mut view(&mut shell, &d, layout));
        assert_eq!(
            shell
                .tree
                .get::<crate::page::Label>(shell.nodes.id("pending.note").unwrap())
                .unwrap()
                .name(),
            d.word(layout.locale, "conversation.set")
        );
    })
}

#[test]
fn taking_words_away_also_works_after_waiting() {
    let mut tools = Tools::default();
    let mut d = Data::default();
    let mut out = vec![];
    let mut row = row();
    row.insert("code".into(), "sent".into());
    row.insert("once_words".into(), true.into());
    tools.request("remove-once-words", row.clone().into(), &d, &mut out);
    let Effect::Call("remove", c, Work::Action) = out.pop().unwrap() else {
        panic!()
    };
    let (fields, a) = golden("once-words", 6);
    assert_eq!(args(&c), fields);
    tools.reply("remove", a, &mut out);
    assert_eq!(
        take_pending_note(),
        Some((
            text(&row, "interruption_id").map(str::to_owned),
            "once.removed"
        ))
    );
    assert_eq!(take_pending_note(), None);
    assert!(matches!(out.pop(), Some(Effect::AfterChange)));
    row.insert("code".into(), "scheduled".into());
    row.insert("postponed_until".into(), 5.into());
    d.now = 5.;
    tools.request("unpostpone", row.clone().into(), &d, &mut out);
    assert!(out.is_empty());
    d.now = 4.;
    tools.request("unpostpone", row.into(), &d, &mut out);
    assert!(matches!(
        out.pop(),
        Some(Effect::Call("unpostpone", _, Work::Action))
    ));
}

#[test]
fn the_install_is_the_setup_windows_and_yields_to_another_installer() {
    struct Job(Installation, bool);
    impl Pane for Job {
        fn installation(&self) -> Installation {
            self.0
        }
        fn finish(&mut self, a: ResultOf, _: &Data, _: &mut Vec<Effect>) {
            self.0 = match (self.0, a) {
                (Installation::Idle, ResultOf::Dialog(..)) => {
                    self.1 = true;
                    Installation::Running
                }
                (Installation::Running, ResultOf::Setup(ended)) => {
                    assert!(ended.taken);
                    Installation::Idle
                }
                _ => panic!("a second install"),
            }
        }
        fn reopen(&self) -> bool {
            self.0 == Installation::Running
        }
        fn setup(&mut self) -> Option<Setup> {
            std::mem::take(&mut self.1).then(|| Setup::new("".as_ref(), "2", None, |_| 0))
        }
        fn build(&mut self, _: &Typesetter, _: Measuring<'_>, _: Room, _: &Skin) -> Drawn<Dialog> {
            unreachable!()
        }
        fn turn(&mut self, _: &mut Turn<'_>) {
            unreachable!()
        }
    }
    let mut t = Tools::default();
    let mut out = vec![];
    t.open("versions", Job(Installation::Idle, false), &mut out);
    let answer = |t: &mut Tools, a: ResultOf, out: &mut Vec<Effect>| {
        out.clear();
        t.receive(Message::Answered("versions", a), &Data::new(), out);
    };
    answer(&mut t, ResultOf::Dialog(Outcome::Accept, None), &mut out);
    assert!(matches!(
        out.as_slice(),
        [
            Effect::Version(VersionFact::Installing),
            Effect::Setup("versions", _)
        ]
    ));
    assert!(t.working());
    let ended = crate::page::Ended {
        code: Some(0),
        taken: true,
        ..Default::default()
    };
    answer(&mut t, ResultOf::Setup(ended), &mut out);
    assert!(!t.working());
    assert!(matches!(
        out.as_slice(),
        [Effect::Version(VersionFact::Restore)]
    ));
}

#[test]
fn provider_writes_the_edit_and_a_save_press_reaches_the_pane_once() {
    use car_ui::access::Act;
    let mut h = Harness::default();
    let mut draft = Draft::new(
        &Words {
            locale: "en",
            data: &h.data,
        },
        "once_words",
        &row(),
    )
    .unwrap();
    let mut d = build(&mut draft);
    let editor = d.focus.unwrap();
    let save = d
        .stops()
        .into_iter()
        .find(|&id| Some(id) != d.cancel && d.tree.get::<form::Face>(id).is_some())
        .unwrap();
    for (id, act) in [(editor, Act::Write("example".into())), (save, Act::Press)] {
        assert!(form::access(
            &mut d,
            &mut h.input,
            &crate::page::DialogAction {
                id,
                act,
                part: None
            }
        ));
    }
    let click = h.input.route(
        &mut d,
        None,
        &mut CopySink(&mut h.clip),
        std::time::Duration::ZERO,
    );
    assert_eq!(click, Some(save));
    h.step(&mut draft, &mut d, 0, click, None);
    assert_eq!(text(&args(&h.one("save")), "text"), Some("example"));
    assert!(
        h.input
            .route(
                &mut d,
                None,
                &mut CopySink(&mut h.clip),
                std::time::Duration::ZERO
            )
            .is_none()
    );
}
#[test]
fn the_shell_consumes_a_handover_once() {
    let mut tools = Tools::default();
    let mut h = Harness::default();
    let mut out = vec![];
    tools.open("versions", crate::versions::tests::handed(&mut h), &mut out);
    out.clear();
    assert!(tools.installation() == Installation::Running);
    for _ in 0..2 {
        let ended = crate::page::Ended {
            code: Some(car_installer::HANDED_OVER),
            ..Default::default()
        };
        tools.receive(
            Message::Answered("versions", ResultOf::Setup(ended)),
            &Data::new(),
            &mut out,
        );
    }
    assert!(matches!(out.as_slice(), [Effect::Close]));
    assert!(!crate::versions::take_close());
}

#[test]
fn a_message_is_saved_whatever_else_is_in_flight() {
    let mut h = Harness::default();
    h.data.busy.change(false, true);
    let w = Words {
        locale: "en",
        data: &h.data,
    };
    let mut draft = Draft::new(&w, "message", &row()).unwrap();
    let mut d = build(&mut draft);
    let save = d
        .stops()
        .into_iter()
        .rfind(|&id| d.tree.get::<form::Face>(id).is_some());
    h.step(&mut draft, &mut d, 0, save, None);
    let saves = h.out.iter().filter_map(|e| match e {
        Effect::Call("save", _, work) => Some(*work == Work::Beside),
        _ => None,
    });
    assert_eq!(saves.collect::<Vec<_>>(), [true]);
}

#[test]
fn constrained_editors_keep_their_names_and_the_next_dialog_checks_lines_again() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let data = Data::default();
    let w = Words {
        locale: "en",
        data: &data,
    };
    for key in ["message", "once_words"] {
        let mut draft = Draft::new(&w, key, &row()).unwrap();
        draft.current = Some("Continue".into());
        let mut d = build(&mut draft);
        let m = measure(&setter, d.room);
        let edit = d.focus.unwrap();
        let names = |d: &Dialog| {
            let mut names = Vec::new();
            d.tree.walk(|n| {
                if d.stops().contains(&n.id) {
                    names.push(n.widget.unwrap().said().name.to_string());
                }
            });
            names
        };
        let spoken = names(&d);
        assert!(
            spoken.len() >= 3 && spoken.iter().all(|n| !n.trim().is_empty()),
            "{spoken:?}"
        );
        assert!(checks(&d, &setter, &skin).is_empty());
        let mut clipped = d.tree.pixels(edit);
        clipped.h = 4;
        d.tree.arrange_slots(d.room, m, &[(edit, clipped)]);
        let root = d.tree.pixels(d.tree.root());
        let mut audit = Checks::new(1., d.room.flow);
        for (limit, cut) in [
            ((root.w, root.h + 1), false),
            ((root.w + 1, root.h + 1), true),
            ((root.w + 1, root.h), false),
            ((root.w + 1, root.h + 1), true),
        ] {
            audit.lines.clear();
            audit.track_limit(root, limit);
            audit.tree(key, &d.tree, &skin, m, d.room.flow);
            assert_eq!(names(&d), spoken);
            assert_eq!(
                audit
                    .lines
                    .iter()
                    .filter(|l| l.contains("text line cut"))
                    .count(),
                usize::from(cut),
                "{key} {:?}",
                audit.lines
            );
        }
    }
}
