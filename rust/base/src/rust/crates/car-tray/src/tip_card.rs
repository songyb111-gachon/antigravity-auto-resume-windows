//! A pointer-transparent tip, its own second and the backstop for a missing
//! shell POPUPCLOSE. Only a changed layout repaints the full picture.
#[cfg(test)]
use crate::stage::Layer;
use crate::{
    access,
    halo::Halo,
    icon::{self, Icon},
    paint::{self, Canvas, dips},
    plan::*,
    scene, tip,
    wire::{get, number, text},
    words::{self, Parts, flag},
};
use car_machine::json::Value;
#[cfg(not(test))]
use car_platform::ui::tray::layer::Layer;
use car_platform::ui::{
    Drawn, Rect,
    edge::layer::Picture,
    screen::Monitor,
    tray::layer::{Input, Kind},
};
use car_ui::{
    clock::{BREATH, Clock, Glide, Motion, PRESS, TRANSITION},
    theme::{Corner, Design, Token},
    tree::Paint,
};
use std::time::Duration;
const SECOND: Duration = Duration::from_secs(1);
const WATCH: Duration = Duration::from_millis(250);
const FRAME: Duration = Duration::from_millis(16);

fn meter(p: &Paint<'_, '_>, r: Rect, item: &Value, edge: f32) {
    let (skin, b) = (p.skin, p.painter);
    let low = flag(item, "low");
    skin.fill(b, r, Corner::Round, skin.colour(Token::Inset));
    skin.inner_edge(b, r, Corner::Round, car_ui::theme::Recipe::Inset);
    if low || skin.theme().is_contrast() {
        skin.edge(
            b,
            r,
            Corner::Round,
            skin.colour(if low { Token::Warning } else { Token::Line }),
            edge,
        )
    }
    let fraction = number(get(item, "fraction"))
        .unwrap_or_default()
        .clamp(0., 1.) as f32;
    if fraction > 0. {
        let w = (fraction * r.w).max(r.h);
        let x = if flag(item, "mirrored") {
            r.end_x() - w
        } else {
            r.x
        };
        skin.fill(
            b,
            Rect { x, w, ..r },
            Corner::Round,
            skin.colour(if low { Token::Warning } else { Token::Accent }),
        );
    }
}
pub fn draw(canvas: &Canvas, plan: &Plan, p: &Paint<'_, '_>) {
    let (b, skin) = (p.painter, p.skin);
    let scale = b.scale();
    let edge = car_ui::paint::surface_line(scale);
    let r = dips(plan.card, scale);
    let contrast = skin.theme().is_contrast();
    // DrawTip omits both the deep inner edge and Classic's accent bar.
    skin.fill(
        b,
        r,
        Corner::Card,
        skin.colour(if contrast {
            Token::Surface
        } else {
            Token::Card
        }),
    );
    skin.edge(b, r, Corner::Card, skin.colour(Token::Line), edge);
    if let Some(item) = plan.items.iter().find(|v| text(v, "kind") == "scene") {
        scene::draw(canvas, p, plan, item)
    }
    for item in &plan.items {
        let r = dips(rect(item, "rect"), scale);
        match text(item, "kind") {
            "chip" if !contrast => skin.fill(
                b,
                r,
                Corner::Round,
                skin.theme().tint(Token::Surface, Token::Accent),
            ),
            "meter" => meter(p, r, item, edge),
            "text" => crate::draw::label(canvas, p, plan, item, r, canvas.is_korean()),
            _ => {}
        }
    }
}
#[derive(PartialEq)]
struct Content {
    parts: Parts,
    lit: &'static str,
    day: Option<&'static str>,
    locale: String,
}
impl Content {
    fn read(icon: &Icon, canvas: &Canvas) -> Self {
        let theme = canvas.skin.theme();
        let day = if theme.is_contrast() || theme.design() == Design::Classic {
            None
        } else {
            icon::day()
        };
        Self {
            parts: icon.parts(),
            lit: words::light(&icon.shown(), icon::now(), false),
            locale: icon.content.locale.clone(),
            day,
        }
    }
}
struct Frame {
    content: Content,
    plan: Plan,
    picture: Picture,
    halo: Halo,
    origin: (i32, i32),
}
impl Frame {
    fn new(
        content: Content,
        canvas: &Canvas,
        clock: &Clock,
        monitor: &Monitor,
        anchor: BoxPx,
    ) -> Drawn<Self> {
        let plan = canvas.layout(monitor, None, |s| {
            tip::layout(
                &content.parts,
                content.lit,
                s,
                &content.locale,
                content.day,
                canvas,
            )
        })?;
        let origin = tip::place(&plan, edges(monitor.work), edges(monitor.whole), anchor);
        let mut picture = canvas.paint(&plan, clock, |p| draw(canvas, &plan, p))?;
        let halo = Halo::keep(&plan, &mut picture);
        Ok(Self {
            content,
            plan,
            picture,
            halo,
            origin,
        })
    }
    fn notify(&self, layer: &Layer) {
        layer.update(
            vec![access::tip(
                &self.plan,
                &self.content.parts.joined(),
                access::WHOLE,
            )],
            None,
        )
    }
}
#[derive(Default)]
struct Watch(Option<Duration>);
impl Watch {
    fn left(&mut self, now: Duration, away: bool) -> bool {
        if !away {
            self.0 = None;
            return false;
        }
        now.saturating_sub(*self.0.get_or_insert(now)) >= SECOND
    }
}
pub struct Tip {
    layer: Layer,
    monitor: Monitor,
    anchor: BoxPx,
    canvas: Canvas,
    frame: Frame,
    watch: Watch,
    next_watch: Duration,
    second: Duration,
    next_light: Option<Duration>,
    since: Duration,
    alpha: Glide<f32>,
    last: Option<u8>,
    held: bool,
    settings_changed: bool,
    closing: bool,
    done: bool,
}
impl Tip {
    pub fn show(icon: &Icon, point: (i32, i32), clock: &Clock) -> Drawn<Self> {
        let anchor = tip::anchor(icon.rect().map(edges), Some(point), Some(paint::pointer()))
            .expect("a shell position");
        let monitor = paint::screen(anchor)?;
        let canvas = Canvas::new(
            &icon.content.locale,
            &icon.content.settings,
            &icon.content.letters,
        )?;
        let content = Content::read(icon, &canvas);
        let frame = Frame::new(content, &canvas, clock, &monitor, anchor)?;
        let layer = Layer::new(
            Kind::Tip,
            car_brand::names::NAME,
            &icon.content.locale,
            false,
        )?;
        frame.notify(&layer);
        let now = clock.now();
        let mut alpha = Glide::at(0.);
        alpha.go(clock, 1., TRANSITION);
        let mut tip = Self {
            layer,
            monitor,
            anchor,
            canvas,
            frame,
            watch: Watch::default(),
            next_watch: now + WATCH,
            second: now + SECOND,
            next_light: Some(now),
            since: now,
            alpha,
            last: None,
            held: icon.held(),
            closing: false,
            settings_changed: false,
            done: false,
        };
        tip.push(clock)?;
        Ok(tip)
    }
    pub fn follow_settings(&mut self) {
        self.settings_changed = true
    }
    pub fn done(&self) -> bool {
        self.done
    }
    pub fn hide(&mut self, clock: &Clock) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.next_light = None;
        self.layer.closing(false);
        self.alpha.go(clock, 0., PRESS);
    }
    fn push(&mut self, clock: &Clock) -> Drawn<()> {
        let now = clock.now();
        let alpha = (255. * self.alpha.value(clock)).round_ties_even() as u8;
        if self.closing && alpha == 0 {
            self.done = true;
            return Ok(());
        }
        let redraw = self.next_light.is_some_and(|t| now >= t);
        if redraw {
            let animate = self.frame.halo.draw(
                &mut self.frame.picture,
                self.canvas.skin.theme(),
                now.saturating_sub(self.since),
                self.held || clock.motion() != Motion::All,
            );
            self.next_light = animate.then_some(now + BREATH)
        }
        if redraw || self.last != Some(alpha) {
            self.layer
                .show(&self.frame.picture, self.frame.origin, alpha)?;
            self.last = Some(alpha)
        }
        Ok(())
    }
    fn refresh(&mut self, icon: &Icon, clock: &Clock, settings: bool) -> Drawn<()> {
        let now = clock.now();
        let changed = settings || self.frame.content.locale != icon.content.locale;
        if changed {
            self.canvas = Canvas::new(
                &icon.content.locale,
                &icon.content.settings,
                &icon.content.letters,
            )?;
        }
        let held = icon.held();
        let content = Content::read(icon, &self.canvas);
        if content.lit != self.frame.content.lit {
            self.since = now
        }
        if changed || content != self.frame.content {
            self.frame = Frame::new(content, &self.canvas, clock, &self.monitor, self.anchor)?;
            self.frame.notify(&self.layer);
            self.next_light = Some(now);
        }
        if held != self.held {
            self.held = held;
            self.next_light = Some(now)
        }
        self.second = now + SECOND;
        Ok(())
    }
    pub fn tick(&mut self, icon: &Icon, clock: &Clock) -> Drawn<Option<Duration>> {
        let now = clock.now();
        let mut settings = std::mem::take(&mut self.settings_changed);
        for event in self.layer.take() {
            match event {
                Input::Hide | Input::Dismiss => {
                    self.done = true;
                    return Ok(None);
                }
                Input::Settings => settings = true,
                _ => {}
            }
        }
        if !self.closing {
            if settings || now >= self.second {
                self.refresh(icon, clock, settings)?
            }
            if now >= self.next_watch {
                self.next_watch = now + WATCH;
                let (x, y) = self.frame.origin;
                let [w, h] = self.frame.plan.size;
                let away = tip::away(
                    self.anchor,
                    [x, y, x + w, y + h],
                    paint::pointer(),
                    self.frame.plan.scale,
                );
                if self.watch.left(now, away) {
                    self.hide(clock)
                }
            }
        }
        self.push(clock)?;
        if self.done {
            return Ok(None);
        }
        if self.closing {
            return Ok(Some(FRAME));
        }
        let mut wait = self.next_watch.min(self.second);
        if let Some(t) = self.next_light {
            wait = wait.min(t)
        }
        if self.alpha.moves(clock) {
            wait = wait.min(now + FRAME)
        }
        Ok(Some(wait.saturating_sub(now)))
    }
}
#[test]
fn pointer_has_to_stay_away_for_a_whole_second() {
    let mut watch = Watch::default();
    let icon = [-100, 10, -80, 30];
    let card = [-200, 40, -100, 150];
    assert_eq!(
        tip::anchor(Some(icon), Some((0, 0)), Some((-88, 20))),
        Some(icon)
    );
    assert!(!tip::away(icon, card, (-60, 20), 1.5));
    assert!(!tip::away(icon, card, (-150, 90), 1.));
    assert!(tip::away(icon, card, (0, 0), 1.));
    for (t, away, hide) in [
        (0, true, false),
        (750, true, false),
        (1000, false, false),
        (1250, true, false),
        (2000, true, false),
        (2250, true, true),
    ] {
        assert_eq!(watch.left(Duration::from_millis(t), away), hide)
    }
}

