//! The status light (Marks.cs `HaloDot`): a dot in the state's colour, dimmed by the breath, with a glow that comes out
//! of it as the breath rises; while Codex is asked, an arc goes round it. What it says is said in words beside it, so
//! the light may stand still, and does wherever nothing may go on by itself.

mod installer;

use std::time::Duration;

use car_brand::light::{
    GLOW, STATUS_DOT, glow, glow_moves, glow_stops, status_fill, status_system,
};
use car_brand::mark::ICON_ACCENT;
use car_brand::motion::ease;
use car_platform::ui::painter::Stroke;
use car_platform::ui::{Colour, Outline, Piece, Point, Rect};

use crate::clock::{Clock, Glide, Motion, TRANSITION};
use crate::controls::{Access, Kind, Value, curve, read, system};
use crate::layout::{Measuring, Widths};
use crate::theme::{Appearance, Design, Theme};
use crate::tree::{Change, Paint, Widget};

/// What a light says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Monitoring,
    Waiting,
    Checking,
    Recovering,
    Attention,
    Failed,
    Paused,
    Idle,
}

impl State {
    pub const ALL: [State; 8] = [
        State::Monitoring,
        State::Waiting,
        State::Checking,
        State::Recovering,
        State::Attention,
        State::Failed,
        State::Paused,
        State::Idle,
    ];

    /// The brand's name of it.
    pub fn name(self) -> &'static str {
        match self {
            State::Monitoring => "monitoring",
            State::Waiting => "waiting",
            State::Checking => "checking",
            State::Recovering => "recovering",
            State::Attention => "attention",
            State::Failed => "failed",
            State::Paused => "paused",
            State::Idle => "idle",
        }
    }

    /// The state of that name; a name nobody knows is an idle light.
    pub fn named(name: &str) -> State {
        State::ALL
            .into_iter()
            .find(|state| state.name() == name)
            .unwrap_or(State::Idle)
    }

    /// Its colour.
    pub fn colour(self, theme: &Theme) -> Colour {
        let appearance = match theme.appearance() {
            Appearance::Contrast(colours) => {
                return system(&colours, status_system(Some(self.name())));
            }
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        };
        let palette = car_brand::tokens::palette(Some(appearance), Some(theme.design().name()));
        let palette = palette.expect("a theme and a design it has");
        read(palette.at(status_fill(Some(self.name()))).s())
    }
}

/// How much of each state's colour it shows: a colour on its way is part one and part the other, in every theme.
type Shares = [f32; 8];

fn only(state: State) -> Shares {
    std::array::from_fn(|at| if State::ALL[at] == state { 1.0 } else { 0.0 })
}

fn blended(shares: Shares, theme: &Theme) -> Colour {
    let mut sum = [0.0f64; 3];
    for (share, state) in shares.into_iter().zip(State::ALL) {
        if share > 0.0 {
            let colour = state.colour(theme);
            for (sum, part) in sum.iter_mut().zip([colour.r, colour.g, colour.b]) {
                *sum += f64::from(share) * f64::from(part);
            }
        }
    }
    let [r, g, b] = sum.map(|part| part.round() as u8);
    Colour::rgb(r, g, b)
}

/// One sweep round the light and two rings from it, in a box 56 across: how long each takes, when each starts.
const ARC_MS: f64 = 735.0;
const ARC_FADE_MS: f64 = 315.0;
const RING_MS: f64 = 900.0;
const RINGS_AT: [f64; 2] = [750.0, 1000.0];
/// When the sweep is over.
pub const SWEEP: Duration = Duration::from_millis(1900);
const REACH: f64 = 27.0;
const ARC_RADIUS: f64 = 17.0;
const RING_FROM: f64 = 15.0;
const HEAD: f64 = 3.4;
const ARC_WIDTH: f64 = 2.4;
const RING_WIDTHS: [f64; 2] = [1.6, 1.2];
const RING_ALPHA: f64 = 0.65;

/// The colours it has for a running watcher, one after another and back to its own.
const RUN: [State; 4] = [
    State::Monitoring,
    State::Attention,
    State::Paused,
    State::Failed,
];
const RUN_STEP_MS: f64 = 420.0;
/// How long going through its colours takes.
pub const COLOURS: Duration = Duration::from_millis(2100);

