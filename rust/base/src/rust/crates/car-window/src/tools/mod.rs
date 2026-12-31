//! Non-tab tools. The caller passes the chosen row by value, never a row index.
//! See STEP-W2E.md for the Tool keys and payloads.
use crate::{
    bridge::{Answer, Call},
    data::Data,
    display::{Words, object, text, yes},
    page::{
        Ask, Effect, Installation, Key, Message, Page, ResultOf, Setup, VersionFact, View, Work,
    },
    prompts,
};
use car_machine::json::{self, Map, Value};
use car_platform::ui::{Drawn, clipboard::System, text::Typesetter, window::Event};
use car_surface::wire::Reply;
use car_ui::{
    dialog::{Dialog, Session},
    layout::Measuring,
    paint::Skin,
    tree::Room,
};
use std::{cell::RefCell, rc::Rc, time::Instant};

pub(crate) mod form;
mod message;
mod render;
pub use render::render_dialog;
mod log;
pub(crate) mod report;
pub(crate) mod table;
use form::{Input, Turn};
pub(crate) use message::Draft;
pub use message::{requested, waiting};

// Pending is a separate retained page, with no reply channel in Book.
// One window per UI thread. Only an id and a catalog key cross this boundary.
thread_local! {
    static NOTE: std::cell::Cell<Option<(Option<String>,Key)>> = const {std::cell::Cell::new(None)};
}
pub fn take_pending_note() -> Option<(Option<String>, Key)> {
    NOTE.take()
}
pub fn create() -> Box<dyn Page> {
    Box::<Tools>::default()
}

pub(crate) fn result(answer: &Answer) -> Option<&Map> {
    let Ok(Reply::Ok(m)) = answer else {
        return None;
    };
    object(m, "result")
}

