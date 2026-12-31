//! Both surfaces paint from physical plans. Keep the moving faces keyed by
//! the actual targets so a sorted list can't inherit a neighbour's glide.
use crate::{
    paint::{Canvas, dips},
    plan::*,
    popup::layout::lines,
    scene,
    wire::*,
    words::flag,
};
use car_machine::json::Value;
use car_platform::ui::{
    Colour, Point, Rect,
    text::{Align, Fit, Setting},
};
use car_ui::{
    clock::{Between, Clock, Glide, Motion, PRESS, TRANSITION},
    paint::Body,
    theme::{Corner, Recipe, Theme, Token},
    tree::Paint,
};
#[derive(Default)]
pub struct Interaction {
    pub hover: Option<Value>,
    pub down: Option<Value>,
    pub focus: Option<Value>,
}
struct Face {
    key: Value,
    pressed: bool,
    colours: Glide<[Colour; 2]>,
}
#[derive(Default)]
pub struct MotionState {
    buttons: Vec<Face>,
    switches: Vec<(Value, Glide<f32>)>,
}
pub fn colours(
    theme: &Theme,
    primary: bool,
    busy: bool,
    pressed: bool,
    hover: bool,
) -> [Colour; 2] {
    use Token::*;
    match (busy, pressed, hover, primary) {
        (true, ..) => [Surface, Line],
        (_, true, _, true) => [AccentPressed, Accent],
        (_, true, _, false) => [Inset, Line],
        (_, _, true, true) => [AccentHover, AccentHover],
        (_, _, true, false) => [Surface, Line],
        (_, _, _, true) => [Accent, Accent],
        _ => [Raised, Line],
    }
    .map(|t| theme.colour(t))
}
pub(crate) fn face_length(before_pressed: bool, after_pressed: bool) -> std::time::Duration {
    if before_pressed || after_pressed {
        PRESS
    } else {
        TRANSITION
    }
}
impl MotionState {
    pub fn recorded(&mut self, args: &Value) -> Result<(), String> {
        for pair in list(get(args, "glides")) {
            let [key, n] = list(pair) else {
                return Err("glide".into());
            };
            if let Some((_, g)) = self.switches.iter_mut().find(|(k, _)| k == key) {
                g.jump(number(n).ok_or("glide amount")? as f32)
            }
        }
        for face in list(get(args, "faces")) {
            let [key, a, b, t] = list(face) else {
                return Err("face".into());
            };
            let rgb = |v: &Value| -> Result<Colour, String> {
                let [r, g, b] = list(v) else {
                    return Err("colour".into());
                };
                Ok(Colour::rgb(
                    number(r).ok_or("red")? as u8,
                    number(g).ok_or("green")? as u8,
                    number(b).ok_or("blue")? as u8,
                ))
            };
            if let Some(f) = self.buttons.iter_mut().find(|f| &f.key == key) {
                let shown = Between::between(
                    [rgb(a)?, rgb(b)?],
                    f.colours.target(),
                    number(t).ok_or("amount")?,
                );
                f.colours.jump(shown)
            }
        }
        Ok(())
    }

