//! Per-window coordination. Only edition reads with the same payload share
//! an answer. Writes, report polling and credential operations never do.
use super::*;
use crate::bridge::Mode;
use car_machine::json::{self, Map, Value};
use car_surface::wire::Reply;

#[test]
fn hunt_saved_message_survives_reopening_before_dashboard() {
    use crate::tools::tests::{golden, row};
    let mut d = Data::default();
    let mut b = Book::default();
    let row = row();
    let draft = |data: &Data| {
        crate::tools::Draft::new(
            &crate::display::Words { locale: "en", data },
            "message",
            &row,
        )
        .unwrap()
    };
    for (value, i) in [(Some("Carry on with the plan, please."), 0), (None, 3)] {
        b.submit("tools", "save", draft(&d).save(value), Work::Beside, &mut d);
        b.reply(b.next, golden("conversation-message", i).1, &mut d);
        assert_eq!(draft(&d).current.as_deref(), value);
    }
}

#[derive(Default)]
pub(super) struct Edition {
    enabled: bool,
    held: Vec<Key>,
    listing: Option<Map>,
    /// The edition has not answered for its words yet; `kept` while the page has the last answer's meanwhile.
    waiting: bool,
    kept: bool,
    want: Option<String>,
    last_try: Option<u64>,
    asking: bool,
    early: bool,
    report: Option<std::rc::Rc<std::cell::Cell<bool>>>,
    page: Option<Key>,
    warm: Option<Key>,
    generation: u64,
    pending: HashMap<u64, Shared>,
    replies: Vec<(Call, Key, Map)>,
}

struct Shared {
    call: Call,
    generation: u64,
    waiting: Vec<(Key, Key)>,
}

impl Edition {
    pub(super) fn tick(&self, page: Key) -> bool {
        self.warm == Some(page)
            || self.page == Some(page) && self.report.as_ref().is_some_and(|held| held.get())
    }
    fn select(&mut self, d: &mut Data, ms: u64) {
        if d.page != "overview" {
            self.want = None
        }
        if self
            .want
            .as_deref()
            .is_some_and(|p| d.extra_pages.contains(&p))
            && let Some(p) = self.want.take()
        {
            d.show(&p, ms)
        }
    }
    fn invalidate(&mut self) {
        self.generation += 1;
        self.replies.clear();
    }
}

pub(super) fn place_facts(v: &mut View<'_>) {
    let Some(slot) = v.nodes.status_slot else {
        return;
    };
    // The edition adds facts as rows and Other PCs as a card. Keep both
    // parts in one page instance, with one owner of the Fleet list.
    let mut rows = vec![];
    let mut cards = false;
    v.tree.walk(|n| {
        if v.tree.holder(n.id) == Some(v.host) {
            if matches!(v.tree.style(n.id).kind, car_ui::layout::Kind::Row { .. }) {
                rows.push(n.id)
            } else {
                cards = true
            }
        }
    });
    v.tree.show(slot, !rows.is_empty());
    for id in rows {
        v.tree.move_child(id, slot);
    }
    v.tree.show(v.host, cards);
}

#[cfg(test)]
#[path = "edition_tests.rs"]
mod tests;

impl Book {
    pub(crate) fn tabs_ready(&self) -> bool {
        !self.edition.waiting || self.edition.kept
    }
    /// The edition has answered: what was asked for at the start can be shown.
    pub(crate) fn settled(&self) -> bool {
        !self.edition.waiting
    }

