//! Ledger W1b behaviour tests: brand sweep timing, Choice text wrapping,
//! High Contrast system highlight colours, status light High Contrast dot and
//! colour mapping, Primary button hover/pressed tokens and glide, Check brand
//! looks, Scroller glides, Switch press widening & turn glide, Number/Editor
//! focus ring & spin button glides, Page scroll reveal, and initial focus cues.

use std::time::Duration;

use car_brand::checkbox::{check_box, check_box_system};
use car_brand::light::status_system;
use car_brand::tables_gen::SWEEP;
use car_platform::ui::{
    Colour, Drawing, Pixels, Point, Rect,
    clipboard::Clipboard,
    dpi::Dpi,
    painter::{Bitmap, Ground},
    screen::{Monitor, Screens},
    text::{Reading, Typesetter},
    window::Event as WinEvent,
};
use car_ui::{
    access,
    clock::{Clock, Motion, PRESS, Pace, TRANSITION},
    combo::{Combo, DropList},
    controls::{
        By, Control, Input, Where,
        button::{Button, Weight},
        check,
        choice::{self, Choice},
        number::{Bounds, Number},
        switch::Switch,
    },
    edit::{Clicks, Editor, Field, Kind as EditKind, TextField},
    layout::{Edges, Flow, Kind, Measuring, Place, Style},
    light::{self, Light, State},
    list::{Column, List, Row},
    paint::Skin,
    scroll::{Extents, Scroller, Wheel},
    theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    tree::{Label, Paint, Room, Tree, Widget},
};

const SYSTEM: SystemColours = SystemColours {
    window: Colour::rgb(0, 0, 0),
    window_text: Colour::rgb(255, 255, 255),
    window_frame: Colour::rgb(255, 255, 0),
    control: Colour::rgb(0, 0, 32),
    grey_text: Colour::rgb(63, 242, 63),
    highlight: Colour::rgb(26, 235, 255),
    highlight_text: Colour::rgb(5, 1, 9),
};

fn system_colour(name: &str) -> Colour {
    match name {
        "Window" => SYSTEM.window,
        "WindowText" => SYSTEM.window_text,
        "WindowFrame" => SYSTEM.window_frame,
        "Control" => SYSTEM.control,
        "GrayText" => SYSTEM.grey_text,
        "Highlight" => SYSTEM.highlight,
        "HighlightText" => SYSTEM.highlight_text,
        other => panic!("unknown system colour {other}"),
    }
}

fn hex(c: Colour) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b)
}

fn render_widget(
    drawing: &Drawing,
    theme: &Theme,
    setter: &Typesetter,
    clock: &Clock,
    size: (u32, u32),
    widget: &dyn Widget,
) -> Vec<u8> {
    let (w, h) = size;
    let skin = Skin::new(drawing, theme.clone());
    let mut bmp = Bitmap::new(drawing, w, h, 1.0, Ground::Opaque).unwrap();
    let rect = Rect::new(0.0, 0.0, w as f32, h as f32);
    bmp.draw(|painter| {
        painter.clear(skin.colour(Token::Card));
        let with = Paint {
            painter,
            skin: &skin,
            setter,
            clock,
            flow: Flow::LeftToRight,
            text: TextSize::default(),
            ground: skin.colour(Token::Card),
        };
        widget.paint(&with, rect);
    })
    .unwrap();
    bmp.pixels().unwrap()
}

pub(super) fn has_colour(pixels: &[u8], target: Colour) -> bool {
    pixels
        .as_chunks::<4>()
        .0
        .iter()
        .any(|p| p[2] == target.r && p[1] == target.g && p[0] == target.b)
}

#[test]
fn light_sweep_duration_matches_brand_sweep_table() {
    let second_ring = SWEEP.at("second_ring_ms").n().f();
    let ring = SWEEP.at("ring_ms").n().f();
    let expected = Duration::from_millis((second_ring + ring).round() as u64);
    assert_eq!(light::SWEEP, expected);

    let clock = Clock::new(Motion::All);
    let mut light = Light::new("Watching", State::Monitoring);
    assert!(light.sweep(&clock).is_some());
    clock.tick(expected - Duration::from_millis(1));
    assert!(light.sweeps(&clock));
    clock.tick(expected);
    assert!(!light.sweeps(&clock));
}

