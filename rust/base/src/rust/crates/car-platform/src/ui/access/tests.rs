//! What a screen reader finds: the trees here are read by a second process through UI Automation itself, from windows
//! that are never shown. Run it through gui_lock.sh: it makes windows, though nobody sees one.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use serde_json::json;
use windows::Win32::UI::Accessibility::{
    IInvokeProvider, IRawElementProviderFragment, IRawElementProviderFragmentRoot,
    NavigateDirection_FirstChild, NavigateDirection_Parent, UIA_E_ELEMENTNOTAVAILABLE,
};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;

use super::probe::{Hidden, Kind, Reader, alone, serve};
use super::*;

const CLIENT: &str = "ui::access::tests::client";
const WAKE: u32 = WM_APP + 1;

/// The second process. In the first one it is over at once.
#[test]
fn client() {
    serve();
}

/// A small page as the window would say it: everything a control of ours can be.
struct Page {
    nodes: Vec<Node<'static>>,
    focus: Option<Key>,
}

const PAGE: Pixels = Pixels {
    x: 0,
    y: 0,
    w: 400,
    h: 300,
};

fn node(key: u64, parent: Option<u64>, said: Said<'static>) -> Node<'static> {
    let at = Pixels {
        x: 10,
        y: 10 * key as i32,
        w: 100,
        h: 10,
    };
    Node {
        key: Key(key),
        parent: parent.map(Key),
        said,
        at,
        shown: at,
        scroll: None,
    }
}

fn page() -> Page {
    let can = |said: Said<'static>| Said {
        focus: Focus::Can,
        ..said
    };
    let button = |name: &'static str| Said {
        press: Some(Press),
        ..can(Said::new(Role::Button, name))
    };
    let tab = |name: &'static str, chosen| Said {
        chosen: Some(chosen),
        press: Some(Press),
        ..can(Said::new(Role::Tab, name))
    };
    let mut nodes = vec![
        node(1, None, Said::new(Role::Window, "Codex Auto Resume")),
        node(2, Some(1), Said::new(Role::Tabs, "Pages")),
        node(3, Some(2), tab("Overview", Chosen::Yes)),
        node(4, Some(2), tab("History", Chosen::No)),
        node(5, Some(1), Said::new(Role::Page, "Overview page")),
        node(6, Some(5), Said::new(Role::Heading(1), "이어서 할 작업")),
        node(
            7,
            Some(5),
            Said {
                live: Live::Polite,
                ..Said::new(Role::Text, "Nothing is waiting")
            },
        ),
        node(8, Some(5), Said::new(Role::Image, "Watching")),
        node(
            9,
            Some(5),
            Said {
                help: "Sends the message now".into(),
                ..button("Retry now")
            },
        ),
        node(
            10,
            Some(5),
            Said {
                ready: Ready::No,
                ..button("Rescan")
            },
        ),
        node(
            11,
            Some(5),
            Said {
                checked: Some(Checked::Off),
                ..can(Said::new(Role::Switch, "Wait for the limit"))
            },
        ),
        node(
            12,
            Some(5),
            Said {
                value: Value::Text("English".into(), Edit::ReadOnly),
                opened: Some(Opened::Closed),
                ..can(Said::new(Role::Combo, "Language"))
            },
        ),
        node(
            13,
            Some(5),
            Said {
                value: Value::Text("Continue".into(), Edit::Open),
                ..can(Said::new(Role::Edit, "Message"))
            },
        ),
        node(
            14,
            Some(5),
            Said {
                value: Value::Secret,
                ..can(Said::new(Role::Edit, "Password"))
            },
        ),
        node(
            15,
            Some(5),
            Said {
                value: Value::Range {
                    at: 5.0,
                    least: 1.0,
                    most: 60.0,
                    step: 1.0,
                    edit: Edit::Open,
                },
                ..can(Said::new(Role::Number, "Minutes"))
            },
        ),
        node(
            16,
            Some(5),
            Said {
                press: Some(Press),
                ..can(Said::new(Role::Link, "See why"))
            },
        ),
    ];
    nodes[4].scroll = Some(Scroll { at: 0.0, view: 0.5 });
    nodes[0].at = PAGE;
    nodes[0].shown = PAGE;
    nodes[4].at = PAGE;
    nodes[4].shown = PAGE;
    // Scrolled away: it is there, and nothing of it shows.
    nodes[15].at.y = 480;
    nodes[15].shown = Pixels::default();
    Page {
        nodes,
        focus: Some(Key(3)),
    }
}