    pub(crate) fn start_edition<'a>(
        &mut self,
        plug: &dyn WindowPlug,
        requested: &'a str,
        d: &mut Data,
        locale: &str,
    ) -> &'a str {
        d.extra_pages = plug.pages().iter().map(|p| p.name).collect();
        let Some(tab) = plug.pages().first().or_else(|| plug.held_tabs().first()) else {
            return requested;
        };
        let e = &mut self.edition;
        e.enabled = true;
        e.held = plug.held_tabs().iter().map(|p| p.name).collect();
        e.page = Some(tab.name);
        e.report = plug.shared_flag("report");
        e.waiting = plug.catalog().is_none();
        if e.waiting
            && let Some(words) = plug.kept_catalog(locale)
        {
            plug.adopt_catalog(locale, &words);
            e.kept = true;
        }
        let defer = (e.waiting && d.extra_pages.contains(&requested))
            || plug.held_tabs().iter().any(|tab| tab.name == requested);
        if defer {
            e.want = Some(requested.to_owned());
        }
        self.edition_turn(plug, d, locale);
        if defer { "overview" } else { requested }
    }

    pub(crate) fn edition_turn(&mut self, plug: &dyn WindowPlug, d: &mut Data, locale: &str) {
        let e = &mut self.edition;
        if let Some(result) = e.listing.take() {
            plug.adopt_listing(&result)
        }
        if e.enabled
            && (!plug
                .pages()
                .iter()
                .map(|p| p.name)
                .eq(d.extra_pages.iter().copied())
                || !plug
                    .held_tabs()
                    .iter()
                    .map(|p| p.name)
                    .eq(e.held.iter().copied()))
        {
            let was_extra = d.extra_pages.contains(&d.page.as_str());
            d.extra_pages = plug.pages().iter().map(|p| p.name).collect();
            e.held = plug.held_tabs().iter().map(|p| p.name).collect();
            let removed = was_extra && !d.extra_pages.contains(&d.page.as_str());
            let refused = e
                .want
                .as_deref()
                .is_some_and(|p| !e.held.contains(&p) && !d.extra_pages.contains(&p));
            let fallback = d.extra_pages.first().copied().unwrap_or("overview");
            if removed {
                e.want = None;
                d.show(fallback, 0);
            } else if refused {
                e.want = Some(fallback.to_owned());
            }
            if !e.waiting {
                e.select(d, 0);
            }
            self.rebuild = true;
        }
        if e.waiting && !e.asking && e.last_try != Some(d.snapshot_revision) {
            e.last_try = Some(d.snapshot_revision);
            e.asking = true;
            let mut args = Map::new();
            if !locale.is_empty() {
                args.insert("locale".into(), locale.into());
            }
            let argument = json::to_string(
                &Value::Object(args),
                &json::Options::wire().separators(",", ":"),
            )
            .expect("finite locale");
            // Book's page ids start at one. Zero is the catalog, before any page exists.
            d.submit(
                Read::Page(0),
                Call {
                    command: "advanced-words".into(),
                    argument,
                    mode: Mode::Edition { action: false },
                },
            );
        }
        if let Some(c) = plug.take_read()
            && !e.early
            && matches!(c.mode, Mode::Edition { action: false })
        {
            e.early = true;
            self.submit("edition", "usage", c, Work::Read, d);
        }
    }

    pub(crate) fn words(
        &mut self,
        plug: &dyn WindowPlug,
        d: &mut Data,
        locale: &str,
        answer: Answer,
        ms: u64,
    ) {
        self.edition.asking = false;
        let kept = std::mem::take(&mut self.edition.kept);
        let words = match &answer {
            Ok(Reply::Ok(reply)) => crate::display::object(reply, "result")
                .filter(|result| crate::display::yes(result, "done"))
                .and_then(|result| crate::display::object(result, "words"))
                .filter(|words| !words.is_empty()),
            _ => None,
        };
        let Some(words) = words else {
            // The words it opened with were the last answer's. This edition does not answer now: its pages go, as from a
            // window that never had them, and the next snapshot asks again.
            if kept {
                plug.forget_catalog();
                if d.extra_pages.contains(&d.page.as_str()) {
                    d.show("overview", ms);
                }
                self.rebuild = true;
            }
            return;
        };
        plug.adopt_catalog(locale, words);
        plug.keep_catalog(locale, words);
        self.edition.waiting = false;
        self.edition.select(d, ms);
        self.rebuild = true;
    }

    pub(super) fn warm(&mut self, v: &mut View<'_>) {
        if !self.edition.enabled || !self.tabs_ready() {
            return;
        }
        let Some(cards) = v.plug.overview_cards() else {
            return;
        };
        self.edition.warm = Some(cards.name);
        if self.pages.contains_key(cards.name) {
            return;
        }
        // Opened on another tab. Initialise the same Overview extension
        // against a detached tree so its early data cannot add tab stops.
        let mut tree = Tree::new(Style::default(), None);
        let host = tree.root();
        if guard(|| {
            self.page(cards).build(&mut View {
                host,
                tree: &mut tree,
                nodes: &mut Nodes::default(),
                data: v.data,
                locale: v.locale,
                theme: v.theme,
                clock: v.clock,
                room: v.room,
                measure: v.measure,
                plug: v.plug,
            });
        })
        .is_none()
        {
            // A half-built extension cannot receive Shown, ticks or later replies.
            self.pages.insert(cards.name, Box::new(Empty));
            return;
        }
        self.deliver(cards.name, Message::Shown, v.data);
    }

    pub(super) fn submit(&mut self, k: Key, key: Key, c: Call, work: Work, d: &mut Data) {
        if self.pending.values().any(|p| p.page == k && p.tag == key) {
            return;
        }
        if work == Work::Action && d.busy.waiting() {
            self.deliver(k, Message::Reply(key, Err(crate::bridge::Error::Lost)), d);
            return;
        }
        let e = &mut self.edition;
        if matches!(c.mode, Mode::Edition { action: true }) {
            e.invalidate();
        }
        if matches!(c.mode, Mode::Edition { action: false })
            && work == Work::Read
            && matches!(
                c.command.as_str(),
                "advanced-list" | "advanced-statement" | "advanced-fleet"
            )
        {
            if let Some(shared) = e
                .pending
                .values_mut()
                .find(|s| s.call == c && s.generation == e.generation)
            {
                if !shared.waiting.contains(&(k, key)) {
                    shared.waiting.push((k, key));
                }
                return;
            }
            if let Some((_, _, m)) = e
                .replies
                .iter()
                .find(|(call, source, _)| *source != k && call == &c)
            {
                let reply = Reply::Ok(m.clone());
                self.deliver(k, Message::Reply(key, Ok(reply)), d);
                return;
            }
            e.pending.insert(
                self.next + 1,
                Shared {
                    call: c.clone(),
                    generation: e.generation,
                    waiting: vec![],
                },
            );
        }
        if work != Work::Read {
            d.busy.change(work == Work::Card, true)
        }
        self.next += 1;
        self.pending.insert(
            self.next,
            PendingCall {
                page: k,
                tag: key,
                work,
                update: c.command == "update",
                stopping: matches!(
                    c.command.as_str(),
                    "enabled"
                        | "cancel"
                        | "cancel-thread"
                        | "cancel-all"
                        | "stop-watcher"
                        | "power-disarm"
                        | "thread-enabled"
                        | "interruption-recovery"
                        | "startup"
                ) || (k == "settings" && matches!(key, "save" | "startup.read"))
                    || (k == "overview" && key == "check"),
                message: (c.command == "conversation-message").then(|| c.argument.clone()),
            },
        );
        d.submit(Read::Page(self.next), c)
    }

    pub(crate) fn snapshot_changed(&mut self, d: &Data) {
        if self.edition.enabled {
            self.edition.invalidate();
            if d.page == "diagnostics" {
                self.rebuild = true;
            }
        }
    }

    pub fn reply(&mut self, id: u64, a: Answer, d: &mut Data) {
        let Some(p) = self.pending.remove(&id) else {
            return;
        };
        if p.stopping && !matches!(a, Ok(Reply::Ok(_))) {
            self.closing = false;
            self.close = false;
        }
        if p.work != Work::Read {
            d.busy.change(p.work == Work::Card, false)
        }
        if let Some(argument) = p.message
            && let Ok(Reply::Ok(m)) = &a
            && let Some(result) = crate::display::object(m, "result")
            && let Ok(Value::Object(args)) = &json::from_str(&argument)
            && let Some(thread) = crate::display::text(args, "thread_id")
            && crate::display::text(result, "thread_id") == Some(thread)
        {
            let text = crate::display::text(args, "text").map(str::to_owned);
            d.message_saved(thread, text);
        }
        if p.update
            && let Ok(Reply::Ok(m)) = &a
            && let Some(Value::Object(settings)) = m.get("settings")
        {
            d.observed = Some(settings.clone());
            self.look_changed = true;
        }
        if let Some(mut shared) = self.edition.pending.remove(&id) {
            if shared.generation == self.edition.generation {
                // A Fleet read on the edition tab refreshes Other PCs too.
                if shared.call.command == "advanced-fleet"
                    && let Some(owner) = self.edition.warm
                    && p.page != owner
                    && !shared.waiting.iter().any(|(w, _)| *w == owner)
                {
                    shared.waiting.push((owner, "overview.fleet"));
                }
                self.edition.replies.retain(|(c, _, _)| c != &shared.call);
                if let Ok(Reply::Ok(m)) = &a
                    && crate::display::object(m, "result")
                        .is_some_and(|r| crate::display::yes(r, "done"))
                {
                    if shared.call.command == "advanced-list" {
                        self.edition.listing = crate::display::object(m, "result").cloned();
                    }
                    self.edition.replies.push((shared.call, p.page, m.clone()));
                }
            }
            for (page, tag) in shared.waiting {
                let reply = match &a {
                    Ok(Reply::Ok(m)) => Ok(Reply::Ok(m.clone())),
                    Ok(Reply::Refused(r)) => Ok(Reply::Refused(car_surface::wire::Refusal {
                        error: r.error.clone(),
                        error_code: r.error_code.clone(),
                    })),
                    Err(error) => Err(*error),
                };
                self.deliver(page, Message::Reply(tag, reply), d)
            }
        }
        self.deliver(p.page, Message::Reply(p.tag, a), d)
    }
}