#[test]
fn choice_wraps_title_and_help_within_the_same_text_column() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let m = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale: 1.0,
    };
    let card = Choice::new(
        "Ask before resuming after a long pause",
        "Shows a short confirmation notice so you stay in control when usage resets.",
    );
    let widths = card.widths(&m);
    assert!(widths.least < widths.ideal);
    let wide_h = card.height(&m, widths.ideal);
    let narrow_h = card.height(&m, 180.0);
    assert!(
        narrow_h > wide_h + 12.0,
        "Choice must grow vertically when its text column narrows ({wide_h} -> {narrow_h})"
    );
}

#[test]
fn high_contrast_uses_system_highlight_colours_on_selected_choice_combo_and_list() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let hc = Theme::new(Appearance::Contrast(SYSTEM), Design::Soft, None);
    let clock = Clock::new(Motion::Nothing);

    // 1. Choice selected look uses Highlight fill and HighlightText for name, mark, help.
    let chosen = choice::looks(&hc)[2];
    assert_eq!(chosen.fill, SYSTEM.highlight);
    assert_eq!(chosen.name, SYSTEM.highlight_text);
    assert_eq!(chosen.mark, SYSTEM.highlight_text);
    assert_eq!(chosen.help, SYSTEM.highlight_text);

    // 2. Combo open drop list draws Highlight and HighlightText on the selected item.
    let mut combo = Combo::new(
        "Filter",
        vec!["All sessions".into(), "Active".into(), "Paused".into()],
        Some(1),
    );
    let screens = Screens(vec![Monitor {
        whole: Pixels::new(0, 0, 1920, 1080),
        work: Pixels::new(0, 0, 1920, 1040),
        dpi: Dpi::new(96),
        first: true,
    }]);
    let drop = DropList::place(
        &screens,
        Pixels::new(40, 40, 220, 34),
        Flow::LeftToRight,
        3,
        6,
        18.0,
        160.0,
    )
    .unwrap();
    combo.expand(&clock, false);
    combo.arrange(drop);
    let skin = Skin::new(&drawing, hc.clone());
    let mut bmp = Bitmap::new(
        &drawing,
        drop.card.w as u32,
        drop.card.h as u32,
        1.0,
        Ground::Opaque,
    )
    .unwrap();
    bmp.draw(|painter| {
        painter.clear(SYSTEM.window);
        let with = Paint {
            painter,
            skin: &skin,
            setter: &setter,
            clock: &clock,
            flow: Flow::LeftToRight,
            text: TextSize::default(),
            ground: SYSTEM.window,
        };
        combo.paint_list(&with);
    })
    .unwrap();
    let combo_px = bmp.pixels().unwrap();
    assert!(has_colour(&combo_px, SYSTEM.highlight));
    assert!(has_colour(&combo_px, SYSTEM.highlight_text));

    // 3. List draws selected row with Highlight ground and HighlightText secondary text.
    let cols = vec![
        Column::new("Session", 1, 80.0, 140.0),
        Column::new("Status", 1, 60.0, 120.0),
    ];
    let mut list = List::new("Pending", cols, 28.0, 18.0);
    let area = Rect::new(0.0, 0.0, 300.0, 120.0);
    let at = Where {
        rect: area,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    list.replace(
        at,
        vec![
            Row::new("a", vec!["First task".into(), "Waiting".into()]),
            Row::new("b", vec!["Second task".into(), "Ready".into()]),
        ],
    );
    let list_px = render_widget(&drawing, &hc, &setter, &clock, (300, 120), &list);
    assert!(has_colour(&list_px, SYSTEM.highlight));
    assert!(has_colour(&list_px, SYSTEM.highlight_text));
}

#[test]
fn status_light_high_contrast_colours_and_flat_dot_without_glow() {
    let hc = Theme::new(Appearance::Contrast(SYSTEM), Design::Soft, None);
    for state in State::ALL {
        let expected = system_colour(status_system(Some(state.name())));
        assert_eq!(state.colour(&hc), expected, "{state:?}");
    }

    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let light = Light::new("Watching", State::Monitoring);

    // High Contrast draws a flat solid dot with no breath dimming and zero glow outside the dot.
    let clock = Clock::new(Motion::All);
    let px0 = render_widget(&drawing, &hc, &setter, &clock, (32, 32), &light);
    clock.tick(Duration::from_millis(1400));
    let px1 = render_widget(&drawing, &hc, &setter, &clock, (32, 32), &light);
    assert_eq!(px0, px1, "High Contrast dot must not breathe or dim");

    let ground = hc.colour(Token::Card);
    let cx = 16.0_f32;
    let cy = 16.0_f32;
    for y in 0..32usize {
        for x in 0..32usize {
            let dist = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            if dist > 6.5 {
                let off = (y * 32 + x) * 4;
                let got = Colour::rgb(px0[off + 2], px0[off + 1], px0[off]);
                assert_eq!(got, ground, "unexpected glow pixel at ({x},{y})");
            }
        }
    }
}

