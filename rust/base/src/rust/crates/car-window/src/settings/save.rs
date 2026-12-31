//! Write the snapshot taken on press. An edit made while the bridge is
//! answering is not part of this save, even if the answer returns settings.
use super::*;
use car_ui::dialog::{Answer as Buttons, Dialog, Prompt};
pub struct Saving {
    pub(super) values: Map,
    startup: Option<bool>,
    language_changed: bool,
}
impl Settings {
    pub fn save(&mut self, d: &Data, out: &mut Vec<Effect>) {
        if !self.ready || self.saving.is_some() || d.busy.waiting() || self.restoring {
            return;
        }
        let m = &self.model;
        let delta = m.changes();
        let argument = encode(&delta);
        self.saving = Some(Saving {
            values: delta.into_object().expect("settings diff is a map"),
            startup: (m.startup != m.registered.unwrap_or(false)).then_some(m.startup),
            language_changed: text(&m.values, "interface_language")
                != text(&m.baseline, "interface_language"),
        });
        out.push(call("save", "update", argument, Work::Action))
    }
    fn failed(&mut self, key: Key, d: &Data, a: &Answer, out: &mut Vec<Effect>) {
        self.saving = None;
        self.restoring = false;
        let why = format!("{}\r\n\r\n{}", d.word(&self.locale, key), error(a));
        out.push(prompts::say(&self.locale, key, why, None))
    }
    pub fn saved(&mut self, key: Key, a: &Answer, d: &Data, out: &mut Vec<Effect>) {
        let Some(save) = &self.saving else { return };
        let m = &mut self.model;
        match key {
            "save" => {
                if ok(a).is_none() {
                    self.failed("settings.save_failed", d, a, out);
                    return;
                }
                // Only advance the fields in this write. An untouched panel_theme
                // can have moved independently while the reply was in flight.
                m.baseline.extend(save.values.clone());
                if m.registered.is_none() && save.startup.is_some() {
                    out.push(call("startup.read", "status", String::new(), Work::Beside));
                    return;
                }
            }
            "startup.read" => {
                if let Some(status) = ok(a).and_then(|r| object(r, "status")) {
                    m.know(status)
                }
            }
            "startup" => {
                if ok(a).is_none() {
                    self.failed("settings.save_failed", d, a, out);
                    return;
                }
                m.registered = save.startup
            }
            _ => return,
        }
        if let (Some(startup), Some(was)) = (save.startup, m.registered)
            && startup != was
        {
            if let Some(family) = &d.stuck {
                m.startup = m.registered.unwrap_or_default();
                let w = Words {
                    locale: &self.locale,
                    data: d,
                };
                let host = car_platform::kernel::app_name(Some(family));
                out.push(prompts::say(
                    &self.locale,
                    "inside",
                    w.field("diag.inside_app", "app", host),
                    None,
                ));
            } else {
                out.push(call(
                    "startup",
                    "startup",
                    encode(&body([("enabled", startup.into())])),
                    Work::Beside,
                ));
                return;
            }
        }
        let note = if m.registered.is_none() && save.startup.is_some() {
            "settings.startup_unchecked"
        } else if save.language_changed {
            "settings.language_changed"
        } else {
            "settings.saved"
        };
        self.saving = None;
        // Started is the shell's status-then-detail path. Never release a
        // real watcher start from a settings response.
        out.push(if d.busy.starting {
            Effect::Status
        } else {
            Effect::Started(Some(note))
        });
    }
    pub fn restore(&mut self, d: &Data, out: &mut Vec<Effect>) {
        if d.busy.waiting() || self.restoring || self.saving.is_some() {
            return;
        }
        self.restoring = true;
        self.confirming_restore = true;
        let s = |k| d.word(&self.locale, k);
        let (body, close, accept, cancel) = (
            s("settings.confirm_restore"),
            s("action.close"),
            s("action.restore"),
            s("action.cancel"),
        );
        out.push(Effect::Ask(
            "restore",
            Ask::Dialog(Box::new(move |setter, m, r, skin| {
                Dialog::build(
                    Prompt {
                        title: car_brand::names::NAME,
                        body: &body,
                        close: &close,
                        answer: Buttons::Question {
                            accept: &accept,
                            cancel: &cancel,
                            weight: Weight::Primary,
                            start_on_cancel: true,
                        },
                    },
                    setter,
                    m,
                    r.flow,
                    skin,
                )
            })),
        ))
    }
    pub fn confirm_restore(&mut self, accepted: bool, out: &mut Vec<Effect>) {
        if !std::mem::take(&mut self.confirming_restore) {
            return;
        }
        if !accepted {
            self.restoring = false;
            return;
        }
        // defaults is missing from bridge::ACTIONS. Never allow a replay
        // after a lost answer on the persistent pipe.
        let mut c = Call::read("defaults");
        c.mode = crate::bridge::Mode::Once;
        out.push(Effect::Call("defaults", c, Work::Action))
    }
    pub fn restored(&mut self, key: Key, a: &Answer, d: &Data, out: &mut Vec<Effect>) {
        if !self.restoring {
            return;
        }
        if key == "defaults" {
            if ok(a).is_none() {
                self.failed("settings.restore_failed", d, a, out);
                return;
            }
            out.push(call(
                "restore.describe",
                "describe",
                String::new(),
                Work::Beside,
            ))
        } else if let Some(Value::Array(schema)) = ok(a).and_then(|m| m.get("schema")) {
            self.reload = Some((Some(schema.clone()), d.settings_generation));
            out.push(Effect::Settings(schema.clone()))
        } else {
            self.ready = false;
            self.rebuild = true;
            self.continuation = None;
            self.reload = Some((None, d.settings_generation));
            out.push(Effect::DescriptionFailed);
            self.failed("settings.load_failed", d, a, out)
        }
    }
}
