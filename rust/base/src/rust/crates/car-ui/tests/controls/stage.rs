//! Every control in every state it has, by the name the reference has for it, and one of them drawn on a card.

use std::cell::RefCell;
use std::time::Duration;

use car_brand::motion::ease;
use car_platform::ui::painter::{Bitmap, Ground, Painter};
use car_platform::ui::text::{Reading, Typesetter};
use car_platform::ui::{Drawing, Pixels, Point};
use car_ui::clock::{Clock, Motion, Pace, TRANSITION};
use car_ui::controls::button::{Button, Weight};
use car_ui::controls::check::Check;
use car_ui::controls::chip::Chip;
use car_ui::controls::choice::{Choice, Group};
use car_ui::controls::icon::{Glyph, Icon};
use car_ui::controls::link::Link;
use car_ui::controls::number::{Bounds, Number};
use car_ui::controls::pill::Pill;
use car_ui::controls::progress::{Meter, Progress};
use car_ui::controls::step::{Stage, Step};
use car_ui::controls::switch::Switch;
use car_ui::controls::tab::{Stand, Tab};
use car_ui::controls::{Ability, By, Control, Input, tell};
use car_ui::layout::{Edges, Flow, Kind, Measuring, Place, Style};
use car_ui::light::{Light, State};
use car_ui::paint::Skin;
use car_ui::theme::{Day, TextSize, Theme, Token};
use car_ui::tree::{NodeId, Paint, Room, Tree, Widget};

/// What is free round a control on its card, in DIPs: more than any shadow of it.
pub const MARGIN: f32 = 24.0;

#[derive(Clone)]
pub struct View {
    pub theme: Theme,
    pub scale: f32,
    pub text: TextSize,
    pub language: &'static str,
}

/// What a control has been through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Been {
    Rest,
    Hot,
    Down,
    Off,
    Busy,
    Ringed,
    /// Half way from off to on.
    Half,
}

/// One control, alone on its card.
pub struct Scene {
    pub tree: Tree,
    pub id: NodeId,
    pub clock: Clock,
    /// What it was laid out for last.
    pub room: Room,
}

const fn ms(ms: u64) -> Duration {
    Duration::from_millis(ms)
}

impl Scene {
    pub fn of(widget: impl Widget, wide: Option<f32>) -> Scene {
        Scene::on(Clock::new(Motion::All), widget, wide)
    }

    fn on(clock: Clock, widget: impl Widget, wide: Option<f32>) -> Scene {
        let page = Kind::Column {
            gap: 0.0,
            place: Place::Start,
        };
        let mut tree = Tree::new(Style::of(page).pad(Edges::all(MARGIN)), None);
        let style = wide.map_or(Style::default(), |wide| {
            Style::default().least(wide, 0.0).widest(wide)
        });
        let id = tree.add(tree.root(), style, Some(Box::new(widget)));
        let id = id.unwrap();
        Scene {
            tree,
            id,
            clock,
            room: Room {
                width: 0,
                height: 0,
                scale: 1.0,
                flow: Flow::LeftToRight,
            },
        }
    }

    /// Later: every glide is over.
    pub fn settle(&mut self) {
        self.clock.tick(self.clock.now() + ms(2000));
    }

    /// Lays it out and answers how large its surface is.
    pub fn arrange(&mut self, view: &View, setter: &Typesetter) -> (u32, u32) {
        let flow = Flow::of(view.language);
        let measuring = Measuring {
            measure: setter,
            text: view.text,
            scale: view.scale,
        };
        let mut room = Room {
            width: 2000,
            height: 1000,
            scale: view.scale,
            flow,
        };
        self.tree.arrange(room, measuring);
        let at = self.tree.pixels(self.id);
        let margin = (MARGIN * view.scale).round() as i32;
        room.width = at.w + 2 * margin;
        room.height = at.h + 2 * margin;
        self.tree.arrange(room, measuring);
        self.room = room;
        (room.width as u32, room.height as u32)
    }

    /// Tells it `input`, the pointer being `(x, y)` DIPs in from its own top left.
    pub fn tell<C: Control>(&mut self, flow: Flow, input: Input) -> Option<C::Event> {
        tell::<C>(&mut self.tree, self.id, &self.clock, flow, input).event
    }