#[test]
fn ledger_tip_lifecycle_has_no_action() {
    let mut icon = crate::stage::icon();
    let clock = Clock::new(Motion::All);
    let mut tip = Tip::show(&icon, (900, 670), &clock).unwrap();
    assert_eq!(tip.last, Some(0));
    // A tip is a read-only surface, including when a provider asks to press.
    let nodes = tip.layer.nodes.borrow();
    assert!(!nodes.is_empty() && nodes.iter().all(|n| !n.said.can_act()));
    drop(nodes);
    icon.content.settings = crate::wire::object([("theme", "light".into())]);
    tip.follow_settings();
    clock.tick(TRANSITION);
    tip.tick(&icon, &clock).unwrap();
    assert_eq!(
        tip.canvas.skin.theme().appearance(),
        car_ui::theme::Appearance::Light
    );
    assert_eq!(tip.last, Some(255));
    tip.hide(&clock);
    assert!(tip.layer.closing.get());
    clock.tick(TRANSITION + PRESS / 2);
    tip.tick(&icon, &clock).unwrap();
    assert!(matches!(tip.last, Some(1..=254)));
    clock.tick(TRANSITION + PRESS);
    assert_eq!(tip.tick(&icon, &clock).unwrap(), None);
    assert!(tip.done());
    let released = tip.layer.release_check();
    drop(tip);
    released();
}

