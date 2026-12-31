//! A page of this crate as a screen reader finds it: read by a second process through UI Automation, from windows that
//! are never shown. Run it through gui_lock.sh.

mod common;

use std::cell::RefCell;
use std::rc::Rc;

use car_platform::ui::Drawing;
use car_platform::ui::access::probe::{Hidden, Kind, Reader, alone, serve};
use car_ui::access::{self, Access};
use car_ui::clock::{Clock, Motion};
use car_ui::layout::{Flow, Measuring};
use car_ui::theme::TextSize;
use car_ui::tree::{NodeId, Room, Tree};
use serde_json::json;

/// WM_APP + 1.
const WAKE: u32 = 0x8001;

/// The second process. In the first one it is over at once.
#[test]
fn client() {
    serve();
}

struct Stage {
    window: Hidden,
    access: Rc<Access>,
    tree: Rc<RefCell<Tree>>,
    clock: Rc<Clock>,
    page: NodeId,
}

fn stage(kind: Kind, language: &'static str, words: &[&str]) -> Stage {
    let drawing = Drawing::new().unwrap();
    let setter = common::setter(&drawing, language);
    let (mut tree, page) = common::page(words);
    let clock = Rc::new(Clock::new(Motion::Nothing));
    tree.arrange(
        Room {
            width: 640,
            height: 120,
            scale: 1.0,
            flow: Flow::of(language),
        },
        Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale: 1.0,
        },
    );
    tree.settle(&clock);
    let window = Hidden::new(kind, 640, 120);
    let access = Rc::new(Access::new(window.handle(), WAKE, language).unwrap());
    let tree = Rc::new(RefCell::new(tree));
    let (answering, read, at) = (access.clone(), tree.clone(), clock.clone());
    window.answers(move |wparam, lparam| {
        let tree = read.borrow();
        answering.get_object(wparam, lparam, || {
            access::read(&tree, &at, "Codex Auto Resume", None)
        })
    });
    Stage {
        window,
        access,
        tree,
        clock,
        page,
    }
}

const WORDS: [&str; 5] = [
    "이미 끝난 일은 반복하지 말고 이어서 하라고 요청합니다",
    "지금 다시 시도",
    "Codex가 다시 답할 때까지 기다립니다",
    "تشغيل",
    "Why it is waiting",
];

#[test]
fn a_reader_finds_the_page_and_the_words_as_they_were_given() {
    let _alone = alone();
    let mut reader = Reader::start("client");
    for (kind, language) in [(Kind::Plain, "ko"), (Kind::Layered, "ar")] {
        let stage = stage(kind, language, &WORDS);
        let found = reader.tree(&stage.window);
        let [one, two, three, four, five] = WORDS;
        let expected = format!(
            "text \"{one}\"\ntext \"{two}\"\ntext \"{three}\"\ntext \"{four}\"\n\
             pane \"\" scroll=0% of ?%\n  image \"Watching\"\n  text \"{one}\"\n  text \"{two}\"\n  text \"{three}\"\n  \
             text \"{four}\"\n  text \"{five}\"\n  button \"{one}\" focusable press\n  \
             button \"{two}\" focusable press\n  button \"{three}\" focusable press\n"
        );
        // How much of the page shows is its layout's; what is scrolled away is there all the same.
        let plain: String = found
            .replace(" offscreen", "")
            .lines()
            .map(|line| match line.split_once(" scroll=0% of ") {
                Some((before, _)) => format!("{before} scroll=0% of ?%\n"),
                None => format!("{line}\n"),
            })
            .collect();
        assert_eq!(plain, expected, "{language}");
        assert!(
            found.contains(" offscreen"),
            "the page is longer than its window"
        );
        // The Korean lines are drawn with joiners between their letters. None of them is said.
        assert!(!found.contains('\u{2060}'));
    }
}

#[test]
fn what_a_reader_asks_for_reaches_the_page_or_the_window() {
    let _alone = alone();
    let mut reader = Reader::start("client");
    let stage = stage(Kind::Plain, "ko", &WORDS);
    // The second of that name is the button; the reader takes the first: the words on the card.
    assert_eq!(reader.act(&stage.window, WORDS[4], "show", json!(null)), "");
    let left: Vec<_> = stage
        .access
        .take_requests()
        .into_iter()
        .filter_map(|each| access::perform(&mut stage.tree.borrow_mut(), &stage.clock, each))
        .collect();
    assert_eq!(left, [], "scrolling is the tree's");
    let tree = stage.tree.borrow();
    assert!(tree.page(stage.page).unwrap().offset(&stage.clock) > 0);
    drop(tree);
    assert_ne!(
        reader.act(&stage.window, "Watching", "press", json!(null)),
        "",
        "a light is not pressed"
    );
    assert_eq!(stage.access.take_requests().len(), 0);
}