    pub fn within(&self, x: f32, y: f32) -> Point {
        let rect = self.tree.rect(self.id);
        Point::new(rect.x + x, rect.y + y)
    }

    fn been<C: Control>(mut self, view: &View, setter: &Typesetter, been: Been) -> Scene {
        self.arrange(view, setter);
        let flow = Flow::of(view.language);
        let at = self.within(5.0, 5.0);
        match been {
            Been::Rest | Been::Half => {}
            Been::Hot => drop(self.tell::<C>(flow, Input::Move(at))),
            Been::Down => {
                self.tell::<C>(flow, Input::Move(at));
                self.tell::<C>(flow, Input::Down(at));
            }
            Been::Off | Been::Busy => {
                let to = if been == Been::Off {
                    Ability::Off
                } else {
                    Ability::Busy
                };
                let clock = &self.clock;
                self.tree
                    .change::<C>(self.id, |control| control.set_ability(clock, to));
            }
            Been::Ringed => drop(self.tell::<C>(flow, Input::Focus(By::Keyboard))),
        }
        self.settle();
        self
    }
}

/// Every case there is: its name, and what it is.
pub fn cases(view: &View, setter: &Typesetter) -> Vec<(String, Scene)> {
    const PRESSED: [(&str, Been); 6] = [
        ("rest", Been::Rest),
        ("hot", Been::Hot),
        ("down", Been::Down),
        ("off", Been::Off),
        ("busy", Been::Busy),
        ("ring", Been::Ringed),
    ];
    let mut all = Vec::new();
    let mut add = |name: String, scene| all.push((name, scene));
    for (words, short) in [("Save", "s"), ("Restore defaults", "l")] {
        for (weight, kind) in [
            (Weight::Plain, "plain"),
            (Weight::Primary, "primary"),
            (Weight::Danger, "danger"),
        ] {
            for (state, been) in PRESSED {
                let scene = Scene::of(Button::new(words, weight), None);
                let scene = scene.been::<Button>(view, setter, been);
                add(format!("button-{kind}-{short}-{state}"), scene);
            }
        }
    }
    let half = {
        let steps = (0..10_000).map(|step| f64::from(step) / 10_000.0);
        let half = steps.take_while(|at| ease(*at) < 0.5).last().unwrap();
        TRANSITION.mul_f64(half)
    };
    for on in [false, true] {
        let word = if on { "on" } else { "off" };
        for (state, been) in PRESSED.into_iter().chain([("half", Been::Half)]) {
            if on && been == Been::Half {
                continue;
            }
            let scene = Scene::of(Switch::new("Notify", on), None);
            let mut scene = scene.been::<Switch>(view, setter, been);
            if been == Been::Half {
                let clock = &scene.clock;
                scene
                    .tree
                    .change::<Switch>(scene.id, |switch| switch.set_on(clock, true));
                scene.clock.tick(scene.clock.now() + half);
            }
            add(format!("switch-{word}-{state}"), scene);
            let scene = Scene::of(Check::new("Notify", on), None);
            let mut scene = scene.been::<Check>(view, setter, been);
            if been == Been::Half {
                let clock = &scene.clock;
                scene
                    .tree
                    .change::<Check>(scene.id, |check| check.set_on(clock, true));
                scene.clock.tick(scene.clock.now() + half);
            }
            add(format!("check-{word}-{state}"), scene);
        }
    }
    for (state, been) in PRESSED {
        if been != Been::Off && been != Been::Busy {
            let scene = Scene::of(Link::new("Open settings"), None);
            add(
                format!("link-{state}"),
                scene.been::<Link>(view, setter, been),
            );
        }
        for (glyph, name) in [
            (Glyph::Minimise, "minimise"),
            (Glyph::Maximise, "maximise"),
            (Glyph::Restore, "restore"),
            (Glyph::Close, "close"),
        ] {
            if been != Been::Busy && been != Been::Ringed {
                let scene = Scene::of(Icon::new(name, glyph), None);
                add(
                    format!("icon-{name}-{state}"),
                    scene.been::<Icon>(view, setter, been),
                );
            }
        }
        for on in [false, true] {
            if !matches!(been, Been::Rest | Been::Hot | Been::Ringed) {
                continue;
            }
            let words = "Only asks Codex to retry, without saying why.";
            let mut scene = Scene::of(Choice::new("Minimal", words), Some(300.0));
            let chosen = on.then_some(0);
            Group::new(&mut scene.tree, &scene.clock, vec![scene.id], chosen);
            let word = if on { "on" } else { "off" };
            add(
                format!("choice-{word}-{state}"),
                scene.been::<Choice>(view, setter, been),
            );
        }
        let bounds = Bounds {
            least: 0,
            most: 100,
            step: 1,
        };
        let scene = Scene::of(Number::new("Minutes", 42, bounds), None);
        add(
            format!("number-{state}"),
            scene.been::<Number>(view, setter, been),
        );
    }
    for (half, down) in [("more", 0.3), ("less", 0.7)] {
        for held in [false, true] {
            let bounds = Bounds {
                least: 0,
                most: 100,
                step: 1,
            };
            let mut scene = Scene::of(Number::new("Minutes", 42, bounds), None);
            scene.arrange(view, setter);
            let flow = Flow::of(view.language);
            let rect = scene.tree.rect(scene.id);
            let across = if flow == Flow::RightToLeft {
                9.0
            } else {
                rect.w - 9.0
            };
            let at = scene.within(across, rect.h * down);
            scene.tell::<Number>(flow, Input::Move(at));
            if held {
                scene.tell::<Number>(flow, Input::Down(at));
            }
            scene.settle();
            let state = if held { "down" } else { "hot" };
            add(format!("number-{half}-{state}"), scene);
        }
    }
    for (stage, name) in [
        (Stage::Number, "Number"),
        (Stage::Done, "Done"),
        (Stage::Now, "Now"),
        (Stage::Todo, "Todo"),
    ] {
        add(
            format!("step-{name}"),
            Scene::of(Step::new("Install", "2", stage), None),
        );
    }
    for (value, name) in [(0.0, "0"), (0.01, "1"), (0.4, "40"), (1.0, "100")] {
        let clock = Clock::new(Motion::Nothing);
        let mut bar = Progress::new("Installing");
        bar.set(&clock, value);
        let mut scene = Scene::on(clock, bar, Some(200.0));
        let id = scene.id;
        let tall = Style::default().least(200.0, 10.0).widest(200.0);
        scene.tree.set_style(id, tall);
        add(format!("bar-{name}"), scene);
    }
    for used in [None, Some(0.0), Some(55.0), Some(95.0), Some(100.0)] {
        let name = used.map_or("none".to_owned(), |used: f64| format!("{used}"));
        add(
            format!("meter-{name}"),
            Scene::of(Meter::new("5 hours", used), None),
        );
    }
    for state in State::ALL {
        for at in [0, 550, 1100, 2200] {
            let mut scene = Scene::of(Light::new("Watching", state), Some(16.0));
            scene
                .tree
                .set_style(scene.id, Style::default().least(16.0, 16.0).widest(16.0));
            scene.clock.tick(ms(at));
            add(format!("light-{}-{at}", state.name()), scene);
        }
    }
    for at in [300, 900, 1200] {
        let clock = Clock::new(Motion::All);
        let mut light = Light::new("Watching", State::Monitoring);
        // The breath is at its top again when the picture is taken.
        clock.tick(ms(4400 - at));
        light.sweep(&clock);
        clock.tick(ms(4400));
        let mut scene = Scene::on(clock, light, Some(40.0));
        let id = scene.id;
        let square = Style::default().least(40.0, 40.0).widest(40.0);
        scene.tree.set_style(id, square);
        add(format!("sweep-{at}"), scene);
    }
    for (stand, kind) in [(Stand::Strip, "tab"), (Stand::Column, "section")] {
        for on in [false, true] {
            let word = if on { "on" } else { "off" };
            for (state, been) in PRESSED {
                if been == Been::Off || been == Been::Busy {
                    continue;
                }
                let mut scene = Scene::of(Tab::new("Overview", stand), None);
                let clock = &scene.clock;
                scene
                    .tree
                    .change::<Tab>(scene.id, |tab| tab.set_chosen(clock, on));
                add(
                    format!("{kind}-{word}-{state}"),
                    scene.been::<Tab>(view, setter, been),
                );
            }
        }
    }
    for (edition, name) in [(None, "pill"), (Some("Advanced"), "pill-advanced")] {
        add(
            name.to_owned(),
            Scene::of(Pill::new("v0.6.29", edition), None),
        );
    }
    {
        // On a special day, on its way up, its ring half there.
        let clock = Clock::new(Motion::All);
        let mut pill = Pill::new("v0.6.29", None);
        pill.follow(&clock, &view.theme, Some(Day::Christmas));
        clock.tick(ms(7000 * 88 / 100));
        add("pill-nudged".to_owned(), Scene::on(clock, pill, None));
    }
    for (words, tone, name) in [
        ("Verified", Token::Success, "chip"),
        ("Blocked", Token::Danger, "chipw"),
    ] {
        add(name.to_owned(), Scene::of(Chip::new(words, tone), None));
    }
    all
}