/// The shares `ms` into going through its colours, where `own` are its own: each step glides in its first half and holds
/// in its second.
fn run_at(ms: f64, own: Shares) -> Shares {
    if ms <= 0.0 || ms >= RUN_STEP_MS * (RUN.len() + 1) as f64 {
        return own;
    }
    let at = ((ms / RUN_STEP_MS) as usize).min(RUN.len());
    let from = if at == 0 { own } else { only(RUN[at - 1]) };
    let to = RUN.get(at).map_or(own, |state| only(*state));
    let way = ease(((ms - at as f64 * RUN_STEP_MS) / (RUN_STEP_MS / 2.0)).min(1.0)) as f32;
    std::array::from_fn(|each| from[each] + (to[each] - from[each]) * way)
}

/// The arc `ms` into the sweep: how much of the circle it covers from the top, and how opaque it and its head are.
fn arc_at(ms: f64) -> (f64, f64) {
    let opacity = if ms <= ARC_MS {
        1.0
    } else {
        1.0 - ease((ms - ARC_MS) / ARC_FADE_MS)
    };
    (ease(ms / ARC_MS), opacity)
}

/// A ring `since` it started: how far out, and how opaque.
fn ring_at(since: f64) -> (f64, f64) {
    if !(0.0..RING_MS).contains(&since) {
        return (0.0, 0.0);
    }
    let out = ease(since / RING_MS);
    (out, RING_ALPHA * (1.0 - out))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    /// What it says, in words.
    name: String,
    state: State,
    entered: Duration,
    colour: Glide<Shares>,
    sweep: Once,
    run: Once,
}

/// Something that goes from its start to its end once.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Once {
    pinned: Option<Duration>,
    began: Duration,
    /// On its way as long as that is, so that the clock hears of it.
    way: Glide<f32>,
}

impl Once {
    fn over() -> Once {
        Once {
            pinned: None,
            began: Duration::ZERO,
            way: Glide::at(1.0),
        }
    }

    fn start(&mut self, clock: &Clock, takes: Duration) -> Option<Change> {
        if clock.motion() == Motion::Nothing {
            return None;
        }
        self.began = clock.now();
        self.way = Glide::at(0.0);
        self.way.go(clock, 1.0, takes);
        Some(Change::Look)
    }

    /// How many milliseconds in it is, while it is on its way.
    fn at(&self, clock: &Clock) -> Option<f64> {
        if let Some(at) = self.pinned {
            return Some(millis(at));
        }
        self.way.moves(clock).then(|| {
            self.way.value(clock);
            millis(clock.now().saturating_sub(self.began))
        })
    }
}

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn dot() -> f32 {
    STATUS_DOT.at("window").f() as f32
}

fn part(key: &str) -> f64 {
    GLOW.at(key).f()
}

/// How far the glow reaches from the middle of the dot, in whole pixels.
pub fn extent(scale: f32) -> f32 {
    let whole = car_brand::light::glow_extent(f64::from(dot())) as f32;
    (whole * scale - 1e-3).ceil() / scale
}