#[test]
fn primary_button_paints_match_brand_hover_and_pressed_tokens_and_glide() {
    for appearance in [Appearance::Light, Appearance::Dark] {
        let theme = Theme::new(appearance, Design::Soft, None);
        let btn = Button::new("Save", Weight::Primary);
        let paints = btn.paints(&theme);
        assert_eq!(paints[0].fill, theme.colour(Token::Accent));
        assert_eq!(paints[1].fill, theme.colour(Token::AccentHover));
        assert_eq!(paints[2].fill, theme.colour(Token::AccentPressed));
        assert_eq!(paints[0].ink, theme.colour(Token::OnAccent));
        assert_eq!(paints[1].ink, theme.colour(Token::OnAccent));
        assert_eq!(paints[2].ink, theme.colour(Token::OnAccent));
    }

    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let clock = Clock::new(Motion::All);
    let mut btn = Button::new("Save", Weight::Primary);
    let rect = Rect::new(0.0, 0.0, 120.0, 36.0);
    let rest = render_widget(&drawing, &theme, &setter, &clock, (120, 36), &btn);

    let at = Where {
        rect,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    btn.handle(at, Input::Move(Point::new(60.0, 18.0)));
    clock.tick(TRANSITION / 2);
    let mid = render_widget(&drawing, &theme, &setter, &clock, (120, 36), &btn);
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(TRANSITION + Duration::from_millis(20));
    let hot = render_widget(&drawing, &theme, &setter, &clock, (120, 36), &btn);
    assert_eq!(clock.take_pace(), Pace::Still);
    assert_ne!(rest, mid);
    assert_ne!(mid, hot);
}

#[test]
fn check_box_look_matches_brand_across_light_dark_and_high_contrast() {
    for design in Design::ALL {
        for (appearance, name) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
            let theme = Theme::new(appearance, design, None);
            for on in [false, true] {
                for usable in [false, true] {
                    let got = check::look(&theme, on, usable);
                    let want = check_box(on, usable, Some(name), Some(design.name())).unwrap();
                    assert_eq!(hex(got.fill), want.fill, "{design:?} {name} {on} {usable}");
                    assert_eq!(hex(got.edge), want.edge, "{design:?} {name} {on} {usable}");
                    assert_eq!(got.mark.map(hex).as_deref(), want.mark);
                    assert_eq!(got.well, want.well);
                }
            }
        }
    }

    let hc = Theme::new(Appearance::Contrast(SYSTEM), Design::Soft, None);
    for on in [false, true] {
        for usable in [false, true] {
            let got = check::look(&hc, on, usable);
            let (fill, edge, mark) = check_box_system(on, usable);
            assert_eq!(got.fill, system_colour(fill));
            assert_eq!(got.edge, system_colour(edge));
            assert_eq!(got.mark, mark.map(system_colour));
            assert!(!got.well, "High Contrast checkbox draws no inset well");
        }
    }
}

#[test]
fn scroller_glides_monotonically_and_jumps_immediately_when_motion_is_off() {
    let extents = Extents {
        extent: 1200,
        viewport: 300,
    };

    // Motion::All glides monotonically without overshooting and stops requesting frames on arrival.
    let clock = Clock::new(Motion::All);
    let mut s = Scroller::default();
    s.set_extents(extents, 1.0);
    s.wheel(&clock, -120, Wheel::Lines(3));
    let target = s.target();
    assert!(target > 0);
    let mut prev = s.offset(&clock);
    assert_eq!(prev, 0);
    for ms in (16..=300).step_by(16) {
        clock.tick(Duration::from_millis(ms));
        let now = s.offset(&clock);
        assert!(
            now >= prev && now <= target,
            "overshoot or regression at {ms}ms: {prev} -> {now} (target {target})"
        );
        prev = now;
    }
    assert_eq!(prev, target);
    let _ = clock.take_pace();
    clock.tick(Duration::from_millis(400));
    assert_eq!(s.offset(&clock), target);
    assert_eq!(clock.take_pace(), Pace::Still);

    // Motion::Nothing jumps directly to the target without animation.
    let still = Clock::new(Motion::Nothing);
    let mut s_still = Scroller::default();
    s_still.set_extents(extents, 1.0);
    s_still.wheel(&still, -120, Wheel::Lines(3));
    assert_eq!(s_still.offset(&still), target);
    assert_eq!(still.take_pace(), Pace::Still);
}

