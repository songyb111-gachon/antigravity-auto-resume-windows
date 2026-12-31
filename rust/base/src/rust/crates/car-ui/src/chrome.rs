//! The common frame. The platform deals with the non-client mouse, snap layouts,
//! drag, double click and Alt+Space. Only client presses and UIA call Window::act.
use crate::{
    access::{self, Said},
    clock::{Clock, Glide, PRESS, Quiet, TRANSITION},
    controls::{Ability, Access, Action, Control, Input, Keys, Kind, Reply, Touch, Where, mark},
    layout::{Flow, Measuring, Widths},
    paint::{Body, shape},
    render_job::window::Corner as Cut,
    theme::{Appearance, Corner, Recipe, Theme, Token},
    tree::{Change, Paint, Widget},
};
use car_brand::{
    scale::{LAYOUT, WINDOW_SQUIRCLE},
    shape::Profile,
};
use car_platform::ui::{
    Colour, Outline, Pixels, Rect,
    dpi::Dpi,
    edge::{Route, rim},
    frame::{
        Button, Caption, Look, Placed,
        buttons::{self, Contrast, Face, Glyph, Tints},
    },
    png::Picture,
    taskbar,
    window::{Framed, Window},
};
use std::{cell::RefCell, rc::Rc, time::Duration};

struct Curve {
    smoothing: f64,
    profile: RefCell<Option<(f64, f64, Profile)>>,
}
impl Curve {
    fn new(theme: &Theme) -> Self {
        Self {
            smoothing: theme.smoothing(),
            profile: RefCell::default(),
        }
    }
}
impl rim::Shape for Curve {
    fn outline(&self, rect: Rect, radius: f32) -> Outline {
        shape::outline(rect, radius, self.smoothing)
    }
    fn distance(&self, (x, y): (f64, f64), (w, h): (f64, f64), radius: f64) -> f64 {
        // As paint::shape::Mask, with the profile kept across a whole companion.
        let side = w.min(h);
        let mut cached = self.profile.borrow_mut();
        if !cached
            .as_ref()
            .is_some_and(|(r, s, _)| (*r, *s) == (radius, side))
        {
            *cached = Some((
                radius,
                side,
                car_brand::shape::profile(radius, self.smoothing, side),
            ));
        }
        let profile = &cached.as_ref().unwrap().2;
        let p = profile.p;
        let (a, b) = (x.abs() - (w - p), y.abs() - (h - p));
        if a <= 0. || b <= 0. {
            return a.max(b) - p;
        }
        if !car_brand::shape::smoothed(&profile.corner) {
            return a.hypot(b) - p;
        }
        let index = (b / (a + b) * (profile.rho.len() - 1) as f64 + 0.5) as usize;
        (a.hypot(b) - profile.rho[index]) * profile.lean[index]
    }
}
pub fn framed(theme: &Theme) -> Framed {
    Framed {
        route: Route::Region,
        corner: WINDOW_SQUIRCLE.b(),
        look: rim::Look {
            shape: Rc::new(Curve::new(theme)),
            radius: theme.radius(Corner::Card, f32::INFINITY),
            ground: theme.colour(Token::Canvas),
            line: theme.colour(Token::Line),
            shade: theme.colour(if theme.appearance() == Appearance::Dark {
                Token::ShadowDark
            } else {
                Token::Ink
            }),
        },
    }
}

/// WindowRender.cs 1633, 1648. Round takes a device radius and adds no hairline.
pub fn cut(picture: &mut Picture, theme: &Theme, corner: Cut, dpi: u32) -> bool {
    let (w, h) = (picture.width, picture.height);
    if w == 0 || h == 0 || (w as u64 * h as u64).checked_mul(4) != Some(picture.bytes.len() as u64)
    {
        return false;
    }
    match corner {
        Cut::Own => {
            let look = framed(theme).look;
            let rim =
                rim::Corners::default().rim(&look, (w as i32, h as i32), Dpi::new(dpi).scale());
            rim.cut_still(&look, &mut picture.bytes);
        }
        Cut::Round(r) if r > 0 && r.saturating_mul(2) < w.min(h) => {
            let mask = shape::Mask::new(w as usize, h as usize, r.into(), 0.);
            for y in 0..r {
                for x in 0..r {
                    let amount = mask.coverage(x as isize, y as isize);
                    for row in [y, h - y - 1] {
                        for col in [x, w - x - 1] {
                            let at = 4 * (row as usize * w as usize + col as usize);
                            let alpha = &mut picture.bytes[at + 3];
                            *alpha = (f64::from(*alpha) * amount).round() as u8;
                        }
                    }
                }
            }
        }
        _ => {}
    }
    true
}

