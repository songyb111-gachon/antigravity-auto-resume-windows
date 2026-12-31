//! The layout and the tree, with sizes from a recorded table: the same on a machine without this product's faces.
//! The table is made anew with `cargo test -p car-ui --test layout -- --ignored`, where the texts below change.

mod common;

use std::time::Duration;

use car_platform::ui::{Drawing, Pixels, Point, Rect};
use car_ui::clock::{Clock, Motion, Pace};
use car_ui::layout::{Edges, Flow, Kind, Measuring, Place, Side, Style, Widths, shares};
use car_ui::measure::{Measure, Recorded, Recorder};
use car_ui::scroll::Wheel;
use car_ui::theme::{Role, TextSize, Token};
use car_ui::tree::{Change, Label, NodeId, Room, Tree, Widget};

const TABLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/measured.txt");

const LONG: &str = "이미 끝난 일은 반복하지 말고 이어서 하라고 요청합니다";

/// A thing of one size.
struct Block(f32, f32);

impl Widget for Block {
    fn widths(&self, _with: &Measuring<'_>) -> Widths {
        Widths {
            least: self.0,
            ideal: self.0,
        }
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        self.1
    }
}

fn block(width: f32, height: f32) -> Option<Box<dyn Widget>> {
    Some(Box::new(Block(width, height)))
}

fn label(text: &str) -> Option<Box<dyn Widget>> {
    Some(Box::new(Label::new(text, Role::Body, Token::Ink)))
}

fn room(width: i32, height: i32) -> Room {
    Room {
        width,
        height,
        scale: 1.0,
        flow: Flow::LeftToRight,
    }
}

fn arrange(tree: &mut Tree, measure: &dyn Measure, room: Room) {
    let measuring = Measuring {
        measure,
        text: TextSize::default(),
        scale: room.scale,
    };
    tree.arrange(room, measuring);
}

fn with_blocks(kind: Kind, sizes: &[(f32, f32)]) -> (Tree, Vec<NodeId>) {
    let mut tree = Tree::new(Style::of(kind), None);
    let root = tree.root();
    let ids = sizes
        .iter()
        .map(|&(w, h)| tree.add(root, Style::default(), block(w, h)).unwrap())
        .collect();
    (tree, ids)
}

fn nothing() -> Recorded {
    Recorded::read("").unwrap()
}

#[test]
fn a_thing_is_no_wider_than_it_may_be_unless_its_word_is() {
    for place in [Place::Fill, Place::Start] {
        let mut tree = Tree::new(Style::of(Kind::Column { gap: 0.0, place }), None);
        let root = tree.root();
        let narrow = Style::default().widest(80.0);
        let word = tree.add(root, narrow, block(120.0, 10.0)).unwrap();
        let short = tree.add(root, narrow, block(30.0, 10.0)).unwrap();
        arrange(&mut tree, &nothing(), room(300, 100));
        assert_eq!(tree.pixels(word).w, 120, "{place:?}");
        let filled = if place == Place::Fill { 80 } else { 30 };
        assert_eq!(tree.pixels(short).w, filled, "{place:?}");
    }
}

/// A page with Korean and English labels in a row, a column and a wrap.
fn worded() -> Tree {
    let mut tree = Tree::new(
        Style::of(Kind::Column {
            gap: 8.0,
            place: Place::Fill,
        })
        .pad(Edges::all(10.0)),
        None,
    );
    let root = tree.root();
    tree.add(root, Style::default(), label(LONG));
    let row = Kind::Row {
        gap: 8.0,
        place: Place::Start,
    };
    let row = tree.add(root, Style::of(row), None).unwrap();
    tree.add(row, Style::default(), label("Retry now"));
    tree.add(row, Style::default(), label(LONG));
    let wrap = Kind::Wrap {
        gap: 8.0,
        line_gap: 4.0,
    };
    let wrap = tree.add(root, Style::of(wrap), None).unwrap();
    for text in ["설정", "Conversations", "알림을 보냅니다", "Usage"] {
        tree.add(wrap, Style::default(), label(text));
    }
    tree
}

const WIDTHS: [i32; 3] = [180, 260, 420];

fn worded_rects(measure: &dyn Measure) -> Vec<Vec<Pixels>> {
    WIDTHS
        .map(|width| {
            let mut tree = worded();
            arrange(&mut tree, measure, room(width, 400));
            let mut ids = Vec::new();
            tree.walk(|seen| ids.push(seen.id));
            ids.into_iter().map(|id| tree.pixels(id)).collect()
        })
        .to_vec()
}