/// A window never shown, with a tree behind it that a test can change.
struct Stage {
    window: Hidden,
    access: Rc<Access>,
    page: Rc<RefCell<Page>>,
}

impl Stage {
    fn new(kind: Kind) -> Stage {
        let window = Hidden::new(kind, 416, 339);
        let access = Rc::new(Access::new(window.handle(), WAKE, "ko").expect("an apartment"));
        let page = Rc::new(RefCell::new(page()));
        let (answering, read) = (access.clone(), page.clone());
        window.answers(move |wparam, lparam| {
            answering.get_object(wparam, lparam, || {
                let page = read.borrow();
                (page.nodes.clone(), page.focus)
            })
        });
        Stage {
            window,
            access,
            page,
        }
    }

    fn change(&self, change: impl FnOnce(&mut Page)) {
        change(&mut self.page.borrow_mut());
        self.access.update(|| {
            let page = self.page.borrow();
            (page.nodes.clone(), page.focus)
        });
    }
}

const TREE: &str = r#"tabs "Pages" selection=["Overview"]
  tab "Overview" 1/2 focusable FOCUSED press chosen
  tab "History" 2/2 focusable press not-chosen
pane "Overview page" scroll=0% of 50%
  text "이어서 할 작업" heading=1
  text "Nothing is waiting" live=1
  image "Watching"
  button "Retry now" help="Sends the message now" focusable press
  button "Rescan" off focusable press
  check "Wait for the limit" focusable toggle=off
  combo "Language" focusable closed value="English" read-only
  edit "Message" focusable value="Continue"
  edit "Password" focusable secret value=""
  number "Minutes" focusable range=1..5..60
  link "See why" focusable offscreen press
"#;

#[test]
fn a_second_process_finds_the_tree_in_both_kinds_of_window() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    for kind in [Kind::Plain, Kind::Layered] {
        let stage = Stage::new(kind);
        assert!(!stage.access.is_asked(), "nobody asked yet");
        assert_eq!(reader.tree(&stage.window), TREE, "{kind:?}");
        assert!(stage.access.is_asked());
    }
}

#[test]
fn a_row_of_a_long_list_is_counted_among_all_of_them() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let stage = Stage::new(Kind::Plain);
    // The tabs stand in for rows, of which the last two of ten thousand show.
    let mut page = stage.page.borrow_mut();
    let tabs = page.nodes.iter_mut();
    for (i, each) in tabs.filter(|n| n.said.role == Role::Tab).enumerate() {
        each.said.place = Some((9998 + i, 10_000));
    }
    drop(page);
    let found = reader.tree(&stage.window);
    assert!(found.contains("tab \"Overview\" 9999/10000 "), "{found}");
    assert!(found.contains("tab \"History\" 10000/10000 "), "{found}");
}

#[test]
fn an_element_stands_where_it_is_drawn() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let stage = Stage::new(Kind::Layered);
    let all = reader.ask(&stage.window, json!({"at": stage.window.handle()}));
    let of = |name: &str| {
        all.as_array()
            .and_then(|all| all.iter().find(|each| each[0] == name))
            .map(|each| each[1].clone())
    };
    // The window has no frame: its client area begins where it does.
    assert_eq!(
        of("Codex Auto Resume"),
        Some(json!([-30_000, -30_000, 400, 300]))
    );
    assert_eq!(of("Retry now"), Some(json!([-29_990, -29_910, 100, 10])));
}