/// Run on the returned deadline even during Seen(false). A date change
/// replaces both icons and invalidates the saved frame key.
#[cfg(test)]
#[test]
fn mend_ordinary_day_saver_holds_both_light_and_mark() {
    use crate::clock::Motion;
    let mut mark = TaskbarMark::default();
    let clock = Clock::new(Motion::All);
    let q = mark.ambient(&clock, Quiet::default(), || true);
    assert_eq!(clock.motion(), Motion::OnceOnly);
    assert!(!mark::may_move(q, false, Some(32)));
    clock.tick(Duration::from_secs(1));
    mark.ambient(&clock, Quiet::default(), || false);
    assert_eq!(clock.motion(), Motion::All);
}
#[derive(Default)]
pub struct TaskbarMark(mark::Mark, crate::days::Icons, crate::still::Ambient);
impl TaskbarMark {
    fn ambient(&mut self, clock: &Clock, quiet: Quiet, read: impl FnOnce() -> bool) -> Quiet {
        // The live status light and taskbar mark can move on every date.
        self.2.follow(clock, quiet, read)
    }
    pub fn follow(&mut self, state: crate::light::State) {
        self.0.follow(state);
    }
    pub fn update(
        &mut self,
        button: &mut taskbar::Button,
        clock: &Clock,
        quiet: Quiet,
        gone: bool,
        day: Option<&str>,
    ) -> Option<Duration> {
        // The live shell reaches this even when a hold leaves nothing
        // to paint. Pictures and audits never ask the desktop.
        let quiet = self.ambient(clock, quiet, car_platform::presence::still);
        let size = button.size()?;
        self.1.follow(day, |look| {
            let make = |side, look| taskbar::Icon::new(side, &mark::day_icon(side, look)?);
            let icons = match look {
                Some(name) => Some((make(size, name)?, make(button.small_size()?, name)?)),
                None => None,
            };
            button.dress(icons).then_some(())
        })?;
        let (frame, next) = self
            .0
            .show(clock, mark::may_move(quiet, gone, Some(size)))?;
        button.show(frame.key(), || {
            taskbar::Icon::new(size, &self.0.pixels(frame, size, day)?)
        });
        next
    }
}

/// SettingsApp.cs BuildHeader. The second line gets all the width below the buttons.
pub struct Header {
    pub light: Pixels,
    pub headline: Pixels,
    pub detail: Pixels,
    pub caption: Caption,
}
/// SettingsApp.cs 1646-1664. Both keep the whole accessible name.
pub fn hero(
    headline: &str,
    detail: &str,
    state: crate::light::State,
) -> (Spoken<crate::light::Light>, [crate::tree::Label; 2]) {
    (
        Spoken(crate::light::Light::new(headline, state)),
        titles(headline, detail),
    )
}
pub fn titles(headline: &str, detail: &str) -> [crate::tree::Label; 2] {
    use crate::{theme::Role, tree::Label};
    [
        Label::new(headline, Role::Display, Token::Ink).one_line(),
        Label::new(detail, Role::Body, Token::Secondary).one_line(),
    ]
}
pub fn header(card: Pixels, dpi: Dpi, flow: Flow, lines: [i32; 2]) -> Header {
    header_at(card, dpi, flow, lines, crate::theme::TextSize::default())
}
pub fn header_at(
    card: Pixels,
    dpi: Dpi,
    flow: Flow,
    lines: [i32; 2],
    text: crate::theme::TextSize,
) -> Header {
    let dpi = Dpi::new((dpi.scale() * 96. * text.factor()).round() as u32);
    let mirrored = flow == Flow::RightToLeft;
    let px = |n| dpi.pixels(n);
    let pad = px(LAYOUT.at("hero_pad").list()[1].f() as f32);
    let top = px(15.);
    let gap = px(2.);
    let line = lines[0]
        .max(lines[1] + gap)
        .max(px(buttons::INSET.0 + buttons::HEIGHT) - top);
    let glow = (crate::light::extent(dpi.scale()) * dpi.scale()).round() as i32;
    let body = (2 * line)
        .max(2 * glow + gap)
        .max(px(76.) - 2 * top)
        .max(card.h - 2 * top);
    let start = pad + px(28.);
    let place = |x, y, w: i32, h| {
        Pixels::new(
            card.x + if mirrored { card.w - x - w } else { x },
            card.y + y,
            w.max(0),
            h,
        )
    };
    let [minimise, maximise, close] = [Button::Minimise, Button::Maximise, Button::Close];
    let positions = buttons::places(&[minimise, maximise, close], card, mirrored, dpi);
    let at = |i: usize| {
        Some(Placed {
            at: positions[i].1,
            on: true,
        })
    };
    let end = px(buttons::INSET.1) + 3 * px(buttons::WIDTH) + 2 * px(buttons::GAP) + px(8.);
    Header {
        light: place(pad, top, px(28.), body),
        headline: place(
            start,
            top + body / 2 - lines[0],
            card.w - start - end.max(pad),
            lines[0],
        ),
        detail: place(
            start,
            top + body / 2 + gap,
            card.w - start - pad,
            body - body / 2 - gap,
        ),
        caption: Caption {
            mirrored,
            minimise: at(0),
            maximise: at(1),
            close: at(2),
            solid: vec![],
        },
    }
}

