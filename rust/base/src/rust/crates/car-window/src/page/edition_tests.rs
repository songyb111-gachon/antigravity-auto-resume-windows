use super::*;
use crate::{
    actions::tests::{data, matrix},
    hero::Hero,
    plug::NoPlug,
    reopen::Request,
};
use car_platform::ui::frame::Bounds;
use car_ui::tree::Widget;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
const SPEC: PageSpec = PageSpec {
    name: "extra",
    tab: "page.nav",
    create: || Box::new(Extra),
};
#[derive(Default)]
struct Plug {
    words: RefCell<Option<Map>>,
    report: Rc<Cell<bool>>,
    asked: Cell<bool>,
    kept: RefCell<Option<Map>>,
}
impl WindowPlug for Plug {
    fn pages(&self) -> &[PageSpec] {
        &[SPEC]
    }
    fn catalog(&self) -> Option<Map> {
        self.words.borrow().clone()
    }
    fn adopt_catalog(&self, _: &str, w: &Map) {
        self.words.replace(Some(w.clone()));
    }
    fn kept_catalog(&self, locale: &str) -> Option<Map> {
        assert_eq!(locale, "en");
        self.kept.borrow().clone()
    }
    fn keep_catalog(&self, _: &str, w: &Map) {
        self.kept.replace(Some(w.clone()));
    }
    fn forget_catalog(&self) {
        self.words.replace(None);
    }
    fn tab_text(&self, key: &str) -> Option<String> {
        (key == SPEC.tab).then(|| {
            self.catalog()
                .and_then(|m| crate::display::text(&m, key).map(String::from))
                .unwrap_or_default()
        })
    }
    fn shared_flag(&self, _: &str) -> Option<Rc<Cell<bool>>> {
        Some(self.report.clone())
    }
    fn hold_reopen(&self) -> bool {
        self.report.get()
    }
    fn usage_asked(&self) {
        self.asked.set(true)
    }
    fn take_read(&self) -> Option<Call> {
        self.asked.take().then(|| call("usage"))
    }
}
struct Extra;
impl Page for Extra {
    fn build(&mut self, v: &mut View<'_>) {
        v.tree
            .set_style(v.host, Style::of(car_ui::layout::Kind::Page));
    }
    fn update(&mut self, v: &mut View<'_>) {
        if v.tree.pixels(v.host).w > 0 {
            v.nodes.name("placed", v.host);
        }
    }
    fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<Effect>) {
        if matches!(m, Message::Tick | Message::Reply(_, Ok(_))) {
            out.push(Effect::Enabled(true))
        }
    }
}
fn call(cmd: &str) -> Call {
    Call {
        command: cmd.into(),
        argument: "{}".into(),
        mode: Mode::Edition { action: false },
    }
}
fn answer() -> Answer {
    let v=json::from_str(r#"{"result":{"done":true,"words":{"page.nav":"A long translated caption for a tab with the additional edition features in another language"}}}"#).unwrap();
    Ok(Reply::Ok(v.into_object().unwrap()))
}

#[test]
fn catalog_before_tab_wrapping_own_footer_and_second_update() {
    matrix(false, |l, _, _| {
        let p = Plug::default();
        let mut b = Book::default();
        let mut d = data("overview");
        d.drain();
        assert_eq!(b.start_edition(&p, "extra", &mut d, "en"), "overview");
        let calls = d.drain();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1.command, "advanced-words");
        assert_eq!(calls[0].1.argument, r#"{"locale":"en"}"#);
        let hero = Hero::read("en", &d, d.now);
        assert_eq!(l.mount(&d, &hero, &p, &mut b).tabs.len(), 6);
        b.words(&p, &mut d, "en", answer(), 0);
        assert_eq!(d.page, "extra");
        let sh = l.mount(&d, &hero, &p, &mut b);
        assert!(sh.footer.is_none());
        assert_eq!(sh.nodes.id("placed"), Some(sh.page));
        assert_eq!(sh.tabs.len(), 7);
        let last = sh.tabs[6];
        assert!(sh.tree.pixels(last).y > sh.tree.pixels(sh.tabs[0]).y);
        assert_eq!(
            sh.tree
                .get::<Spoken<car_ui::controls::tab::Tab>>(last)
                .unwrap()
                .0
                .name(),
            p.tab_text(SPEC.tab).unwrap()
        );
        assert!(sh.tree.pixels(last).bottom() <= sh.tree.pixels(sh.page).y);
    })
}
/// tests/test_gui_v0624_dashboard.py (ledger LED4): the late tab takes the pill's room, and the pill stays.
#[test]
fn a_tab_shown_later_takes_the_pills_room_and_nothing_is_cut() {
    matrix(true, |l, _, skin| {
        if l.room.scale != 1. {
            return;
        }
        let p = Plug::default();
        let mut b = Book::default();
        let mut d = data("overview");
        b.start_edition(&p, "extra", &mut d, "en");
        let hero = Hero::read(l.locale, &d, d.now);
        let before = l.mount(&d, &hero, &p, &mut b);
        assert_eq!(before.tabs.len(), 6);
        assert!(before.pill.is_some() && !before.pill_in_header);
        b.words(&p, &mut d, "en", answer(), 0);
        let after = l.mount(&d, &hero, &p, &mut b);
        assert_eq!(after.tabs.len(), 7);
        assert!(after.pill.is_some(), "never hidden");
        assert!(after.pill_in_header, "{}: {:?}", l.locale, l.room.flow);
        let found = after.audit(skin, l.measure);
        assert!(found.is_empty(), "{} {found:?}", l.locale);
    })
}
#[test]
fn edition_page_precedes_section_and_focus_follows_the_generation() {
    let r = Request {
        page: Some("extra".into()),
        section: Some("general".into()),
        ..Default::default()
    };
    let args = r.arguments(
        &["--page=extra".into(), "--focus=page.extra".into()],
        true,
        false,
    );
    assert_eq!(args[0], "--page=extra");
    assert_eq!(args[1], "--section=general");
    assert_eq!(
        &args[args.len() - 3..],
        ["--reopened=1", "--focus=page.extra", "--outside"]
    );
    assert!(!crate::reopen::focus("page.extra"));
    assert!(crate::start::hand_over(&args[..1], &r, false).is_none());
}
#[test]
fn no_standard_read_and_only_one_early_read_per_window() {
    let mut d = Data::default();
    let mut b = Book::default();
    b.start_edition(&NoPlug, "overview", &mut d, "en");
    b.edition_turn(&NoPlug, &mut d, "en");
    assert!(d.drain().is_empty());
    let p = Plug::default();
    for _ in 0..2 {
        p.usage_asked();
        b.edition_turn(&p, &mut d, "en");
    }
    let calls = d.drain();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, call("usage"));
}
#[test]
fn hidden_report_ticks_while_held() {
    let mut b = Book::default();
    let mut d = Data::default();
    let p = Plug::default();
    b.start_edition(&p, "overview", &mut d, "en");
    b.page(SPEC);
    for on in [false, true, false] {
        p.report.set(on);
        b.send(Message::Tick, &d);
        b.flush(&mut d, 0);
        assert_eq!(d.enabled.take().unwrap_or(false), on);
    }
}
#[test]
fn shared_reads_fan_out_and_expire_at_the_next_snapshot() {
    for cmd in ["advanced-list", "advanced-statement", "advanced-fleet"] {
        let mut b = Book::default();
        let mut d = Data::default();
        b.edition.enabled = true;
        b.page(SPEC);
        b.submit("overview", "read", call(cmd), Work::Read, &mut d);
        b.submit("extra", "read", call(cmd), Work::Read, &mut d);
        assert_eq!(d.drain().len(), 1);
        b.reply(1, answer(), &mut d);
        b.flush(&mut d, 0);
        assert_eq!(d.enabled, Some(true));
        b.submit("extra", "again", call(cmd), Work::Read, &mut d);
        assert!(d.drain().is_empty());
        b.snapshot_changed(&d);
        b.submit("extra", "later", call(cmd), Work::Read, &mut d);
        assert_eq!(d.drain().len(), 1);
    }
}