    pub fn moving(&self, c: &Clock) -> bool {
        self.buttons.iter().any(|b| b.colours.moves(c))
            || self.switches.iter().any(|(_, g)| g.moves(c))
    }
    pub fn follow(&mut self, c: &Clock, plan: &Plan, ui: &Interaction, theme: &Theme) {
        let held = c.motion() != Motion::All;
        let mut buttons = vec![];
        let mut switches = vec![];
        for item in &plan.items {
            let target = get(item, "target");
            match text(item, "kind") {
                "button" => {
                    let busy = flag(item, "busy");
                    let primary = flag(item, "primary");
                    let pressed = !busy && ui.down.as_ref() == Some(target);
                    let hover = ui.hover.as_ref() == Some(target);
                    let pair = colours(theme, primary, busy, pressed, hover);
                    let mut face = self
                        .buttons
                        .iter()
                        .position(|f| f.key == *target)
                        .map(|i| self.buttons.swap_remove(i))
                        .unwrap_or_else(|| Face {
                            key: target.clone(),
                            pressed,
                            colours: Glide::at(pair),
                        });
                    if held {
                        face.colours.jump(pair)
                    } else {
                        face.colours.go(c, pair, face_length(face.pressed, pressed))
                    }
                    face.pressed = pressed;
                    buttons.push(face);
                }
                "switch" => {
                    let end = if flag(item, "checked") { 1. } else { 0. };
                    let mut glide = self
                        .switches
                        .iter()
                        .position(|(k, _)| k == target)
                        .map(|i| self.switches.swap_remove(i).1)
                        .unwrap_or_else(|| Glide::at(end));
                    if held {
                        glide.jump(end)
                    } else {
                        glide.go(c, end, TRANSITION)
                    }
                    switches.push((target.clone(), glide));
                }
                _ => {}
            }
        }
        self.switches = switches;
        self.buttons = buttons;
    }
}
pub(crate) fn token(s: &str) -> Token {
    match s {
        "muted" => Token::Muted,
        "idle" => Token::Idle,
        "attention" => Token::Attention,
        "active" => Token::Active,
        "success" => Token::Success,
        "danger" => Token::Danger,
        "line" => Token::Line,
        "surface" => Token::Surface,
        "raised" => Token::Raised,
        "inset" => Token::Inset,
        "focus" => Token::Focus,
        "on_accent" => Token::OnAccent,
        "warning" => Token::Warning,
        "waiting" => Token::Waiting,
        "paused" => Token::Paused,
        "accent" => Token::Accent,
        _ => Token::Ink,
    }
}
// Ask the same measuring function as layout, even for the last
// character on a line. GDI uses three periods for DT_END_ELLIPSIS.
fn prefix(s: &str, fits: impl Fn(&str) -> bool) -> usize {
    let mut lo = 0;
    let mut hi = s.len();
    while lo < hi {
        let mid = s.ceil_char_boundary(lo + (hi - lo).div_ceil(2));
        if fits(&s[..mid]) {
            lo = mid
        } else {
            hi = s.floor_char_boundary(mid - 1)
        }
    }
    lo
}
fn shorten(s: &str, room: i32, width: impl Fn(&str) -> i32) -> String {
    let end = prefix(s, |part| width(&format!("{part}...")) <= room);
    format!("{}...", &s[..end])
}
// GDI's DT_EDITCONTROL splits an overlong Latin word at the last
// character that fits. DirectWrite would prefer an earlier hyphen.
fn split_word(mut s: &str, room: i32, width: impl Fn(&str) -> i32) -> String {
    let mut lines = String::new();
    while !s.is_empty() {
        let end = prefix(s, |part| width(part) <= room).max(s.ceil_char_boundary(1));
        if !lines.is_empty() {
            lines.push('\n')
        }
        lines.push_str(&s[..end]);
        s = &s[end..];
    }
    lines
}
#[test]
fn exact_tip_heading_and_chip_keep_their_last_letter() {
    let width = |s: &str| s.chars().count() as i32 * 5;
    assert_eq!(prefix("Codex Auto Resume", |s| width(s) <= 85), 17);
    assert_eq!(shorten("하나둘셋", 20, width), "하...");
    assert_eq!(split_word("Auto-resume", 40, width), "Auto-res\nume");
    assert_eq!(split_word("하나", 0, width), "하\n나");
}
// In an RTL line GDI can wrap after the end of an embedded
// time even when the next word follows immediately.
fn embedded_lines(s: &str, fits: impl Fn(&str) -> bool) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for part in s.split_inclusive([' ', '\u{202c}']) {
        let next = format!("{line}{part}");
        if !line.is_empty() && !fits(next.trim_end()) {
            out.push_str(line.trim_end());
            out.push('\n');
            line.clear();
        }
        line.push_str(part);
    }
    out.push_str(&line);
    out
}
// GDI keeps a bare numeric percentage in logical order. DirectWrite
// otherwise puts the percent sign first in a right-to-left paragraph.
fn number_percent(s: &str) -> bool {
    s.strip_suffix('%')
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}
#[test]
fn rtl_times_and_percentages_keep_their_order() {
    assert!(number_percent("42%"));
    assert!(!number_percent("ن 42%"));
    assert_eq!(
        embedded_lines("a \u{202a}1:35\u{202c}b", |s| s.chars().count() <= 8),
        "a \u{202a}1:35\u{202c}\nb"
    );
}
pub(crate) fn label(
    canvas: &Canvas,
    p: &Paint<'_, '_>,
    plan: &Plan,
    item: &Value,
    r: Rect,
    ko: bool,
) {
    let role = text(item, "role");
    let raw = text(item, "text");
    let wrap = flag(item, "wrap");
    let owned;
    let room = pixels(rect(item, "rect"));
    let words = if wrap && (ko || raw.contains('\u{202a}')) {
        owned = if ko {
            lines(canvas, role, raw, room.w)
        } else {
            embedded_lines(raw, |s| canvas.size(role, s, room.w, false).0 <= room.w)
        };
        &owned
    } else {
        raw
    };
    let target = get(item, "target");
    let busy = *target != Value::Null
        && plan
            .items
            .iter()
            .any(|i| flag(i, "busy") && get(i, "target") == target);
    let colour = p.skin.colour(if busy {
        Token::Muted
    } else {
        token(text(item, "colour"))
    });
    // A Latin conversation name keeps its own reading order even
    // when the plan puts it against the right edge of an Arabic row.
    let own_left = plan.rtl
        && (number_percent(raw)
            || (role == "name" && car_words::l10n::first_strong(get(item, "text")) == Some('L')));
    let setter = if own_left { canvas.left() } else { p.setter };
    let (width, height) = canvas.size(role, words, room.w, false);
    let (ascent, _) = canvas.metrics(role);
    let measure = |s: &str| canvas.size(role, s, room.w, false).0;
    let shown;
    let words = if !wrap && width > room.w {
        shown = shorten(words, room.w, measure);
        &shown
    } else if wrap
        && width > room.w
        && words.is_ascii()
        && words.contains('-')
        && !words.contains(char::is_whitespace)
    {
        shown = split_word(words, room.w, measure);
        &shown
    } else {
        words
    };
    let align = text(item, "align");
    let scale = p.painter.scale();
    let top = if wrap { 0 } else { (room.h - height) / 2 };
    let rtl = plan.rtl && !own_left;
    // Explicit breaks stay on GDI's baseline grid. Give DirectWrite
    // the original direction, with a physical origin for single lines.
    for (n, part) in words.split('\n').enumerate() {
        let width = measure(part);
        let multi = wrap && width > room.w;
        let setting = Setting {
            style: canvas.font(role),
            fit: if multi { Fit::Words } else { Fit::Line },
            room: r.w.max(1.),
            align: if multi && align == "center" {
                Align::Centre
            } else if (align == "right") == rtl {
                Align::Start
            } else {
                Align::End
            },
        };
        let dx = if !multi && align == "center" {
            (room.w - width) / 2
        } else {
            0
        };
        match setter.paragraph(part, &setting) {
            Ok(line) => {
                let baseline = line.lines().first().map_or(0., |l| l.baseline);
                let y =
                    (room.y + top + n as i32 * height + ascent as i32) as f32 / scale - baseline;
                let x = (room.x + dx) as f32 / scale;
                p.painter
                    .clipped(r, |b| b.text(&line, Point::new(x, y), colour))
            }
            Err(e) => p.painter.fail(e),
        }
    }
}
fn switch(p: &Paint<'_, '_>, item: &Value, r: Rect, amount: f32) {
    let (b, s) = (p.painter, p.skin);
    let ink = |t| s.colour(t);
    let scale = b.scale();
    let px = |n: f32| (n * scale).round_ties_even() / scale;
    let fade = if flag(item, "busy") { 0.5 } else { 1. };
    if amount < 1. {
        if fade == 1. {
            s.well(b, r, Corner::Round, false)
        } else {
            s.fill(b, r, Corner::Round, ink(Token::Inset).at(fade))
        }
        if fade < 1. {
            s.edge(
                b,
                r,
                Corner::Round,
                ink(Token::Line).at(fade),
                car_ui::paint::surface_line(scale),
            )
        }
    }
    if amount > 0. {
        s.fill(
            b,
            r,
            Corner::Round,
            ink(Token::Accent).at(fade * amount as f64),
        )
    }
    let off = if s.theme().is_contrast() {
        Token::Ink
    } else {
        Token::Muted
    };
    let knob = Colour::between(ink(off), ink(Token::OnAccent), amount.into());
    let x = px(3.) + px(18.) * amount + px(16.) / 2.;
    let cx = if flag(item, "mirrored") {
        r.end_x() - x
    } else {
        r.x + x
    };
    b.fill_circle(Point::new(cx, r.centre().y), px(16.) / 2., knob.at(fade));
}
pub struct Frame<'a> {
    pub ui: &'a Interaction,
    pub motion: &'a MotionState,
    pub scene_ms: f64,
    pub sweep: Option<u64>,
    pub lone: bool,
    pub locale: &'a str,
}
fn ground(p: &Paint<'_, '_>, card: Rect) {
    let (b, s) = (p.painter, p.skin);
    let contrast = s.theme().is_contrast();
    s.fill(
        b,
        card,
        Corner::Card,
        s.colour(if contrast {
            Token::Surface
        } else {
            Token::Card
        }),
    );
    if !contrast {
        s.accent_bar(b, card, Corner::Card, s.colour(Token::Accent), p.flow)
    }
    s.inner_edge(b, card, Corner::Card, Recipe::Card);
    s.edge(
        b,
        card,
        Corner::Card,
        s.colour(Token::Line),
        car_ui::paint::surface_line(b.scale()),
    );
}
impl Frame<'_> {
    pub fn paint(&self, canvas: &Canvas, plan: &Plan, p: &Paint<'_, '_>) {
        let (b, s) = (p.painter, p.skin);
        let c = |t| s.colour(t);
        let scale = b.scale();
        let edge = car_ui::paint::surface_line(scale);
        let rect_of = |i| dips(rect(i, "rect"), scale);
        let card = dips(plan.card, scale);
        if !self.lone && plan.card[0] > 0 {
            crate::layers::shade(
                canvas,
                p,
                pixels(plan.card),
                &crate::layers::shadows(canvas),
            );
        }
        ground(p, card);
        for i in &plan.items {
            let r = rect_of(i);
            let key = get(i, "target");
            match text(i, "kind") {
                "panel" => {
                    s.body(
                        b,
                        r,
                        Body {
                            corner: Corner::Control,
                            fill: c(Token::Raised),
                            edge: c(Token::Line),
                            depth: Some(Recipe::Control),
                        },
                    );
                    if matches!(s.theme().appearance(), car_ui::theme::Appearance::Dark) {
                        s.inner_edge(b, r, Corner::Control, Recipe::Card)
                    }
                }
                "well" => s.well(b, r, Corner::Control, false),
                "rule" => b.fill(r, c(Token::Line)),
                "note" | "chip" => {
                    let note = text(i, "kind") == "note";
                    let corner = if note { Corner::Control } else { Corner::Round };
                    if s.theme().is_contrast() {
                        if note {
                            s.edge(b, r, corner, c(Token::Line), edge)
                        }
                    } else {
                        s.fill(
                            b,
                            r,
                            corner,
                            s.theme().tint(Token::Surface, token(text(i, "tone"))),
                        )
                    }
                }
                "scene" => scene::draw_at(canvas, p, plan, i, self.scene_ms),
                "switch" => {
                    if let Some((_, g)) = self.motion.switches.iter().find(|(k, _)| k == key) {
                        switch(p, i, r, g.value(p.clock))
                    }
                }
                "button" => {
                    if let Some(f) = self.motion.buttons.iter().find(|f| f.key == *key) {
                        let [fill, border] = f.colours.value(p.clock);
                        let depth = if f.pressed {
                            Some(Recipe::Inset)
                        } else if flag(i, "busy") {
                            None
                        } else {
                            Some(Recipe::Control)
                        };
                        s.body(
                            b,
                            r,
                            Body {
                                corner: Corner::Control,
                                fill,
                                edge: border,
                                depth,
                            },
                        );
                    }
                }
                "focusable" if self.ui.focus.as_ref() == Some(key) => s.ring(
                    b,
                    r,
                    if text(i, "corner") == "small" {
                        Corner::Small
                    } else {
                        Corner::Control
                    },
                ),
                "halo" => {
                    if let Some(ms) = self.sweep {
                        sweep(p, i, ms)
                    }
                }
                _ => {}
            }
        }
        for i in plan.items.iter().filter(|i| text(i, "kind") == "text") {
            label(canvas, p, plan, i, rect_of(i), self.locale == "ko")
        }
    }
}
fn sweep(p: &Paint<'_, '_>, i: &Value, ms: u64) {
    let b = p.painter;
    let n = |k| number(get(i, k)).unwrap_or_default() as f32 / b.scale();
    let unit = n("sweep_reach") / 27.;
    let centre = Point::new(n("cx"), n("cy"));
    let (covered, opacity, rings) =
        car_brand::days::sweep_at(car_brand::data::Num::I(ms as i64), &car_brand::ease);
    let ink = p.skin.colour(Token::Accent);
    for (spread, a) in rings {
        if a > 0. {
            b.stroke_circle(
                centre,
                unit * (15. + 12. * spread as f32),
                ink.at(a),
                1.5 * unit,
            )
        }
    }
    if opacity > 0. {
        let point = |fraction: f64| {
            let a = std::f64::consts::TAU * fraction;
            Point::new(
                centre.x + 17. * unit * a.sin() as f32,
                centre.y - 17. * unit * a.cos() as f32,
            )
        };
        for step in 0..(covered * 160.) as usize {
            b.fill_circle(point(step as f64 / 160.), unit, ink.at(opacity))
        }
        b.fill_circle(point(covered), unit * 3.4, ink.at(opacity));
    }
}