impl Light {
    pub fn new(name: impl Into<String>, state: State) -> Light {
        Light {
            name: name.into(),
            state,
            entered: Duration::ZERO,
            colour: Glide::at(only(state)),
            sweep: Once::over(),
            run: Once::over(),
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Another state: from the colour it shows to the new one's, once, and its breath begins at its brightest.
    pub fn set(&mut self, clock: &Clock, name: &str, state: State) -> Option<Change> {
        let said = self.name != name;
        if said {
            name.clone_into(&mut self.name);
        }
        if state == self.state {
            return said.then_some(Change::Look);
        }
        let shown = self.shares(clock);
        self.colour.jump(shown);
        self.colour.go(clock, only(state), TRANSITION);
        self.state = state;
        self.entered = clock.now();
        Some(Change::Look)
    }

    /// One arc round the light, then two rings from it, once: an answer to a press on it.
    pub fn sweep(&mut self, clock: &Clock) -> Option<Change> {
        self.sweep.start(clock, SWEEP)
    }

    /// WindowRender.RenderSweep supplies elapsed time even on an arrived frame.
    pub fn pin_sweep(&mut self, elapsed: Option<Duration>) -> Option<Change> {
        let at = elapsed.filter(|v| *v < SWEEP);
        if self.sweep.pinned == at {
            return None;
        }
        self.sweep.pinned = at;
        Some(Change::Look)
    }

    pub fn sweeps(&self, clock: &Clock) -> bool {
        self.sweep.way.moves(clock)
    }

    /// Ends the sweep at once.
    pub fn stop_sweep(&mut self, clock: &Clock) -> Option<Change> {
        let going = self.sweeps(clock);
        self.sweep = Once::over();
        going.then_some(Change::Look)
    }

    /// Goes once through each colour it has. A high-contrast light has the system's and does not.
    pub fn colours(&mut self, clock: &Clock, theme: &Theme) -> Option<Change> {
        if theme.is_contrast() {
            return None;
        }
        self.run.start(clock, COLOURS)
    }

    fn shares(&self, clock: &Clock) -> Shares {
        let own = self.colour.value(clock);
        self.run.at(clock).map_or(own, |ms| run_at(ms, own))
    }

    pub fn access(&self) -> Access<'_> {
        Access::shown(Kind::Status, &self.name, Value::None)
    }

    /// Where its breath is; None for a light that has none.
    fn breath(&self, clock: &Clock, design: Design) -> Option<car_brand::light::Glow> {
        let state = self.state.name();
        let still = clock.motion() != Motion::All;
        let (shared, asked) = clock.asks(|| clock.glow(state, design));
        if clock.light_pinned() || (!asked && glow_moves(Some(state), still)) {
            // A picture's clock: the breath is where the picture says.
            return shared;
        }
        let since = millis(clock.now().saturating_sub(self.entered));
        glow(Some(state), since, still, Some(design.name()))
            .ok()
            .flatten()
    }
}

/// Part of a circle, clockwise from `from` degrees (0 is right, -90 the top).
fn arc(centre: Point, radius: f32, from: f64, sweep: f64) -> Outline {
    let at = |degrees: f64| {
        let turn = degrees.to_radians();
        Point::new(
            centre.x + radius * turn.cos() as f32,
            centre.y + radius * turn.sin() as f32,
        )
    };
    // In parts short enough that each has one way to go.
    let parts = (sweep / 90.0).ceil().max(1.0) as u32;
    let each = sweep / f64::from(parts);
    Outline {
        start: at(from),
        pieces: (1..=parts)
            .map(|part| Piece::Arc {
                to: at(from + each * f64::from(part)),
                radius,
                large: false,
            })
            .collect(),
        closed: false,
    }
}

/// How opaque the glow is `at` of the way out (0 to 1), of a hundred parts: brand.glow_stops, in straight lines.
fn falloff(at: f64) -> f64 {
    let stops = glow_stops(f64::from(dot()));
    let next = stops.iter().position(|(place, _)| *place >= at);
    match next {
        None => 0.0,
        Some(0) => stops[0].1.f(),
        Some(next) => {
            let (from, to) = (&stops[next - 1], &stops[next]);
            let way = (at - from.0) / (to.0 - from.0);
            from.1.f() + (to.1.f() - from.1.f()) * way
        }
    }
}

/// The discs a glow is laid down as, from the largest in: how far out each goes, and how opaque it is over those before
/// it. Half a pixel apart, so no step is seen; each takes up what the ones before it were rounded by.
fn discs(outer: f32, opacity: f64, scale: f32) -> Vec<(f32, f64)> {
    let steps = (outer * scale * 2.0).ceil().max(1.0) as u32;
    let mut there = 0.0;
    let mut discs = Vec::new();
    for step in (1..=steps).rev() {
        let radius = f64::from(step) / f64::from(steps);
        let middle = radius - 0.5 / f64::from(steps);
        let wanted = falloff(middle) * opacity;
        let alpha = (wanted - there) / (1.0 - there);
        let alpha = (alpha * 255.0).round() / 255.0;
        if alpha > 0.0 {
            there += (1.0 - there) * alpha;
            discs.push((outer * radius as f32, alpha));
        }
    }
    discs
}

impl Widget for Light {
    fn name(&self) -> &str {
        &self.name
    }

