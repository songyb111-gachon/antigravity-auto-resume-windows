//! Codex homes come from status. Only extra path/alias pairs go back to update.
use super::*;
use car_platform::ui::desktop::{Native, Picked};
const RENAME: [Key; 3] = ["homes.rename.0", "homes.rename.1", "homes.rename.2"];
const REMOVE: [Key; 3] = ["homes.remove.0", "homes.remove.1", "homes.remove.2"];
const MAX: usize = 3;
#[derive(Default)]
pub struct Homes {
    shown: Vec<Map>,
    warning: bool,
    pub suggesting: Option<bool>,
    suggestion: Option<String>,
    full: bool,
    refusal: Option<(Key, String)>,
    initial_alias: String,
    pub alias: Option<(String, String)>,
    pub picker: bool,
    renaming: bool,
    /// Written, and not answered yet; what was asked for meanwhile goes after it.
    writing: Option<Vec<(String, String)>>,
    saved: Option<Vec<(String, String)>>,
    next_homes: Option<Vec<(String, String)>>,
    toggling: Option<bool>,
    confirmed: Option<bool>,
    next_toggle: Option<bool>,
}
impl Homes {
    pub fn status(&mut self, status: &Map) -> bool {
        self.saved = None;
        let old = (
            std::mem::take(&mut self.shown),
            self.warning,
            self.suggesting,
        );
        let view = object(status, "codex_homes");
        self.shown = view
            .map(|v| items(v, "homes").iter().filter_map(map).cloned().collect())
            .unwrap_or_default();
        self.warning = view.is_some_and(|v| yes(v, "unmeasured"));
        if self.toggling.is_none() {
            self.suggesting = Some(
                object(status, "settings").and_then(|s| s.get("home_suggestions"))
                    != Some(&Value::Bool(false)),
            );
            self.confirmed = self.suggesting;
        }
        old.0 != self.shown || old.1 != self.warning || old.2 != self.suggesting
    }
    pub fn suggest(&mut self, r: &Map) {
        self.full = yes(r, "full");
        self.suggestion = text(r, "path")
            .filter(|p| yes(r, "on") && !p.is_empty())
            .map(String::from)
    }
    fn extras(&self) -> Vec<(String, String)> {
        self.shown
            .iter()
            .filter(|h| text(h, "key") != Some(""))
            .filter_map(|h| {
                Some((
                    text(h, "path")?.into(),
                    text(h, "alias").unwrap_or_default().into(),
                ))
            })
            .collect()
    }
    fn pending(&self) -> Vec<(String, String)> {
        self.next_homes
            .as_ref()
            .or(self.writing.as_ref())
            .or(self.saved.as_ref())
            .cloned()
            .unwrap_or_else(|| self.extras())
    }
    pub fn build(&self, v: &mut View<'_>, stack: Id) {
        if car_brand::names::lacks("homes") {
            return;
        }
        let card = card(v, stack, "homes.title");
        help(v, card, "homes.help");
        let mut index = 0;
        for home in &self.shown {
            let extra = text(home, "key") != Some("");
            let alias = if extra {
                text(home, "alias").unwrap_or_default().to_owned()
            } else {
                v.word("homes.default")
            };
            let state = text(home, "state")
                .filter(|s| {
                    matches!(
                        *s,
                        "watched"
                            | "lock_busy"
                            | "unavailable"
                            | "other_home"
                            | "duplicate"
                            | "retiring"
                    )
                })
                .unwrap_or("waiting");
            let state = v.word(&format!("homes.state.{state}"));
            let shown = [&alias, text(home, "path").unwrap_or_default(), &state]
                .into_iter()
                .filter(|part| !part.trim().is_empty())
                .map(|part| words(v).embed(part))
                .collect::<Vec<_>>()
                .join(" · ");
            line(v, card, shown, Token::Ink);
            if extra && text(home, "path").is_some() && index < MAX {
                let r = buttons(v, card);
                v.tree.belongs(r, text(home, "path").unwrap_or_default());
                action(v, r, RENAME[index], "homes.rename", true);
                action(v, r, REMOVE[index], "homes.remove", true);
                index += 1;
            }
        }
        if self.warning {
            help(v, card, "homes.unmeasured")
        }
        if let Some((_, refusal)) = &self.refusal {
            line(
                v,
                card,
                words(v).field("homes.refused", "reason", refusal),
                Token::Danger,
            );
        }
        let add = group(v, card, column(0.).pad(pad(0., 6., 0.)));
        let id = action(v, add, "homes.add", "homes.add", index < MAX);
        v.tree.set_style(id, Style::default().place(Place::Start));
        if let Some(path) = &self.suggestion {
            let k = if self.full {
                "homes.suggest.full"
            } else {
                "homes.suggest.line"
            };
            let b = group(v, card, column(0.).pad(pad(0., 10., 2.)));
            label(
                v,
                b,
                words(v).field(k, "path", path),
                Role::Body,
                Token::Ink,
            );
            let r = buttons(v, card);
            if !self.full {
                action(v, r, "homes.suggest.add", "homes.suggest.add", index < MAX);
            }
            action(v, r, "homes.dismiss", "action.not_now", true);
        }
        let b = group(v, card, column(0.).pad(pad(0., 10., 2.)));
        check(
            v,
            b,
            "homes.suggest.switch",
            v.word("homes.suggest.switch"),
            self.suggesting.unwrap_or(true),
            false,
            true,
        );
        help(v, card, "homes.suggest.help");
    }
    pub fn press(&mut self, key: Key, w: &Words<'_>, out: &mut Vec<Effect>) {
        if self.picker || self.alias.is_some() {
            return;
        }
        let homes = self.extras();
        match key {
            "homes.add" if homes.len() < MAX => {
                self.picker = true;
                out.push(Effect::Ask(
                    "homes.pick",
                    Ask::Windows(Native::File {
                        title: w.s("homes.pick"),
                        folder: true,
                        save_as: None,
                    }),
                ))
            }
            "homes.suggest.add" if !self.full && homes.len() < MAX => {
                if let Some(path) = self.suggestion.clone() {
                    self.ask(path, None, w, out)
                }
            }
            "homes.dismiss" => {
                if let Some(path) = self.suggestion.clone() {
                    out.push(call(
                        "home-dismiss",
                        "home-dismiss",
                        encode(&body([("path", path.into())])),
                        Work::Beside,
                    ))
                }
            }
            "homes.suggest.switch" => {
                let on = !self.suggesting.unwrap_or(true);
                self.suggesting = Some(on);
                self.toggle(on, out)
            }
            _ => {
                if let Some(i) = RENAME.iter().position(|k| *k == key)
                    && let Some((path, name)) = homes.get(i)
                {
                    self.ask(path.clone(), Some(name.clone()), w, out)
                } else if let Some(i) = REMOVE.iter().position(|k| *k == key)
                    && i < homes.len()
                {
                    let mut next = self.pending();
                    next.retain(|(path, _)| *path != homes[i].0);
                    self.write(next, out)
                }
            }
        }
    }
    pub fn picked(&mut self, picked: ResultOf, w: &Words<'_>, out: &mut Vec<Effect>) {
        if std::mem::take(&mut self.picker)
            && let ResultOf::Windows(Picked::File(path)) = picked
            && let Some(path) = path.to_str().filter(|p| !p.is_empty())
        {
            self.ask(path.into(), None, w, out)
        }
    }
    fn ask(&mut self, path: String, name: Option<String>, w: &Words<'_>, out: &mut Vec<Effect>) {
        let suggested = path
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&path);
        self.renaming = name.is_some();
        let name = alias(name.as_deref().unwrap_or(suggested));
        self.initial_alias.clone_from(&name);
        self.alias = Some((path, name.clone()));
        out.push(dialogs::alias(w, name));
    }
    pub fn unfinished(&self) -> bool {
        self.alias
            .as_ref()
            .is_some_and(|(_, alias)| alias != &self.initial_alias)
    }
    pub fn answered(&mut self, accept: bool, out: &mut Vec<Effect>) {
        let Some((path, name)) = self.alias.take() else {
            return;
        };
        if !accept || name.trim().is_empty() {
            return;
        }
        let mut entries = self.pending();
        let name = name.trim().to_owned();
        if self.renaming {
            let Some(entry) = entries.iter_mut().find(|item| item.0 == path) else {
                return;
            };
            entry.1 = name
        } else if entries.len() < MAX {
            entries.push((path, name))
        } else {
            return;
        }
        self.write(entries, out)
    }
    fn toggle(&mut self, on: bool, out: &mut Vec<Effect>) {
        if self.toggling.is_some() {
            self.next_toggle = Some(on);
            return;
        }
        self.toggling = Some(on);
        out.push(call(
            "homes.toggle",
            "update",
            encode(&body([("home_suggestions", on.into())])),
            Work::Beside,
        ))
    }
    fn write(&mut self, entries: Vec<(String, String)>, out: &mut Vec<Effect>) {
        if self.writing.is_some() {
            self.next_homes = Some(entries);
            return;
        }
        let list = |items: &[(String, String)]| {
            Value::Array(
                items
                    .iter()
                    .map(|(p, a)| body([("path", p.clone().into()), ("alias", a.clone().into())]))
                    .collect(),
            )
        };
        let expected = list(&self.pending());
        let homes = list(&entries);
        self.writing = Some(entries);
        self.refusal = None;
        out.push(call(
            "homes.write",
            "update",
            encode(&body([
                ("codex_homes", homes),
                ("expected_codex_homes", expected),
            ])),
            Work::Beside,
        ))
    }
    pub fn reply(&mut self, key: Key, a: &Answer, d: &Data, out: &mut Vec<Effect>) {
        match key {
            "homes.write" => {
                let sent = self.writing.take();
                if ok(a).is_some() {
                    self.saved = sent;
                } else {
                    self.next_homes = None;
                    out.push(Effect::Refresh);
                }
            }
            "homes.toggle" => {
                if let Some(sent) = self.toggling.take() {
                    if ok(a).is_some() {
                        self.confirmed = Some(sent);
                        if matches!(self.refusal, Some(("homes.toggle", _))) {
                            self.refusal = None;
                        }
                    }
                    self.suggesting = Some(self.next_toggle.or(self.confirmed).unwrap_or(true));
                }
            }
            _ => {}
        }
        if key == "homes.write"
            && let Some(homes) = self.next_homes.take()
        {
            self.write(homes, out)
        } else if key == "homes.toggle"
            && let Some(on) = self.next_toggle.take()
        {
            self.toggle(on, out)
        }
        if let Some(m) = ok(a) {
            if key == "homes.write" {
                out.push(Effect::Refresh)
            }
            if matches!(key, "homes.write" | "homes.toggle") {
                if !d.loading(Read::Homes) {
                    out.push(call(
                        "home-suggestion",
                        "home-suggestion",
                        String::new(),
                        Work::Card,
                    ))
                }
            } else if let Some(s) = object(m, "result") {
                self.suggest(s)
            }
        } else if key != "home-suggestion" {
            self.refusal = Some((key, error(a)))
        }
    }
}
fn buttons(v: &mut View<'_>, p: Id) -> Id {
    group(
        v,
        p,
        Style::of(Kind::Wrap {
            gap: 9.,
            line_gap: 0.,
        })
        .pad(pad(9., 2., 6.)),
    )
}
pub fn alias(start: &str) -> String {
    let mut left = 32usize;
    start
        .chars()
        .take_while(|c| {
            if c.len_utf16() > left {
                return false;
            }
            left -= c.len_utf16();
            true
        })
        .collect()
}

#[test]
fn successful_retry_clears_the_switch_refusal() {
    let mut homes = Homes::default();
    let mut out = vec![];
    let data = Data::new();
    homes.toggle(false, &mut out);
    homes.reply(
        "homes.toggle",
        &Err(crate::bridge::Error::Lost),
        &data,
        &mut out,
    );
    assert!(homes.refusal.is_some());
    homes.toggle(false, &mut out);
    homes.reply(
        "homes.toggle",
        &crate::data::tests::golden("update"),
        &data,
        &mut out,
    );
    assert!(homes.refusal.is_none());
}
