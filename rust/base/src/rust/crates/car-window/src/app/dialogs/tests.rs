//! A question over a dialog, with real windows that are never shown (`own.rs` leaves `show` out of a test).
use super::*;
use crate::{
    page::{Effect, Page},
    pages::PageSpec,
};
use car_platform::ui::window::Key as Stroke;
use car_ui::{
    controls::button::Weight,
    dialog::{Answer as Buttons, Dialog, Prompt},
    edit::{Editor, Field, Kind as Edit, TextField},
    layout::Style,
};

thread_local! {
    static TOLD: RefCell<Vec<(Key, Outcome)>> = const { RefCell::new(vec![]) };
    /// The words of the lower dialog as its page read them last.
    static READ: RefCell<String> = const { RefCell::new(String::new()) };
    /// The keys its page was given, and [`WHEEL`] for a turn of that.
    static HEARD: RefCell<Vec<u16>> = const { RefCell::new(vec![]) };
}
const SPEC: crate::pages::PageSpec = PageSpec {
    name: "asker",
    tab: "",
    create: || Box::new(Asker),
};
const WHEEL: u16 = 0;
mod answers;
struct Asker;
impl Page for Asker {
    fn build(&mut self, _: &mut crate::page::View<'_>) {}
    fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<Effect>) {
        match m {
            Message::Press("low") => out.push(Effect::Ask("low", question(true))),
            Message::Press("looked at") => {
                let Ask::Dialog(make) = question(true) else {
                    return;
                };
                out.push(Effect::Ask(
                    "looked at",
                    Ask::Dialog(Box::new(move |setter, m, room, skin| {
                        let mut d = make(setter, m, room, skin)?;
                        d.manner.answers = car_ui::dialog::Answers::Open;
                        Ok(d)
                    })),
                ))
            }
            Message::Press("high") => out.push(Effect::Over("high", question(false))),
            Message::Answered(key, ResultOf::Dialog(outcome, _)) => {
                TOLD.with_borrow_mut(|told| told.push((key, outcome)))
            }
            _ => {}
        }
    }
    fn dialog(&mut self, key: Key, s: &Session, e: Option<&Event>, _: &Data, _: &mut Vec<Effect>) {
        if key == "low" {
            let heard = match e {
                Some(Event::Key(k)) => Some(k.code),
                Some(Event::Pointer(Pointer::Wheel { .. })) => Some(WHEEL),
                _ => None,
            };
            HEARD.with_borrow_mut(|all| all.extend(heard));
            s.with_dialog(|d| {
                d.tree.walk(|n| {
                    if let Some(e) = d.tree.get::<Editor>(n.id) {
                        READ.set(e.value().to_owned())
                    }
                })
            });
        }
    }
}
fn question(typed: bool) -> Ask {
    Ask::Dialog(Box::new(move |setter, m, room, skin| {
        let mut d = Dialog::build(
            Prompt {
                title: "Example",
                close: "Close",
                body: "Example",
                answer: Buttons::Question {
                    accept: "Yes",
                    cancel: "No",
                    weight: Weight::Primary,
                    start_on_cancel: false,
                },
            },
            setter,
            m,
            room.flow,
            skin,
        )?;
        if typed {
            let mut words = Editor::new(Field::new(Edit::Line, "Words"));
            words.load("as typed");
            let id = d.tree.add(d.card, Style::default(), Some(Box::new(words)));
            let room = d.room;
            d.arrange(setter, m, room, "Example")?;
            d.focus(&Clock::new(Motion::Nothing), id.unwrap(), By::Keyboard);
        }
        Ok(d)
    }))
}

struct Bench {
    host: Host,
    owner: Rc<Window>,
    _mail: Rc<RefCell<Mail>>,
    drawing: Drawing,
    data: Data,
}
impl Bench {
    fn own(&self, at: usize) -> &Own {
        let Kind::Own(own) = &self.host.live[at].kind else {
            panic!()
        };
        own
    }
    fn press(&self, at: usize, code: u16) {
        self.own(at)
            .mail
            .borrow_mut()
            .0
            .push_back(Event::Key(Stroke {
                code,
                down: true,
                again: false,
                held: Default::default(),
            }))
    }
    fn step(&mut self, surface: &mut Surface<'_>, s: &mut Scene) {
        surface.book.flush(&mut self.data, 0);
        self.host.review(&mut surface.book, false);
        self.host
            .step(
                &self.owner,
                surface,
                s,
                &self.data,
                &self.drawing,
                Pixels::new(-3000, 0, 3000, 1500),
            )
            .unwrap();
    }
}

