//! What tests/test_gui_v065_rows.py held of the C# window's soft list, held on car-ui's own (ledger LED4, the
//! gui_v065_rows rows): the chosen row's fill, the keyboard mark, the switch's place and the headings'.

use car_platform::ui::{
    Colour, Drawing, Rect,
    painter::{Bitmap, Ground},
    text::{Reading, Typesetter},
};
use car_ui::{
    clock::{Clock, Motion},
    controls::{By, Control, Input, Where},
    layout::{Flow, Measuring},
    list::{Column, List, Row, fit},
    paint::Skin,
    theme::{Appearance, Design, Role, SystemColours, TextSize, Theme, Token},
    tree::{Paint, Widget},
};

use super::w1c::px_at;

const TITLES: [&str; 6] = [
    "Conversation",
    "State",
    "Reason",
    "Next try",
    "Tries",
    "Auto-resume",
];
const HEADER: f32 = 28.;
const HEIGHT: f32 = 140.;

struct Drawn {
    pixels: Vec<u8>,
    width: usize,
    scale: f32,
    /// The columns' left edges and widths, in device pixels, from the list's left.
    columns: Vec<(usize, usize)>,
}
impl Drawn {
    fn px(&self, dip: f32) -> usize {
        (dip * self.scale).round_ties_even() as usize
    }
    fn at(&self, x: usize, y: usize) -> Colour {
        px_at(&self.pixels, self.width, x, y)
    }
    /// Device rows of row `i`, without its hairline, and the hairline itself.
    fn row(&self, i: usize) -> (std::ops::Range<usize>, usize) {
        let step = self.px(34.) + 1;
        let top = self.px(HEADER) + i * step;
        let hair = self.scale.floor().max(1.) as usize;
        (top..top + step - hair, top + step - 1)
    }
}

fn themes() -> [(&'static str, Theme); 3] {
    let contrast = Appearance::Contrast(SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    });
    [
        ("light", Appearance::Light),
        ("dark", Appearance::Dark),
        ("contrast", contrast),
    ]
    .map(|(name, a)| (name, Theme::new(a, Design::Soft, None)))
}

/// Pending's list with its six columns, two rows with a switch each and nothing written in the cells.
fn draw(theme: &Theme, scale: f32, flow: Flow, width: f32, keyboard: bool) -> Drawn {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(
        &drawing,
        "en",
        if flow == Flow::RightToLeft {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        },
    );
    setter.set_scale(scale);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale,
    };
    let columns: Vec<Column> = TITLES
        .iter()
        .enumerate()
        .map(|(i, title)| {
            let text = m
                .measure
                .extent(
                    title,
                    &car_platform::ui::text::Setting::line(Role::Body.style(m.text)),
                )
                .width;
            let mut c = Column::new(*title, 1, text + 14., text + 14.);
            c.switch = i == 5;
            c
        })
        .collect();
    let clock = Clock::new(Motion::Nothing);
    let area = Rect::new(0., 0., width, HEIGHT);
    let at = Where {
        rect: area,
        flow,
        clock: &clock,
        scale,
    };
    let mut x = 0;
    let places = fit(&columns, (width * scale).round_ties_even() as i32, scale)
        .into_iter()
        .map(|w| {
            let place = (x, w as usize);
            x += w as usize;
            place
        })
        .collect();
    let mut list = List::new("Pending", columns, HEADER, 18.);
    list.replace(
        at,
        ["1", "2"]
            .map(|key| {
                let mut row = Row::new(key, vec![String::new(); 6]);
                row.switch = Some(false);
                row
            })
            .into(),
    );
    assert_eq!(list.selected().unwrap().key, "1");
    if keyboard {
        list.handle(at, Input::Focus(By::Keyboard));
    }
    let skin = Skin::new(&drawing, theme.clone());
    let wide = (width * scale).round_ties_even() as u32;
    let mut bmp = Bitmap::new(
        &drawing,
        wide,
        (HEIGHT * scale).round_ties_even() as u32,
        scale,
        Ground::Opaque,
    )
    .unwrap();
    bmp.draw(|painter| {
        painter.clear(skin.colour(Token::Card));
        list.paint(
            &Paint {
                painter,
                skin: &skin,
                setter: &setter,
                clock: &clock,
                flow,
                text: TextSize::default(),
                ground: skin.colour(Token::Card),
            },
            area,
        );
    })
    .unwrap();
    Drawn {
        pixels: bmp.pixels().unwrap(),
        width: wide as usize,
        scale,
        columns: places,
    }
}