#[test]
#[ignore = "writes tests/data/measured.txt from this PC's DirectWrite"]
fn record() {
    let setter = common::setter(&Drawing::new().unwrap(), "ko");
    let recorder = Recorder::new(&setter);
    worded_rects(&recorder);
    std::fs::write(TABLE, recorder.table()).unwrap();
}

#[test]
fn a_surface_height_uses_the_recorded_scale_before_it_is_arranged() {
    let setter = common::setter(&Drawing::new().unwrap(), "ko");
    let recorder = Recorder::new(&setter);
    let tall = |measure: &dyn Measure, scale| {
        worded().tall(
            420,
            Measuring {
                measure,
                scale,
                text: TextSize::default(),
            },
        )
    };
    let first = tall(&recorder, 1.5);
    assert_eq!(setter.scale(), 1.5);
    let second = tall(&recorder, 1.0);
    let measured = Recorded::read(&recorder.table()).unwrap();
    assert_eq!(tall(&measured, 1.0), second);
    assert_eq!(tall(&measured, 1.5), first);
    assert!(measured.unknown().is_empty());
}

#[test]
fn words_are_given_the_width_they_need_from_the_recorded_table() {
    let measured = Recorded::read(&std::fs::read_to_string(TABLE).unwrap()).unwrap();
    let all = worded_rects(&measured);
    assert_eq!(
        measured.unknown(),
        Vec::<String>::new(),
        "record the table anew"
    );
    for (rects, width) in all.iter().zip(WIDTHS) {
        let [_, whole, row, button, words, wrap, chips @ ..] = &rects[..] else {
            panic!("the page has other parts now");
        };
        assert_eq!((whole.x, whole.w), (10, width - 20));
        assert_eq!(row.y, whole.y + whole.h + 8);
        assert_eq!(words.x, button.x + button.w + 8);
        assert_eq!(row.h, button.h.max(words.h));
        // Each line of the wrap goes as far as its room and no further.
        let mut lines = 1;
        for pair in chips.windows(2) {
            if pair[1].y == pair[0].y {
                assert_eq!(pair[1].x, pair[0].x + pair[0].w + 8);
            } else {
                assert_eq!((pair[1].x, pair[1].y), (10, pair[0].y + pair[0].h + 4));
                assert!(pair[0].x + pair[0].w + 8 + pair[1].w > 10 + wrap.w);
                lines += 1;
            }
            assert!(pair[1].x + pair[1].w <= 10 + wrap.w);
        }
        assert_eq!(lines > 1, width < 300, "{width}");
    }
    let line = |rects: &[Pixels]| rects[1].h;
    assert!(
        line(&all[0]) > line(&all[2]),
        "a narrower room has more lines"
    );
}

#[test]
fn a_row_shares_what_is_left_and_takes_what_is_missing() {
    let row = Kind::Row {
        gap: 10.0,
        place: Place::Centre,
    };
    let (mut tree, ids) = with_blocks(row, &[(50.0, 20.0), (30.0, 40.0), (20.0, 10.0)]);
    tree.set_style(ids[1], Style::default().grow(2));
    tree.set_style(ids[2], Style::default().grow(1));
    arrange(&mut tree, &nothing(), room(210, 60));
    let at = |tree: &Tree, id| tree.pixels(id);
    assert_eq!(at(&tree, ids[0]), Pixels::new(0, 20, 50, 20));
    assert_eq!(at(&tree, ids[1]), Pixels::new(60, 10, 90, 40));
    assert_eq!(at(&tree, ids[2]), Pixels::new(160, 25, 50, 10));
    // Too little even for the narrowest: all give, and none stands outside.
    arrange(&mut tree, &nothing(), room(70, 60));
    assert_eq!(at(&tree, ids[2]).x + at(&tree, ids[2]).w, 70);
}

#[test]
fn a_grid_has_as_many_equal_columns_as_go_in() {
    let grid = Kind::Grid {
        least: 90.0,
        gap: 10.0,
        line_gap: 10.0,
    };
    let sizes = [(40.0, 20.0), (40.0, 50.0), (40.0, 10.0), (40.0, 30.0)];
    let (mut tree, ids) = with_blocks(grid, &sizes);
    arrange(&mut tree, &nothing(), room(289, 200));
    assert_eq!(tree.pixels(ids[0]), Pixels::new(0, 0, 139, 50));
    assert_eq!(
        tree.pixels(ids[1]),
        Pixels::new(149, 0, 140, 50),
        "every pixel is given"
    );
    assert_eq!(tree.pixels(ids[2]), Pixels::new(0, 60, 139, 30));
    arrange(&mut tree, &nothing(), room(600, 200));
    assert_eq!(tree.pixels(ids[3]).y, 0, "no more columns than things");
}