    /// The glow at its largest; a taller row gives the sweep more room.
    fn widths(&self, with: &Measuring<'_>) -> Widths {
        let side = 2.0 * extent(with.scale);
        Widths {
            least: side,
            ideal: side,
        }
    }

    fn height(&self, with: &Measuring<'_>, _width: f32) -> f32 {
        self.widths(with).ideal
    }

    /// Nothing of it leaves its box: the arc and the rings are cut there, as they are in the C# window.
    fn paint(&self, with: &Paint<'_, '_>, rect: Rect) {
        with.painter.clipped(rect, |_| self.draw(with, rect));
    }
}

impl Light {
    fn draw(&self, with: &Paint<'_, '_>, rect: Rect) {
        let (painter, clock) = (with.painter, with.clock);
        let theme = with.skin.theme();
        let colour = blended(self.shares(clock), theme);
        // In high contrast it stands still, whatever the clock allows: a dot in a system colour and nothing round it.
        let breath = (!theme.is_contrast())
            .then(|| self.breath(clock, theme.design()))
            .flatten();
        let centre = rect.centre();
        let mut fill = colour;
        if let Some(breath) = breath {
            if breath.opacity > 0.0 {
                let reach = car_brand::light::glow_radius(f64::from(dot()), breath.spread);
                for (radius, alpha) in discs(reach as f32, breath.opacity, painter.scale()) {
                    painter.fill_circle(centre, radius, colour.at(alpha));
                }
            }
            if breath.dim > 0.0 {
                fill = colour.at(1.0 - breath.dim);
            }
        }
        painter.fill_circle(centre, dot(), fill);
        if let Some(ms) = self.sweep.at(clock) {
            draw_sweep(with, rect, colour, ms);
        }
        if let Some(from) = breath.and_then(|breath| breath.arc) {
            let radius = dot() + part("arc_gap") as f32;
            let line = arc(centre, radius, from.f(), part("arc_sweep"));
            let stroke = Stroke {
                width: part("arc_width") as f32,
                round: true,
            };
            if let Some(line) = curve(with, &line) {
                painter.stroke_shape(&line, colour.at(part("arc_alpha")), stroke);
            }
        }
    }
}

/// The sweep `ms` in, as large as `rect` holds.
fn draw_sweep(with: &Paint<'_, '_>, rect: Rect, colour: Colour, ms: f64) {
    let painter = with.painter;
    let pixel = 1.0 / painter.scale();
    let unit = f64::from(rect.w.min(rect.h) / 2.0 - 1.0) / REACH;
    let centre = rect.centre();
    for (start, width) in RINGS_AT.into_iter().zip(RING_WIDTHS) {
        let (out, opacity) = ring_at(ms - start);
        if opacity > 0.0 {
            let radius = unit * (RING_FROM + (REACH - RING_FROM) * out);
            let width = pixel.max((unit * width) as f32);
            painter.stroke_circle(centre, radius as f32, colour.at(opacity), width);
        }
    }
    let (covered, opacity) = arc_at(ms);
    if opacity <= 0.0 {
        return;
    }
    let radius = (unit * ARC_RADIUS) as f32;
    if covered > 0.001 {
        let line = arc(centre, radius, -90.0, 360.0 * covered);
        let stroke = Stroke {
            width: pixel.max((unit * ARC_WIDTH) as f32),
            round: true,
        };
        if let Some(line) = curve(with, &line) {
            painter.stroke_shape(&line, colour.at(opacity), stroke);
        }
    }
    let turn = (360.0 * covered - 90.0).to_radians();
    let at = Point::new(
        centre.x + radius * turn.cos() as f32,
        centre.y + radius * turn.sin() as f32,
    );
    let head = (1.5 * pixel).max((unit * HEAD) as f32);
    painter.fill_circle(at, head, read(ICON_ACCENT.s()).at(opacity));
}

#[cfg(test)]
#[path = "light_tests.rs"]
mod tests;