#[test]
fn switch_glides_track_and_knob_and_widens_knob_while_pressed() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let rect = Rect::new(0.0, 0.0, 140.0, 32.0);

    // 1. Turning on glides through intermediate frames and settles to Still.
    let clock = Clock::new(Motion::All);
    let mut sw = Switch::new("Auto", false);
    let off_px = render_widget(&drawing, &theme, &setter, &clock, (140, 32), &sw);
    sw.set_on(&clock, true);
    clock.tick(TRANSITION / 2);
    let mid_px = render_widget(&drawing, &theme, &setter, &clock, (140, 32), &sw);
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(TRANSITION + Duration::from_millis(20));
    let on_px = render_widget(&drawing, &theme, &setter, &clock, (140, 32), &sw);
    assert_eq!(clock.take_pace(), Pace::Still);
    assert_ne!(off_px, mid_px);
    assert_ne!(mid_px, on_px);

    // 2. Holding the pointer down widens the white knob inside the track.
    let on_accent = theme.colour(Token::OnAccent);
    let knob_span = |pixels: &[u8]| -> usize {
        let y = 16usize;
        let xs: Vec<_> = (0..48usize)
            .filter(|&x| {
                let o = (y * 140 + x) * 4;
                pixels[o + 2] == on_accent.r
                    && pixels[o + 1] == on_accent.g
                    && pixels[o] == on_accent.b
            })
            .collect();
        xs.last().copied().unwrap_or(0) - xs.first().copied().unwrap_or(0)
    };
    let rest_span = knob_span(&on_px);
    let at = Where {
        rect,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    sw.handle(at, Input::Down(Point::new(15.0, 16.0)));
    clock.tick(TRANSITION + PRESS + Duration::from_millis(40));
    let down_px = render_widget(&drawing, &theme, &setter, &clock, (140, 32), &sw);
    let held_span = knob_span(&down_px);
    assert!(
        held_span > rest_span,
        "held switch knob must widen ({rest_span} -> {held_span})"
    );

    // 3. Motion::Nothing completes turn immediately with Pace::Still.
    let still = Clock::new(Motion::Nothing);
    let mut sw_still = Switch::new("Auto", false);
    sw_still.set_on(&still, true);
    let instant_px = render_widget(&drawing, &theme, &setter, &still, (140, 32), &sw_still);
    assert_eq!(still.take_pace(), Pace::Still);
    assert_eq!(instant_px, on_px);
}

#[derive(Default)]
struct NoClip;
impl Clipboard for NoClip {
    fn available(&self) -> bool {
        false
    }
    fn put(&mut self, _: &str) -> bool {
        false
    }
    fn get(&mut self) -> Option<String> {
        None
    }
}

