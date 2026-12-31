//! A page with one of everything this crate draws, for the tests that look at it whole. The widgets here are the
//! tests' own: the product's controls come after this crate's base.

#![allow(dead_code)] // each test file is a program of its own and uses its part of this

use std::time::Duration;

use car_platform::ui::painter::{Bitmap, Ground};
use car_platform::ui::text::{Align, Reading, Typesetter};
use car_platform::ui::{Colour, Drawing, Rect};
use car_ui::access::{self, Focus, Press, Said};
use car_ui::clock::Clock;
use car_ui::layout::{Edges, Flow, Kind, Measuring, Place, Style, Widths};
use car_ui::paint::{Body, Skin};
use car_ui::theme::{Corner, Recipe, Role, SystemColours, TextSize, Theme, Token};
use car_ui::tree::{Label, NodeId, Paint, Room, Tree, Widget};

/// Colours no palette of the brand holds.
pub const SYSTEM: SystemColours = SystemColours {
    window: Colour::rgb(0, 0, 0),
    window_text: Colour::rgb(255, 255, 255),
    window_frame: Colour::rgb(255, 255, 0),
    control: Colour::rgb(0, 0, 32),
    grey_text: Colour::rgb(63, 242, 63),
    highlight: Colour::rgb(26, 235, 255),
    highlight_text: Colour::rgb(0, 0, 0),
};

/// The canvas everything stands on.
pub struct Page;

impl Widget for Page {
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Canvas))
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.painter.fill(rect, with.skin.colour(Token::Canvas));
    }
}

pub struct Card;

impl Widget for Card {
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Card))
    }

    fn overhang(&self) -> f32 {
        28.0
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.skin.card(with.painter, rect);
        let accent = with.skin.colour(Token::Accent);
        with.skin
            .accent_bar(with.painter, rect, Corner::Card, accent, with.flow);
    }
}

pub struct Button {
    pub label: Label,
    pub focused: bool,
}

impl Widget for Button {
    fn name(&self) -> &str {
        self.label.name()
    }

    fn said(&self) -> Said<'_> {
        Said {
            press: Some(Press),
            focus: Focus::Can,
            ..Said::new(access::Role::Button, self.name())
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
        skin.body(
            with.painter,
            rect,
            Body {
                corner: Corner::Control,
                fill: skin.colour(Token::Raised),
                edge: skin.colour(Token::Line),
                depth: Some(Recipe::Control),
            },
        );
        if self.focused {
            skin.ring(with.painter, rect, Corner::Control);
        }
        self.label.paint(with, rect.grown(-6.0));
    }
}

pub struct Well;

impl Widget for Well {
    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.skin.well(with.painter, rect, Corner::Control, false);
    }
}

/// A light that breathes.
pub struct Light;

impl Widget for Light {
    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Image, "Watching")
    }

    fn widths(&self, _with: &Measuring<'_>) -> Widths {
        Widths {
            least: 16.0,
            ideal: 16.0,
        }
    }

    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        16.0
    }

    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let theme = with.skin.theme();
        let colour = theme.colour(Token::Active);
        if let Some(glow) = with.clock.glow("monitoring", theme.design()) {
            with.painter
                .fill_circle(rect.centre(), 8.0, colour.at(glow.opacity));
        }
        with.painter.fill_circle(rect.centre(), 5.0, colour);
    }
}