#[test]
fn the_chosen_row_is_filled_softly_and_nothing_else_changes() {
    for (name, theme) in themes() {
        for scale in [1., 1.5] {
            let d = draw(&theme, scale, Flow::LeftToRight, 620., false);
            let colour = |token| theme.colour(token);
            let fill = colour(if theme.is_contrast() {
                Token::AccentSoft
            } else {
                Token::Inset
            });
            assert_ne!(fill, colour(Token::Card), "{name}");
            let (rows, hair) = d.row(0);
            // The first column has no switch: the fill is flat to the hairline, with nothing darker under its top.
            for y in rows {
                for x in 0..d.columns[1].0 {
                    assert_eq!(d.at(x, y), fill, "{name} {scale} at {x},{y}");
                }
            }
            assert_eq!(d.at(2, hair), colour(Token::Line), "{name} {scale}");
            assert_eq!(
                d.at(2, d.px(HEADER) - 1),
                colour(Token::Line),
                "{name} {scale}: the headings' hairline"
            );
            let (rows, _) = d.row(1);
            for y in rows {
                for x in 0..d.columns[1].0 {
                    assert_eq!(d.at(x, y), colour(Token::Card), "{name} {scale} at {x},{y}");
                }
            }
        }
    }
}

#[test]
fn the_keyboard_mark_is_at_the_chosen_rows_start_only_with_the_keyboard() {
    for (name, theme) in themes() {
        for scale in [1., 1.5, 2.] {
            for flow in [Flow::LeftToRight, Flow::RightToLeft] {
                let fill = theme.colour(if theme.is_contrast() {
                    Token::AccentSoft
                } else {
                    Token::Inset
                });
                let ink = theme.colour(if theme.is_contrast() {
                    Token::OnAccent
                } else {
                    Token::Focus
                });
                let [without, with] =
                    [false, true].map(|keyboard| draw(&theme, scale, flow, 620., keyboard));
                let rows = with.row(0).0;
                let y = (rows.start + rows.end) / 2;
                // Counted from the row's start: the left, or the right in a mirrored window.
                let from_start = |d: &Drawn, x: usize| {
                    d.at(
                        if flow == Flow::RightToLeft {
                            d.width - 1 - x
                        } else {
                            x
                        },
                        y,
                    )
                };
                let two = with.px(2.);
                assert!(
                    [two - 1, two].iter().any(|&x| from_start(&with, x) == ink),
                    "{name} {scale} {flow:?}: no mark 2 px in"
                );
                for x in with.px(4.)..with.px(10.) {
                    assert_eq!(from_start(&with, x), fill, "{name} {scale} {flow:?} at {x}");
                }
                for x in 0..without.px(10.) {
                    assert_eq!(
                        from_start(&without, x),
                        fill,
                        "{name} {scale} {flow:?}: a mark without the keyboard at {x}"
                    );
                }
            }
        }
    }
}

#[test]
fn the_switch_stands_where_its_column_puts_it() {
    for (name, theme) in themes() {
        for scale in [1., 1.5] {
            for width in [620., 900.] {
                let d = draw(&theme, scale, Flow::LeftToRight, width, false);
                let (x0, wide) = d.columns[5];
                let rows = d.row(1).0;
                let y = (rows.start + rows.end) / 2;
                let drawn: Vec<_> = (0..wide)
                    .filter(|&x| d.at(x0 + x, y) != theme.colour(Token::Card))
                    .collect();
                let (first, last) = (drawn[0], *drawn.last().unwrap() + 1);
                // The cell's 10 px and 2 more from the column's left edge, the switch 40 wide.
                assert!(
                    first.abs_diff(d.px(12.)) <= 1,
                    "{name} {scale} {width}: {first}"
                );
                assert!(
                    last.abs_diff(d.px(52.)) <= 1,
                    "{name} {scale} {width}: {last}"
                );
                assert!(
                    wide - last > d.px(4.),
                    "{name} {scale} {width}: not pinned to the column's end"
                );
            }
        }
    }
}

#[test]
fn every_heading_starts_where_its_cells_do() {
    for (name, theme) in themes() {
        for scale in [1., 1.5] {
            let ink = |d: &Drawn, column: usize| {
                let (x0, wide) = d.columns[column];
                let hair = d.px(HEADER) - 2;
                (0..wide)
                    .find(|&x| (0..hair).any(|y| d.at(x0 + x, y) != theme.colour(Token::Card)))
                    .unwrap_or_else(|| panic!("no heading over column {column}"))
            };
            let [opening, wider] =
                [620., 900.].map(|w| draw(&theme, scale, Flow::LeftToRight, w, false));
            for column in 0..TITLES.len() {
                let grown = wider.columns[column].1 - opening.columns[column].1;
                assert!(grown >= opening.px(20.), "{column}: {grown}");
                let (at, stays) = (ink(&opening, column), ink(&wider, column));
                // The cells' 10 px, then the first letter's own side bearing.
                assert!(
                    at >= opening.px(10.) && at <= opening.px(16.),
                    "{name} {scale} column {column}: {at}"
                );
                assert!(
                    at.abs_diff(stays) <= 1,
                    "{name} {scale} column {column}: {at} then {stays}, {grown} px wider"
                );
            }
        }
    }
}