/// A window with a page that asks, and no dialog yet.
fn asking(run: impl FnOnce(&mut Bench, &mut Surface<'_>, &mut Scene)) {
    let _aware = PerMonitor::enter();
    let mail = Rc::new(RefCell::new(Mail::default()));
    let theme = measure::preferences().theme;
    let plan = Plan {
        kind: ui::window::Kind::Main,
        title: TITLE,
        at: Pixels::new(-2400, 100, 1000, 618),
        sizes: Sizes::new((1000., 618.), (800., 420.)),
        framed: Some(chrome::framed(&theme)),
    };
    let drawing = Drawing::new().unwrap();
    let mut surface = Surface {
        book: Book::default(),
        locale: "en",
        plug: &crate::plug::NoPlug,
        skin: Skin::new(&drawing, theme),
        egg_day: None,
        setter: Typesetter::new(&drawing, "en", Reading::LeftToRight),
        room: Room {
            width: 1000,
            height: 618,
            scale: 1.,
            flow: Flow::LeftToRight,
        },
        commands: Default::default(),
    };
    let mut bench = Bench {
        host: Host::default(),
        owner: Rc::new(Window::unshown(plan, &mail).unwrap()),
        _mail: mail,
        drawing,
        data: Data::default(),
    };
    let clock = Rc::new(Clock::new(Motion::Nothing));
    let hero = Hero::read("en", &bench.data, 0.);
    let shell = surface.build(&bench.data, &clock, &hero);
    let mut s = Scene {
        providers: Default::default(),
        shell,
        clock,
        hero,
        router: Router::default(),
    };
    surface.book.page(SPEC);
    run(&mut bench, &mut surface, &mut s)
}
fn send(b: &Bench, surface: &mut Surface<'_>, key: Key) {
    surface.book.deliver("asker", Message::Press(key), &b.data)
}

/// The dialog stands on a denser screen than the window's, which is laid out and drawn between two turns of it.
#[test]
#[ignore = "gui_lock.sh, a hidden window and its dialogs, never shown"]
fn a_dialog_on_a_denser_screen_is_drawn_at_its_own_scale_in_every_turn() {
    asking(|bench, surface, s| {
        send(bench, surface, "low");
        bench.step(surface, s);
        let dpi = Dpi::new(288);
        let scale = dpi.scale() / bench.owner.dpi().scale();
        assert_ne!(scale, 1.);
        let scaled = Event::Scaled(dpi);
        bench.own(0).mail.borrow_mut().0.push_back(scaled);
        for turn in 0..3 {
            bench.step(surface, s);
            let own = bench.own(0);
            assert_eq!(own.session.with_dialog(|d| d.room.scale), Some(scale));
            assert_eq!(own.setter.scale(), scale, "{turn}");
            assert_eq!(surface.setter.scale(), 1., "{turn}");
            surface.contents(s, &bench.data);
        }
    })
}

#[test]
#[ignore = "gui_lock.sh, a hidden window and its dialogs, never shown"]
fn a_question_over_a_dialog_is_answered_alone_and_the_one_under_it_stays() {
    asking(|bench, surface, s| {
        let told = || TOLD.take();
        send(bench, surface, "low");
        bench.step(surface, s);
        assert_eq!(bench.host.live.len(), 1);
        let words = |b: &Bench| {
            b.own(0)
                .session
                .with_dialog(|d| {
                    let id = d.focus.unwrap();
                    d.tree.get::<Editor>(id).unwrap().value().to_owned()
                })
                .unwrap()
        };
        let enabled =
            |b: &Bench, at: usize| b.own(at).session.with_window(Window::enabled).unwrap();
        for (key, outcome) in [(27, Outcome::Cancel), (13, Outcome::Accept)] {
            send(bench, surface, "high");
            bench.step(surface, s);
            assert_eq!(bench.host.live.len(), 2, "the one under it stays open");
            assert!(!enabled(bench, 0) && enabled(bench, 1) && !bench.owner.enabled());
            // Whatever still reaches the one below is not for it.
            bench.press(0, 27);
            bench.press(0, 13);
            bench.press(0, 65);
            bench.step(surface, s);
            assert_eq!(bench.host.live.len(), 2);
            assert_eq!(told(), []);
            assert!(HEARD.take().is_empty());
            bench.press(1, key);
            bench.step(surface, s);
            assert_eq!(told(), [("high", outcome)]);
            assert_eq!(bench.host.live.len(), 1);
            assert!(enabled(bench, 0) && !bench.owner.enabled());
            assert_eq!(words(bench), "as typed");
        }
        // A syllable is still being composed as Enter answers: the page has read it by then.
        let field = bench.own(0).session.with_dialog(|d| {
            let id = d.focus.unwrap();
            d.tree.get::<Editor>(id).unwrap().ime_target()
        });
        let Some(ui::ime::Target::Field(inbox)) = field else {
            panic!()
        };
        inbox.post(ui::ime::Message::Change(ui::ime::Update {
            preedit: Some("한".into()),
            ..Default::default()
        }));
        bench.step(surface, s);
        assert_eq!(READ.take(), "as typed");
        bench.press(0, 13);
        bench.step(surface, s);
        assert_eq!(told(), [("low", Outcome::Accept)]);
        assert!(READ.take().contains('한'));
        send(bench, surface, "low");
        bench.step(surface, s);
        // The one below ends, and what is over it with it: that one is told first.
        send(bench, surface, "high");
        bench.step(surface, s);
        let below = bench.own(0).session.clone();
        use ui::window::modal::{Observer, Signal};
        below.notify(false, Signal::Shutdown);
        bench.step(surface, s);
        assert_eq!(
            told(),
            [("high", Outcome::Cancel), ("low", Outcome::Cancel)]
        );
        assert!(!bench.host.active() && bench.owner.enabled());
        // Its page never says what it makes of the yes: it can be written in and left all the same.
        for close in [false, true] {
            send(bench, surface, "looked at");
            bench.step(surface, s);
            bench.press(0, 13);
            bench.step(surface, s);
            assert!(bench.own(0).session.checking());
            assert_eq!(told(), []);
            bench.own(0).mail.borrow_mut().0.push_back(Event::Text('!'));
            bench.step(surface, s);
            if close {
                let session = bench.own(0).session.clone();
                session.notify(false, Signal::Close);
            } else {
                bench.press(0, 27);
            }
            bench.step(surface, s);
            assert_eq!(told(), [("looked at", Outcome::Cancel)]);
        }
        assert!(!bench.owner.visible());
    })
}

#[test]
#[ignore = "gui_lock.sh, a hidden window, never shown"]
fn a_window_under_a_prompt_of_windows_is_left_on_and_takes_no_input() {
    let _aware = PerMonitor::enter();
    let mail = Rc::new(RefCell::new(Mail::default()));
    let plan = Plan {
        kind: ui::window::Kind::Main,
        title: TITLE,
        at: Pixels::new(-2400, 100, 1000, 618),
        sizes: Sizes::new((1000., 618.), (800., 420.)),
        framed: Some(chrome::framed(&measure::preferences().theme)),
    };
    let owner = Window::unshown(plan, &mail).unwrap();
    assert!(owner.free());
    let (hold, number) = lent(&owner);
    assert_eq!(number, owner.number());
    assert!(owner.enabled(), "the prompt switches it off, and on again");
    assert!(owner.held() && !owner.free());
    drop(hold);
    assert!(owner.free() && !owner.visible());
}

/// The dialog turns a box itself. A page that was told as well turned it a second time (review 1227).
#[test]
#[ignore = "gui_lock.sh, a hidden window and its dialogs, never shown"]
fn a_turn_of_the_wheel_over_a_box_is_not_the_pages_too() {
    asking(|bench, surface, s| {
        send(bench, surface, "low");
        bench.step(surface, s);
        let (over, beside) = bench
            .own(0)
            .session
            .with_dialog(|d| {
                let mut boxed = None;
                d.tree.walk(|n| {
                    if d.tree.get::<Editor>(n.id).is_some() {
                        boxed = Some(n.id)
                    }
                });
                let rect = d.tree.rect(boxed.unwrap());
                (rect.centre(), ui::Point::new(rect.x, rect.y - 4.))
            })
            .unwrap();
        let text = bench.own(0).text;
        for (at, heard) in [(over, vec![]), (beside, vec![WHEEL])] {
            HEARD.with_borrow_mut(Vec::clear);
            let at = ui::Point::new(at.x * text, at.y * text);
            let turned = Event::Pointer(Pointer::Wheel {
                at,
                notches: -1.,
                across: false,
                held: Default::default(),
            });
            bench.own(0).mail.borrow_mut().0.push_back(turned);
            bench.step(surface, s);
            assert_eq!(HEARD.with_borrow(Clone::clone), heard, "{at:?}");
        }
    })
}

mod closeask;