// SoftChrome.cs 379, 1689. The scene under the glyph is already on opaque ground.
pub fn tip(pointer: (i32, i32), words: (i32, i32), work: Pixels, flow: Flow, dpi: Dpi) -> Pixels {
    let pad = 2 * dpi.pixels(8.);
    let (w, h) = (words.0 + pad, words.1 + pad);
    let x = pointer.0 - if flow == Flow::RightToLeft { w } else { 0 };
    Pixels::new(
        x.min(work.x + work.w - w).max(work.x),
        (pointer.1 + dpi.pixels(20.))
            .min(work.y + work.h - h)
            .max(work.y),
        w,
        h,
    )
}
pub fn under_glyph(picture: &Picture, dpi: Dpi) -> Option<Colour> {
    let side = dpi.pixels(LAYOUT.at("caption_glyph").f() as f32).max(1) as u32;
    let x = picture.width.checked_sub(side)? / 2;
    let y = picture.height.checked_sub(side)? / 2;
    let mut sum = [0u64; 3];
    for row in y..y + side {
        for col in x..x + side {
            let [b, g, r, _] = picture.pixel(col, row);
            for (total, value) in sum.iter_mut().zip([r, g, b]) {
                *total += u64::from(value);
            }
        }
    }
    let [r, g, b] = sum.map(|v| (v / u64::from(side).pow(2)) as u8);
    Some(Colour::rgb(r, g, b))
}
fn tints(theme: &Theme, under: Option<Colour>) -> Tints {
    let colour = |token| theme.colour(token);
    let (muted, ink, on_accent) = (
        colour(Token::Muted),
        colour(Token::Ink),
        colour(Token::OnAccent),
    );
    let muted = if let Some(under) = under {
        let ratio = |c| crate::audit::contrast(c, under).unwrap_or_default();
        if ratio(muted) >= 3. {
            muted
        } else if ratio(ink) >= ratio(on_accent) {
            ink
        } else {
            on_accent
        }
    } else {
        muted
    };
    Tints {
        muted,
        ink,
        on_accent,
        inset: colour(Token::Inset),
        line: colour(Token::Line),
        danger: colour(Token::Danger),
        contrast: match theme.appearance() {
            Appearance::Contrast(c) => Some(Contrast {
                text: c.window_text,
                grey: c.grey_text,
                highlight: c.highlight,
                highlight_text: c.highlight_text,
            }),
            _ => None,
        },
    }
}

