//! The edition's Dashboard. The only path to the core is the shell's bridge.
#![forbid(unsafe_code)]
use car_window::{pages::PageSpec, plug::WindowPlug, reopen::Request};
use std::cell::RefCell;

mod account;
mod accounts;
mod analytics;
mod arm;
#[cfg(test)]
mod audit;
mod courier;
mod dropdown;
mod fleet;
mod frame;
mod input;
mod keep_on;
mod kept;
#[cfg(test)]
mod ledger_tests;
mod meter;
mod model;
mod remote;
mod render;
mod report;
mod status;
mod switch;
mod usage;
mod wrap;
use car_machine::json::Map;
mod chat;
mod chat_page;
mod compose;
mod editor;
mod examples;
mod figures;
mod find;
mod follow;
mod open_list;
mod options;
mod page;
mod pictures;
mod power_tasks;
mod resets;
mod rules;
mod scenes;
mod schedule;
mod seen;
mod slot;
mod work;

#[cfg(test)]
mod gaps;
#[cfg(test)]
mod held_tests;
mod joined;
mod lists;
mod runs;
#[cfg(test)]
mod tests;
mod watch;
#[cfg(test)]
mod work_tests;

#[derive(Default)]
pub struct Advanced {
    lists: lists::Lists,
    capability: RefCell<Option<String>>,
    chat: RefCell<Option<String>>,
    words: RefCell<model::Catalog>,
    kept: kept::Kept,
    early: RefCell<Option<Map>>,
    asked: std::cell::Cell<bool>,
    feed: std::rc::Rc<std::cell::Cell<bool>>,
    holding: std::rc::Rc<std::cell::Cell<bool>>,
}

const PAGES: &[PageSpec] = &[
    PageSpec {
        name: "advanced",
        tab: "page.nav",
        create: page::create,
    },
    chat_page::PAGE,
];

fn thread_id(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_digit() || matches!(b, b'a'..=b'f')
            }
        })
}
impl WindowPlug for Advanced {
    fn replacement_state(&self) -> Option<String> {
        self.lists.shared.borrow().view.encode()
    }
    fn restore_view(&self, state: &str) {
        if let Some(view) = frame::order::Bookmark::decode(state) {
            self.lists.shared.borrow_mut().view = view;
        }
    }
    fn split_page(&self, page: &str) -> bool {
        page == "advanced"
    }
    fn render_state(&self, name: &str) -> bool {
        matches!(name, "advanced" | "chat")
    }
    /// Chat's room while no listing has said yet whether it shows.
    fn held_tabs(&self) -> &[PageSpec] {
        if self.lists.shared.borrow().known {
            &[]
        } else {
            &PAGES[1..]
        }
    }
    fn adopt_listing(&self, result: &Map) {
        let mut state = self.lists.shared.borrow_mut();
        state.adopt("advanced-list", result, &figures::today());
    }
    fn hero(&self, h: &mut car_window::hero::Hero) {
        chat::hero(&self.lists.shared.borrow(), h)
    }
    fn pages(&self) -> &[PageSpec] {
        if chat::armed(&self.lists.shared.borrow().c) {
            PAGES
        } else {
            &PAGES[..1]
        }
    }
    fn adopt_catalog(&self, locale: &str, words: &Map) {
        if !words.is_empty() {
            let mut c = self.words.borrow_mut();
            c.locale = locale.into();
            c.words.clone_from(words);
            let mut state = self.lists.shared.borrow_mut();
            state.c.locale = locale.into();
            state.c.words.clone_from(words);
        }
    }
    fn catalog(&self) -> Option<Map> {
        let c = self.words.borrow();
        (!c.words.is_empty()).then(|| c.words.clone())
    }
    fn opens(&self, root: &std::path::Path) {
        self.kept.opens(root)
    }
    fn kept_catalog(&self, locale: &str) -> Option<Map> {
        self.kept.read(locale)
    }
    fn keep_catalog(&self, locale: &str, words: &Map) {
        self.kept.write(locale, words)
    }
    fn forget_catalog(&self) {
        self.words.borrow_mut().words.clear();
        self.lists.shared.borrow_mut().c.words.clear();
    }
    fn snapshot(&self, data: Option<&car_surface::wire::Dashboard>) {
        self.applied(data);
        self.lists.snapshot(data);
    }
    fn page_state(&self) -> Option<std::rc::Rc<dyn std::any::Any>> {
        Some(self.lists.shared.clone())
    }
    fn list_ext(&self, list: car_window::plug::ListKind) -> Option<&dyn car_window::plug::ListExt> {
        Some(self.lists.extension(list))
    }
    fn timeline_line(&self, row: &car_surface::wire::PendingRow, line: &mut String) {
        let m = row.record().to_row();
        if model::get(m, "code") == "withdraw" && model::get(m, "reason") == "channel_not_taken" {
            let word = self.words.borrow().w("timeline.channel_not_taken");
            *line = if word.is_empty() {
                "Taken back: Codex did not take the continuation in time. It is sent the ordinary way once nothing ran.".into()
            } else {
                word
            };
        }
    }
    fn shared_flag(&self, key: &str) -> Option<std::rc::Rc<std::cell::Cell<bool>>> {
        match key {
            "feed" => Some(self.feed.clone()),
            "report" => Some(self.holding.clone()),
            _ => None,
        }
    }
    fn hold_reopen(&self) -> bool {
        self.holding.get()
    }
    fn usage_asked(&self) {
        self.asked.set(self.early.borrow().is_some())
    }
    fn usage_note(&self, note: &mut String) {
        if let Some(m) = self.early.borrow().as_ref() {
            note.push_str(&self.words.borrow().early_text(m))
        }
    }
    fn take_read(&self) -> Option<car_window::bridge::Call> {
        self.asked.replace(false).then(|| car_window::bridge::Call {
            command: "advanced-early-check".into(),
            argument: "{}".into(),
            mode: car_window::bridge::Mode::Edition { action: false },
        })
    }
    fn overview_cards(&self) -> Option<PageSpec> {
        Some(fleet::OVERVIEW)
    }
    fn diagnostics_cards(&self) -> Option<PageSpec> {
        Some(status::PROOF)
    }
    fn tab_text(&self, key: &str) -> Option<String> {
        if key == "page.chat.nav" {
            return Some(
                car_window::display::text(&self.words.borrow().words, key)
                    .unwrap_or("Chat")
                    .into(),
            );
        }
        (key == "page.nav").then(|| {
            car_window::display::text(&self.words.borrow().words, key)
                .unwrap_or("Advanced features")
                .into()
        })
    }
    fn take_target(&self, page: &str) -> Option<String> {
        match page {
            "advanced" => self.capability.take(),
            "chat" => self.chat.take(),
            _ => None,
        }
    }
    fn argument(&self, arg: &str, r: &mut Request) -> bool {
        match arg.split_once('=') {
            Some(("--page", p @ ("advanced" | "chat"))) => {
                r.page = Some(
                    if self.chat.borrow().is_some() {
                        "chat"
                    } else {
                        p
                    }
                    .into(),
                );
            }
            Some(("--focus", "page.advanced")) => r.focus = Some("page.advanced".into()),
            Some(("--capability", id)) => {
                if (1..=64).contains(&id.len())
                    && id.as_bytes()[0].is_ascii_lowercase()
                    && id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
                {
                    self.capability.replace(Some(id.into()));
                }
            }
            Some(("--chat", id)) => {
                if thread_id(id) {
                    self.chat.replace(Some(id.into()));
                    r.page = Some("chat".into());
                }
            }
            _ => return false,
        }
        true
    }
    fn reopen_arguments(&self, r: &Request) -> Vec<String> {
        let mut args = vec![];
        if let Some(p @ ("advanced" | "chat")) = r.page.as_deref() {
            args.push(format!("--page={p}"));
        }
        if r.focus.as_deref() == Some("page.advanced") {
            args.push("--focus=page.advanced".into());
        }
        args
    }
}