#[test]
fn rows_of_cards_share_a_page_as_the_window_always_has() {
    assert_eq!(shares(&[10, 20, 30], 90), [30, 30, 30], "all alike");
    assert_eq!(shares(&[10, 20, 30], 60), [10, 20, 30]);
    assert_eq!(
        shares(&[10, 20, 30], 40),
        [10, 20, 30],
        "less than they need: the page scrolls"
    );
    assert_eq!(shares(&[10, 20, 60], 110), [25, 25, 60]);
    assert_eq!(shares(&[10, 20, 60], 111).iter().sum::<i32>(), 111);
    assert_eq!(shares(&[0, 0], 9).iter().sum::<i32>(), 9);
    assert_eq!(shares(&[], 9), Vec::<i32>::new());
    let (mut tree, ids) = with_blocks(Kind::Shares { gap: 10.0 }, &[(9.0, 10.0), (9.0, 60.0)]);
    arrange(&mut tree, &nothing(), room(100, 110));
    assert_eq!(tree.pixels(ids[0]).h, 40);
    assert_eq!(tree.pixels(ids[1]), Pixels::new(0, 50, 100, 60));
}

/// A page of ten blocks of forty in a column, under a head of thirty.
fn paged() -> (Tree, NodeId, Vec<NodeId>) {
    let column = Kind::Column {
        gap: 0.0,
        place: Place::Fill,
    };
    let mut tree = Tree::new(Style::of(column), None);
    let root = tree.root();
    tree.add(root, Style::default(), block(50.0, 30.0));
    let page = tree.add(root, Style::of(Kind::Page).grow(1), None).unwrap();
    let inside = tree.add(page, Style::of(column), None).unwrap();
    let blocks = (0..10)
        .map(|_| {
            tree.add(inside, Style::default(), block(50.0, 40.0))
                .unwrap()
        })
        .collect();
    (tree, page, blocks)
}

#[test]
fn a_page_gives_up_room_for_a_bar_only_when_it_is_too_long() {
    let (mut tree, page, blocks) = paged();
    arrange(&mut tree, &nothing(), room(300, 430));
    assert_eq!(tree.pixels(blocks[0]), Pixels::new(0, 30, 300, 40));
    assert_eq!(tree.track(page), None);
    arrange(&mut tree, &nothing(), room(300, 429));
    assert_eq!(tree.pixels(blocks[0]), Pixels::new(0, 30, 282, 40));
    assert_eq!(tree.track(page), Some(Rect::new(285.0, 33.0, 12.0, 393.0)));
    let from_the_right = Room {
        flow: Flow::RightToLeft,
        ..room(300, 429)
    };
    arrange(&mut tree, &nothing(), from_the_right);
    assert_eq!(tree.track(page), Some(Rect::new(3.0, 33.0, 12.0, 393.0)));
    assert_eq!(tree.pixels(blocks[0]).x, 18);
}

#[test]
fn a_page_moves_what_it_holds_and_nothing_is_measured_again() {
    let (mut tree, page, blocks) = paged();
    let clock = Clock::new(Motion::All);
    arrange(&mut tree, &nothing(), room(300, 230));
    tree.settle(&clock);
    tree.take_dirty();
    tree.scroll(page, |page| page.wheel(&clock, -120, Wheel::Lines(3)));
    assert!(!tree.is_stale(room(300, 230)));
    clock.tick(Duration::from_millis(60));
    clock.take_pace();
    tree.settle(&clock);
    let on_its_way = tree.pixels(blocks[0]).y;
    assert!(on_its_way < 30 && on_its_way > 30 - 99);
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(Duration::from_secs(1));
    tree.settle(&clock);
    assert_eq!(tree.pixels(blocks[0]).y, 30 - 99);
    let page_rect = tree.rect(page);
    assert!(tree.take_dirty().iter().all(|rect| *rect == page_rect));
    assert_eq!(clock.take_pace(), Pace::Still);

    // What is scrolled out is not under the pointer, though its box is there.
    assert_eq!(
        tree.at(Point::new(50.0, 10.0)).map(|id| id == blocks[1]),
        Some(false)
    );
    assert_eq!(tree.at(Point::new(50.0, 31.0)), Some(blocks[2]));
    // A layout in between leaves the page where it is.
    arrange(&mut tree, &nothing(), room(320, 230));
    tree.settle(&clock);
    assert_eq!(tree.pixels(blocks[0]).y, 30 - 99);
}