pub struct CaptionButton {
    pub command: Button,
    name: String,
    restores: bool,
    touch: Touch,
    nc: Look,
    state: Look,
    tints: Tints,
    from: [Colour; 3],
    to: [Colour; 3],
    progress: Glide<f32>,
    tip: Option<Duration>,
}
fn colours(face: Face) -> [Colour; 3] {
    [face.fill, face.line, face.ink]
}
impl CaptionButton {
    pub fn new(command: Button, name: impl Into<String>, theme: &Theme) -> Self {
        let tints = tints(theme, None);
        Self {
            command,
            name: name.into(),
            restores: false,
            touch: Touch::new(Keys::None),
            nc: Look::Rest,
            state: Look::Rest,
            tints,
            from: colours(Face::of(command, Look::Rest, true, &tints)),
            to: colours(Face::of(command, Look::Rest, true, &tints)),
            progress: Glide::at(1.),
            tip: None,
        }
    }
    pub fn refresh(&mut self, window: &Window) {
        self.stance(window.stance());
        if let Some(name) = window.word(self.command) {
            self.name = name;
        }
    }
    pub fn stance(&mut self, stance: car_platform::ui::frame::Stance) {
        self.restores = stance == car_platform::ui::frame::Stance::Maximised;
    }
    /// Call with the clipped scene behind the button on each scene paint.
    pub fn scene(&mut self, theme: &Theme, picture: Option<&Picture>, dpi: Dpi) {
        self.tints = tints(theme, picture.and_then(|p| under_glyph(p, dpi)));
        self.to = colours(self.target());
    }
    pub fn dress(&mut self, theme: &Theme, under: Option<Colour>) {
        self.tints = tints(theme, under);
        self.to = colours(self.target());
        self.progress.jump(1.);
    }
    fn target(&self) -> Face {
        Face::of(self.command, self.state, self.touch.is_ready(), &self.tints)
    }
    pub fn face(&self, clock: &Clock) -> Face {
        let [fill, line, ink] =
            crate::clock::Between::between(self.from, self.to, self.progress.value(clock) as f64);
        Face {
            fill,
            line,
            ink,
            well: self.target().well && self.progress.value(clock) >= 0.5,
        }
    }
    pub fn tip_at(&self, snap_layouts: bool) -> Option<(Duration, &str)> {
        if snap_layouts && self.command == Button::Maximise || self.name.is_empty() {
            return None;
        }
        Some((self.tip?, &self.name))
    }
    /// Event::Caption is visual only. Windows has already sent the command.
    pub fn non_client(&mut self, clock: &Clock, look: Look) -> Option<Change> {
        self.nc = look;
        self.sync(clock, false)
    }
    fn sync(&mut self, clock: &Clock, force: bool) -> Option<Change> {
        let press = self.touch.press();
        let next = if !self.touch.is_ready() {
            Look::Rest
        } else if press.is_down() || self.nc == Look::Down {
            Look::Down
        } else if press.over() || self.nc == Look::Under {
            Look::Under
        } else {
            Look::Rest
        };
        if !force && self.state == next {
            return None;
        }
        let before = self.state;
        self.state = next;
        self.tip = if next == Look::Under && before == Look::Rest {
            Some(clock.now() + Duration::from_millis(500))
        } else {
            None
        };
        let duration = if next == Look::Down || before == Look::Down && next == Look::Under {
            PRESS
        } else {
            TRANSITION
        };
        self.from = colours(self.face(clock));
        self.to = colours(self.target());
        if self.tints.contrast.is_some() {
            self.progress.jump(1.);
        } else {
            self.progress.jump(0.);
            self.progress.go(clock, 1., duration);
        }
        Some(Change::Look)
    }
}
impl Control for CaptionButton {
    type Event = Button;
    fn touch(&self) -> &Touch {
        &self.touch
    }
    fn hand(&self) -> bool {
        false
    }
    fn access(&self) -> Access<'_> {
        Access {
            tab_stop: false,
            ..Access::pressed(Kind::Button, &self.name, Action::Press, &self.touch)
        }
    }
    fn set_ability(&mut self, clock: &Clock, ability: Ability) -> Option<Change> {
        self.touch.set_ability(clock, ability)?;
        self.sync(clock, true)
    }
    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<Button> {
        if matches!(input, Input::Focus(_) | Input::KeyDown(_) | Input::KeyUp(_)) {
            return Reply::passed();
        }
        let (felt, _) = self.touch.feel(at, input);
        if matches!(input, Input::Leave)
            || matches!(input, Input::Move(_)) && !self.touch.press().over()
        {
            self.touch.feel(at, Input::Lost);
        }
        Reply {
            taken: felt.taken,
            event: felt.click.then_some(self.command),
            change: self.sync(at.clock, false),
        }
    }
}
impl Widget for CaptionButton {
    fn name(&self) -> &str {
        &self.name
    }
    fn said(&self) -> Said<'_> {
        Said {
            press: Some(access::Press),
            ready: if self.touch.is_ready() {
                access::Ready::Yes
            } else {
                access::Ready::No
            },
            ..Said::new(access::Role::Button, &self.name)
        }
    }
    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let w = crate::controls::exact(buttons::WIDTH * with.text.factor(), with.scale);
        Widths { least: w, ideal: w }
    }
    fn height(&self, with: &Measuring<'_>, _: f32) -> f32 {
        crate::controls::exact(buttons::HEIGHT * with.text.factor(), with.scale)
    }
    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        let face = self.face(with.clock);
        if face.fill.a > 0 || face.line.a > 0 {
            with.skin.body(
                with.painter,
                rect,
                Body {
                    fill: face.fill,
                    edge: face.line,
                    corner: Corner::Small,
                    depth: face.well.then_some(Recipe::Inset),
                },
            );
        }
        let scale = with.painter.scale();
        let [x, y, w, h] = [rect.x, rect.y, rect.w, rect.h].map(|n| (n * scale).round() as i32);
        let dpi = Dpi::new((scale * 96.).round() as u32);
        match Glyph::scaled(
            with.skin.drawing(),
            self.command,
            self.restores,
            Pixels::new(x, y, w, h),
            dpi,
            &Curve::new(with.skin.theme()),
            with.text.factor(),
        ) {
            Ok(glyph) => glyph.draw(with.painter, face.ink),
            Err(error) => with.painter.fail(error),
        }
    }
}

