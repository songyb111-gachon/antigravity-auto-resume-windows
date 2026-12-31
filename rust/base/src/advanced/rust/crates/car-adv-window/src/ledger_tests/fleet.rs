//! Other PCs on the Overview and this PC's card: test_advanced_page_fleet.
use super::*;
use car_platform::ui::{
    Point,
    desktop::{Native, Picked},
    window::{Event, Pointer, Press},
};
use car_ui::{edit::Field, list::List};
use car_window::{display::Words, page::Ask};

const PCS: &str = r#"{"done":true,"stand":"","ignored":2,"peers":[{"alias":"Fresh","seen":"fresh","written_at":1799999000,"pending":3,"next_check_at":1800003600},{"alias":"Clock","seen":"clock","written_at":1799999000,"pending":1},{"alias":"Quiet","seen":"quiet","written_at":1799990000,"pending":2},{"alias":"Old","seen":"old","written_at":1799000000,"pending":9},{"alias":"Stopped","seen":"fresh","watcher":"stopped","written_at":1799999000},{"alias":"Paused","seen":"fresh","recovery":"paused","written_at":1799999000},{"alias":"Observing","seen":"fresh","recovery":"observe_only","written_at":1799999000}]}"#;

fn overview() -> Box<dyn Page> {
    (crate::fleet::OVERVIEW.create)()
}
fn at(on: &str, now: f64, revision: u64) -> Data {
    let mut d = status(on);
    d.now = now;
    d.snapshot_revision = revision;
    d
}
const ON: &str = r#"{"fleet_on":true}"#;
fn reads(p: &mut dyn Page, d: &Data, m: Message) -> usize {
    let asks = calls(send(p, d, m));
    assert!(asks.iter().all(|c| c.0.starts_with("advanced-")));
    asks.iter().filter(|c| c.0 == "advanced-fleet").count()
}

/// The folder is read a minute apart at most, only while the feature is on.
#[test]
fn other_pcs_are_read_once_a_minute_and_only_while_it_is_on() {
    let mut p = overview();
    assert_eq!(reads(p.as_mut(), &at(ON, 100., 1), Message::Shown), 1);
    assert_eq!(
        reads(p.as_mut(), &at(ON, 110., 2), Message::Tick),
        0,
        "one is out"
    );
    send(p.as_mut(), &at(ON, 111., 2), reply("overview.fleet", PCS));
    assert_eq!(reads(p.as_mut(), &at(ON, 130., 3), Message::Tick), 0);
    assert_eq!(reads(p.as_mut(), &at(ON, 159., 4), Message::Shown), 0);
    assert_eq!(reads(p.as_mut(), &at(ON, 161., 5), Message::Tick), 1);
    for off in ["{}", r#"{"fleet_on":false}"#] {
        let mut p = overview();
        for revision in 1..4 {
            let now = 100. * revision as f64;
            assert_eq!(reads(p.as_mut(), &at(off, now, revision), Message::Tick), 0);
        }
        let mut look = Look::default();
        view(&at(off, 400., 4), &Advanced::default(), |v| {
            laid(p.as_mut(), v);
            assert!(v.nodes.id("other.pcs").is_none());
            look = Look::of(v);
        });
        assert!(!look.says(&catalog().w("fleet.title")));
    }
}