#[cfg(test)]
mod arguments {
    use super::*;
    use car_window::start::{Start, parse_with};
    #[test]
    fn validated_targets_are_one_shot_and_never_reopened() {
        let plug = Advanced::default();
        let parse = |args: Vec<String>| parse_with(&args, |s, r| plug.argument(s, r));
        let Start::Window(req) = parse(
            [
                "--page=advanced",
                "--focus=page.advanced",
                "--capability=usage_wrap_up",
                "--capability=_bad",
                "--capability=A",
                "--capability=a1",
                "--chat=12345678-abcd-1111-2222-123456789abc",
                "--chat=oops",
            ]
            .map(String::from)
            .to_vec(),
        )
        .unwrap() else {
            panic!()
        };
        assert_eq!(
            plug.take_target("advanced").as_deref(),
            Some("usage_wrap_up")
        );
        assert!(plug.take_target("advanced").is_none());
        assert!(plug.take_target("chat").is_some());
        assert_eq!(plug.pages()[0].name, "advanced");
        let args = req.arguments(&plug.reopen_arguments(&req), false, false);
        assert!(
            !args
                .iter()
                .any(|s| s.starts_with("--capability") || s.starts_with("--chat"))
        );
        let Start::Window(again) = parse(args).unwrap() else {
            panic!()
        };
        assert_eq!((again.page, again.focus), (req.page, req.focus));
        assert!(parse(vec!["--unknown".into()]).is_err());
        // The setup window's entries are the same in this edition: its program is the one Apps and a handover start.
        for (line, code) in [
            (vec!["--uninstall", "script"], 31),
            (vec!["--uninstall-from", "home", "10"], 31),
            (vec!["--uninstall"], 31),
            (vec!["--setup-progress", "another"], 32),
        ] {
            let line: Vec<_> = line.into_iter().map(String::from).collect();
            let ended = car_window::start::first(
                &line,
                |s, r| plug.argument(s, r),
                |_| 31,
                |kind| if kind == "another" { 32 } else { 0 },
            );
            assert_eq!(ended.err(), Some(code), "{line:?}");
        }
    }
}