/// A block with a shadow round it.
struct Raised;

impl Widget for Raised {
    fn widths(&self, with: &Measuring<'_>) -> Widths {
        Block(40.0, 20.0).widths(with)
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        20.0
    }

    fn overhang(&self) -> f32 {
        12.0
    }
}

#[test]
fn a_shadow_goes_with_the_box_its_caster_was_in() {
    for remove in [true, false] {
        let mut tree = Tree::new(
            Style::of(Kind::Column {
                gap: 0.0,
                place: Place::Start,
            }),
            None,
        );
        let root = tree.root();
        tree.add(root, Style::default(), block(100.0, 30.0));
        let row = Kind::Row {
            gap: 0.0,
            place: Place::Start,
        };
        let inside = tree.add(root, Style::of(row), None).unwrap();
        tree.add(inside, Style::default(), Some(Box::new(Raised)));
        arrange(&mut tree, &nothing(), room(300, 200));
        tree.take_dirty();
        if remove {
            tree.remove(inside);
        } else {
            tree.show(inside, false);
        }
        let shadow = Rect::new(0.0, 30.0, 40.0, 20.0).grown(12.0);
        assert!(tree.take_dirty().contains(&shadow), "{remove}");
    }
}

#[test]
fn only_what_changed_is_drawn_again() {
    let (mut tree, ids) = with_blocks(
        Kind::Column {
            gap: 10.0,
            place: Place::Start,
        },
        &[(50.0, 20.0), (60.0, 20.0), (70.0, 20.0)],
    );
    arrange(&mut tree, &nothing(), room(200, 200));
    assert_eq!(tree.take_dirty(), [Rect::new(0.0, 0.0, 200.0, 200.0)]);
    arrange(&mut tree, &nothing(), room(200, 200));
    assert!(tree.take_dirty().is_empty(), "nothing changed");

    tree.change::<Block>(ids[0], |_| Some(Change::Look));
    assert!(!tree.is_stale(room(200, 200)), "a look is no layout");
    assert_eq!(tree.take_dirty(), [Rect::new(0.0, 0.0, 50.0, 20.0)]);

    tree.change::<Block>(ids[1], |block| {
        block.1 = 30.0;
        Some(Change::Size)
    });
    arrange(&mut tree, &nothing(), room(200, 200));
    let dirty = tree.take_dirty();
    assert!(dirty.contains(&Rect::new(0.0, 30.0, 60.0, 30.0)));
    assert!(
        dirty.contains(&Rect::new(0.0, 60.0, 70.0, 20.0)),
        "where the third was"
    );
    assert!(
        dirty.contains(&Rect::new(0.0, 70.0, 70.0, 20.0)),
        "and where it is"
    );
    assert!(
        dirty.iter().all(|rect| rect.y >= 30.0),
        "the first did not move"
    );

    tree.change_all(Change::Look);
    assert!(!tree.is_stale(room(200, 200)), "a new theme is no layout");
    assert_eq!(tree.take_dirty(), [Rect::new(0.0, 0.0, 200.0, 200.0)]);
}

#[test]
fn a_thing_in_a_row_or_a_grid_stops_at_its_widest_and_leaves_the_rest_to_the_others() {
    let across = |kind, wants: &[(f32, f32)]| {
        let mut tree = Tree::new(Style::of(kind), None);
        let root = tree.root();
        let ids: Vec<NodeId> = wants
            .iter()
            .map(|&(ideal, widest)| {
                let style = Style::default().grow(1).widest(widest);
                tree.add(root, style, block(ideal, 10.0)).unwrap()
            })
            .collect();
        arrange(&mut tree, &nothing(), room(300, 100));
        ids.iter().map(|id| tree.pixels(*id).w).collect::<Vec<_>>()
    };
    let row = Kind::Row {
        gap: 0.0,
        place: Place::Start,
    };
    let free = f32::INFINITY;
    assert_eq!(across(row, &[(30.0, 80.0)]), [80]);
    assert_eq!(across(row, &[(30.0, 80.0), (30.0, free)]), [80, 220]);
    assert_eq!(
        across(
            row,
            &[(30.0, 50.0), (30.0, 90.0), (30.0, free), (30.0, free)]
        ),
        [50, 83, 83, 84]
    );
    assert_eq!(across(row, &[(120.0, 80.0), (30.0, free)]), [120, 180]);
    let grid = Kind::Grid {
        least: 100.0,
        gap: 0.0,
        line_gap: 0.0,
    };
    assert_eq!(across(grid, &[(30.0, 80.0), (30.0, free)]), [80, 150]);
}