/// The page with `card` read, as it stands under `d`.
fn stands(card: &str, d: &Data, run: impl FnOnce(&mut dyn Page, &mut View<'_>)) {
    use car_window::plug::WindowPlug;
    let plug = Advanced::default();
    plug.adopt_catalog("en", &english());
    let mut p = overview();
    send(p.as_mut(), &at(ON, 1.8e9, 1), Message::Shown);
    send(p.as_mut(), &at(ON, 1.8e9, 1), reply("overview.fleet", card));
    send(p.as_mut(), d, Message::Tick);
    view(d, &plug, |v| {
        laid(p.as_mut(), v);
        run(p.as_mut(), v)
    })
}

#[test]
fn each_pc_is_said_as_it_was_last_seen() {
    let c = catalog();
    let d = at(ON, 1.8e9, 2);
    stands(PCS, &d, |_, v| {
        let w = Words {
            locale: "en",
            data: v.data,
        };
        let list = v
            .tree
            .get::<List>(v.nodes.id("other.pcs").unwrap())
            .unwrap();
        let s = |k: &str| c.w(&format!("fleet.state.{k}"));
        let clock = |t: f64| w.clock_time(t);
        let expected = [
            (
                "Fresh",
                s("running"),
                "3",
                clock(1800003600.),
                clock(1799999000.),
            ),
            ("Clock", s("running"), "1", String::new(), s("clock")),
            (
                "Quiet",
                c.fill("fleet.state.last_heard", "time", clock(1799990000.)),
                "2",
                String::new(),
                clock(1799990000.),
            ),
            ("Old", s("not_seen"), "", String::new(), w.when(1799000000.)),
            (
                "Stopped",
                s("stopped"),
                "0",
                String::new(),
                clock(1799999000.),
            ),
            (
                "Paused",
                s("paused"),
                "0",
                String::new(),
                clock(1799999000.),
            ),
            (
                "Observing",
                s("observing"),
                "0",
                String::new(),
                clock(1799999000.),
            ),
        ];
        assert_eq!(list.rows().len(), expected.len());
        for (row, (pc, state, waiting, next, written)) in list.rows().iter().zip(expected) {
            assert_eq!(
                row.cells,
                [pc.into(), state, waiting.into(), next, written],
                "{pc}"
            );
            assert_eq!(row.quiet, pc == "Old");
        }
        assert!(Look::of(v).says(&c.fill("fleet.ignored", "n", 2)));
    });
    // Turned off, or no PC there, the list goes; where the folder is, is said.
    stands(PCS, &at("{}", 1.8e9, 2), |_, v| {
        assert!(v.nodes.id("other.pcs").is_none() && !Look::of(v).says(&c.w("fleet.title")));
    });
    for (stand, says) in [
        ("missing", "missing"),
        ("held", "held"),
        ("link", "refused"),
        ("", "none"),
    ] {
        let card = format!(r#"{{"done":true,"stand":"{stand}","peers":[]}}"#);
        stands(&card, &d, |_, v| {
            assert!(v.nodes.id("other.pcs").is_none());
            let l = Look::of(v);
            assert!(l.says(&c.w("fleet.title")) && l.says(&c.w(&format!("fleet.stand.{says}"))));
        });
    }
}

/// The other PCs are only looked at: no press, double click, menu or key on one does anything.
#[test]
fn nothing_can_be_done_to_another_pc() {
    stands(PCS, &at(ON, 1.8e9, 2), |p, v| {
        let at = v.tree.rect(v.nodes.id("other.pcs").unwrap());
        let point = Point::new(at.x + 20., at.y + 60.);
        let mut events = vec![Event::Menu(Some(point))];
        for press in [Press::Left, Press::Right] {
            for twice in [false, true] {
                let held = Default::default();
                events.push(Event::Pointer(Pointer::Down {
                    at: point,
                    press,
                    twice,
                    held,
                }));
                events.push(Event::Pointer(Pointer::Up { at: point, press }));
            }
        }
        events.extend([13, 32, 0x5d].map(|code| Event::Key(crate::work_tests::key(code))));
        let mut out = vec![];
        for e in &events {
            assert!(!p.input(e, Some("other.pcs"), v, &mut out), "{e:?}");
        }
        let list = v.nodes.id("other.pcs").unwrap();
        assert!(out.is_empty() && v.tree.get::<List>(list).unwrap().selected().is_none());
        assert!(!v.nodes.stops.contains(&list));
    });
}

/// This PC's name and folder: saved together, both given, with quotes round a pasted path let go.
#[test]
fn this_pc_is_saved_with_a_name_and_a_folder() {
    let c = catalog();
    let card = r#"{"done":true,"alias":"","folder":"","stand":"unset"}"#;
    let mut f = feature("fleet_view", "armed", &[("advanced-fleet", card)]);
    let d = Data::default();
    let ready = |f: &mut Features| look(f, &d).button("fleet.save");
    assert_eq!(ready(&mut f), Some(Ability::Off));
    assert!(press(&mut f, "fleet.save").is_empty());
    let mut name = Editor::new(Field::new(car_ui::edit::Kind::Line, ""));
    name.load("Laptop");
    f.fields.edits.insert("fleet.alias", name);
    assert_eq!(ready(&mut f), Some(Ability::Off), "no folder yet");
    let out = press(&mut f, "fleet.pick");
    assert!(matches!(
        out.as_slice(),
        [Effect::Ask(
            "fleet.pick",
            Ask::Windows(Native::File { folder: true, .. })
        )]
    ));
    let picked = ResultOf::Windows(Picked::File("D:/Example shared".into()));
    send(&mut f, &d, Message::Answered("fleet.pick", picked));
    assert_eq!(ready(&mut f), Some(Ability::Ready));
    assert_eq!(
        calls(press(&mut f, "fleet.save")),
        [call_of(
            "advanced-fleet-save",
            r#"{"alias":"Laptop","folder":"D:/Example shared","generation":8}"#
        )]
    );
    send(&mut f, &d, reply("advanced-fleet-save", r#"{"done":true}"#));
    assert_eq!(f.note, c.w("fleet.saved"));
}

/// Off with a folder kept: what becomes of this PC's file there, and nothing to save.
#[test]
fn off_it_says_what_stays_in_the_folder() {
    let c = catalog();
    for (folder, said) in [("D:/Example shared", true), ("", false)] {
        let card = format!(r#"{{"done":true,"alias":"Laptop","folder":"{folder}"}}"#);
        let mut f = feature("fleet_view", "off", &[("advanced-fleet", &card)]);
        let l = look(&mut f, &Data::default());
        assert_eq!(l.says(&c.w("fleet.off_note")), said);
        assert_eq!(l.says(&c.w("fleet.card")), said);
        assert_eq!(l.button("fleet.save"), None);
        assert!(press(&mut f, "fleet.save").is_empty());
    }
}