#[test]
fn ledger_tip_public_surface() {
    let source = include_str!("tip_card.rs").split("#[test]").next().unwrap();
    let methods = source
        .split("impl Tip {")
        .nth(1)
        .unwrap()
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub fn ")?.split('(').next())
        .collect::<Vec<_>>();
    assert_eq!(methods, ["show", "follow_settings", "done", "hide", "tick"]);
    assert!(!source.contains("Action::") && !source.contains(".post("));
}

#[test]
fn tip_dismissal_interrupts_a_fade_without_another_frame() {
    let icon = crate::stage::icon();
    let clock = Clock::new(Motion::All);
    let mut tip = Tip::show(&icon, (900, 670), &clock).unwrap();
    let nodes = tip.layer.nodes.borrow();
    assert_eq!(nodes.len(), 1);
    assert_eq!(nodes[0].said.role, car_platform::ui::access::Role::Tip);
    assert_eq!(nodes[0].said.name, icon.parts().joined());
    assert!(nodes[0].parent.is_none() && !nodes[0].said.can_act());
    assert_eq!(tip.layer.focus.get(), None);
    drop(nodes);
    clock.tick(TRANSITION);
    tip.tick(&icon, &clock).unwrap();
    tip.hide(&clock);
    let before = tip.layer.frames.borrow().len();
    tip.layer.events.borrow_mut().push_back(Input::Hide);
    assert_eq!(tip.tick(&icon, &clock).unwrap(), None);
    assert!(tip.done());
    assert_eq!(tip.layer.frames.borrow().len(), before);
}

#[test]
fn tray_tip_layout_stays_above_the_strip_at_the_scaled_gap() {
    let clock = Clock::new(Motion::Nothing);
    for scale in [1., 2.] {
        crate::stage::TEXT.set(scale);
        let icon = crate::stage::icon();
        let tip = Tip::show(&icon, (900, 670), &clock).unwrap();
        let plan = &tip.frame.plan;
        let (x, y) = tip::place(
            plan,
            [0, 0, 1920, 1040],
            [0, 0, 1920, 1080],
            [1890, 1050, 1914, 1074],
        );
        let gap = round(8. * plan.scale);
        assert_eq!(x + plan.size[0], 1920 - gap);
        assert_eq!(y + plan.size[1], 1040 - gap);
    }
}
