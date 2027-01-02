//! The ordered contents of the sheet. No visibility is inferred from a
//! native handle, so fitting before first paint sees exactly the same rows.
use crate::{
    window::{Action, Window},
    *,
};
use car_ui::{
    controls::step::Stage,
    theme::{Role, Token},
};

fn plugin() -> bool {
    car_brand::names::IS_CODEX || matches!(car_brand::product_text!(setup_plugin, ""), "yes")
}

pub(crate) enum Item {
    Label(Role, Token),
    Point(u8, String),
    Pair(String),
    Rule,
    Bar,
    Step(Stage, String),
    Callout,
    Link(Action),
    Choice(Action, String),
    Check(Action, bool),
    Area(Action),
    Picker,
}
pub(crate) struct Row {
    pub gap: i32,
    pub text: String,
    pub item: Item,
}
#[derive(Default)]
struct Rows(Vec<Row>);
impl Rows {
    fn add(&mut self, gap: i32, text: String, item: Item) {
        self.0.push(Row { gap, text, item })
    }
    fn title(&mut self, s: String) {
        self.add(0, s, Item::Label(Role::Title, Token::Ink))
    }
    fn ink(&mut self, gap: i32, s: String) {
        self.add(gap, s, Item::Label(Role::Body, Token::Ink))
    }
    fn aside(&mut self, gap: i32, s: String) {
        self.add(gap, s, Item::Label(Role::Body, Token::Secondary))
    }
    fn label(&mut self, gap: i32, s: String) {
        self.add(gap, s, Item::Label(Role::Label, Token::Secondary))
    }
    fn call(&mut self, s: String) {
        self.add(12, s, Item::Callout)
    }
    fn place(&mut self, w: &Window, gap: i32) {
        self.label(gap, w.words.say("installer.options.location"));
        self.ink(2, w.flow.facts.home.clone())
    }
    fn notes(&mut self, w: &Window, own: bool) {
        if !own {
            self.add(
                16,
                w.words.versions(&w.flow),
                Item::Label(Role::Label, Token::Ink),
            )
        }
        self.label(
            if own { 8 } else { 6 },
            w.words.say("installer.update.whats_new"),
        );
        self.add(
            6,
            w.flow
                .notes
                .as_deref()
                .map(notes::readable)
                .unwrap_or_else(|| w.words.say("installer.update.no_notes")),
            Item::Area(Action::Notes),
        );
    }
    fn log(&mut self, w: &Window, gap: i32, toggle: bool) {
        if toggle {
            self.add(
                gap,
                w.words.say(if w.log_shown {
                    "installer.log.hide"
                } else {
                    "installer.log.show"
                }),
                Item::Link(Action::Toggle),
            )
        }
        // The buffer belongs to the window. Fitting a hidden page never copies it.
        self.add(6, String::new(), Item::Area(Action::Log))
    }
}
impl Window {
    pub(crate) fn rows(&self, page: Page) -> Vec<Row> {
        use Action::*;
        let mut r = Rows::default();
        let w = self.words;
        let s = |key: &str| w.say(key);
        let f = &self.flow;
        let fact = &f.facts;
        let a = &f.answers;
        match page {
            Page::Welcome => {
                r.title(s("installer.welcome.heading"));
                r.ink(8, s("installer.welcome.what"));
                r.add(8, s("installer.welcome.guide"), Item::Link(Guide));
                for (i, k) in ["notices", "resumes", "message"].into_iter().enumerate() {
                    let name = format!("installer.welcome.{k}");
                    r.add(
                        if i == 0 { 12 } else { 10 },
                        s(&name),
                        Item::Point(i as u8 + 1, s(&format!("{name}_help"))),
                    )
                }
                r.label(16, s("installer.language"));
                r.add(6, s("installer.language"), Item::Picker);
            }
            Page::Options => {
                r.title(s("installer.options.heading"));
                r.place(self, 8);
                if let Some(installed) = fact.installed.filter(|_| f.edition_change()) {
                    let mut notice = w.fill(
                        "installer.options.edition_change",
                        &[
                            ("from", &s(installed.key())),
                            ("to", &s(fact.edition.key())),
                        ],
                    );
                    notice.push(' ');
                    notice.push_str(&s(if fact.edition == Edition::Advanced {
                        "installer.options.to_advanced"
                    } else {
                        "installer.options.to_standard"
                    }));
                    r.add(16, notice, Item::Callout);
                    if f.offers_deletion() {
                        r.ink(16, s("installer.options.saved_accounts"))
                    }
                    r.add(
                        10,
                        s("installer.options.edition_confirm"),
                        Item::Check(Change, a.change),
                    );
                    if f.offers_deletion() {
                        r.add(
                            10,
                            s("installer.options.delete_saved_accounts"),
                            Item::Check(DeleteAccounts, a.delete_accounts),
                        )
                    }
                } else if f.upgrade() {
                    r.ink(16, s("installer.options.kept"))
                } else {
                    r.add(16, s("field.startup"), Item::Check(SignIn, a.sign_in))
                }
                if plugin() {
                    r.aside(16, s("installer.options.plugin"));
                }
                if f.upgrade() && !f.edition_change() && f.notes.is_some() {
                    r.notes(self, false)
                }
                if !f.upgrade() {
                    r.label(16, s("installer.options.installed"));
                    for (key, help) in [
                        ("watcher", "watcher_help"),
                        ("dashboard", "dashboard_help"),
                        ("plugin_name", "plugin_help"),
                        (
                            "advanced",
                            if f.choices_come_back() {
                                "advanced_help_kept"
                            } else {
                                "advanced_help"
                            },
                        ),
                    ] {
                        if (key == "advanced" && fact.edition != Edition::Advanced)
                            || (key == "plugin_name" && !plugin())
                        {
                            continue;
                        }
                        r.add(
                            8,
                            s(&format!("installer.options.{key}")),
                            Item::Pair(s(&format!("installer.options.{help}"))),
                        );
                        r.add(8, String::new(), Item::Rule);
                    }
                    r.aside(8, s("installer.options.no_admin"))
                }
            }
            Page::Maintain => {
                r.title(w.fill("installer.maintain.heading", &[("version", &fact.version)]));
                r.place(self, 8);
                r.add(
                    16,
                    s("installer.maintain.repair"),
                    Item::Choice(Repair, s("installer.maintain.repair_help")),
                );
                r.add(
                    8,
                    s("installer.remove"),
                    Item::Choice(Remove, s("installer.maintain.remove_help")),
                );
            }
            Page::Confirm => {
                r.title(s("installer.uninstall.heading"));
                let removal = if plugin() {
                    "installer.uninstall.what"
                } else {
                    // The plugin-specific explanation promises to remove a registration.
                    "installer.maintain.remove_help"
                };
                r.ink(8, s(removal));
                if fact.shortcut {
                    r.ink(6, s("installer.uninstall.desktop_shortcut"))
                }
                r.place(self, 16);
                r.add(
                    16,
                    s("installer.uninstall.purge"),
                    Item::Check(Purge, a.purge),
                );
                if car_brand::names::IS_CODEX && fact.accounts {
                    r.ink(6, s("installer.uninstall.saved_accounts"))
                }
            }
            Page::Notes => {
                r.title(w.versions(f));
                r.notes(self, true)
            }
            Page::Progress => {
                r.title(s(f.heading()));
                r.ink(8, w.step(self.progress.step));
                r.add(10, String::new(), Item::Bar);
                for (index, (step, stage)) in self.progress.listed(f).into_iter().enumerate() {
                    let status = match stage {
                        Stage::Now => "now",
                        Stage::Done => "done",
                        _ => "todo",
                    };
                    r.add(
                        if index == 0 { 12 } else { 2 },
                        s(&format!("installer.steps.{step}")),
                        Item::Step(stage, s(&format!("installer.progress.{status}"))),
                    )
                }
                r.log(self, 12, true);
                if self.warning {
                    r.aside(8, s("installer.progress.busy"))
                }
            }
            Page::Finish => self.finish_rows(&mut r),
        }
        if matches!(page, Page::Maintain | Page::Confirm | Page::Options)
            && let Some(app) = &fact.inside
        {
            r.add(
                16,
                w.fill("installer.inside_app", &[("app", app)]),
                Item::Callout,
            )
        }
        r.0
    }
    fn finish_rows(&self, r: &mut Rows) {
        let code = self.code.unwrap_or(i32::MIN);
        let f = &self.flow;
        let w = self.words;
        let n = &self.notices;
        let ok = code == 0;
        r.title(w.headline(f, code));
        if ok {
            r.aside(8, w.exit(code));
            if f.mode == Mode::Update
                && let Some(notes) = f.notes.as_ref().filter(|s| !s.is_empty())
            {
                r.aside(8, notes::brief(notes, 4))
            }
        } else {
            if let Some(more) = w.explain(code) {
                r.ink(8, more)
            }
            if let Some(file) = &n.blocked {
                r.call(w.fill("installer.done.blocked", &[("file", file)]))
            }
        }
        let say = |k: &str| w.say(&format!("installer.done.{k}"));
        if self.held() {
            r.call(w.say(car_brand::product_text!(setup_held_word, "")))
        }
        if ok
            && n.without
            && let Some(key) =
                Some(car_brand::product_text!(setup_without_word, "")).filter(|s| !s.is_empty())
        {
            r.call(w.say(key))
        }
        if ok && n.unconfirmed {
            r.call(say("unconfirmed"))
        }
        if ok && n.left_stopped {
            r.call(say("left_stopped"))
        } else if ok && n.started_again {
            r.call(say("started_again"))
        }
        if car_brand::names::IS_CODEX && n.plugin_left && f.mode == Mode::Uninstall {
            r.call(w.fill("installer.done.plugin_left", &[("minutes", "5")]))
        }
        if ok && n.previous_running {
            r.call(say("previous_running"))
        }
        if ok && n.desktop_failed {
            r.call(say("desktop_failed"))
        }
        if ok && n.desktop_taken {
            r.call(say("desktop_taken"))
        }
        if !ok && code != STILL_RUNNING {
            r.aside(8, say("read_log"))
        }
        let open = ok && f.mode == Mode::Install && !n.reopened;
        if open {
            r.add(16, say("open"), Item::Check(Action::Open, f.answers.open))
        }
        if f.offers_shortcut(code) {
            r.add(
                if open { 10 } else { 16 },
                say(if f.facts.shortcut {
                    "desktop_shortcut_keep"
                } else {
                    "desktop_shortcut"
                }),
                Item::Check(Action::Shortcut, f.answers.shortcut),
            )
        }
        r.log(self, 16, ok)
    }
    pub fn buttons(&self) -> Vec<(Action, String)> {
        use Action::*;
        use Page::*;
        let mut buttons = vec![];
        let f = &self.flow;
        if self.held() {
            return vec![
                (
                    Forward,
                    self.words
                        .say(car_brand::product_text!(setup_again_word, "")),
                ),
                (Cancel, self.words.say("action.close")),
            ];
        }
        let forward = match self.page {
            Finish if f.mode == Mode::Update && self.code == Some(0) => "installer.done.open",
            Finish => "installer.finish",
            Page::Notes => "installer.update",
            Confirm => "installer.remove",
            Maintain if f.mode != Mode::Uninstall => "installer.maintain.repair",
            Options if f.upgrade() && !f.edition_change() => "installer.update",
            Options => "action.install",
            _ => "installer.next",
        };
        if self.page != Progress {
            buttons.push((Forward, self.words.say(forward)))
        }
        if self.enabled(Back) {
            buttons.push((Back, self.words.say("installer.back")))
        }
        if self.page != Finish {
            buttons.push((
                Cancel,
                self.words.say(if self.page == Page::Notes {
                    "action.not_now"
                } else {
                    "action.cancel"
                }),
            ))
        }
        buttons
    }
}
