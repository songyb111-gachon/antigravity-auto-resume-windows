//! InstallerWindow's event loop, independent of the owner and the installer.
//! A start effect is delivered after painting the new page. A notes answer
//! goes back to that same run. Nothing in a callback can start a second one.
use crate::{lines::Notices, progress::Progress, *};
use car_ui::{
    clock::Clock,
    controls::progress::Progress as Bar,
    light::{Light, State},
};

pub const TITLE: &str = car_brand::names::NAME;
pub const GUIDE: &str = car_brand::names::GUIDE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Forward,
    Back,
    Cancel,
    Guide,
    Language,
    SignIn,
    Change,
    DeleteAccounts,
    Purge,
    Repair,
    Remove,
    Toggle,
    Log,
    Notes,
    Open,
    Shortcut,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Effect {
    #[default]
    None,
    Start,
    Answer(bool),
    Shortcut(Shortcut),
    Guide,
    Language,
    Closed,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Close {
    User,
    Owner,
    TaskManager,
    Shutdown,
}

pub struct Window {
    pub flow: Flow,
    pub words: Words,
    pub page: Page,
    pub progress: Progress,
    pub bar: Bar,
    pub light: Light,
    pub notices: Notices,
    pub log: String,
    pub log_shown: bool,
    pub warning: bool,
    pub modal: bool,
    pub code: Option<i32>,
    pub closed: bool,
    pub focus: Option<Action>,
    pub cues: bool,
    pub(crate) running: bool,
    pub(crate) one_shot: bool,
    filling: bool,
    hidden: bool,
    declined: bool,
    asked: bool,
    changing: Option<Shortcut>,
    refused: Option<Shortcut>,
}
impl Window {
    pub fn new(flow: Flow, words: Words) -> Self {
        let page = flow.pages()[0];
        let progress = Progress::new(&flow);
        let mut w = Self {
            page,
            words,
            progress,
            bar: Bar::new(words.say(flow.heading())),
            light: Light::new(
                TITLE,
                if page == Page::Progress {
                    State::Checking
                } else {
                    State::Idle
                },
            ),
            flow,
            notices: Notices::default(),
            log: String::new(),
            log_shown: true,
            warning: false,
            modal: false,
            code: None,
            closed: false,
            focus: None,
            cues: false,
            running: false,
            one_shot: false,
            filling: false,
            hidden: false,
            declined: false,
            asked: false,
            changing: None,
            refused: None,
        };
        w.refocus();
        w
    }
    /// Called once the first page is visible. Updates have no welcome.
    pub fn shown(&mut self, clock: &Clock) -> Effect {
        if self.flow.mode == Mode::Update && self.page == Page::Progress && !self.closed {
            self.start(clock)
        } else {
            Effect::None
        }
    }
    pub fn running(&self) -> bool {
        self.running
    }
    pub fn open_dashboard(&self) -> bool {
        self.code == Some(0)
            && self.flow.mode != Mode::Uninstall
            && !self.notices.reopened
            && (self.flow.mode == Mode::Update || self.flow.answers.open)
    }
    pub fn state(&self) -> State {
        let n = &self.notices;
        match (self.page, self.code) {
            (Page::Progress, _) | (Page::Finish, Some(STILL_RUNNING)) => State::Checking,
            (Page::Finish, Some(0))
                if self.flow.mode != Mode::Uninstall && !n.unconfirmed && !n.left_stopped =>
            {
                if n.previous_running {
                    State::Attention
                } else {
                    State::Monitoring
                }
            }
            _ => State::Idle,
        }
    }
    fn show(&mut self, page: Page, clock: &Clock) {
        self.page = page;
        self.light.set(clock, TITLE, self.state());
        self.refocus();
    }
    pub fn language(&mut self, locale: &str) {
        if self.page == Page::Welcome && car_words::l10n::OFFERED.contains(&locale) {
            self.words = Words::new(locale);
            self.refocus();
        }
    }
    fn start(&mut self, clock: &Clock) -> Effect {
        if self.running || self.code.is_some() || !self.flow.can_start() {
            return Effect::None;
        }
        self.running = true;
        self.bar = Bar::new(self.words.say(self.flow.heading()));
        self.advance_bar(clock);
        self.show(Page::Progress, clock);
        Effect::Start
    }
    pub fn ask(&mut self, clock: &Clock, notes: Option<String>) {
        if self.running
            && !self.closed
            && self.page == Page::Progress
            && self.flow.pages().contains(&Page::Notes)
            && !self.flow.relay
            && !self.asked
        {
            self.asked = true;
            self.flow.notes = notes;
            self.show(Page::Notes, clock)
        }
    }
    pub(crate) fn held(&self) -> bool {
        self.page == Page::Finish
            && self.notices.held
            && self.progress.before_changes()
            && !self.flow.relay
            && !self.running
            && !self.declined
            && self.notices.handed_to.is_none()
            && !self.one_shot
            && self.code.is_some_and(|c| {
                !matches!(
                    c,
                    0 | NOT_STARTED | STILL_RUNNING | LATER | HANDED_OVER | i32::MIN
                )
            })
            && [
                car_brand::product_text!(setup_held_word, ""),
                car_brand::product_text!(setup_again_word, ""),
            ]
            .iter()
            .all(|s| !s.is_empty())
    }
    pub fn enabled(&self, a: Action) -> bool {
        if self.closed {
            return false;
        }
        match a {
            Action::Forward => {
                self.page != Page::Progress
                    && !self.declined
                    && self.changing.is_none()
                    && (self.page != Page::Options || self.flow.can_start())
            }
            Action::Cancel => {
                self.held() || !matches!(self.page, Page::Progress | Page::Finish) && !self.declined
            }
            Action::Back => {
                self.page == Page::Options || self.page == Page::Confirm && self.flow.maintaining
            }
            Action::Log => self.log_shown && matches!(self.page, Page::Finish | Page::Progress),
            Action::Toggle => {
                self.page == Page::Progress || self.page == Page::Finish && self.code == Some(0)
            }
            Action::Guide | Action::Language => self.page == Page::Welcome,
            Action::Repair | Action::Remove => self.page == Page::Maintain,
            Action::Purge => self.page == Page::Confirm,
            Action::Change => self.page == Page::Options && self.flow.edition_change(),
            Action::DeleteAccounts => self.page == Page::Options && self.flow.offers_deletion(),
            Action::SignIn => self.page == Page::Options && !self.flow.upgrade(),
            Action::Notes => {
                self.page == Page::Notes
                    || self.page == Page::Options
                        && self.flow.upgrade()
                        && !self.flow.edition_change()
                        && self.flow.notes.is_some()
            }
            Action::Open => {
                self.page == Page::Finish
                    && self.code == Some(0)
                    && self.flow.mode == Mode::Install
                    && !self.notices.reopened
            }
            Action::Shortcut => {
                self.page == Page::Finish && self.code.is_some_and(|c| self.flow.offers_shortcut(c))
            }
        }
    }
    pub fn tabs(&self) -> Vec<Action> {
        use Action::*;
        [
            Guide,
            Language,
            Change,
            DeleteAccounts,
            SignIn,
            Notes,
            if self.flow.mode == Mode::Uninstall {
                Remove
            } else {
                Repair
            },
            Purge,
            Open,
            Shortcut,
            Toggle,
            Log,
            Cancel,
            Back,
            Forward,
        ]
        .into_iter()
        .filter(|&a| self.enabled(a))
        .collect()
    }
    fn refocus(&mut self) {
        self.focus = if self.enabled(Action::Forward) {
            Some(Action::Forward)
        } else {
            self.tabs().first().copied()
        }
    }
    pub fn tab(&mut self, backward: bool) {
        self.cues = true;
        let tabs = self.tabs();
        let n = tabs.len();
        self.focus = if n == 0 {
            None
        } else {
            let index = tabs.iter().position(|t| Some(*t) == self.focus);
            Some(
                tabs[if backward {
                    (index.unwrap_or(0) + n - 1) % n
                } else {
                    index.map_or(0, |i| (i + 1) % n)
                }],
            )
        }
    }
    pub fn press(&mut self, a: Action, clock: &Clock) -> Effect {
        use Action::*;
        if !self.enabled(a) {
            return Effect::None;
        }
        self.focus = Some(a);
        match a {
            Forward => match self.page {
                Page::Welcome => self.show(Page::Options, clock),
                Page::Maintain if self.flow.mode == Mode::Uninstall => {
                    self.show(Page::Confirm, clock)
                }
                Page::Notes => {
                    self.show(Page::Progress, clock);
                    return Effect::Answer(true);
                }
                Page::Finish if self.held() => {
                    self.progress = Progress::new(&self.flow);
                    self.notices = Notices::default();
                    self.code = None;
                    self.warning = false;
                    self.asked = false;
                    self.declined = false;
                    return self.start(clock);
                }
                Page::Finish => {
                    if self.flow.offers_shortcut(self.code.unwrap_or(NOT_STARTED))
                        && let Some(change) = self.flow.shortcut_change()
                        && self.refused != Some(change)
                    {
                        self.running = true;
                        self.changing = Some(change);
                        self.refocus();
                        return Effect::Shortcut(change);
                    }
                    return self.shut();
                }
                _ => return self.start(clock),
            },
            Back => self.show(self.flow.pages()[0], clock),
            Cancel => return self.close(Close::User),
            Guide => return Effect::Guide,
            Language => return Effect::Language,
            SignIn => self.flow.answers.sign_in ^= true,
            Change => self.flow.answers.change ^= true,
            DeleteAccounts => self.flow.answers.delete_accounts ^= true,
            Purge => self.flow.answers.purge ^= true,
            Repair | Remove => self.flow.choose(a == Remove),
            Toggle => self.log_shown ^= true,
            Open => self.flow.answers.open ^= true,
            Shortcut => self.flow.answers.shortcut ^= true,
            Notes | Log => {}
        }
        Effect::None
    }
    fn shut(&mut self) -> Effect {
        self.closed = true;
        Effect::Closed
    }
    pub fn close(&mut self, why: Close) -> Effect {
        if self.closed {
            return Effect::None;
        }
        if self.running && why == Close::User && self.page == Page::Notes {
            if self.declined {
                return Effect::None;
            }
            self.declined = true;
            self.refocus();
            return Effect::Answer(false);
        }
        if self.running && why != Close::Shutdown {
            self.warning = true;
            return Effect::None;
        }
        if self.modal && !self.flow.relay && matches!(why, Close::Owner | Close::TaskManager) {
            return Effect::None;
        }
        self.shut()
    }
    fn append(&mut self, line: &str) {
        self.log.push_str(line);
        self.log.push_str("\r\n")
    }
    pub fn hear(&mut self, clock: &Clock, line: &str) {
        if self.closed || self.code.is_some() && self.changing.is_none() {
            return;
        }
        self.one_shot |= self.modal && crate::lines::handover_result(line);
        if !self.progress.line(self.flow.mode, line) {
            self.append(line);
            // Only the preflight refusal has this prefix. A later sharing error cannot be retried here.
            let held = if self.flow.mode == Mode::Uninstall {
                car_brand::product_text!(setup_held_remove, "")
            } else {
                car_brand::product_text!(setup_held, "")
            };
            let says = |prefix: &str| !prefix.is_empty() && line.trim_start().starts_with(prefix);
            self.notices.held |= says(held);
            self.notices.without |= says(car_brand::product_text!(setup_without, ""));
            self.notices.read(line)
        }
        self.advance_bar(clock);
    }
    pub(crate) fn visibility(&mut self, seen: bool) {
        self.hidden = !seen;
        if self.hidden {
            self.bar.snap(self.progress.at);
        }
    }
    fn advance_bar(&mut self, clock: &Clock) {
        if self.hidden {
            self.bar.snap(self.progress.at);
        } else {
            self.bar.set(clock, self.progress.at);
        }
    }
    pub fn unpack(&mut self, clock: &Clock, share: f64) {
        if self.running && self.code.is_none() && !self.closed {
            self.progress.unpack(share);
            self.advance_bar(clock);
        }
    }
    /// Supply the shortcut observation made *after* the run, before Finish.
    pub fn ended(&mut self, clock: &Clock, code: i32, shortcut: bool) -> Effect {
        if self.closed || self.code.is_some() {
            return Effect::None;
        }
        self.running = false;
        self.code = Some(code);
        if matches!(code, LATER | HANDED_OVER) {
            return self.shut();
        }
        if self.flow.offers_shortcut(code) {
            self.flow.know_shortcut(shortcut)
        }
        if !matches!(code, NOT_STARTED | STILL_RUNNING | i32::MIN) {
            self.append(&self.words.exit(code))
        }
        if code != 0 {
            self.log_shown = true;
            self.show(Page::Finish, clock);
            return Effect::None;
        }
        self.progress.at = 1.;
        if self.hidden {
            self.bar.snap(1.);
        } else {
            self.bar.finish(clock);
        }
        self.filling = true;
        self.tick(clock)
    }
    pub fn tick(&mut self, clock: &Clock) -> Effect {
        self.bar.catch_up(clock);
        if self.filling && !self.closed && !self.bar.is_moving(clock) {
            self.filling = false;
            if self.flow.relay {
                return self.shut();
            }
            self.show(Page::Finish, clock)
        }
        Effect::None
    }
    pub fn changed(&mut self, clock: &Clock, result: i32, said: &str) -> Effect {
        let Some(change) = self.changing else {
            return Effect::None;
        };
        if !said.is_empty() {
            for line in said.split('\n') {
                self.hear(clock, &format!("    {}", line.trim_end_matches('\r')))
            }
        }
        self.running = false;
        if result == 0 {
            self.changing = None;
            self.flow.facts.shortcut = change == Shortcut::Make;
            return self.shut();
        }
        self.refused = Some(change);
        self.notices.desktop_taken = result == 3;
        self.notices.desktop_failed = result != 3;
        let line = if result == 3 {
            format!("{}. It was left as it is, and none was made.", lines::TAKEN)
        } else {
            format!("{}. Nothing else was changed.", lines::FAILED)
        };
        self.hear(clock, &line);
        self.changing = None;
        self.show(Page::Finish, clock);
        Effect::None
    }
}