/// W1b supplies Control::access separately from Widget. Keep the control
/// itself, including its input state, as the single source for both trees.
pub struct Spoken<T>(pub T);
impl<T: Widget> Widget for Spoken<T> {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn said(&self) -> Said<'_> {
        match crate::controls::access(&self.0) {
            Some(a) if a.kind != Kind::Spinner => said(a),
            _ => self.0.said(),
        }
    }
    fn ink(&self, s: &crate::paint::Skin) -> Option<Colour> {
        self.0.ink(s)
    }
    fn ground(&self, s: &crate::paint::Skin) -> Option<Colour> {
        self.0.ground(s)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        self.0.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, w: f32) -> f32 {
        self.0.height(m, w)
    }
    fn overhang(&self) -> f32 {
        self.0.overhang()
    }
    fn paint_lift(&self, p: &Paint<'_, '_>, r: Rect) {
        self.0.paint_lift(p, r)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.0.paint(p, r)
    }
}
/// What a control is to a screen reader.
pub(crate) fn said(a: Access<'_>) -> Said<'_> {
    use crate::controls::{Kind::*, Value};
    use access::{Edit, Role};
    let role = match a.kind {
        Button => Role::Button,
        Tab => Role::Tab,
        Link => Role::Link,
        Switch => Role::Switch,
        CheckBox => Role::Check,
        Radio => Role::Radio,
        Spinner => Role::Number,
        Progress | Meter => Role::Progress,
        Status => Role::Image,
        Text => Role::Text,
    };
    let mut s = Said::new(role, a.name);
    s.help = a.help.into();
    if a.action == Action::Press {
        s.press = Some(access::Press);
    }
    if a.tab_stop {
        s.focus = access::Focus::Can;
    }
    if a.ability != Ability::Ready {
        s.ready = access::Ready::No;
    }
    match a.value {
        Value::On(on) => {
            s.checked = Some(if on {
                access::Checked::On
            } else {
                access::Checked::Off
            })
        }
        Value::Chosen(on) => {
            s.chosen = Some(if on {
                access::Chosen::Yes
            } else {
                access::Chosen::No
            })
        }
        Value::Percent(n) => {
            s.value = access::Value::Range {
                at: n.into(),
                least: 0.,
                most: 100.,
                step: 1.,
                edit: Edit::ReadOnly,
            }
        }
        Value::Text(t) => s.value = access::Value::Text(t.into(), Edit::ReadOnly),
        _ => {}
    }
    s
}
impl<T: Control> Control for Spoken<T> {
    type Event = T::Event;
    fn touch(&self) -> &Touch {
        self.0.touch()
    }
    fn hand(&self) -> bool {
        self.0.hand()
    }
    fn access(&self) -> Access<'_> {
        self.0.access()
    }
    fn handle(&mut self, at: Where<'_>, input: Input) -> Reply<T::Event> {
        self.0.handle(at, input)
    }
    fn set_ability(&mut self, clock: &Clock, a: Ability) -> Option<Change> {
        self.0.set_ability(clock, a)
    }
}

#[cfg(test)]
#[path = "audit/hero.rs"]
mod tests;