fn call(command: Key, fields: impl IntoIterator<Item = (&'static str, Value)>) -> Call {
    let args: Map = fields.into_iter().map(|(k, v)| (k.into(), v)).collect();
    let options = json::Options::wire().separators(",", ":");
    Call {
        argument: json::to_string(&args.into(), &options).expect("flat string arguments"),
        ..Call::read(command)
    }
}

pub(crate) trait Pane {
    fn dirty(&self) -> bool {
        false
    }
    fn installation(&self) -> Installation {
        Installation::Idle
    }
    fn build(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog>;
    fn access(&mut self, _d: &mut Dialog, _input: &Input, _r: &crate::page::DialogAction) -> bool {
        false
    }
    fn turn(&mut self, t: &mut Turn<'_>);
    /// What comes next is the setup window's, not a dialog of its own.
    fn setup(&mut self) -> Option<Setup> {
        None
    }
    fn after(&mut self) -> Option<crate::versions::After> {
        None
    }
    fn reopen(&self) -> bool {
        false
    }
    fn finish(&mut self, _answer: ResultOf, _data: &Data, _out: &mut Vec<Effect>) {}
}

struct Active {
    tag: Key,
    pane: Rc<RefCell<dyn Pane>>,
    input: Input,
    started: Instant,
    reply: std::collections::VecDeque<(Key, Answer)>,
}

// Only a mounted dialog receives its read. A new opening may have to wait
// for a previous read of the same kind to finish on the shared pipe.
#[derive(Default)]
struct Tools {
    rendered: Option<Dialog>,
    active: Option<Active>,
    reading: std::collections::HashMap<Key, bool>,
    loading: Option<Draft>,
    after: Option<crate::versions::After>,
    saving: bool,
    pending_id: Option<String>,
    locale: String,
}
impl Tools {
    fn open(&mut self, tag: Key, pane: impl Pane + 'static, out: &mut Vec<Effect>) {
        let pane = Rc::new(RefCell::new(pane));
        let make = pane.clone();
        out.push(Effect::Ask(
            tag,
            Ask::Dialog(Box::new(move |setter, m, r, s| {
                make.borrow_mut().build(setter, m, r, s)
            })),
        ));
        self.active = Some(Active {
            tag,
            pane,
            input: Input::default(),
            started: Instant::now(),
            reply: Default::default(),
        });
    }
    fn request(&mut self, key: Key, payload: Value, d: &Data, out: &mut Vec<Effect>) {
        if self.active.is_some()
            || self.after.is_some()
            || self.loading.is_some()
            || self.saving
            || d.busy.waiting()
                && !matches!(
                    key,
                    "logs"
                        | "log"
                        | "own-report"
                        | "own_report"
                        | "detection-check"
                        | "detection_check"
                )
        {
            return;
        }
        self.locale = d
            .words
            .as_ref()
            .and_then(|w| w.language.as_str())
            .unwrap_or("en")
            .into();
        let w = Words {
            locale: &self.locale,
            data: d,
        };
        match key {
            "versions" | "install-version" => {
                if let Some(p) = crate::versions::open(&self.locale, d, out) {
                    self.open("versions", p, out)
                }
            }
            "own-report" | "own_report" => {
                self.open("own-report", crate::own_report::open(&self.locale), out)
            }
            "detection-check" | "detection_check" => {
                self.open("detection-check", report::Report::check(&self.locale), out)
            }
            "logs" | "log" => {
                let query = match &payload {
                    Value::Str(s) => s.as_str(),
                    Value::Object(m) => text(m, "query"),
                    _ => None,
                };
                self.open(
                    "logs",
                    log::Log::new(&self.locale, query.unwrap_or_default()),
                    out,
                )
            }
            "unpostpone" => {
                let Ok(row) = payload.into_object() else {
                    return;
                };
                let (Some(id), Some(thread)) =
                    (text(&row, "interruption_id"), text(&row, "thread_id"))
                else {
                    return;
                };
                if waiting(&row, true) && crate::display::number(&row, "postponed_until") > d.now {
                    self.pending_id = Some(id.into());
                    self.saving = true;
                    out.push(Effect::Call(
                        "unpostpone",
                        call(
                            "unpostpone",
                            [("interruption_id", id.into()), ("thread_id", thread.into())],
                        ),
                        Work::Action,
                    ));
                }
            }
            "message"
            | "conversation-message"
            | "once_words"
            | "once-words"
            | "remove-once-words" => {
                let Ok(row) = payload.into_object() else {
                    return;
                };
                let Some(draft) = Draft::new(&w, key, &row) else {
                    if matches!(key, "message" | "conversation-message")
                        && !yes(&row, "demo")
                        && d.snapshot_revision != 0
                        && d.message_settings().is_none()
                    {
                        let reason = "settings.load_failed";
                        out.push(prompts::say(&self.locale, reason, w.s(reason), None));
                    }
                    return;
                };
                self.pending_id = text(&row, "interruption_id").map(str::to_owned);
                match key {
                    "remove-once-words" => {
                        self.saving = true;
                        out.push(Effect::Call("remove", draft.save(None), Work::Action));
                    }
                    "once_words" | "once-words" => {
                        out.push(Effect::Call("read-once", draft.read(), Work::Action));
                        self.loading = Some(draft)
                    }
                    _ => self.open("message", draft, out),
                }
            }
            _ => {}
        }
    }
    fn reply(&mut self, key: Key, a: Answer, out: &mut Vec<Effect>) {
        if key == "pick-status" {
            if let Some(after) = self.after.take() {
                let data = Data::default();
                let said = after.said(
                    &Words {
                        locale: &self.locale,
                        data: &data,
                    },
                    &a,
                );
                out.push(prompts::say(&self.locale, "report", said, None));
                out.push(Effect::AfterChange);
            }
            return;
        }
        if key == "read-once" {
            if let Some(mut edit) = self.loading.take() {
                if matches!(a, Ok(Reply::Ok(_))) {
                    edit.current = result(&a).and_then(|m| text(m, "text")).map(str::to_owned);
                    self.open("once_words", edit, out)
                } else {
                    prompts::report(&self.locale, &a, out)
                }
            }
            return;
        }
        if matches!(key, "save" | "remove" | "unpostpone") && self.saving {
            self.saving = false;
            if matches!(a, Ok(Reply::Ok(_))) {
                let set = result(&a).is_some_and(|r| yes(r, "set"));
                let once = key == "remove"
                    || self.active.as_ref().is_some_and(|a| a.tag == "once_words")
                    || result(&a).is_some_and(|r| r.contains_key("interruption_id"));
                let word = match (key, once, set) {
                    ("unpostpone", _, _) => "result.unpostponed",
                    (_, true, true) => "once.set",
                    (_, true, false) => "once.removed",
                    (_, false, true) => "conversation.set",
                    (_, false, false) => "conversation.removed",
                };
                NOTE.set(Some((self.pending_id.take(), word)));
            }
            if matches!(a, Ok(Reply::Ok(_))) || key != "save" {
                prompts::report(&self.locale, &a, out);
                out.push(Effect::AfterChange);
            } else if self.active.is_none() {
                prompts::report(&self.locale, &a, out)
            }
            if key != "save" {
                return;
            }
        }
        if self.reading.remove(key) == Some(true)
            && let Some(active) = &mut self.active
        {
            active.reply.push_back((key, a));
        }
    }
}
impl Page for Tools {
    fn dirty(&self) -> bool {
        self.active
            .as_ref()
            .is_some_and(|a| a.pane.borrow().dirty())
    }
    fn installation(&self) -> Installation {
        self.active
            .as_ref()
            .map_or(Installation::Idle, |a| a.pane.borrow().installation())
    }
    fn working(&self) -> bool {
        self.installation() != Installation::Idle
    }
    fn build(&mut self, _: &mut View<'_>) {}
    fn render(
        &mut self,
        frame: car_ui::render_job::window::Frame<'_>,
        view: &mut View<'_>,
        answers: &car_ui::render_job::Answers,
        notes: &mut Vec<String>,
    ) {
        let dialog = frame.map("dialog");
        let Some(kind) = dialog["kind"].as_str() else {
            return;
        };
        if !matches!(
            kind,
            "logs" | "detection-check" | "own-report" | "versions" | "message" | "once_words"
        ) {
            return;
        }
        self.rendered = render::show(dialog, view, answers);
        if self.rendered.is_none() {
            notes.push(format!("cannot build the {kind} dialog from this frame"))
        }
    }
    fn receive(&mut self, m: Message, d: &Data, out: &mut Vec<Effect>) {
        match m {
            Message::Tool(key, value) => self.request(key, value, d, out),
            Message::Reply(key, a) => self.reply(key, a, out),
            Message::Answered(key, a) if self.active.as_ref().is_some_and(|x| x.tag == key) => {
                let active = self.active.take().unwrap();
                for live in self.reading.values_mut() {
                    *live = false
                }
                let before = active.pane.borrow().installation();
                active.pane.borrow_mut().finish(a, d, out);
                let now = active.pane.borrow().installation();
                if now == Installation::Running && before == Installation::Idle {
                    out.push(Effect::Version(VersionFact::Installing));
                }
                if now == Installation::Idle && crate::versions::take_close() {
                    out.push(Effect::Close);
                    return;
                }
                if now == Installation::Idle && before != Installation::Idle {
                    out.push(Effect::Version(VersionFact::Restore));
                }
                if let Some(after) = active.pane.borrow_mut().after() {
                    out.push(Effect::Version(VersionFact::Installed(
                        after.version.clone(),
                    )));
                    self.after = Some(after);
                    out.push(Effect::Call(
                        "pick-status",
                        Call::read("status"),
                        Work::Action,
                    ));
                }
                if active.pane.borrow().reopen() {
                    let pane = active.pane.clone();
                    let setup = pane.borrow_mut().setup();
                    out.push(match setup {
                        Some(setup) => Effect::Setup(key, setup),
                        None => Effect::Ask(
                            key,
                            Ask::Dialog(Box::new(move |s, m, r, skin| {
                                pane.borrow_mut().build(s, m, r, skin)
                            })),
                        ),
                    });
                    self.active = Some(Active {
                        tag: key,
                        pane: active.pane,
                        input: Input::default(),
                        started: Instant::now(),
                        reply: Default::default(),
                    });
                }
            }
            _ => {}
        }
    }
    fn dialog_access(&mut self, key: Key, s: &Session, r: &crate::page::DialogAction) -> bool {
        let Some(active) = self.active.as_mut().filter(|a| a.tag == key) else {
            return false;
        };
        s.with_dialog(|d| {
            active.pane.borrow_mut().access(d, &active.input, r)
                || form::access(d, &mut active.input, r)
        })
        .unwrap_or(false)
    }
    fn dialog(
        &mut self,
        key: Key,
        s: &Session,
        event: Option<&Event>,
        data: &Data,
        out: &mut Vec<Effect>,
    ) {
        let Some(active) = self.active.as_mut().filter(|x| x.tag == key) else {
            return;
        };
        let Some(handle) = s.with_window(|w| w.number()) else {
            return;
        };
        let mut cursor = None;
        let close = s
            .with_dialog(|dialog| {
                let mut clip = System(handle);
                let now = active.started.elapsed();
                let click = active.input.route(dialog, event, &mut clip, now);
                let mut t = Turn {
                    dialog,
                    data,
                    out,
                    event,
                    click,
                    now,
                    clip: &mut clip,
                    input: &active.input,
                    reply: active.reply.pop_front(),
                    reading: &mut self.reading,
                    saving: &mut self.saving,
                    close: false,
                    cursor: None,
                };
                active.pane.borrow_mut().turn(&mut t);
                cursor = t.cursor;
                if t.close {
                    Some(t.dialog.close)
                } else if t.click.is_some()
                    && (t.click == t.dialog.accept || t.click == t.dialog.cancel)
                {
                    t.click
                } else {
                    None
                }
            })
            .flatten();
        if let Some(c) = cursor {
            s.with_window(|w| w.set_cursor(c));
        }
        if let Some(id) = close {
            s.press(id)
        }
    }
}
#[cfg(test)]
pub(crate) mod tests;
