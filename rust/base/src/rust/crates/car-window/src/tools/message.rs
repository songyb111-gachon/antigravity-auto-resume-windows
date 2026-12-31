//! The two Pending editors share a surface, but never an address or a save payload.
use super::{form::*, *};
use crate::{data::Counts, display::conversation};
use car_platform::ui::{Colour, Rect};
use car_ui::{
    clock::{Clock, Motion},
    controls::button::Weight,
    edit::{Counter, Editor, Field, Kind as Edit, TextField},
    layout::{Edges, Kind, Style},
    theme::{Corner, Role, Token},
    tree::{Change, Label, Paint, Widget},
};
use std::time::Duration;
const DELAY: Duration = Duration::from_millis(400);

pub fn waiting(row: &Map, idle: bool) -> bool {
    idle && !yes(row, "demo")
        && !yes(row, "cancel_requested")
        && Counts::is_waiting(text(row, "code"))
}
/// Called after Pending has applied the requested reread.
pub fn requested<'a>(
    asked: &str,
    rows: impl IntoIterator<Item = &'a Map>,
    idle: bool,
) -> Option<&'a Map> {
    if !idle || !crate::reopen::row(asked) {
        return None;
    }
    let mut fields = asked.split(':');
    let once = fields.next() == Some("once_words");
    let id = fields.next()?;
    let thread = fields.next()?;
    let row = rows
        .into_iter()
        .find(|r| text(r, "interruption_id") == Some(id))?;
    (text(row, "thread_id") == Some(thread) && !yes(row, "demo") && (!once || waiting(row, true)))
        .then_some(row)
}

struct Parts {
    frame: Frame,
    edit: Id,
    count: Id,
    refusal: Id,
    preview: Id,
    source: Option<Id>,
    save: Id,
    remove: Option<Id>,
}

pub(crate) struct Draft {
    locale: String,
    title: String,
    category: String,
    thread: String,
    interruption: Option<String>,
    pub current: Option<String>,
    parts: Option<Parts>,
    value: String,
    due: Option<Duration>,
    sent: Option<String>,
    submitted: Option<(String, bool)>,
}
impl Draft {
    pub fn new(w: &Words<'_>, key: &str, row: &Map) -> Option<Self> {
        let once = matches!(key, "once_words" | "once-words" | "remove-once-words");
        if yes(row, "demo")
            || (once
                && if key == "remove-once-words" {
                    !yes(row, "once_words")
                } else {
                    !waiting(row, true)
                })
        {
            return None;
        }
        let thread = text(row, "thread_id")?;
        let current = if once {
            None
        } else if w.data.snapshot_revision != 0 && w.data.message_settings().is_none() {
            return None;
        } else if let Some((saved, _)) = w.data.saved_messages.get(thread) {
            saved.clone()
        } else {
            w.data
                .message_settings()
                .and_then(|m| object(m, "custom_message_by_thread"))
                .and_then(|map| text(map, thread))
                .map(str::to_owned)
        };
        Some(Self {
            locale: w.locale.into(),
            title: conversation(row),
            thread: thread.into(),
            category: text(row, "category").unwrap_or("usage_limit").into(),
            interruption: if once {
                Some(text(row, "interruption_id")?.into())
            } else {
                None
            },
            current,
            parts: None,
            value: String::new(),
            due: Some(Duration::ZERO),
            sent: None,
            submitted: None,
        })
    }
    pub fn read(&self) -> Call {
        call(
            "once-words",
            [(
                "interruption_id",
                self.interruption.as_deref().unwrap().into(),
            )],
        )
    }
    pub fn save(&self, value: Option<&str>) -> Call {
        let mut fields = vec![];
        if let Some(id) = &self.interruption {
            fields.push(("interruption_id", id.as_str().into()));
        }
        fields.push(("thread_id", self.thread.as_str().into()));
        fields.push(("text", stored(value.unwrap_or_default())));
        call(
            if self.interruption.is_some() {
                "once-words"
            } else {
                "conversation-message"
            },
            fields,
        )
    }
    fn preview(&self) -> Call {
        let payload = stored(&self.value);
        let edit = if self.interruption.is_some() {
            ("once_words", payload)
        } else {
            let by_thread = if payload == Value::Null {
                payload
            } else {
                Value::Object(Map::from([(self.thread.as_str().into(), payload)]))
            };
            (
                "changes",
                Value::Object(Map::from([("custom_message_by_thread".into(), by_thread)])),
            )
        };
        call(
            "preview-continuation",
            [
                ("category", self.category.as_str().into()),
                ("thread_id", self.thread.as_str().into()),
                edit,
            ],
        )
    }
}
fn stored(raw: &str) -> Value {
    if raw.trim().is_empty() {
        Value::Null
    } else {
        raw.replace("\r\n", "\n").into()
    }
}