const CHAT: PageSpec = PageSpec {
    name: "chat",
    tab: "chat.caption",
    create: || Box::new(Extra),
};
const CARDS: PageSpec = PageSpec {
    name: "cards",
    tab: "",
    create: || Box::new(Cards),
};
#[derive(Default)]
struct Delayed(Cell<Option<bool>>);
impl WindowPlug for Delayed {
    fn adopt_listing(&self, m: &Map) {
        self.0.set(Some(crate::display::yes(m, "done")))
    }

    fn pages(&self) -> &[PageSpec] {
        if self.0.get() == Some(true) {
            &[SPEC, CHAT]
        } else {
            &[SPEC]
        }
    }
    fn held_tabs(&self) -> &[PageSpec] {
        if self.0.get().is_some() { &[] } else { &[CHAT] }
    }
    fn tab_text(&self, key: &str) -> Option<String> {
        match key {
            "chat.caption" => Some("An extra tab with a translated name occupying room".into()),
            "page.nav" => Some("More options for this computer".into()),
            _ => None,
        }
    }
    fn catalog(&self) -> Option<Map> {
        Some(Map::from_iter([("page.nav".into(), "More".into())]))
    }
    fn overview_cards(&self) -> Option<PageSpec> {
        Some(CARDS)
    }
    fn diagnostics_cards(&self) -> Option<PageSpec> {
        Some(PageSpec {
            name: "proof",
            ..CARDS
        })
    }
}
struct Cards;
impl Page for Cards {
    fn build(&mut self, v: &mut View<'_>) {
        use car_ui::layout::{Kind, Place};
        if v.nodes.status_slot.is_some() {
            let row = v
                .tree
                .add(
                    v.host,
                    Style::of(Kind::Row {
                        gap: 12.,
                        place: Place::Centre,
                    })
                    .least(0., 22.),
                    None,
                )
                .unwrap();
            v.nodes.name("fact", row);
        }
        let card = v
            .tree
            .add(v.host, Style::default().least(0., 44.), None)
            .unwrap();
        v.nodes.name("card", card);
    }
}
#[test]
fn held_tabs_reserve_their_row_without_a_focus_stop_and_cards_keep_their_hosts() {
    matrix(false, |l, _, _| {
        let p = Delayed::default();
        let mut d = data("overview");
        let mut b = Book::default();
        assert_eq!(b.start_edition(&p, "chat", &mut d, "en"), "overview");
        let hero = Hero::read("en", &d, d.now);
        let initial = l.mount(&d, &hero, &p, &mut b);
        assert!(!initial.names.contains(&"chat"));
        assert_eq!(
            initial.tree.holder(initial.nodes.id("fact").unwrap()),
            initial.nodes.status_slot
        );
        assert_eq!(
            initial.tree.holder(initial.nodes.id("card").unwrap()),
            initial.nodes.extension
        );
        b.submit("cards", "list", call("advanced-list"), Work::Read, &mut d);
        b.reply(1, answer(), &mut d);
        b.edition_turn(&p, &mut d, "en");
        assert!(b.rebuild && d.page == "chat");
        let next = l.mount(&d, &hero, &p, &mut b);
        assert!(next.names.contains(&"chat"));
        assert_eq!(
            next.tree.pixels(next.tabs[6]),
            initial.tree.pixels(initial.tabs[6])
        );
        assert_eq!(
            next.tree.pixels(next.page).y,
            initial.tree.pixels(initial.page).y
        );
        p.0.set(Some(false));
        b.edition_turn(&p, &mut d, "en");
        assert_eq!(d.page, "extra");
        d.show("diagnostics", 0);
        let diag = l.mount(&d, &hero, &p, &mut b);
        assert_eq!(
            diag.tree.holder(diag.nodes.id("card").unwrap()),
            diag.nodes.extension
        );
    });
}