/// The factories, which outlive every picture.
pub struct Kit {
    pub drawing: Drawing,
    /// The one surface every picture of a scale is drawn on, as a window has one: making it is most of a picture's cost.
    sheet: RefCell<Option<Sheet>>,
}

struct Sheet {
    scale: f32,
    size: (u32, u32),
    bitmap: Bitmap,
}

impl Kit {
    pub fn new() -> Kit {
        Kit {
            drawing: Drawing::new().unwrap(),
            sheet: RefCell::new(None),
        }
    }

    /// Draws on a sheet of `size` or more, and answers its first `size` pixels.
    fn on_sheet(&self, size: (u32, u32), scale: f32, paint: impl FnOnce(&Painter<'_>)) -> Vec<u8> {
        let mut kept = self.sheet.borrow_mut();
        let before = kept.take().filter(|sheet| sheet.scale == scale);
        let had = before.as_ref().map_or((0, 0), |sheet| sheet.size);
        let size_now = (size.0.max(had.0), size.1.max(had.1));
        let sheet = before.filter(|_| size_now == had).unwrap_or_else(|| Sheet {
            scale,
            size: size_now,
            bitmap: Bitmap::new(&self.drawing, size_now.0, size_now.1, scale, Ground::Opaque)
                .unwrap(),
        });
        let sheet = kept.insert(sheet);
        sheet.bitmap.draw(paint).unwrap();
        let pixels = sheet.bitmap.pixels().unwrap();
        let rows = pixels.chunks_exact(sheet.size.0 as usize * 4);
        let rows = rows.map(|row| &row[..size.0 as usize * 4]);
        rows.take(size.1 as usize).collect::<Vec<_>>().concat()
    }

    pub fn skin(&self, view: &View) -> Skin {
        Skin::new(&self.drawing, view.theme.clone())
    }

    pub fn setter(&self, language: &str) -> Typesetter {
        let reading = match Flow::of(language) {
            Flow::LeftToRight => Reading::LeftToRight,
            Flow::RightToLeft => Reading::RightToLeft,
        };
        Typesetter::new(&self.drawing, language, reading)
    }
}

/// A scene drawn: its pixels, how wide they are, where the control is in them, and what it asked of the clock.
pub struct Picture {
    pub pixels: Vec<u8>,
    pub width: usize,
    pub control: Pixels,
    pub pace: Pace,
}

impl Picture {
    pub fn at(&self, x: i32, y: i32) -> [u8; 3] {
        let at = (y as usize * self.width + x as usize) * 4;
        [self.pixels[at + 2], self.pixels[at + 1], self.pixels[at]]
    }

    pub fn height(&self) -> usize {
        self.pixels.len() / 4 / self.width
    }
}

pub fn draw(
    kit: &Kit,
    view: &View,
    setter: &Typesetter,
    skin: &Skin,
    scene: &mut Scene,
) -> Picture {
    let (width, height) = scene.arrange(view, setter);
    let flow = Flow::of(view.language);
    let ground = skin.colour(Token::Card);
    let whole = scene.tree.rect(scene.tree.root());
    scene.clock.take_pace();
    let pixels = kit.on_sheet((width, height), view.scale, |painter| {
        painter.clear(ground);
        let paint = Paint {
            painter,
            skin,
            setter,
            clock: &scene.clock,
            flow,
            text: view.text,
            ground,
        };
        scene.tree.paint(&paint, whole);
    });
    Picture {
        pixels,
        width: width as usize,
        control: scene.tree.pixels(scene.id),
        pace: scene.clock.take_pace(),
    }
}