#[test]
fn what_a_client_asks_for_waits_for_the_window() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let stage = Stage::new(Kind::Plain);
    // Of something the keyboard can stand on, UI Automation asks for that first and Windows would then bring the window
    // up: these are read without it, and the keyboard is asked for in the test of the objects themselves.
    stage
        .page
        .borrow_mut()
        .nodes
        .iter_mut()
        .for_each(|each| each.said.focus = Focus::Never);
    let window = &stage.window;
    let mut did = |name: &str, verb: &str, with: serde_json::Value| {
        let said = reader.act(window, name, verb, with);
        let asked: Vec<Act> = stage
            .access
            .take_requests()
            .into_iter()
            .map(|each| each.act)
            .collect();
        (said, asked)
    };
    let yes = |act: Act| (String::new(), vec![act]);
    let no = |said: &str| (said.to_owned(), Vec::new());
    let null = serde_json::Value::Null;
    assert_eq!(did("Retry now", "press", null.clone()), yes(Act::Press));
    assert_eq!(
        did("Wait for the limit", "toggle", null.clone()),
        yes(Act::Toggle)
    );
    assert_eq!(did("History", "choose", null.clone()), yes(Act::Choose));
    assert_eq!(did("Language", "open", null.clone()), yes(Act::Open));
    assert_eq!(did("Language", "close", null.clone()), yes(Act::Close));
    assert_eq!(
        did("Message", "write", json!("Go on")),
        yes(Act::Write("Go on".into()))
    );
    assert_eq!(did("Minutes", "set", json!(12.0)), yes(Act::Set(12.0)));
    assert_eq!(
        did("Overview page", "scroll", json!(0.25)),
        yes(Act::ScrollTo(0.25))
    );
    assert_eq!(
        did("Overview page", "page", null.clone()),
        yes(Act::ScrollBy(Step::PageOn))
    );
    assert_eq!(did("See why", "show", null.clone()), yes(Act::Show));
    // Greyed, not to be written, and past its end: said, and nothing waits.
    assert_eq!(did("Rescan", "press", null.clone()), no("80040200"));
    assert_eq!(did("Language", "write", json!("x")).1, Vec::new());
    assert_eq!(did("Minutes", "set", json!(61.0)).1, Vec::new());
    assert_eq!(did("Watching", "press", null), no("no such pattern"));
}

#[test]
fn what_changes_is_told_and_nothing_else() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let stage = Stage::new(Kind::Plain);
    let handle = stage.window.handle();
    reader.ask(&stage.window, json!({"listen": handle}));
    // The same again: nothing to tell. Then every kind of change at once.
    stage.change(|_| {});
    stage.change(|page| {
        page.nodes[6].said.name = "One task waits".into();
        page.nodes[10].said.checked = Some(Checked::On);
        page.nodes[9].said.ready = Ready::Yes;
        page.nodes[11].said.opened = Some(Opened::Open);
        page.nodes[2].said.chosen = Some(Chosen::No);
        page.nodes[3].said.chosen = Some(Chosen::Yes);
        page.nodes[4].scroll = Some(Scroll { at: 0.5, view: 0.5 });
        page.focus = Some(Key(4));
        page.nodes.pop();
    });
    let heard = reader.ask(&stage.window, json!({"heard": 5000}));
    let heard: BTreeSet<String> = heard
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|each| each.as_str().map(str::to_owned))
        .collect();
    let expected: BTreeSet<String> = [
        r#"children "Overview page""#,
        r#"name=One task waits "One task waits""#,
        r#"said "One task waits""#,
        r#"toggle=1 "Wait for the limit""#,
        r#"enabled=-1 "Rescan""#,
        r#"expand=1 "Language""#,
        r#"scroll=50 "Overview page""#,
        r#"chosen "History""#,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    assert_eq!(heard, expected);
}

#[test]
fn an_element_that_is_gone_says_so_and_the_others_answer() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let stage = Stage::new(Kind::Plain);
    let window = &stage.window;
    let kept = reader.ask(window, json!({"keep": window.handle()}));
    assert_eq!(kept, 16);
    stage.change(|page| page.nodes.retain(|each| each.key != Key(9)));
    let after = reader.ask(window, json!({"gone": ""}));
    assert_eq!((&after["gone"], &after["all"]), (&json!(1), &json!(16)));
    // The one that took its place in the list is not taken for it.
    let mut other = node(90, Some(5), Said::new(Role::Button, "Another"));
    other.said.press = Some(Press);
    stage.change(|page| page.nodes.insert(8, other));
    assert_eq!(reader.ask(window, json!({"gone": ""}))["gone"], 1);
    assert!(reader.tree(window).contains("button \"Another\" press"));
}

