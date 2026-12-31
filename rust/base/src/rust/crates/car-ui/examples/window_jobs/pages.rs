//! Two pages for the jobs to draw until the windows' own are here: a small one with one of everything that can go wrong,
//! and an Overview, with today's words and the replies the C# window's Overview reads. Neither is a page of the
//! product: the seat that makes one puts it in this one's place, behind the same job.

use std::time::Duration;

use car_platform::ui::text::Align;
use car_platform::ui::{Colour, Rect, to_pixels};
use car_ui::access::{self, Chosen, Focus, Press, Said};
use car_ui::clock::{Clock, Glide, PRESS, TRANSITION};
use car_ui::layout::{Edges, Kind, Measuring, Place, Style, Widths};
use car_ui::paint::{Body, Skin};
use car_ui::render_job::host::{Laid, Surface};
use car_ui::render_job::window::{Frame, Look, Stage, Window};
use car_ui::render_job::{Answers, Json};
use car_ui::theme::{Corner, Recipe, Role, Token};
use car_ui::tree::{Change, Label, NodeId, Paint, Tree, Widget};

/// What everything stands on.
struct Canvas;

impl Widget for Canvas {
    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Window, "Codex Auto Resume")
    }

    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Canvas))
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.painter.fill(rect, with.skin.colour(Token::Canvas));
    }
}

struct Card;

impl Widget for Card {
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Card))
    }

    fn overhang(&self) -> f32 {
        28.0
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.skin.card(with.painter, rect);
    }
}

/// Something to press, which warms under the pointer.
struct Button {
    label: Label,
    kind: access::Role,
    chosen: Option<Chosen>,
    warm: Glide<f32>,
    down: Glide<f32>,
}

impl Button {
    fn new(text: &str, kind: access::Role, chosen: Option<Chosen>) -> Button {
        Button {
            label: Label::new(text, Role::Button, Token::Ink).align(Align::Centre),
            kind,
            chosen,
            warm: Glide::at(0.0),
            down: Glide::at(0.0),
        }
    }

    fn face(&mut self, over: bool, held: bool, clock: &Clock) {
        self.warm
            .go(clock, if over { 1.0 } else { 0.0 }, TRANSITION);
        self.down.go(clock, if held { 1.0 } else { 0.0 }, PRESS);
    }
}

impl Widget for Button {
    fn name(&self) -> &str {
        self.label.name()
    }

    fn said(&self) -> Said<'_> {
        Said {
            press: Some(Press),
            chosen: self.chosen,
            focus: Focus::Can,
            ..Said::new(self.kind, self.name())
        }
    }

    fn ink(&self, skin: &Skin) -> Option<Colour> {
        self.label.ink(skin)
    }

    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Raised))
    }

    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let widths = self.label.widths(with);
        Widths {
            least: widths.least + 32.0,
            ideal: widths.ideal + 32.0,
        }
    }

    fn height(&self, with: &Measuring<'_>, width: f32) -> f32 {
        (self.label.height(with, width - 32.0) + 12.0).max(34.0)
    }

    fn overhang(&self) -> f32 {
        12.0
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let skin = with.skin;
        let towards = |from, to, amount: f32| car_ui::theme::mix(from, to, f64::from(amount));
        let warm = towards(
            skin.colour(Token::Raised),
            skin.colour(Token::AccentSoft),
            self.warm.value(with.clock),
        );
        let fill = towards(warm, skin.colour(Token::Inset), self.down.value(with.clock));
        let body = Body {
            corner: Corner::Control,
            fill,
            edge: skin.colour(Token::Line),
            depth: Some(Recipe::Control),
        };
        skin.body(with.painter, rect, body);
        let measuring = Measuring {
            measure: with.setter,
            text: with.text,
            scale: with.painter.scale(),
        };
        let inner = Rect::new(rect.x + 16.0, rect.y, rect.w - 32.0, rect.h);
        let tall = self.label.height(&measuring, inner.w);
        let line = Rect::new(inner.x, inner.y + (inner.h - tall) / 2.0, inner.w, tall);
        self.label.paint(with, line);
    }
}

/// The status light.
struct Light(String);

impl Widget for Light {
    fn name(&self) -> &str {
        &self.0
    }

    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Image, &self.0)
    }

    fn widths(&self, _with: &Measuring<'_>) -> Widths {
        Widths {
            least: 24.0,
            ideal: 24.0,
        }
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        24.0
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let theme = with.skin.theme();
        let colour = theme.colour(Token::Active);
        if let Some(glow) = with.clock.glow("monitoring", theme.design()) {
            let ring = colour.at(glow.opacity);
            with.painter.fill_circle(rect.centre(), 9.0, ring);
        }
        with.painter.fill_circle(rect.centre(), 5.0, colour);
    }
}

fn column(gap: f32) -> Style {
    Style::of(Kind::Column {
        gap,
        place: Place::Fill,
    })
}

fn row(gap: f32) -> Style {
    Style::of(Kind::Row {
        gap,
        place: Place::Centre,
    })
}