/// AdvancedFirstFrameTests: the first start keeps the words it is answered, and the next has its tab in the first frame.
#[test]
fn the_tab_is_in_the_first_frame_with_the_last_answers_words() {
    matrix(false, |l, _, _| {
        let caption = |shell: &crate::header::Shell| {
            let tab = shell.tabs.get(6)?;
            let tab = shell.tree.get::<Spoken<car_ui::controls::tab::Tab>>(*tab)?;
            Some(tab.0.name().to_owned())
        };
        let first = Plug::default();
        let mut b = Book::default();
        let mut d = data("overview");
        let hero = Hero::read("en", &d, d.now);
        b.start_edition(&first, "overview", &mut d, "en");
        assert_eq!(caption(&l.mount(&d, &hero, &first, &mut b)), None);
        b.words(&first, &mut d, "en", answer(), 0);
        let kept = first
            .kept
            .borrow()
            .clone()
            .expect("kept for the next window");
        for (requested, fails) in [
            ("overview", false),
            ("extra", false),
            ("overview", true),
            ("extra", true),
        ] {
            let p = Plug::default();
            p.kept
                .replace(Some(Map::from_iter([("page.nav".into(), "Kept".into())])));
            let mut b = Book::default();
            let mut d = data("overview");
            // A window asked to open on the page opens on the Overview, and goes there with this start's own answer.
            assert_eq!(b.start_edition(&p, requested, &mut d, "en"), "overview");
            let calls = d.drain();
            assert_eq!(calls.len(), 1, "the edition is asked all the same");
            assert_eq!(calls[0].1.command, "advanced-words");
            let shell = l.mount(&d, &hero, &p, &mut b);
            assert_eq!(caption(&shell).as_deref(), Some("Kept"));
            assert!(!b.settled());
            if fails {
                // A person went there meanwhile.
                d.show("extra", 0);
                b.words(&p, &mut d, "en", Err(crate::bridge::Error::Lost), 0);
                assert!(b.rebuild);
                assert_eq!(d.page, "overview");
                assert_eq!(caption(&l.mount(&d, &hero, &p, &mut b)), None);
                d.drain();
                d.snapshot_revision += 1;
                b.edition_turn(&p, &mut d, "en");
                assert_eq!(d.drain()[0].1.command, "advanced-words", "asked again");
            }
            b.words(&p, &mut d, "en", answer(), 0);
            assert!(b.settled());
            assert_eq!(d.page, requested);
            assert_eq!(p.kept.borrow().as_ref(), Some(&kept));
            assert_eq!(
                caption(&l.mount(&d, &hero, &p, &mut b)),
                p.tab_text(SPEC.tab)
            );
        }
    })
}