#[test]
fn number_and_editor_focus_rings_and_spin_pills_glide_and_respect_reduced_motion() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let theme = Theme::new(Appearance::Light, Design::Soft, None);

    // 1. Number focus ring and upper spin button pill glide and settle.
    let clock = Clock::new(Motion::All);
    let mut num = Number::new(
        "Minutes",
        15,
        Bounds {
            least: 0,
            most: 60,
            step: 5,
        },
    );
    let rect = Rect::new(0.0, 0.0, 110.0, 36.0);
    let rest = render_widget(&drawing, &theme, &setter, &clock, (110, 36), &num);
    let at = Where {
        rect,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    num.handle(at, Input::Focus(By::Keyboard));
    clock.tick(TRANSITION / 2);
    let mid_ring = render_widget(&drawing, &theme, &setter, &clock, (110, 36), &num);
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(TRANSITION + Duration::from_millis(20));
    let full_ring = render_widget(&drawing, &theme, &setter, &clock, (110, 36), &num);
    assert_eq!(clock.take_pace(), Pace::Still);
    assert_ne!(rest, mid_ring);
    assert_ne!(mid_ring, full_ring);

    // Hovering the upper spin button glides its pill in PRESS (80ms) and hot touch in TRANSITION (160ms).
    let at2 = Where {
        rect,
        flow: Flow::LeftToRight,
        clock: &clock,
        scale: 1.0,
    };
    num.handle(at2, Input::Move(Point::new(98.0, 9.0)));
    clock.tick(TRANSITION + Duration::from_millis(20) + PRESS / 2);
    let mid_pill = render_widget(&drawing, &theme, &setter, &clock, (110, 36), &num);
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(TRANSITION + Duration::from_millis(20) + TRANSITION + Duration::from_millis(20));
    let full_pill = render_widget(&drawing, &theme, &setter, &clock, (110, 36), &num);
    assert_eq!(clock.take_pace(), Pace::Still);
    assert_ne!(full_ring, mid_pill);
    assert_ne!(mid_pill, full_pill);

    // 2. Editor focus ring glides under Motion::All and snaps under Motion::Nothing.
    let ed_clock = Clock::new(Motion::All);
    let mut ed = Editor::new(Field::new(EditKind::Line, "note"));
    ed.load("text");
    let mut clip = NoClip;
    let ed_rest = render_widget(&drawing, &theme, &setter, &ed_clock, (160, 36), &ed);
    ed.route(
        &WinEvent::Focus(true),
        &ed_clock,
        &Clicks::system(1.0),
        &mut clip,
    )
    .unwrap();
    ed_clock.tick(TRANSITION / 2);
    let ed_mid = render_widget(&drawing, &theme, &setter, &ed_clock, (160, 36), &ed);
    assert_eq!(ed_clock.take_pace(), Pace::Frame);
    ed_clock.tick(TRANSITION + Duration::from_millis(20));
    let ed_full = render_widget(&drawing, &theme, &setter, &ed_clock, (160, 36), &ed);
    assert_ne!(ed_rest, ed_mid);
    assert_ne!(ed_mid, ed_full);

    let still = Clock::new(Motion::Nothing);
    let mut ed_still = Editor::new(Field::new(EditKind::Line, "note"));
    ed_still.load("text");
    ed_still
        .route(
            &WinEvent::Focus(true),
            &still,
            &Clicks::system(1.0),
            &mut clip,
        )
        .unwrap();
    let ed_now = render_widget(&drawing, &theme, &setter, &still, (160, 36), &ed_still);
    assert_eq!(still.take_pace(), Pace::Still);
    assert_eq!(ed_now, ed_full);
}

#[test]
fn access_show_glides_page_scroll_under_motion_and_jumps_when_reduced() {
    let drawing = Drawing::new().unwrap();
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let build = || {
        let mut tree = Tree::new(Style::of(Kind::Page), None);
        let root = tree.root();
        let col = tree
            .add(
                root,
                Style::of(Kind::Column {
                    gap: 10.0,
                    place: Place::Fill,
                })
                .pad(Edges::all(8.0)),
                None,
            )
            .unwrap();
        let mut last = col;
        for i in 0..25 {
            last = tree
                .add(
                    col,
                    Style::default(),
                    Some(Box::new(Label::new(
                        format!("Row {i}"),
                        car_ui::theme::Role::Body,
                        Token::Ink,
                    ))),
                )
                .unwrap();
        }
        let room = Room {
            width: 300,
            height: 160,
            scale: 1.0,
            flow: Flow::LeftToRight,
        };
        tree.arrange(
            room,
            Measuring {
                measure: &setter,
                text: TextSize::default(),
                scale: 1.0,
            },
        );
        (tree, root, last)
    };

    // Motion::All glides the enclosing page scroller.
    let (mut tree, _root, last) = build();
    let clock = Clock::new(Motion::All);
    let start_y = tree.pixels(last).y;
    access::show(&mut tree, &clock, last);
    tree.settle(&clock);
    assert_eq!(tree.pixels(last).y, start_y);
    clock.tick(Duration::from_millis(80));
    tree.settle(&clock);
    let mid_y = tree.pixels(last).y;
    assert!(
        mid_y < start_y,
        "node must move up as page glides ({start_y} -> {mid_y})"
    );
    assert_eq!(clock.take_pace(), Pace::Frame);
    clock.tick(Duration::from_millis(320));
    tree.settle(&clock);
    let end_y = tree.pixels(last).y;
    assert!(end_y < mid_y);
    let _ = clock.take_pace();
    clock.tick(Duration::from_millis(400));
    tree.settle(&clock);
    assert_eq!(tree.pixels(last).y, end_y);
    assert_eq!(clock.take_pace(), Pace::Still);

    // Motion::Nothing jumps immediately.
    let (mut tree2, _root2, last2) = build();
    let still = Clock::new(Motion::Nothing);
    access::show(&mut tree2, &still, last2);
    tree2.settle(&still);
    assert_eq!(tree2.pixels(last2).y, end_y);
    assert_eq!(still.take_pace(), Pace::Still);
}