/// A page being built. What is added to a holder that is there is there.
struct Build {
    tree: Tree,
    named: Vec<(String, NodeId)>,
}

impl Build {
    fn new(style: Style) -> Build {
        Build {
            tree: Tree::new(style, Some(Box::new(Canvas))),
            named: Vec::new(),
        }
    }

    fn add(&mut self, to: NodeId, style: Style, widget: Option<Box<dyn Widget>>) -> NodeId {
        self.tree.add(to, style, widget).unwrap_or(to)
    }

    fn words(&mut self, to: NodeId, text: &str, role: Role, token: Token) -> NodeId {
        let label = Box::new(Label::new(text, role, token));
        self.add(to, Style::default(), Some(label))
    }

    fn button(&mut self, to: NodeId, name: &str, button: Button) {
        let id = self.add(to, Style::default(), Some(Box::new(button)));
        self.named.push((name.to_owned(), id));
    }

    fn card(&mut self, to: NodeId, title: &str) -> NodeId {
        let style = column(8.0).pad(Edges::of(16.0, 18.0));
        let card = self.add(to, style, Some(Box::new(Card)));
        self.words(card, title, Role::Heading, Token::Ink);
        card
    }

    /// A name and what it is now, at the two ends of a line.
    fn fact(&mut self, card: NodeId, name: &str, value: &str) {
        let line = self.add(card, row(12.0), None);
        let label = Label::new(name, Role::Body, Token::Secondary);
        self.add(line, Style::default().grow(1), Some(Box::new(label)));
        self.words(line, value, Role::Name, Token::Ink);
    }
}

/// The words of the window's language, by the names the bridge gives them.
struct Words(Json);

impl Words {
    fn say(&self, key: &str) -> String {
        self.0["strings"][key].as_str().unwrap_or(key).to_owned()
    }
}

/// The pages of the `strings` reply's `nav.` words, the current one first in line.
const PAGES: [&str; 3] = ["overview", "pending", "history"];

/// Overview and the small page, `test`.
#[derive(Default)]
pub struct Pages {
    page: String,
    faced: Option<String>,
    paged: Option<NodeId>,
}

impl Pages {
    fn build(&mut self, page: &str, look: &Look, answers: &Answers) -> Result<Stage, String> {
        let words = Words(answers.ask("strings", None));
        if !["overview", "test"].contains(&page) {
            return Err(format!("no page called {page} is in this window"));
        }
        let mut build = Build::new(column(14.0).pad(Edges::of(16.0, 20.0)));
        self.paged = Some(match page {
            "overview" => overview(&mut build, &words, &answers.ask("dashboard", None)),
            _ => test(&mut build, &words),
        });
        page.clone_into(&mut self.page);
        self.faced = None;
        let pixels = |length| to_pixels(length, look.scale).max(1) as u32;
        Ok(Stage {
            tree: build.tree,
            size: (pixels(1000.0), pixels(420.0)),
            named: build.named,
            boxes: vec![],
            veil: None,
        })
    }
}

fn overview(build: &mut Build, words: &Words, now: &Json) -> NodeId {
    let root = build.tree.root();
    let head = build.add(root, row(10.0), None);
    let watching = words.say("status.watching");
    build.add(
        head,
        Style::default(),
        Some(Box::new(Light(watching.clone()))),
    );
    let lines = build.add(head, column(2.0).grow(1), None);
    build.words(lines, &watching, Role::Display, Token::Ink);
    build.words(
        lines,
        &words.say("status.aside"),
        Role::Help,
        Token::Secondary,
    );
    let tabs = build.add(root, row(8.0), None);
    for page in PAGES {
        let chosen = if page == "overview" {
            Chosen::Yes
        } else {
            Chosen::No
        };
        let text = words.say(&format!("nav.{page}"));
        let tab = Button::new(&text, access::Role::Tab, Some(chosen));
        build.button(tabs, &format!("nav.{page}"), tab);
    }
    let paged = build.add(root, Style::of(Kind::Page).grow(1), None);
    let cards = build.add(paged, column(14.0).pad(Edges::all(10.0)), None);
    let status = &now["status"];
    let paused = status["enabled"] == false;
    let card = build.card(cards, &words.say("overview.now"));
    let recovery = if paused {
        "overview.off"
    } else {
        "overview.on"
    };
    build.fact(card, &words.say("overview.recovery"), &words.say(recovery));
    let running = match status["watcher_running"].as_bool() {
        Some(true) => "diag.running",
        Some(false) => "diag.stopped",
        None => "diag.unknown",
    };
    build.fact(card, &words.say("diag.watcher"), &words.say(running));
    let line = build.add(card, row(8.0), None);
    let action = if paused {
        "action.resume"
    } else {
        "action.pause"
    };
    for name in [action, "action.rescan"] {
        let button = Button::new(&words.say(name), access::Role::Button, None);
        build.button(line, name, button);
    }
    let card = build.card(cards, &words.say("overview.waiting"));
    let waiting = now["pending"].as_array().map_or(0, Vec::len);
    let text = if waiting == 0 {
        words.say("overview.none_waiting")
    } else {
        words
            .say("overview.waiting_count")
            .replace("{n}", &waiting.to_string())
    };
    build.words(card, &text, Role::Body, Token::Ink);
    let card = build.card(cards, &words.say("overview.week"));
    let week = &now["week"];
    for (name, count) in [
        ("overview.detected", &week["interruptions_detected"]),
        ("overview.sent", &week["continuations_submitted"]),
        ("overview.recovered", &week["outcomes"]["recovered"]),
    ] {
        let count = count.as_u64().unwrap_or(0).to_string();
        build.fact(card, &words.say(name), &count);
    }
    paged
}

