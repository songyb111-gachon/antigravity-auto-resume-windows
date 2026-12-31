//! Test only. Does not create a window, write a picture, or ask the machine
//! for preferences. cargo run -p car-ui --example gallery
#![forbid(unsafe_code)]
use car_platform::ui::{
    Colour, Drawing, Point, Rect,
    frame::Button as Command,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    access::{self, Focus, Ready},
    audit::{self, Checks},
    chrome::{CaptionButton, Spoken},
    clock::{Clock, Motion, PRESS, TRANSITION},
    controls::{
        self, Ability, By, Control, Input, Where,
        button::{Button, Weight},
        check::Check,
        chip::Chip,
        choice::{Choice, Group},
        icon::{Glyph, Icon},
        link::Link,
        number::{Bounds, Number},
        pill::Pill,
        progress::{Meter, Progress},
        step::{Stage, Step},
        switch::Switch,
        tab::{Stand, Tab},
    },
    dialog::{Answer, Dialog, Prompt},
    edit::{Editor, Field, Kind as Edit, TextField},
    layout::{Edges, Flow, Kind, Measuring, Place, Style},
    light::{Light, State},
    paint::Skin,
    theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    tree::{NodeId, Paint, Room, Tree, Widget},
};
use std::time::Duration;

fn contrast() -> Appearance {
    let black = Colour::rgb(0, 0, 0);
    let white = Colour::rgb(255, 255, 255);
    Appearance::Contrast(SystemColours {
        window: black,
        control: black,
        window_text: white,
        window_frame: white,
        grey_text: Colour::rgb(170, 170, 170),
        highlight: Colour::rgb(255, 255, 0),
        highlight_text: black,
    })
}

fn times() {
    // SoftChrome.cs 1569, SoftTheme.cs Motion, and the brand.
    let ms = |name| Duration::from_millis(car_brand::motion::MOTION.at(name).i() as u64);
    assert_eq!(TRANSITION, ms("transition_ms"));
    assert_eq!(PRESS, ms("press_ms"));
    let clock = Clock::new(Motion::All);
    let mut control = Button::new("Press", Weight::Primary);
    let p = Point::new(2., 2.);
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 112., 34.),
        flow: Flow::default(),
        scale: 1.,
    };
    for (input, duration, from, to) in [
        (Input::Move(p), TRANSITION, 0., 1.),
        (Input::Down(p), PRESS, 0., 1.),
        (Input::Up(p), PRESS, 1., 0.),
        (Input::Leave, TRANSITION, 1., 0.),
    ] {
        let start = clock.now();
        control.handle(at, input);
        for i in 0..=8 {
            clock.tick(start + duration * i / 8);
            let looks = control.touch().looks(&clock);
            let value = if duration == PRESS {
                looks.down
            } else {
                looks.hot
            };
            let wanted = from + (to - from) * car_brand::motion::ease(i as f64 / 8.);
            assert!((value - wanted).abs() < 1e-6, "{input:?} at {i}");
        }
    }
}