/// A dialog that closes over its window: both have an element of every key.
#[test]
fn a_window_that_closes_takes_nothing_from_another() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let (stays, goes) = (Stage::new(Kind::Plain), Stage::new(Kind::Layered));
    let living = stays.access.living();
    for stage in [&stays, &goes] {
        reader.ask(&stage.window, json!({"keep": stage.window.handle()}));
    }
    assert_eq!(living.count(), 16);
    goes.access.close();
    drop(goes);
    assert_eq!(living.count(), 16);
    let after = reader.ask(&stays.window, json!({"gone": ""}));
    assert_eq!((&after["gone"], &after["all"]), (&json!(16), &json!(32)));
}

/// Windows of several threads, one of which ends before the others: the first that had a client, and a later one.
///
/// Whether the later one is read at all is not asked. A window of a thread that begins after another thread with a window
/// has ended was told of as empty in 11 of 144 runs on a busy PC (2026-12-27), by Windows and for as long as its process
/// lived. No program of ours is so: the windows that can be read are all of one thread, which lives as long as it.
#[test]
fn a_thread_that_ends_leaves_the_windows_of_the_others() {
    let _alone = alone();
    let (ended, wait) = std::sync::mpsc::channel::<()>();
    let first = std::thread::spawn(move || {
        let mut reader = Reader::start(CLIENT);
        let stage = Stage::new(Kind::Layered);
        let said = reader.tree(&stage.window);
        ended.send(()).expect("heard");
        said
    });
    wait.recv().expect("the first has a client");
    let mut reader = Reader::start(CLIENT);
    let stays = Stage::new(Kind::Plain);
    assert_eq!(reader.tree(&stays.window), TREE);
    assert_eq!(first.join().expect("the first ends"), TREE);
    assert_eq!(reader.tree(&stays.window), TREE);
    let goes = std::thread::spawn(|| {
        let stage = Stage::new(Kind::Layered);
        Reader::start(CLIENT).tree(&stage.window)
    });
    goes.join().expect("another ends");
    assert_eq!(reader.tree(&stays.window), TREE);
    // And for a client that comes only now.
    assert_eq!(Reader::start(CLIENT).tree(&stays.window), TREE);
}

/// What made windows of two threads lose their trees: a thread that left its apartment with a window and came back to it
/// with the next.
#[test]
fn a_threads_apartment_stays_when_its_window_goes() {
    use windows::Win32::System::Com::{APTTYPE, APTTYPE_MAINSTA, APTTYPE_STA, CoGetApartmentType};
    std::thread::spawn(|| {
        drop(Access::new(0, WAKE, "ko").expect("an apartment"));
        let (mut kind, mut more) = (APTTYPE(-1), Default::default());
        // SAFETY: two answers in this frame.
        let asked = unsafe { CoGetApartmentType(&mut kind, &mut more) };
        assert_eq!(asked, Ok(()));
        assert!([APTTYPE_STA, APTTYPE_MAINSTA].contains(&kind), "{kind:?}");
    })
    .join()
    .expect("the thread still has it");
}

/// The gate's other half: a client that keeps everything it found, 200 windows after each other.
#[test]
fn two_hundred_windows_leave_no_provider_alive() {
    let _alone = alone();
    let mut reader = Reader::start(CLIENT);
    let rest = Hidden::new(Kind::Layered, 10, 10);
    for round in 0..200 {
        let kind = if round % 2 == 0 {
            Kind::Plain
        } else {
            Kind::Layered
        };
        let stage = Stage::new(kind);
        let living = stage.access.living();
        let mut kept = reader.ask(&stage.window, json!({"keep": stage.window.handle()}));
        // On a busy PC UI Automation can give a window up for that once and hand out Windows' own element for it alone
        // (once in 200 windows on GitHub, 2026-12-30). A reader asks again; a window that stays empty is still wrong.
        for _ in 0..4 {
            if kept != 1 {
                break;
            }
            reader.ask(&stage.window, json!({"gone": "drop"}));
            kept = reader.ask(&stage.window, json!({"keep": stage.window.handle()}));
        }
        assert_eq!(kept, 16, "round {round}");
        assert_eq!(living.count(), 16, "round {round}: the client holds them");
        stage.access.close();
        drop(stage);
        // What the client held is let go of with a call or two of Windows' own to this thread.
        assert!(
            rest.pump(Duration::from_secs(5), || living.count() == 0),
            "round {round}: {} live",
            living.count()
        );
        let after = reader.ask(&rest, json!({"gone": "drop"}));
        assert_eq!(after["gone"], after["all"], "round {round}: {after}");
    }
}