fn refusal(w: &Words<'_>, m: &Map) -> String {
    let Some(english) = text(m, "refusal") else {
        return String::new();
    };
    let reason = text(m, "refusal_code")
        .map(|code| {
            w.data
                .lookup(w.locale, &format!("custom.refusal.{code}"))
                .unwrap_or_else(|| english.into())
                .replace(
                    "{placeholder}",
                    text(m, "refusal_detail").unwrap_or_default(),
                )
                .replace("{max}", &w.embed(Counter::custom("").limit))
        })
        .unwrap_or_else(|| english.into());
    w.field("custom.refused", "reason", reason)
}
fn counter(text: &str) -> Label {
    let count = Counter::custom(text);
    Label::new(
        count.label(),
        Role::Count,
        if count.over() {
            Token::Danger
        } else {
            Token::Secondary
        },
    )
}

struct Quote(Label);
impl Widget for Quote {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.0
            .height(m, (width - 28.).max(1.))
            .max(m.measure.font_height(Role::Body.style(m.text)))
            + 24.
    }
    fn ink(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Ink))
    }
    fn ground(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Inset))
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.skin.well(p.painter, r, Corner::Control, false);
        self.0.paint(
            p,
            Rect::new(
                r.x + 14.,
                r.y + 12.,
                (r.w - 28.).max(0.),
                (r.h - 24.).max(0.),
            ),
        );
    }
}
impl Pane for Draft {
    fn dirty(&self) -> bool {
        self.parts.is_some() && self.value != self.current.as_deref().unwrap_or_default()
    }
    fn build(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog> {
        let s = |k| crate::hero::word(&self.locale, k);
        let once = self.interruption.is_some();
        let name = s(if once {
            "once.title"
        } else {
            "conversation.title"
        });
        let title = format!("{name} - {}", self.title);
        let (mut d, frame) = Frame::new(
            setter,
            m,
            room,
            skin,
            (&title, None),
            &self.locale,
            (624., 545.),
        )?;
        let tree = &mut d.tree;
        tree.set_style(d.body, Style::of(Kind::Page).grow(1));
        let body = tree.add(d.body, column(), None).unwrap();
        label(
            tree,
            body,
            &s(if once {
                "once.help"
            } else {
                "conversation.help"
            }),
            Token::Secondary,
        );
        label(tree, body, &s("custom.placeholders"), Token::Secondary);
        tree.add(body, Style::default().least(0., 6.), None);
        let mut editor = Editor::new(Field::new(Edit::Multi, name));
        editor.load(self.current.as_deref().unwrap_or_default());
        self.value = editor.value().into();
        // Compare edits with the line endings the editor actually loaded.
        if let Some(current) = &mut self.current {
            current.clone_from(&self.value);
        }
        let edit = add(tree, body, Style::default().least(0., 140.), editor);
        tree.add(body, Style::default().least(0., 2.), None);
        let counts = tree
            .add(
                body,
                column().pad(Edges {
                    start: 2.,
                    top: 6.,
                    ..Edges::default()
                }),
                None,
            )
            .unwrap();
        let count = add(tree, counts, Style::default(), counter(&self.value));
        let refusal = label(tree, body, "", Token::Danger);
        tree.show(refusal, false);
        let caption = tree
            .add(
                body,
                column().pad(Edges {
                    top: 10.,
                    bottom: 4.,
                    ..Edges::default()
                }),
                None,
            )
            .unwrap();
        add(
            tree,
            caption,
            Style::default(),
            Label::new(s("preview.title"), Role::Heading, Token::Ink),
        );
        tree.add(body, Style::default().least(0., 2.), None);
        let preview = add(
            tree,
            body,
            Style::default(),
            Quote(Label::new("", Role::Body, Token::Ink)),
        );
        tree.add(body, Style::default().least(0., 2.), None);
        let source = (!once).then(|| label(tree, body, "", Token::Secondary));
        if let Some(id) = source {
            tree.show(id, false)
        }
        let foot = frame.footer;
        let remove = (!once).then(|| button(tree, foot, &s("conversation.remove"), Weight::Plain));
        if let Some(id) = remove {
            enable(
                tree,
                id,
                &Clock::new(Motion::Nothing),
                self.current.is_some(),
            );
        }
        d.cancel = Some(button(tree, foot, &s("action.cancel"), Weight::Plain));
        let save = button(tree, foot, &s("action.save"), Weight::Primary);
        frame.ready(&mut d, edit);
        self.parts = Some(Parts {
            frame,
            edit,
            count,
            refusal,
            preview,
            source,
            save,
            remove,
        });
        Ok(d)
    }
    fn turn(&mut self, t: &mut Turn<'_>) {
        let w = Words {
            locale: &self.locale,
            data: t.data,
        };
        let p = self.parts.as_ref().unwrap();
        let value = t.dialog.tree.get::<Editor>(p.edit).unwrap().value();
        if self.value != value {
            value.clone_into(&mut self.value);
            self.due = Some(t.now + DELAY);
            t.dialog.tree.change::<Label>(p.count, |l| {
                *l = counter(&self.value);
                Some(Change::Size)
            });
        }
        match t.reply.take() {
            Some(("preview", answer)) if self.sent.as_ref() == Some(&self.value) => {
                let m = result(&answer);
                let quote = m.map_or_else(
                    || w.s("preview.unavailable"),
                    |m| text(m, "text").unwrap_or_default().into(),
                );
                let tree = &mut t.dialog.tree;
                tree.change::<Quote>(p.preview, |q| q.0.set_text(&quote));
                let why = m.map(|m| refusal(&w, m)).unwrap_or_default();
                set(tree, p.refusal, &why);
                tree.show(p.refusal, !why.is_empty());
                if let Some(id) = p.source {
                    let own = m.and_then(|m| text(m, "source")) == Some("conversation");
                    set(
                        tree,
                        id,
                        &if own {
                            w.s("preview.source.conversation")
                        } else {
                            String::new()
                        },
                    );
                    tree.show(id, own);
                }
            }
            Some(("save", answer)) => {
                let submitted = self.submitted.take();
                if matches!(answer, Ok(Reply::Ok(_))) {
                    if let Some((value, save)) = submitted {
                        self.current = (save && !value.trim().is_empty()).then(|| value.clone());
                        t.close = self.value == value;
                    }
                } else {
                    prompts::report_over(&self.locale, &answer, t.out);
                }
            }
            _ => {}
        }
        if let Some(id) = t.click
            && (id == p.save || Some(id) == p.remove)
            && t.submit(
                "save",
                self.save((id == p.save).then_some(&self.value)),
                // DashboardData.CallAsync: sent whatever else is in flight.
                Work::Beside,
            )
        {
            self.submitted = Some((self.value.clone(), id == p.save));
        }
        if !*t.saving
            && self.due.is_some_and(|due| t.now >= due)
            && t.submit("preview", self.preview(), Work::Read)
        {
            self.sent = Some(self.value.clone());
            self.due = None;
        }
        enable(&mut t.dialog.tree, p.save, &t.input.clock, !*t.saving);
        if let Some(id) = p.remove {
            enable(
                &mut t.dialog.tree,
                id,
                &t.input.clock,
                !*t.saving && self.current.is_some(),
            );
        }
        p.frame.layout(t.dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::{Harness, args, build, golden, row};
    fn edit(d: &mut Dialog, value: &str) {
        d.tree.change::<Editor>(d.focus.unwrap(), |e| {
            e.load(value);
            Some(Change::Look)
        });
    }
    #[test]
    fn preview_and_save_are_separate_and_bound_to_the_row() {
        for (key, cmd, index) in [
            ("message", "conversation-message", 0),
            ("once_words", "once-words", 1),
        ] {
            let mut h = Harness::default();
            let mut draft = Draft::new(
                &Words {
                    locale: "en",
                    data: &h.data,
                },
                key,
                &row(),
            )
            .unwrap();
            let mut d = build(&mut draft);
            let (fields, a) = golden(cmd, index);
            let words = text(&fields, "text").unwrap();
            h.step(&mut draft, &mut d, 0, None, None);
            let first = h.one("preview");
            assert_eq!(first.command, "preview-continuation");
            let empty = args(&first);
            assert_eq!(empty["thread_id"], fields["thread_id"]);
            if key == "message" {
                assert_eq!(
                    object(&empty, "changes").unwrap()["custom_message_by_thread"],
                    Value::Null
                );
            } else {
                assert_eq!(empty["once_words"], Value::Null);
            }
            edit(&mut d, words);
            h.step(&mut draft, &mut d, 1, None, None);
            h.step(
                &mut draft,
                &mut d,
                400,
                None,
                Some(("preview", golden("preview-continuation", 0).1)),
            );
            assert!(h.out.is_empty());
            let p = draft.parts.as_ref().unwrap();
            let save = p.save;
            assert_eq!(d.tree.get::<Quote>(p.preview).unwrap().name(), "");
            h.step(&mut draft, &mut d, 401, None, None);
            let next = args(&h.one("preview"));
            assert_eq!(text(&next, "category"), Some("usage_limit"));
            if key == "message" {
                let map = object(
                    object(&next, "changes").unwrap(),
                    "custom_message_by_thread",
                )
                .unwrap();
                assert_eq!(text(map, &draft.thread), Some(words));
            } else {
                assert_eq!(next["once_words"], fields["text"]);
            }
            h.step(
                &mut draft,
                &mut d,
                402,
                Some(save),
                Some(("preview", golden("preview-continuation", 5).1)),
            );
            let c = h.one("save");
            assert_eq!(c.command, cmd);
            assert_eq!(args(&c), fields);
            h.step(&mut draft, &mut d, 403, Some(save), None);
            assert!(h.out.is_empty());
            assert!(h.step(&mut draft, &mut d, 410, None, Some(("save", a))));
            assert_eq!(args(&draft.save(Some(" \r\n ")))["text"], Value::Null);
            assert_eq!(
                text(&args(&draft.save(Some(" a\r\n "))), "text"),
                Some(" a\n ")
            );
        }
    }
    #[test]
    fn hunt_edits_while_saving_survive_the_reply() {
        for (key, command) in [
            ("message", "conversation-message"),
            ("once_words", "once-words"),
        ] {
            for remove in [false, true] {
                if remove && key == "once_words" {
                    continue; // The menu removes one-time words without opening this editor.
                }
                let mut h = Harness::default();
                let mut draft = Draft::new(
                    &Words {
                        locale: "en",
                        data: &h.data,
                    },
                    key,
                    &row(),
                )
                .unwrap();
                draft.current = Some("old".into());
                let mut d = build(&mut draft);
                let p = draft.parts.as_ref().unwrap();
                let button = if remove { p.remove.unwrap() } else { p.save };
                edit(&mut d, "first");
                h.step(&mut draft, &mut d, 0, Some(button), None);
                h.one("save");
                edit(&mut d, "first plus second");
                let index = if remove {
                    3
                } else {
                    usize::from(key == "once_words")
                };
                assert!(!h.step(
                    &mut draft,
                    &mut d,
                    1,
                    None,
                    Some(("save", golden(command, index).1))
                ));
                assert_eq!(draft.value, "first plus second");
            }
        }
    }
    #[test]
    fn refused_text_is_not_lost_and_remove_is_explicit() {
        let mut h = Harness::default();
        let mut draft = Draft::new(
            &Words {
                locale: "en",
                data: &h.data,
            },
            "message",
            &row(),
        )
        .unwrap();
        draft.current = Some("old".into());
        let mut d = build(&mut draft);
        let p = draft.parts.as_ref().unwrap();
        let save = p.save;
        edit(&mut d, "{prompt}");
        h.step(&mut draft, &mut d, 0, Some(save), None);
        assert_eq!(args(&h.one("save")), golden("conversation-message", 1).0);
        // Refused, it is said over the dialog, which stays with every word and its caret.
        assert!(!h.step(
            &mut draft,
            &mut d,
            3,
            None,
            Some(("save", golden("conversation-message", 1).1))
        ));
        let said = h
            .out
            .iter()
            .position(|e| matches!(e, Effect::Over("report", _)));
        h.out.remove(said.expect("said over it"));
        assert_eq!(
            d.tree.get::<Editor>(d.focus.unwrap()).unwrap().value(),
            "{prompt}"
        );
        let remove = draft.parts.as_ref().unwrap().remove.unwrap();
        h.out.clear();
        h.step(&mut draft, &mut d, 4, Some(remove), None);
        assert_eq!(args(&h.one("save")), golden("conversation-message", 3).0);
    }
}

// tests/test_gui_v0611_tools.py: ToolsTests.
#[test]
fn a_conversations_message_is_read_for_that_conversation_alone() {
    let read = |settings: &str| {
        let mut data = Data::default();
        let raw = format!(
            r#"{{"ok":true,"status":{{"enabled":true,"settings":{settings}}},"pending":[],"week":{{}},"history":[]}}"#
        );
        let reply = Reply::read(json::from_str(&raw).unwrap()).unwrap();
        data.complete(crate::data::Read::Dashboard, Ok(reply), 0);
        let w = Words {
            locale: "en",
            data: &data,
        };
        let row = super::tests::row();
        Draft::new(&w, "message", &row).unwrap().current
    };
    let own = super::tests::row();
    let own = text(&own, "thread_id").unwrap();
    let map = |thread: &str| format!(r#"{{"custom_message_by_thread":{{"{thread}":"Carry on"}}}}"#);
    assert_eq!(read(&map(own)).as_deref(), Some("Carry on"));
    assert_eq!(read(&map("another")), None);
    assert_eq!(read("{}"), None);
    let mut data = Data::default();
    data.now = 1.;
    let w = Words {
        locale: "en",
        data: &data,
    };
    let row = super::tests::row();
    assert_eq!(Draft::new(&w, "message", &row).unwrap().current, None);
}

#[test]
fn an_unreadable_message_cannot_be_cleared_from_a_blank_editor() {
    let mut data = Data::default();
    let row = super::tests::row();
    let thread = text(&row, "thread_id").unwrap();
    let draft = |data: &Data| Draft::new(&Words { locale: "en", data }, "message", &row);
    let failed = || {
        crate::data::tests::good(
            r#"{"ok":true,"status":{"settings_unreadable":true,"settings":{}},"pending":[],"history":[],"week":{}}"#,
        )
    };
    let read = crate::data::Read::Dashboard;
    data.ask(read);
    data.complete(read, failed(), 0);
    assert!(draft(&data).is_none());
    let mut effects = vec![];
    Tools::default().request("message", Value::Object(row.clone()), &data, &mut effects);
    assert!(matches!(
        effects.as_slice(),
        [Effect::Ask("settings.load_failed", _)]
    ));
    data.message_saved(thread, Some("A".into()));
    data.ask(read);
    data.complete(read, failed(), 1);
    assert_eq!(data.saved_messages[thread].0.as_deref(), Some("A"));
    assert!(draft(&data).is_none());
    data.ask(read);
    data.complete(read, crate::data::tests::golden("dashboard"), 2);
    assert!(draft(&data).unwrap().current.is_none());
}

#[cfg(test)]
#[path = "once_tests.rs"]
mod once_tests;