struct Page {
    tree: Tree,
    entries: Vec<(NodeId, Route)>,
}
type Route = fn(&mut Tree, NodeId, &Clock, Flow, Event) -> bool;
#[derive(Clone, Copy)]
enum Event {
    Input(Input),
    Ability(Ability),
    TabStop,
}
fn route<T: Control>(tree: &mut Tree, id: NodeId, clock: &Clock, flow: Flow, event: Event) -> bool {
    match event {
        Event::Input(i) => {
            controls::tell::<T>(tree, id, clock, flow, i);
        }
        Event::Ability(a) => tree.change::<T>(id, |c| c.set_ability(clock, a)),
        Event::TabStop => return tree.get::<T>(id).unwrap().access().tab_stop,
    }
    false
}
fn edit(tree: &mut Tree, id: NodeId, clock: &Clock, _: Flow, event: Event) -> bool {
    if let Event::Input(i @ (Input::Focus(_) | Input::Blur)) = event {
        tree.change::<Editor>(id, |e| {
            e.focus(clock, i != Input::Blur);
            Some(car_ui::tree::Change::Look)
        });
    }
    matches!(event, Event::TabStop)
}
impl Page {
    fn new() -> Self {
        let style = Style::of(Kind::Column {
            gap: 12.,
            place: Place::Start,
        })
        .pad(Edges::all(12.));
        Self {
            tree: Tree::new(style, None),
            entries: vec![],
        }
    }
    fn add(&mut self, w: impl Widget, style: Style) -> NodeId {
        self.tree
            .add(self.tree.root(), style, Some(Box::new(w)))
            .unwrap()
    }
    fn control<T: Control>(&mut self, c: T) {
        let id = self.add(Spoken(c), Style::default());
        self.entries.push((id, route::<Spoken<T>>));
    }
    fn show(&mut self, w: impl Widget) {
        self.add(Spoken(w), Style::default());
    }
    fn buttons(&mut self, theme: &Theme) {
        for weight in [Weight::Plain, Weight::Primary, Weight::Danger] {
            self.control(Button::new("Continue", weight));
        }
        for command in [Command::Minimise, Command::Maximise, Command::Close] {
            let id = self.add(
                CaptionButton::new(command, format!("{command:?}"), theme),
                Style::default(),
            );
            self.entries.push((id, route::<CaptionButton>));
        }
        for glyph in [
            Glyph::Minimise,
            Glyph::Maximise,
            Glyph::Restore,
            Glyph::Close,
        ] {
            self.control(Icon::new(format!("{glyph:?}"), glyph));
        }
        self.control(Link::new("More information"));
        self.control(Pill::new("0.0.0", None));
        self.control(Pill::new("0.0.0", Some("Example")));
    }
    fn choices(&mut self, clock: &Clock) {
        for on in [false, true] {
            self.control(Check::new("Notify", on));
            self.control(Switch::new("Notify", on));
            for stand in [Stand::Strip, Stand::Column] {
                let mut tab = Tab::new("History", stand);
                tab.set_chosen(clock, on);
                self.control(tab);
            }
        }
        let mut group = Tree::new(Style::default(), None);
        let ids = ["First", "Second"].map(|s| {
            group
                .add(
                    group.root(),
                    Style::default(),
                    Some(Box::new(Choice::new(s, "Explanation"))),
                )
                .unwrap()
        });
        let mut radio = Group::new(&mut group, clock, ids.to_vec(), Some(0));
        for which in [0, 1] {
            let (i, next) = radio.arrow(ids[1 - which], controls::Key::Right).unwrap();
            assert_eq!(next, ids[which]);
            radio.choose(&mut group, clock, Some(i));
            for id in ids {
                self.control(group.get::<Choice>(id).unwrap().clone());
            }
        }
        for now in [0, 5, 10] {
            self.control(Number::new(
                "Count",
                now,
                Bounds {
                    least: 0,
                    most: 10,
                    step: 1,
                },
            ));
        }
    }
    fn fields(&mut self) {
        for kind in [
            Edit::Line,
            Edit::Multi,
            Edit::Number,
            Edit::Password,
            Edit::Log,
        ] {
            for filled in [false, true] {
                let mut field = Field::new(kind, format!("{kind:?}"));
                field.placeholder = "Placeholder".into();
                let mut e = Editor::new(field);
                if filled {
                    e.load(if kind == Edit::Number {
                        "123"
                    } else {
                        "Example\nSecond line"
                    });
                    e.select(0, 2);
                }
                let id = self.add(e, Style::default());
                self.entries.push((id, edit));
            }
        }
    }
    fn indicators(&mut self, clock: &Clock) {
        for s in State::ALL {
            self.show(Light::new(s.name(), s));
        }
        for t in [
            Token::Active,
            Token::Idle,
            Token::Attention,
            Token::Warning,
            Token::Danger,
            Token::Success,
            Token::Waiting,
            Token::Paused,
        ] {
            self.show(Chip::new("Status", t));
        }
        for stage in [Stage::Number, Stage::Now, Stage::Todo, Stage::Done] {
            self.show(Step::new("Install", "1", stage));
        }
        for used in [None, Some(0.), Some(50.), Some(90.), Some(100.)] {
            self.show(Meter::new("Usage", used));
        }
        for n in [0., 0.5, 1.] {
            let mut p = Progress::new("Preparing");
            p.set(clock, n);
            self.add(Spoken(p), Style::default().least(200., 10.));
        }
    }
    // W1c appends list, menu, pop-out and scrolling pages here.
    fn pages(theme: &Theme, clock: &Clock) -> Vec<Page> {
        let mut pages = vec![Self::new(), Self::new(), Self::new(), Self::new()];
        pages[0].buttons(theme);
        pages[1].choices(clock);
        pages[2].fields();
        pages[3].indicators(clock);
        pages
    }
    fn send(&mut self, clock: &Clock, flow: Flow, event: impl Fn(Rect) -> Event) {
        for &(id, send) in &self.entries {
            let rect = self.tree.rect(id);
            send(&mut self.tree, id, clock, flow, event(rect));
        }
    }
    fn inspect(&mut self, c: &Context<'_>, m: Measuring<'_>) {
        let mut checks = Checks::new(m.scale, c.flow);
        checks.lines = audit::audit("gallery", &self.tree, c.skin, m, c.flow);
        let (nodes, _) = access::read(&self.tree, c.clock, "Gallery", None);
        for n in &nodes {
            assert!(
                !n.said.name.is_empty() && n.at.w > 0 && n.at.h > 0,
                "{:?}",
                n.said
            );
            if n.said.can_act() {
                assert_ne!(n.said.role, access::Role::Text);
            }
            if n.said.role == access::Role::Edit && n.said.name == "Password" {
                assert_eq!(n.said.value, access::Value::Secret);
            }
        }
        let declared: Vec<_> = nodes
            .iter()
            .filter(|n| n.said.focus == Focus::Can && n.said.ready == Ready::Yes)
            .map(|n| NodeId::of(n.key))
            .collect();
        drop(nodes);
        let stops: Vec<_> = self
            .entries
            .iter()
            .filter_map(|&(id, send)| {
                send(&mut self.tree, id, c.clock, c.flow, Event::TabStop).then_some(id)
            })
            .collect();
        assert_eq!(stops, declared);
        for back in [false, true] {
            let mut visited = vec![];
            let mut focus = None;
            for _ in 0..=stops.len() {
                focus = car_ui::dialog::tab(&stops, focus, back);
                let Some(id) = focus else { break };
                let send = self.entries.iter().find(|(node, _)| *node == id).unwrap().1;
                send(
                    &mut self.tree,
                    id,
                    c.clock,
                    c.flow,
                    Event::Input(Input::Focus(By::Keyboard)),
                );
                let (nodes, focus) = access::read(&self.tree, c.clock, "Gallery", Some(id));
                let target = nodes.iter().find(|n| Some(n.key) == focus).unwrap();
                visited.push(NodeId::of(target.key));
                send(
                    &mut self.tree,
                    id,
                    c.clock,
                    c.flow,
                    Event::Input(Input::Blur),
                );
            }
            checks.walk(&self.tree, &visited, back);
        }
        assert!(
            checks.lines.is_empty(),
            "{:?} {} {:?}",
            c.flow,
            m.scale,
            checks.lines
        );
    }
}
struct Context<'a> {
    drawing: &'a Drawing,
    skin: &'a Skin,
    clock: &'a Clock,
    setter: &'a Typesetter,
    flow: Flow,
}
impl Context<'_> {
    fn draw(&self, tree: &mut Tree, m: Measuring<'_>, bitmap: &mut Bitmap) {
        let whole = tree.rect(tree.root());
        tree.settle(self.clock);
        bitmap
            .draw(|painter| {
                let ground = self.skin.colour(Token::Canvas);
                painter.clear(ground);
                let with = Paint {
                    painter,
                    skin: self.skin,
                    setter: self.setter,
                    clock: self.clock,
                    flow: self.flow,
                    text: m.text,
                    ground,
                };
                tree.paint(&with, whole);
            })
            .unwrap();
        assert!(m.measure.take_failed().is_none());
    }
    fn run(&self, scale: f32) {
        let m = Measuring {
            measure: self.setter,
            text: TextSize::default(),
            scale,
        };
        let clock = self.clock;
        let flow = self.flow;
        for mut page in Page::pages(self.skin.theme(), clock) {
            let width = (360. * scale) as i32;
            let height = page.tree.tall(width, m);
            page.tree.arrange(
                Room {
                    width,
                    height,
                    scale,
                    flow,
                },
                m,
            );
            let mut bitmap = {
                Bitmap::new(
                    self.drawing,
                    width as u32,
                    height as u32,
                    scale,
                    Ground::Opaque,
                )
                .unwrap()
            };
            for state in 0..8 {
                match state {
                    0 => {}
                    1 => page.send(clock, flow, |r| Event::Input(Input::Move(r.centre()))),
                    2 => page.send(clock, flow, |r| Event::Input(Input::Down(r.centre()))),
                    3 => page.send(clock, flow, |r| Event::Input(Input::Up(r.centre()))),
                    4 => {
                        page.send(clock, flow, |_| Event::Input(Input::Leave));
                        page.send(clock, flow, |_| Event::Input(Input::Focus(By::Keyboard)));
                    }
                    5 => page.send(clock, flow, |_| Event::Ability(Ability::Busy)),
                    6 => page.send(clock, flow, |_| Event::Ability(Ability::Off)),
                    _ => page.send(clock, flow, |_| Event::Ability(Ability::Ready)),
                }
                clock.tick(
                    clock.now()
                        + if state == 5 {
                            controls::touch::BUSY_HOLD / 2
                        } else {
                            TRANSITION
                        },
                );
                self.draw(&mut page.tree, m, &mut bitmap);
                page.inspect(self, m);
            }
        }
        let prompt = Prompt {
            title: "Example",
            body: "Continue?",
            close: "Close",
            answer: Answer::Question {
                accept: "Continue",
                cancel: "Cancel",
                weight: Weight::Danger,
                start_on_cancel: false,
            },
        };
        let mut dialog = Dialog::build(prompt, self.setter, m, flow, self.skin).unwrap();
        let mut checks = Checks::new(scale, flow);
        checks.lines = audit::audit("dialog", &dialog.tree, self.skin, m, flow);
        checks.dialog(&dialog, self.setter, m.text);
        assert!(checks.lines.is_empty(), "{:?}", checks.lines);
        {
            let mut bitmap = Bitmap::new(
                self.drawing,
                dialog.room.width as u32,
                dialog.room.height as u32,
                scale,
                Ground::Opaque,
            )
            .unwrap();
            self.draw(&mut dialog.tree, m, &mut bitmap);
        }
    }
}