/// The objects themselves, held past the window by somebody Windows cannot take them from.
#[test]
fn a_provider_kept_past_its_window_answers_that_it_is_gone() {
    let _alone = alone();
    let stage = Stage::new(Kind::Plain);
    // Nobody asked: what is kept is put there by hand.
    let page = page();
    stage.access.keep(page.nodes, page.focus);
    let window = stage.access.shared.provider(Key(1));
    let button = stage.access.shared.provider(Key(9));
    assert_eq!(stage.access.living().count(), 2);
    let root: IRawElementProviderFragmentRoot = window.cast().expect("the window's");
    let fragment: IRawElementProviderFragment = button.cast().expect("a part");
    let press: IInvokeProvider = button.cast().expect("pressed");
    let code = |error: windows::core::Error| error.code().0 as u32;
    // SAFETY (each block here): objects of this thread.
    unsafe {
        assert!(fragment.Navigate(NavigateDirection_Parent).is_ok());
        assert!(fragment.Navigate(NavigateDirection_FirstChild).is_err());
        assert!(press.Invoke().is_ok());
        assert!(fragment.SetFocus().is_ok());
        assert!(root.GetFocus().is_ok());
        // Where the button stands, and where nothing does.
        let at = fragment.BoundingRectangle().expect("a place");
        let hit = root
            .ElementProviderFromPoint(at.left + 5.0, at.top + 5.0)
            .expect("the button");
        assert_eq!(hit, fragment);
        assert!(
            root.ElementProviderFromPoint(at.left, at.top - 5000.0)
                .is_err()
        );
    }
    let asked: Vec<Act> = stage
        .access
        .take_requests()
        .into_iter()
        .map(|each| each.act)
        .collect();
    assert_eq!(asked, [Act::Press, Act::Focus]);

    // From another thread it is as if it were gone, and dropping it there breaks nothing.
    struct Sent(IInvokeProvider);
    // SAFETY: what this test is about: the object refuses every thread but its own, and its count is atomic.
    unsafe impl Send for Sent {}
    let sent = Sent(press.clone());
    let away = std::thread::spawn(move || {
        let sent = sent;
        // SAFETY: as above.
        code(unsafe { sent.0.Invoke() }.expect_err("not its thread"))
    });
    assert_eq!(away.join().expect("no panic"), UIA_E_ELEMENTNOTAVAILABLE);

    let living = stage.access.living();
    drop(stage);
    // SAFETY: as above.
    unsafe {
        assert_eq!(
            code(fragment.BoundingRectangle().expect_err("gone")),
            UIA_E_ELEMENTNOTAVAILABLE
        );
        assert_eq!(
            code(press.Invoke().expect_err("gone")),
            UIA_E_ELEMENTNOTAVAILABLE
        );
        assert_eq!(
            code(root.GetFocus().expect_err("gone")),
            UIA_E_ELEMENTNOTAVAILABLE
        );
    }
    drop((window, button, root, fragment, press));
    assert_eq!(living.count(), 0);
}

#[test]
fn a_provider_let_go_is_not_remembered() {
    let _alone = alone();
    let stage = Stage::new(Kind::Plain);
    let page = page();
    stage.access.keep(page.nodes, page.focus);
    let shared = &stage.access.shared;
    let first = shared.provider(Key(9));
    assert!(first == shared.provider(Key(9)), "one element, one object");
    assert_eq!(shared.made.borrow().len(), 1);
    drop(first);
    assert!(shared.made.borrow().is_empty());
}

#[test]
fn a_tree_with_a_missing_holder_or_a_second_key_is_still_a_tree() {
    let (model, _) = events::replaced(
        Model::default(),
        [
            node(1, None, Said::new(Role::Window, "w")),
            node(2, Some(1), Said::new(Role::Text, "a")),
            node(2, Some(1), Said::new(Role::Text, "again")),
            node(3, Some(9), Said::new(Role::Text, "held by nothing")),
            node(4, None, Said::new(Role::Window, "a second root")),
        ],
        Some(Key(3)),
    );
    assert_eq!(model.kept.len(), 2);
    assert_eq!(model.kept[0].children, [1]);
    assert_eq!(model.focus, None);
}