fn test(build: &mut Build, words: &Words) -> NodeId {
    let root = build.tree.root();
    let paged = build.add(root, Style::of(Kind::Page).grow(1), None);
    let cards = build.add(paged, column(10.0).pad(Edges::all(10.0)), None);
    for name in ["status.watching", "overview.none_waiting", "status.aside"] {
        let card = build.card(cards, &words.say(name));
        build.words(card, &words.say("status.aside"), Role::Body, Token::Ink);
        let button = Button::new(&words.say("action.rescan"), access::Role::Button, None);
        build.button(card, &format!("button.{name}"), button);
    }
    paged
}

/// Gives the button called `over` or `held` its face, and takes it from the one that had it.
fn face(
    tree: &mut Tree,
    named: &[(String, NodeId)],
    before: Option<&str>,
    over: Option<&str>,
    held: Option<&str>,
    clock: &Clock,
) -> Result<(), String> {
    let of = |name: &str| named.iter().find(|(each, _)| each == name);
    let mut give = |name: &str, over, held| match of(name) {
        None => Err(format!("no control is called {name}")),
        Some((_, id)) => {
            tree.change::<Button>(*id, |button| {
                button.face(over, held, clock);
                Some(Change::Look)
            });
            Ok(())
        }
    };
    let now = held.or(over);
    if let Some(before) = before.filter(|before| Some(*before) != now) {
        give(before, false, false)?;
    }
    now.map_or(Ok(()), |now| give(now, true, held.is_some()))
}

impl Window for Pages {
    fn open(&mut self, look: &Look, answers: &Answers) -> Result<Stage, String> {
        self.build("overview", look, answers)
    }

    fn put(
        &mut self,
        stage: &mut Stage,
        look: &Look,
        frame: Frame<'_>,
        clock: &Clock,
        answers: &Answers,
        notes: &mut Vec<String>,
    ) -> Result<bool, String> {
        let page = frame.text("page").unwrap_or("overview");
        if page != self.page {
            *stage = self.build(page, look, answers)?;
            return Ok(true);
        }
        if let Some(id) = self.paged {
            let scroll = frame.map("scroll");
            let notches = scroll["notches"].as_u64().unwrap_or(0) as u32;
            let into = scroll["glide_ms"].as_u64().map(Duration::from_millis);
            stage.tree.scroll(id, |page| page.notched(notches, into));
        }
        let (over, held) = (frame.text("hover"), frame.text("pressed"));
        let before = self.faced.take();
        let given = face(
            &mut stage.tree,
            &stage.named,
            before.as_deref(),
            over,
            held,
            clock,
        );
        match given {
            Ok(()) => self.faced = held.or(over).map(str::to_owned),
            Err(note) => notes.push(note),
        }
        Ok(false)
    }
}

/// A card as a surface of the notification area would be: `{"title", "lines", "action"}`.
#[derive(Default)]
pub struct Small {
    faced: Option<String>,
}

impl Surface for Small {
    fn build(&mut self, vm: &Json, _look: &Look) -> Result<Laid, String> {
        let title = vm["title"].as_str().ok_or("the view has no title")?;
        let mut build = Build::new(column(8.0).pad(Edges::of(14.0, 16.0)));
        let root = build.tree.root();
        let head = build.add(root, row(10.0), None);
        build.add(
            head,
            Style::default(),
            Some(Box::new(Light(title.to_owned()))),
        );
        let title = Label::new(title, Role::Title, Token::Ink).surface();
        build.add(head, Style::default(), Some(Box::new(title)));
        for line in vm["lines"].as_array().into_iter().flatten() {
            let line = line.as_str().unwrap_or_default();
            let line = Label::new(line, Role::Body, Token::Ink).surface();
            build.add(root, Style::default(), Some(Box::new(line)));
        }
        if let Some(action) = vm["action"].as_str() {
            let mut button = Button::new(action, access::Role::Button, None);
            button.label = button.label.surface();
            build.button(root, "action", button);
        }
        Ok(Laid {
            tree: build.tree,
            named: build.named,
        })
    }

    fn width(&self) -> f32 {
        320.0
    }

    fn face(
        &mut self,
        laid: &mut Laid,
        hover: Option<&str>,
        pressed: Option<&str>,
        clock: &Clock,
    ) -> Result<(), String> {
        let before = self.faced.take();
        let Laid { tree, named } = laid;
        face(tree, named, before.as_deref(), hover, pressed, clock)?;
        self.faced = pressed.or(hover).map(str::to_owned);
        Ok(())
    }
}