#[test]
fn ledger_held_switch_reaches_its_target_now() {
    let theme = Theme::new(
        car_ui::theme::Appearance::Dark,
        car_ui::theme::Design::Soft,
        None,
    );
    for motion in [Motion::All, Motion::OnceOnly, Motion::Nothing] {
        let clock = Clock::new(motion);
        let mut state = MotionState::default();
        let mut plan = Plan {
            scale: 1.,
            rtl: false,
            size: [60, 40],
            card: [0, 0, 60, 40],
            targets: vec![],
            items: vec![decode(r#"{"kind":"switch","checked":false,"target":"s"}"#)],
        };
        let ui = Interaction::default();
        state.follow(&clock, &plan, &ui, &theme);
        set(&mut plan.items[0], "checked", true);
        state.follow(&clock, &plan, &ui, &theme);
        assert_eq!(state.moving(&clock), motion == Motion::All);
        assert_eq!(
            state.switches[0].1.value(&clock),
            if motion == Motion::All { 0. } else { 1. }
        );
        clock.tick(TRANSITION);
        assert_eq!(state.switches[0].1.value(&clock), 1.);
    }
}

#[test]
fn popup_hover_and_press_glide_only_with_full_motion() {
    let theme = Theme::new(
        car_ui::theme::Appearance::Dark,
        car_ui::theme::Design::Soft,
        None,
    );
    let plan = Plan {
        scale: 1.,
        rtl: false,
        size: [60, 40],
        card: [0, 0, 60, 40],
        targets: vec![],
        items: vec![decode(r#"{"kind":"button","target":"ok"}"#)],
    };
    for motion in [Motion::All, Motion::OnceOnly, Motion::Nothing] {
        let clock = Clock::new(motion);
        let mut state = MotionState::default();
        let mut ui = Interaction::default();
        state.follow(&clock, &plan, &ui, &theme);
        for down in [false, true] {
            ui.hover = Some("ok".into());
            ui.down = down.then(|| "ok".into());
            state.follow(&clock, &plan, &ui, &theme);
            assert_eq!(state.moving(&clock), motion == Motion::All);
            clock.tick(clock.now() + if down { PRESS } else { TRANSITION });
            assert!(!state.moving(&clock));
            assert_eq!(
                state.buttons[0].colours.value(&clock),
                colours(&theme, false, false, down, true)
            );
        }
    }
}