/// A block whose shadow comes and goes.
struct Lifted(f32);

impl Widget for Lifted {
    fn widths(&self, with: &Measuring<'_>) -> Widths {
        Block(40.0, 20.0).widths(with)
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        20.0
    }

    fn overhang(&self) -> f32 {
        self.0
    }
}

#[test]
fn a_shadow_that_goes_is_drawn_over() {
    for change in [Change::Look, Change::Size] {
        let mut tree = Tree::new(
            Style::of(Kind::Column {
                gap: 0.0,
                place: Place::Start,
            }),
            None,
        );
        let root = tree.root();
        let id = tree.add(root, Style::default(), Some(Box::new(Lifted(12.0))));
        let id = id.unwrap();
        arrange(&mut tree, &nothing(), room(300, 200));
        tree.take_dirty();
        tree.change::<Lifted>(id, |lifted| {
            lifted.0 = 0.0;
            Some(change)
        });
        arrange(&mut tree, &nothing(), room(300, 200));
        let shadow = Rect::new(0.0, 0.0, 40.0, 20.0).grown(12.0);
        assert!(tree.take_dirty().contains(&shadow), "{change:?}");
    }
}

#[test]
fn a_page_that_is_hidden_asks_for_no_frame() {
    let row = Style::of(Kind::Row {
        gap: 0.0,
        place: Place::Fill,
    });
    let mut tree = Tree::new(row, None);
    let holder = tree.add(tree.root(), row.grow(1), None).unwrap();
    let page = tree.add(holder, Style::of(Kind::Page).grow(1), None);
    let page = page.unwrap();
    tree.add(page, Style::default(), block(50.0, 400.0));
    arrange(&mut tree, &nothing(), room(120, 100));
    let clock = Clock::new(Motion::All);
    tree.settle(&clock);
    tree.scroll(page, |page| page.wheel(&clock, -120, Wheel::Lines(3)));
    tree.settle(&clock);
    assert_eq!(clock.take_pace(), Pace::Frame, "it scrolls");
    for hidden in [page, holder] {
        tree.show(hidden, false);
        clock.tick(clock.now() + Duration::from_millis(5));
        tree.settle(&clock);
        assert_eq!(clock.take_pace(), Pace::Still);
        tree.show(hidden, true);
        tree.settle(&clock);
        assert_eq!(clock.take_pace(), Pace::Frame, "seen again, it goes on");
    }
}

#[test]
fn a_node_taken_out_is_not_the_one_put_in_its_place() {
    let (mut tree, ids) = with_blocks(Kind::Shares { gap: 0.0 }, &[(1.0, 1.0), (1.0, 1.0)]);
    tree.remove(ids[0]);
    assert!(!tree.holds(ids[0]));
    let root = tree.root();
    let new = tree.add(root, Style::default(), block(5.0, 5.0)).unwrap();
    assert_ne!(new, ids[0]);
    assert!(tree.get::<Block>(ids[0]).is_none() && tree.get::<Block>(new).is_some());
    assert_eq!(tree.add(ids[0], Style::default(), None), None);
    tree.remove(root);
    assert!(tree.holds(root));

    tree.show(ids[1], false);
    arrange(&mut tree, &nothing(), room(10, 10));
    assert_eq!(tree.pixels(new).h, 10, "what is not shown takes no room");
}

#[test]
fn the_arrow_keys_turn_with_the_page() {
    assert_eq!(Flow::of("ko"), Flow::LeftToRight);
    assert_eq!(Flow::of("ar"), Flow::RightToLeft);
    assert_eq!(Flow::LeftToRight.left_arrow(), Side::Start);
    assert_eq!(Flow::RightToLeft.left_arrow(), Side::End);
    assert_eq!(Flow::RightToLeft.right_arrow(), Side::Start);
}
