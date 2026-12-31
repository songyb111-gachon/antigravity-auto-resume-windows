//! The composer as the window drives it: a pass for each event and one for each turn, the dialog laid out in between.
use super::*;
use car_platform::ui::{
    Drawing, Pixels,
    ime::{Message as Composed, Target, Update},
    text::Reading,
    window::Press,
};
use car_ui::{
    layout::Flow,
    paint::Skin,
    theme::{Appearance, Design, Theme},
    tree::{Room, Widget},
};

use crate::pictures::tests::{Clip, Folder};

struct Bench {
    form: Form,
    draft: Draft,
    dialog: Dialog,
    setter: Typesetter,
}
impl Bench {
    fn new() -> Self {
        Self::with(r#"{"generation":11}"#)
    }
    /// With this answer of the bridge's about the messages.
    fn with(prompts: &str) -> Self {
        let mut c = Catalog {
            words: crate::tests::english(),
            locale: "en".into(),
            ..Default::default()
        };
        c.adopt(crate::tests::map(
            r#"{"done":true,"capabilities":[{"id":"steer_send","state":"armed"}],"generation":11}"#,
        ));
        let p = crate::tests::map(prompts);
        let names = vec![("a".into(), "A".into()), ("b".into(), "B".into())];
        let draft = Rc::new(RefCell::new(Draft::new(&c, &p, names, None).unwrap()));
        let mut form = Form::default();
        form.shelf.borrow_mut().clip = Box::new(Clip::default());
        let Effect::Ask(_, Ask::Dialog(make)) = form.ask(&c, &p, draft.clone()) else {
            panic!()
        };
        let drawing = Drawing::new().unwrap();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
        let room = Room {
            width: 960,
            height: 1000,
            scale: 1.,
            flow: Flow::of("en"),
        };
        let m = car_window::page::measure(&setter, room);
        let dialog = make(&setter, m, room, &skin).unwrap();
        let draft = draft.borrow().clone();
        Self {
            form,
            draft,
            dialog,
            setter,
        }
    }
    /// A turn of the window: the event, if there is one, a pass without, and the layout.
    fn turn(&mut self, e: Option<Event>) -> Option<Id> {
        let press = self
            .form
            .pass(&mut self.dialog, e.as_ref(), &mut self.draft);
        self.form.pass(&mut self.dialog, None, &mut self.draft);
        let m = car_window::page::measure(&self.setter, self.dialog.room);
        let work = Pixels::new(0, 0, 1600, 1200);
        self.dialog.follow(&self.setter, m, work).unwrap();
        press
    }
    fn key(&mut self, code: u16) -> Option<Id> {
        self.turn(Some(Event::Key(crate::work_tests::key(code))))
    }
    fn focus(&mut self, id: Id) {
        self.dialog
            .focus(&Clock::new(Motion::Nothing), id, By::Keyboard);
        self.turn(None);
    }
    fn part(&self, of: impl Fn(&Controls) -> Id) -> Id {
        of(&self.form.controls.borrow())
    }
    fn editor(&mut self, change: impl FnMut(&mut Editor)) {
        let id = self.part(|c| c.edit.unwrap());
        let mut change = change;
        self.dialog.tree.change::<Editor>(id, |e| {
            change(e);
            Some(Change::Look)
        });
    }
    /// Which list the window finds open.
    fn open(&self) -> Option<Id> {
        let mut open = None;
        self.dialog.tree.walk(|n| {
            if n.widget
                .and_then(Widget::combo)
                .is_some_and(|c| c.borrow().is_open())
            {
                open = Some(n.id)
            }
        });
        open
    }
}

#[test]
fn find_is_a_step_of_its_own_and_enter_on_it_never_sends() {
    let mut b = Bench::new();
    b.draft.words = "hello".into();
    b.editor(|e| e.load("hello"));
    b.turn(None);
    assert_eq!(b.dialog.default, b.dialog.accept);
    let find = b.part(|c| c.buttons[0].0);
    b.focus(find);
    let k = crate::work_tests::key(13);
    assert!(b.dialog.page_key(k));
    assert_eq!(b.dialog.key(&Clock::new(Motion::Nothing), k), None);
    assert_eq!(b.key(13), None);
    assert!(matches!(b.draft.next, Some(Step::Find)));
}
#[test]
fn saved_destination_disables_the_original_find_button() {
    let mut b = Bench::new();
    let find = b.part(|c| c.buttons[0].0);
    b.focus(find);
    b.draft.id = Some(5);
    b.turn(None);
    b.key(13);
    assert!(b.draft.next.is_none());
}

#[test]
fn saved_destination_cannot_change_on_the_first_key_after_the_reply() {
    let mut b = Bench::new();
    b.key(115);
    b.key(40);
    assert!(b.open().is_some());
    b.draft.id = Some(5);
    b.key(13);
    let id = b.part(|c| c.combos[0].0);
    let field = b.dialog.tree.get::<dropdown::Field>(id).unwrap();
    assert_eq!(field.combo.borrow().selected(), Some(0));
    assert_eq!(b.draft.thread, "a");
}

#[test]
fn an_open_list_gets_escape_enter_and_tab() {
    for (code, thread) in [(27, "a"), (13, "b"), (9, "b")] {
        let mut b = Bench::new();
        for k in [115, 40] {
            b.key(k);
        }
        assert!(b.open().is_some());
        let k = crate::work_tests::key(code);
        if code != 9 {
            assert!(b.dialog.page_key(k));
        }
        b.key(code);
        assert_eq!(b.open(), None, "{code}");
        assert_eq!(b.draft.thread, thread, "{code}");
    }
}
/// The window lets no press through an open list, and closes it at one outside, where it finds the list by its field.
#[test]
fn an_open_list_is_found_by_the_window_and_a_pick_in_it_presses_nothing() {
    let mut b = Bench::new();
    b.editor(|e| e.load("hello"));
    let when = b.part(|c| c.combos[1].0);
    b.focus(when);
    b.key(115);
    assert_eq!(b.open(), Some(when));
    let field = b.dialog.tree.get::<dropdown::Field>(when).unwrap();
    let place = field.combo.borrow().position().unwrap();
    let row = place.item(4, 0);
    let at = car_platform::ui::Point::new(
        place.card.x as f32 + row.x + row.w / 2.,
        place.card.y as f32 + row.y + row.h / 2.,
    );
    let (press, held) = (Press::Left, Default::default());
    let down = Pointer::Down {
        at,
        press,
        twice: false,
        held,
    };
    assert_eq!(b.turn(Some(Event::Pointer(down))), None);
    assert_eq!(
        b.turn(Some(Event::Pointer(Pointer::Up { at, press }))),
        None
    );
    assert_eq!(b.open(), None);
    assert_eq!(b.draft.trigger, "steer");
}
#[test]
fn what_the_input_method_and_the_edit_menu_write_is_what_is_sent() {
    let mut b = Bench::new();
    let id = b.part(|c| c.edit.unwrap());
    let compose = |b: &mut Bench, result: Option<&str>, preedit: Option<&str>| {
        let Target::Field(inbox) = b.dialog.tree.get::<Editor>(id).unwrap().ime_target() else {
            panic!()
        };
        inbox.post(Composed::Change(Update {
            result: result.map(str::to_owned),
            preedit: preedit.map(str::to_owned),
            ..Default::default()
        }));
    };
    // The window puts what was composed into the field (`Editing::follow`), and no event comes with it.
    compose(&mut b, None, Some("한"));
    b.editor(|e| _ = e.receive());
    compose(&mut b, Some("한글"), None);
    b.editor(|e| _ = e.receive());
    b.turn(None);
    assert_eq!(b.draft.words, "한글");
    assert!(b.draft.ready() && b.dialog.default == b.dialog.accept);
    b.editor(|e| e.select(0, 1));
    car_ui::menu::field::apply(&mut b.dialog.tree, id, car_ui::edit::Action::Delete, 0);
    b.turn(None);
    assert_eq!(b.draft.words, "글");
}
#[test]
fn what_a_choice_brings_on_has_its_room_at_once() {
    for (index, part) in [
        (1, (|c| c.modes.unwrap()) as fn(&Controls) -> Id),
        (4, |c| c.warning.unwrap()),
    ] {
        let mut b = Bench::new();
        let (when, shown) = (b.part(|c| c.combos[1].0), b.part(part));
        assert!(b.dialog.tree.pixels(shown).h == 0);
        let field = b.dialog.tree.get::<dropdown::Field>(when).unwrap();
        field.combo.borrow_mut().select(Some(index));
        b.turn(None);
        let at = b.dialog.tree.pixels(shown);
        assert!(at.h > 0 && at.w > 0, "{index}");
        let card = b.dialog.tree.pixels(b.dialog.card);
        assert!(card.y + card.h <= b.dialog.room.height);
    }
}
/// A reader presses with the space bar what the keyboard comes to (`dialogs/asked.rs`): each of these has to be a stop.
#[test]
fn every_button_and_choice_of_the_composer_is_reached_and_answers() {
    let mut b = Bench::new();
    let when = b.part(|c| c.combos[1].0);
    let field = b.dialog.tree.get::<dropdown::Field>(when).unwrap();
    field.combo.borrow_mut().select(Some(1));
    b.turn(None);
    let space = |b: &mut Bench| {
        for down in [true, false] {
            let mut k = crate::work_tests::key(32);
            k.down = down;
            b.turn(Some(Event::Key(k)));
        }
    };
    let mut choices = vec![];
    b.dialog.tree.walk(|n| {
        if b.dialog.tree.get::<Choice>(n.id).is_some() {
            choices.push(n.id)
        }
    });
    let [wait, queue] = choices[..] else { panic!() };
    let said = b.dialog.tree.widget(wait).unwrap().said();
    assert_eq!(said.role, car_ui::access::Role::Radio);
    assert!(b.dialog.stops().contains(&wait) && !b.draft.queue);
    b.focus(wait);
    b.key(40);
    assert!(b.draft.queue && b.dialog.stops().contains(&queue));
    // Tab comes to the chosen one alone; a reader chooses the other all the same.
    b.dialog.focus = Some(wait);
    space(&mut b);
    assert!(!b.draft.queue);
    let find = b.part(|c| c.buttons[0].0);
    b.focus(find);
    space(&mut b);
    assert!(matches!(b.draft.next.take(), Some(Step::Find)));
}

fn names(b: &Bench) -> Vec<String> {
    let mut provider = car_ui::list::providers::Providers::default();
    let clock = Clock::new(Motion::Nothing);
    let d = &b.dialog;
    let (nodes, _) = provider.read(&d.tree, &clock, "", None, d.room.flow);
    nodes
        .iter()
        .map(|n| n.said.name.to_string())
        .filter(|name| name.contains("Picture ") && !name.contains("Pictures"))
        .collect()
}
#[test]
fn a_kept_remove_button_never_takes_the_next_picture_away() {
    let folder = Folder::new("kept");
    let files = [folder.picture("a.png"), folder.picture("b.png")];
    let mut b = Bench::new();
    b.turn(Some(Event::Files(files.into())));
    let mut readers = car_ui::list::providers::Providers::default();
    let clock = Clock::new(Motion::Nothing);
    let mut first = |b: &Bench| {
        let d = &b.dialog;
        let (nodes, _) = readers.read(&d.tree, &clock, "", None, d.room.flow);
        let found = nodes.iter().find(|n| n.said.name == "Remove Picture 1");
        let key = found.unwrap().key;
        (key, readers.node(key).unwrap())
    };
    let (a, id) = first(&b);
    b.turn(None);
    assert_eq!(first(&b), (a, id));
    assert_eq!(b.part(|c| c.pictures[0].remove), id);
    b.focus(id);
    b.key(32);
    b.turn(Some(Event::Key(car_platform::ui::window::Key {
        down: false,
        ..crate::work_tests::key(32)
    })));
    assert!(matches!(b.draft.next, Some(Step::Remove(0))));
    b.draft.images.remove(0);
    b.turn(None);
    let (next, _) = first(&b);
    assert_ne!(next, a, "the second is the first now, by another button");
    assert!(readers.node(a).is_none());
}
#[test]
fn dropped_and_pasted_pictures_have_a_well_and_a_way_out_each() {
    let folder = Folder::new("compose");
    let files: Vec<_> = (0..3)
        .map(|i| folder.picture(&format!("{i}.png")))
        .collect();
    let mut b = Bench::new();
    b.editor(|e| e.load("hello"));
    assert!(names(&b).is_empty());
    let before = b.dialog.room.height;
    b.turn(Some(Event::Files(files[..2].into())));
    assert!(b.dialog.room.height > before, "it grows with them");
    // Ctrl+V, wherever the keyboard is.
    b.form.shelf.borrow_mut().clip = Box::new(Clip {
        files: Some(files[2..].into()),
        ..Default::default()
    });
    let mut paste = crate::work_tests::key(0x56);
    paste.held.control = true;
    b.turn(Some(Event::Key(paste)));
    assert_eq!(b.draft.images.len(), 3);
    assert_eq!(
        names(&b),
        [
            "Picture 1",
            "Remove Picture 1",
            "Picture 2",
            "Remove Picture 2",
            "Picture 3",
            "Remove Picture 3"
        ]
    );
    crate::pictures::tests::settle(&mut b.form.shelf.borrow_mut(), &mut b.draft.images);
    b.turn(None);
    let wells = b
        .form
        .controls
        .borrow()
        .pictures
        .iter()
        .map(|t| t.well)
        .collect::<Vec<_>>();
    for id in wells {
        let well = b.dialog.tree.get::<Thumb>(id).unwrap();
        assert!(well.has_picture());
        let at = b.dialog.tree.pixels(id);
        assert_eq!((at.w, at.h), (64, 64));
    }
    // By the keyboard: the button of the next one has it after, then the last one's, then Add.
    let remove = |b: &Bench, i: usize| b.part(|c| c.pictures[i].remove);
    let id = remove(&b, 1);
    b.focus(id);
    for left in [2, 1, 0] {
        b.key(13);
        let Some(Step::Remove(i)) = b.draft.next.take() else {
            panic!()
        };
        b.draft.images.remove(i);
        b.turn(None);
        assert_eq!(names(&b).len(), 2 * left);
        let next = match left {
            2 => remove(&b, 1),
            1 => remove(&b, 0),
            _ => b.part(|c| c.add.unwrap()),
        };
        assert_eq!(b.dialog.focus, Some(next), "{left}");
        assert!(b.dialog.stops().contains(&next));
    }
    assert_eq!(b.dialog.room.height, before);
}
#[test]
fn the_first_refusal_is_said_and_the_good_ones_are_kept() {
    let folder = Folder::new("refused");
    let good = folder.picture("good.png");
    let bad = folder.file("bad.png", b"words");
    let mut b = Bench::new();
    b.turn(Some(Event::Files(vec![bad.clone(), good.clone()])));
    assert_eq!(b.draft.images.len(), 1);
    let said = b.part(|c| c.said.unwrap());
    let text = |b: &Bench| b.dialog.tree.get::<Label>(said).unwrap().name().to_owned();
    assert_eq!(text(&b), b.form.words.w("refused.image_refused"));
    assert!(b.dialog.tree.pixels(said).h > 0);
    b.turn(Some(Event::Files(vec![good.clone(); 11])));
    assert_eq!(b.draft.images.len(), 10);
    assert!(text(&b).contains("10"), "{}", text(&b));
    let add = b.part(|c| c.add.unwrap());
    assert!(!b.dialog.stops().contains(&add), "no more are taken");
    b.draft.limits = crate::tests::map(r#"{"image_bytes":1048576,"images":20}"#);
    let mut large = b"GIF89a".to_vec();
    large.resize(1048577, 0);
    let large = folder.file("large.gif", &large);
    b.turn(Some(Event::Files(vec![large, bad])));
    assert_eq!(b.draft.images.len(), 10);
    assert!(text(&b).contains("20") || text(&b).contains('1'));
    b.turn(Some(Event::Files(vec![good])));
    let mut shown = false;
    b.dialog.tree.walk(|n| shown |= n.id == said);
    assert!(b.draft.error.is_empty() && !shown);
}

/// AdvancedEditor.cs 311, ReadingFont: the message is read three points larger than the window's own words, at every text
/// size, which is folded into the scale. Find's box keeps the window's size, and the message's box its height.
#[test]
fn the_message_is_in_the_reading_size() {
    let b = Bench::new();
    let id = b.part(|c| c.edit.unwrap());
    let edit = b.dialog.tree.get::<Editor>(id).unwrap();
    assert_eq!(edit.field().role, Role::Reading);
    let size = |role: Role| role.style(Default::default());
    let (reading, body) = (size(Role::Reading), size(Role::Body));
    assert_eq!((reading.size, body.size), (16., 12.), "12 and 9 points");
    assert_eq!(reading.weight, body.weight);
    assert_eq!(b.dialog.tree.pixels(id).h, 150);
}

#[test]
fn steer_cannot_drop_a_picture_the_editor_still_shows() {
    use car_machine::json::Value;
    let folder = Folder::new("steer");
    let mut b = Bench::new();
    b.turn(Some(Event::Files(vec![folder.picture("good.png")])));
    b.editor(|e| e.load("Use this."));
    b.draft.thread = "a".into();
    let when = b.part(|c| c.combos[1].0);
    b.focus(when);
    b.key(115);
    assert_eq!(b.open(), Some(when));
    let field = b.dialog.tree.get::<dropdown::Field>(when).unwrap();
    let place = field.combo.borrow().position().unwrap();
    let row = place.item(4, 0);
    let at = car_platform::ui::Point::new(
        place.card.x as f32 + row.x + row.w / 2.,
        place.card.y as f32 + row.y + row.h / 2.,
    );
    let (press, held) = (Press::Left, Default::default());
    let down = Pointer::Down {
        at,
        press,
        twice: false,
        held,
    };
    assert_eq!(b.turn(Some(Event::Pointer(down))), None);
    assert_eq!(
        b.turn(Some(Event::Pointer(Pointer::Up { at, press }))),
        None
    );
    b.turn(None);
    assert_eq!(b.draft.images.len(), 1);
    assert!(b.draft.command(0., Value::from(11)).is_none());
    assert!(b.dialog.default.is_none());
    b.draft.images.clear();
    b.turn(None);
    assert_eq!(
        b.draft.command(0., Value::from(11)).unwrap().0,
        "advanced-steer"
    );
}

/// Discussion #84: a person who met the 2,000 characters found nothing here that says where more is turned on.
#[test]
fn the_ordinary_length_says_where_a_longer_one_is_turned_on() {
    let said = |limits: &str| {
        let b = Bench::with(&format!(r#"{{"generation":11,"limits":{limits}}}"#));
        let mut said = vec![];
        b.dialog.tree.walk(|n| {
            if let Some(label) = b.dialog.tree.get::<Label>(n.id) {
                said.push(label.name().to_owned());
            }
        });
        said
    };
    let hint =
        r#"Turn on "Longer messages" under Advanced features to write up to 29962 characters."#;
    let ordinary = said(r#"{"words":2000}"#);
    let at = ordinary
        .iter()
        .position(|each| each == "0 of 2000 characters");
    assert_eq!(ordinary[at.unwrap() + 1], hint);
    let longer = said(r#"{"words":29962}"#);
    assert!(longer.iter().any(|each| each == "0 of 29962 characters"));
    assert!(!longer.iter().any(|each| each == hint));
}

#[test]
fn large_conversation_picker_is_laid_out_within_the_opening_budget() {
    // Time the actual Pending button through the first paint, without an HWND or the compositor.
    use car_platform::ui::{
        Rect,
        painter::{Bitmap, Ground},
    };
    use car_ui::{theme::TextSize, tree::Paint};
    use car_window::{
        data::Data,
        page::{Message, Page},
    };
    use std::time::{Duration, Instant};
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let room = Room {
        width: 960,
        height: 1000,
        scale: 1.,
        flow: Flow::of("en"),
    };
    let clock = Clock::new(Motion::Nothing);
    let mut c = Catalog {
        words: crate::tests::english(),
        locale: "en".into(),
        ..Default::default()
    };
    c.adopt(crate::tests::map(
        r#"{"done":true,"capabilities":[{"id":"prompt_queue","state":"armed"}],"generation":11}"#,
    ));
    let prompts = crate::tests::map(r#"{"generation":11}"#);
    let mut elapsed = [Duration::ZERO; 4];
    for time in &mut elapsed {
        let mut bar = crate::schedule::Bar::new(true);
        let names = (1..=67)
            .map(|i| {
                (
                    format!("{i:08x}-0000-7000-8000-{i:012x}"),
                    format!("Conversation number {i} about the release and its tests"),
                )
            })
            .collect();
        {
            let mut state = bar.shared.borrow_mut();
            state.c.words.clone_from(&c.words);
            state.c.locale.clone_from(&c.locale);
            state.c.adopt(c.list.clone());
            state.prompts.clone_from(&prompts);
            state.names = names;
        }
        let mut out = Vec::new();
        let data = Data::default();
        let start = Instant::now();
        bar.receive(Message::Press("schedule.add"), &data, &mut out);
        let Effect::Ask("compose", Ask::Dialog(make)) = out.pop().unwrap() else {
            panic!()
        };
        let setter = setter.for_edit();
        let measure = car_window::page::measure(&setter, room);
        let mut dialog = make(&setter, measure, room, &skin).unwrap();
        let r = dialog.room;
        if dialog.manner.height != Height::Kept {
            dialog
                .fit(
                    &setter,
                    car_window::page::measure(&setter, r),
                    Pixels::new(0, 0, 1600, 1200),
                )
                .unwrap();
        }
        let r = dialog.room;
        let mut frame = Bitmap::new(
            &drawing,
            r.width as u32,
            r.height as u32,
            r.scale,
            Ground::Opaque,
        )
        .unwrap();
        dialog.tree.settle(&clock);
        dialog.tree.change_all(Change::Look);
        let area = Rect::new(0., 0., r.width as f32 / r.scale, r.height as f32 / r.scale);
        let ground = skin.colour(Token::Canvas);
        frame
            .draw(|painter| {
                painter.fill(area, ground);
                dialog.tree.paint(
                    &Paint {
                        painter,
                        skin: &skin,
                        clock: &clock,
                        setter: &setter,
                        flow: r.flow,
                        text: TextSize::default(),
                        ground,
                    },
                    area,
                );
            })
            .unwrap();
        *time = start.elapsed();
        let draft = bar.shared.borrow().composing.borrow().upgrade().unwrap();
        assert_eq!(draft.borrow().names.len(), 67);
        assert!(dialog.tree.holds(dialog.body) && dialog.room.height <= room.height);
    }
    elapsed.sort();
    assert!(
        (elapsed[1] + elapsed[2]) / 2 <= Duration::from_millis(2200),
        "{elapsed:?}"
    );
}