// WindowAudit.cs 436-531, 697-756, 784-824. Build a small real page on
// every visit, measuring both directions and the adjacent opening heights.
fn example(drawing: &Drawing) {
    use audit::{Match, Phase, Sample};
    let skin = Skin::new(drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let lines = audit::drive(&["Start", "Pause"], |state, flow, phase| {
        let rtl = flow == Flow::RightToLeft;
        let setter = Typesetter::new(
            drawing,
            "en",
            if rtl {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        let m = Measuring {
            measure: &setter,
            text: TextSize::default(),
            scale: 1.,
        };
        let mut p = Page::new();
        p.control(Button::new(*state, Weight::Primary));
        let width = if phase == Phase::Resize { 450 } else { 360 };
        let extent = p.tree.tall(width, m);
        let height = if let Phase::AtHeight(h) = phase {
            h
        } else {
            extent + 20
        };
        p.tree.arrange(
            Room {
                width,
                height,
                scale: 1.,
                flow,
            },
            m,
        );
        let at = p.tree.pixels(p.entries[0].0);
        Sample {
            width,
            height,
            extent,
            needed: extent,
            slots: vec![("action".into(), at, Match::Rigid)],
            lines: audit::audit("example", &p.tree, &skin, m, flow),
        }
    });
    assert!(lines.is_empty(), "{lines:?}");
}
fn gallery() {
    times();
    let drawing = Drawing::new().unwrap();
    example(&drawing);
    let mut runs = 0;
    for design in Design::ALL {
        for a in [Appearance::Light, Appearance::Dark, contrast()] {
            let skin = Skin::new(&drawing, Theme::new(a, design, None));
            for lang in ["en", "ar", "he", "fa"] {
                let flow = Flow::of(lang);
                let reading = if flow == Flow::RightToLeft {
                    Reading::RightToLeft
                } else {
                    Reading::LeftToRight
                };
                let setter = Typesetter::new(&drawing, lang, reading);
                let clock = Clock::new(if skin.theme().is_contrast() {
                    Motion::Nothing
                } else {
                    Motion::All
                });
                let c = Context {
                    drawing: &drawing,
                    skin: &skin,
                    clock: &clock,
                    setter: &setter,
                    flow,
                };
                for scale in [1., 1.25, 1.5, 2., 2.5] {
                    c.run(scale);
                    runs += 1;
                }
            }
        }
    }
    println!("{runs} gallery layouts passed");
}
fn main() {
    if std::env::args_os().len() != 1 {
        std::process::exit(2);
    }
    gallery();
}
#[test]
fn all_rooms() {
    gallery();
}