/// `words` as a page: a list of pages at its start, cards that scroll beside it.
pub fn page(words: &[&str]) -> (Tree, NodeId) {
    let mut tree = Tree::new(
        Style::of(Kind::Row {
            gap: 14.0,
            place: Place::Fill,
        })
        .pad(Edges::of(14.0, 16.0)),
        Some(Box::new(Page)),
    );
    let root = tree.root();
    let column = |gap| {
        Style::of(Kind::Column {
            gap,
            place: Place::Fill,
        })
    };
    let label =
        |text: &str, role, token| Some(Box::new(Label::new(text, role, token)) as Box<dyn Widget>);
    let nav = tree.add(root, column(6.0).widest(180.0), None).unwrap();
    for text in words.iter().take(4) {
        tree.add(nav, Style::default(), label(text, Role::Nav, Token::Ink));
    }
    let scroll = tree.add(root, Style::of(Kind::Page).grow(1), None).unwrap();
    let cards = tree
        .add(scroll, column(14.0).pad(Edges::all(10.0)), None)
        .unwrap();
    for chunk in words.chunks(5) {
        let card = tree
            .add(
                cards,
                column(8.0).pad(Edges::of(16.0, 18.0)),
                Some(Box::new(Card)),
            )
            .unwrap();
        let head = tree
            .add(
                card,
                Style::of(Kind::Row {
                    gap: 10.0,
                    place: Place::Centre,
                }),
                None,
            )
            .unwrap();
        tree.add(head, Style::default(), Some(Box::new(Light)));
        tree.add(
            head,
            Style::default().grow(1),
            label(chunk[0], Role::Heading, Token::Ink),
        );
        let well = tree
            .add(
                card,
                column(4.0).pad(Edges::of(9.0, 12.0)),
                Some(Box::new(Well)),
            )
            .unwrap();
        for text in &chunk[1..] {
            tree.add(
                well,
                Style::default(),
                label(text, Role::Help, Token::Secondary),
            );
        }
        let buttons = tree
            .add(
                card,
                Style::of(Kind::Wrap {
                    gap: 8.0,
                    line_gap: 8.0,
                }),
                None,
            )
            .unwrap();
        for (at, text) in chunk.iter().take(3).enumerate() {
            let label = Label::new(*text, Role::Button, Token::Ink).align(Align::Centre);
            tree.add(
                buttons,
                Style::default(),
                Some(Box::new(Button {
                    label,
                    focused: at == 1,
                })),
            );
        }
    }
    (tree, scroll)
}

pub struct View {
    pub language: &'static str,
    pub theme: Theme,
    pub text: TextSize,
    pub scale: f32,
    pub size: (u32, u32),
    pub scrolled: i32,
}

pub fn setter(drawing: &Drawing, language: &str) -> Typesetter {
    let reading = match Flow::of(language) {
        Flow::LeftToRight => Reading::LeftToRight,
        Flow::RightToLeft => Reading::RightToLeft,
    };
    Typesetter::new(drawing, language, reading)
}

/// The page, drawn from nothing: every factory, cache and layout is this call's own.
pub fn picture(view: &View, words: &[&str]) -> Vec<u8> {
    let drawing = Drawing::new().unwrap();
    let setter = setter(&drawing, view.language);
    let skin = Skin::new(&drawing, view.theme.clone());
    let clock = Clock::at_moment(Duration::from_millis(1234));
    let (mut tree, scroll) = page(words);
    let flow = Flow::of(view.language);
    let room = Room {
        width: view.size.0 as i32,
        height: view.size.1 as i32,
        scale: view.scale,
        flow,
    };
    tree.arrange(
        room,
        Measuring {
            measure: &setter,
            text: view.text,
            scale: view.scale,
        },
    );
    tree.scroll(scroll, |page| page.jump(view.scrolled));
    tree.settle(&clock);
    let mut bitmap = Bitmap::new(
        &drawing,
        view.size.0,
        view.size.1,
        view.scale,
        Ground::Opaque,
    )
    .unwrap();
    let whole = tree.rect(tree.root());
    bitmap
        .draw(|painter| {
            tree.paint(
                &Paint {
                    painter,
                    skin: &skin,
                    setter: &setter,
                    clock: &clock,
                    flow,
                    text: view.text,
                    ground: skin.colour(Token::Canvas),
                },
                whole,
            );
        })
        .unwrap();
    bitmap.pixels().unwrap()
}