#[cfg(test)]
mod closing;

#[test]
fn a_failed_detached_build_is_logged_once_and_does_not_hold_later_pages() {
    use crate::{
        actions::tests::data,
        faults::{self, tests::Home},
        pages::statistics::audit::matrix_one,
    };
    struct Broken;
    impl Page for Broken {
        fn build(&mut self, _: &mut View<'_>) {
            panic!("detached build failed")
        }
        fn receive(&mut self, _: Message, _: &Data, _: &mut Vec<Effect>) {
            panic!("a failed page was called again")
        }
    }
    struct Cards;
    impl WindowPlug for Cards {
        fn overview_cards(&self) -> Option<PageSpec> {
            Some(PageSpec {
                name: "broken",
                tab: "",
                create: || Box::new(Broken),
            })
        }
    }
    let home = Home::new();
    faults::watch();
    faults::follow(&home.0);
    matrix_one("en", |layout, _, _| {
        let mut book = Book::default();
        book.edition.enabled = true;
        for page in [
            "pending",
            "history",
            "statistics",
            "diagnostics",
            "settings",
            "overview",
        ] {
            let d = data(page);
            let hero = crate::hero::Hero::read("en", &d, d.now);
            let shell = layout.mount(&d, &hero, &Cards, &mut book);
            assert_eq!(book.current, Some(page));
            assert!(shell.tree.pixels(shell.page).h > 0);
            for _ in 0..3 {
                book.send(Message::Tick, &d);
            }
        }
    });
    let log = home.written();
    assert_eq!(log.matches("the window").count(), 1, "{log}");
    assert_eq!(log.matches("detached build failed").count(), 1, "{log}");
}
