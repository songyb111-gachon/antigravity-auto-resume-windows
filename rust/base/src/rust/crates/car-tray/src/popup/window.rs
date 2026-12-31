use super::{
    input::*,
    layout::{self, Layout},
    tree::Tree,
};
#[cfg(test)]
use crate::stage::Layer;
use crate::{
    draw::{Frame, Interaction, MotionState},
    halo::Halo,
    icon::{self, Content, Icon},
    menu,
    menu_window::{self, MenuWindow, Outcome},
    paint::{self, Canvas},
    plan::*,
    pump::Actions,
    surfaces::{Open, Popup},
    wire::*,
    words,
};
use car_machine::{caught::catch, json::Value};
#[cfg(not(test))]
use car_platform::ui::tray::layer::Layer;
use car_platform::ui::{
    Drawn, Pixels,
    access::Act,
    edge::layer::Picture,
    tray::layer::{Input, Kind},
};
use car_surface::{popup::placement, wire::PopupView};
use car_ui::{
    clock::{BREATH, Clock, Motion, TRANSITION},
    theme::{Appearance, Design},
};
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};

struct Pending {
    kind: String,
    key: Option<Busy>,
    rx: Receiver<Value>,
}
struct Painted {
    layout: Layout,
    view: PopupView,
    menus: Vec<(Value, Value)>,
    origin: (i32, i32),
}
impl Painted {
    fn entries(
        &self,
        point: Option<(i32, i32)>,
        focus: Option<&Value>,
        at: (i32, i32),
    ) -> Option<(Value, (i32, i32))> {
        let (id, r) = self.layout.rows.iter().find(|(id, r)| match point {
            Some(p) => contains(*r, p),
            None => focus.is_some_and(|k| list(k).get(1) == Some(id)),
        })?;
        let menu = &self.menus.iter().find(|(k, _)| k == id)?.1;
        let (x, y) = point.unwrap_or((if self.layout.plan.rtl { r[2] } else { r[0] }, r[1]));
        Some((menu.clone(), (at.0 + x, at.1 + y)))
    }
}
struct Layered {
    layer: Layer,
    canvas: Canvas,
    shown: Option<Painted>,
    picture: Option<(Picture, Halo)>,
    motion: MotionState,
    tree: Tree,
    fit: Option<f64>,
    animated: bool,
    plain: bool,
    last_at: Option<(i32, i32)>,
    presented: bool,
    opened: Duration,
}
struct RowMenu {
    window: MenuWindow,
    commands: Vec<Value>,
}
#[derive(Default)]
struct Display {
    menu: Option<RowMenu>,
    native: Option<(menu_window::Native, Vec<Value>)>,
    surface: Option<Layered>,
    press: Press,
    hover: Option<Value>,
    focus: Option<Value>,
}
pub(crate) struct Window {
    actions: Actions,
    c: Content,
    epoch: Instant,
    gate: Gate,
    model: Model,
    waiting: Vec<Pending>,
    anchor: Option<Pixels>,
    pointer: (i32, i32),
    display: Display,
    aside: Aside,
    aside_on: bool,
    light: String,
    since: Duration,
    dirty: bool,
    refresh: bool,
    menu_failed: bool,
    held: bool,
    check: Duration,
}
impl Window {
    pub fn new(c: &Content, actions: Actions) -> Self {
        Self {
            actions,
            c: c.clone(),
            epoch: Instant::now(),
            gate: Gate::default(),
            model: Model::default(),
            waiting: vec![],
            anchor: None,
            pointer: (0, 0),
            display: Display::default(),
            aside: Aside::default(),
            aside_on: false,
            light: String::new(),
            since: Duration::ZERO,
            dirty: true,
            refresh: false,
            menu_failed: false,
            held: false,
            check: Duration::ZERO,
        }
    }
    fn reset(&mut self) {
        self.display = Display::default();
        self.dirty = true
    }
    fn run(&mut self, parts: &[Value]) {
        let Some(call) = self.model.begin(parts) else {
            return;
        };
        if matches!(call.action, Action::Dashboard { .. }) {
            self.hide()
        }
        let (tx, rx) = mpsc::channel();
        self.waiting.push(Pending {
            kind: call.kind,
            key: call.key,
            rx,
        });
        self.actions.ask(call.action, move |answer| {
            let _ = tx.send(answer);
        });
        self.dirty = true;
    }
    fn replies(&mut self) {
        self.waiting.retain_mut(|w| {
            let reply = match w.rx.try_recv() {
                Ok(v) => v,
                Err(TryRecvError::Empty) => return true,
                Err(_) => Value::Null,
            };
            if let Some(line) = self.model.finish(w.key.take(), &w.kind, &reply) {
                self.actions.log.write(line)
            }
            self.dirty = true;
            false
        })
    }
    fn painted(&self) -> Option<&Painted> {
        self.display.surface.as_ref()?.shown.as_ref()
    }
    fn activate(&mut self, key: &Value) {
        if let Some(parts) = self.painted().and_then(|p| action_for(&p.view, key)) {
            self.run(&parts)
        }
    }
    fn context(&mut self, at: Option<(i32, i32)>, icon: &Icon, clock: &Clock) {
        if self.display.native.is_some() || self.display.menu.is_some() {
            return;
        }
        let Some((entries, point)) = self.painted().and_then(|p| {
            p.entries(
                at,
                self.display.focus.as_ref(),
                self.display.surface.as_ref()?.last_at?,
            )
        }) else {
            return;
        };
        let mut commands = vec![];
        let rows = menu::numbered(list(&entries), &mut commands);
        if rows.is_empty() {
            return;
        }
        if !self.menu_failed {
            match catch(|| MenuWindow::open(rows.clone(), &self.c, point, true, clock)) {
                Ok(Ok(window)) => {
                    self.display.menu = Some(RowMenu { window, commands });
                    return;
                }
                Ok(Err(e)) if e.step == "SetForegroundWindow" => {}
                _ => {
                    self.menu_failed = true;
                    self.actions
                        .log
                        .write("tray popup menu drawn unavailable (RuntimeError)")
                }
            }
        }
        let _ = icon.tray.prefer_dark(matches!(
            paint::appearance(&self.c.settings),
            Appearance::Dark
        ));
        if let Some(s) = &self.display.surface
            && let Some(shown) = &s.shown
            && let Some(menu) =
                menu_window::Native::open(&rows, point, Some(shown.layout.plan.rtl), &self.actions)
        {
            self.display.native = Some((menu, commands))
        }
    }
    fn row_tick(&mut self, clock: &Clock) -> Option<Duration> {
        if let Some((native, commands)) = &self.display.native {
            let picked = native.poll()?;
            // The popup heard nothing of it: the menu's own window had the foreground.
            let left = native.left();
            let action = picked.and_then(|id| commands.get(id as usize - 1)).cloned();
            self.display.native = None;
            if let Some(a) = action {
                self.run(list(&a))
            }
            if left {
                self.hide()
            }
            return None;
        }
        let m = self.display.menu.as_mut()?;
        let Ok(Ok(wait)) = catch(|| m.window.tick(clock)) else {
            self.display.menu = None;
            self.menu_failed = true;
            self.actions
                .log
                .write("tray popup menu drawn unavailable (RuntimeError)");
            return None;
        };
        let result = m.window.take();
        let action = match result {
            Some(Outcome::Chosen(id)) => m.commands.get(id as usize - 1).cloned(),
            _ => None,
        };
        if m.window.done() {
            self.display.menu = None
        }
        if result == Some(Outcome::Left) {
            self.hide()
        } else if let Some(a) = action {
            self.run(list(&a))
        }
        wait
    }
    fn input(&mut self, event: Input, icon: &Icon, clock: &Clock) {
        let hit = |point| self.painted().and_then(|p| p.layout.hit(point));
        let press = |point| {
            self.painted()
                .map(|p| Press::at(&p.view, p.layout.hit(point)))
                .unwrap_or_default()
        };
        match event {
            Input::Lost { .. } if self.display.native.is_some() => return,
            Input::Dismiss | Input::Hide | Input::Lost { .. } | Input::Key(27) => self.hide(),
            Input::Screen => {
                self.pointer = paint::pointer();
                self.anchor = icon.rect();
                self.refresh = true;
            }
            Input::Settings => self.refresh = true,
            Input::Move(point) => {
                let now = hit(point);
                if now == self.display.hover {
                    return;
                }
                self.display.hover = now
            }
            Input::Leave => self.display.hover = None,
            Input::Button {
                point,
                right: false,
                down: true,
            } => {
                self.display.press = press(point);
                self.gate.keyboard = false;
                self.display.focus = None;
                if self.painted().is_some_and(|p| {
                    p.layout.plan.items.iter().any(|i| {
                        text(i, "kind") == "title_press" && contains(rect(i, "rect"), point)
                    })
                }) {
                    self.aside.press(clock.now().as_millis() as u64, self.held)
                }
            }
            Input::Button {
                point,
                right: false,
                down: false,
            } => {
                let target = press(point);
                if let Some(parts) = self.display.press.release(target) {
                    self.run(&parts)
                }
            }
            Input::Button {
                point,
                right: true,
                down: false,
            } => self.context(Some(point), icon, clock),
            Input::Context => self.context(None, icon, clock),
            Input::ContextAt(x, y) => {
                if let Some(at) = self.display.surface.as_ref().and_then(|s| s.last_at) {
                    self.context(Some((x - at.0, y - at.1)), icon, clock)
                }
            }
            Input::Key(9 | 38 | 40) | Input::BackTab => {
                if let Some(p) = self.painted() {
                    let reverse = matches!(event, Input::Key(38) | Input::BackTab);
                    self.display.focus = next(&p.layout.keys, self.display.focus.as_ref(), reverse);
                    self.gate.keyboard = true
                }
            }
            Input::Key(13 | 32) => {
                if let Some(key) = self.display.focus.clone() {
                    self.activate(&key)
                }
            }
            _ => return,
        }
        self.dirty = true;
    }
    fn messages(&mut self, icon: &Icon, clock: &Clock) {
        let Some(s) = &self.display.surface else {
            return;
        };
        let requests = s.layer.requests();
        let events = s.layer.take();
        for req in requests {
            if let Some(k) = self
                .display
                .surface
                .as_ref()
                .and_then(|s| s.tree.target(req.key))
            {
                match req.act {
                    Act::Press | Act::Toggle => self.activate(&k),
                    Act::Focus => {
                        self.gate.keyboard = true;
                        self.display.focus = Some(k);
                        self.dirty = true
                    }
                    _ => {}
                }
            }
        }
        for event in events {
            if !self.gate.visible {
                break;
            }
            self.input(event, icon, clock)
        }
    }
    fn start(&mut self, clock: &Clock) -> Drawn<()> {
        let title = words::say(&self.c.catalog, "tray.title", car_brand::names::NAME);
        let layer = Layer::new(Kind::Popup, &title, &self.c.locale, false)?;
        self.display.surface = Some(Layered {
            layer,
            canvas: Canvas::new(&self.c.locale, &self.c.settings, &self.c.letters)?,
            shown: None,
            picture: None,
            motion: MotionState::default(),
            tree: Tree::default(),
            fit: None,
            animated: false,
            plain: false,
            last_at: None,
            presented: false,
            opened: clock.now(),
        });
        self.dirty = true;
        self.refresh = false;
        Ok(())
    }
    fn layout(&mut self, clock: &Clock, icon: &Icon) -> Drawn<()> {
        let Some(s) = &mut self.display.surface else {
            return Ok(());
        };
        if self.refresh {
            s.canvas = Canvas::new(&self.c.locale, &self.c.settings, &self.c.letters)?;
            s.fit = None;
            self.refresh = false;
        }
        let theme = s.canvas.skin.theme();
        let seasonal = theme.design() != Design::Classic && !theme.is_contrast();
        let day = seasonal.then(icon::day).flatten();
        let aside = self
            .aside_on
            .then(|| text(&self.c.catalog, "status.aside"))
            .filter(|x| !x.is_empty());
        let Some(view) = self.model.overlay(day, aside) else {
            return Ok(());
        };
        let light = view.light().and_then(|s| s.as_str()).unwrap_or_default();
        if self.light != light {
            self.since = clock.now();
            self.light = light.into()
        }
        let point = self.pointer;
        self.anchor = icon.rect().or(self.anchor);
        let anchor = self.anchor.map(edges);
        let monitor =
            paint::screen(anchor.unwrap_or([point.0, point.1, point.0 + 1, point.1 + 1]))?;
        let base = monitor.dpi.dots() as f64 / 96.;
        let gap = round(12. * base);
        let make = |scale| {
            s.canvas.set_scale(scale);
            layout::layout(&view, scale, &self.c.locale, &s.canvas)
        };
        let layout = layout::fitted(
            &mut s.fit,
            base,
            s.canvas.text_scale(),
            [monitor.work.w - 2 * gap, monitor.work.h - 2 * gap],
            make,
        );
        let focus = &self.display.focus;
        if focus.as_ref().is_some_and(|k| !layout.keys.contains(k)) {
            self.display.focus = None
        }
        if self.gate.keyboard && self.display.focus.is_none() {
            self.display.focus = layout.keys.first().cloned()
        }
        let body = if s.plain {
            Pixels::new(0, 0, layout.plan.size[0], layout.plan.size[1])
        } else {
            pixels(layout.plan.card)
        };
        let (x, y, _) = placement::place(
            (body.w.into(), body.h.into()),
            edges(monitor.work).map(i64::from),
            edges(monitor.whole).map(i64::from),
            anchor.map(|a| a.map(i64::from)),
            Some((point.0.into(), point.1.into())),
            gap.into(),
        );
        let origin = (x as i32 - body.x, y as i32 - body.y);
        let menus = self
            .model
            .field
            .as_ref()
            .map(|f| f.menus.clone())
            .unwrap_or_default();
        s.shown = Some(Painted {
            layout,
            view,
            origin,
            menus,
        });
        self.dirty = false;
        Ok(())
    }
    fn render(&mut self, clock: &Clock, icon: &Icon) -> Drawn<Option<Duration>> {
        let now = clock.now();
        let ms = now.as_millis() as u64;
        self.messages(icon, clock);
        let menu = self.row_tick(clock);
        if !self.gate.visible {
            return Ok(None);
        }
        let held = clock.motion() != Motion::All;
        let aside = self.aside.shown(ms);
        let sweep = self.aside.sweep(ms).filter(|_| !held);
        let second = now >= self.check;
        if second {
            self.check = now + Duration::from_secs(1)
        }
        let rebuild =
            self.dirty || self.refresh || second || self.held != held || self.aside_on != aside;
        self.held = held;
        self.aside_on = aside;
        if rebuild {
            self.layout(clock, icon)?
        }
        let Some(s) = self.display.surface.as_mut() else {
            return Ok(None);
        };
        s.presented = false;
        let Some(shown) = &s.shown else {
            return Ok(menu);
        };
        let plan = &shown.layout.plan;
        let scene = plan.items.iter().any(|v| text(v, "kind") == "scene") && !held;
        let ui = Interaction {
            hover: self.display.hover.clone(),
            down: self.display.press.down.clone(),
            focus: self.display.focus.clone().filter(|_| self.gate.keyboard),
        };
        let theme = s.canvas.skin.theme();
        s.motion.follow(clock, plan, &ui, theme);
        let moving = s.motion.moving(clock);
        let animate = moving || scene || sweep.is_some();
        let settling = std::mem::replace(&mut s.animated, animate);
        if rebuild || s.picture.is_none() || animate || settling {
            let frame = Frame {
                lone: false,
                ui: &ui,
                motion: &s.motion,
                scene_ms: if held { 0. } else { ms as f64 },
                sweep,
                locale: &self.c.locale,
            };
            let mut pix = s
                .canvas
                .paint(plan, clock, |p| frame.paint(&s.canvas, plan, p))?;
            let halo = Halo::keep(plan, &mut pix);
            s.picture = Some((pix, halo));
        }
        let (picture, halo) = s.picture.as_mut().expect("painted");
        let glow = halo.draw(picture, theme, now.saturating_sub(self.since), held);
        let (alpha, below, opening) =
            opening(now.saturating_sub(s.opened), plan.scale, held || s.plain);
        let at = (shown.origin.0, shown.origin.1 + below);
        let mut body = pixels(plan.card);
        body.x += at.0;
        body.y += at.1;
        s.layer.body(body);
        if s.last_at.replace(at) != Some(at) || rebuild {
            let (tree, focus) = s.tree.build(
                &shown.view,
                &shown.layout,
                &self.c.catalog,
                crate::access::WHOLE,
                ui.focus.as_ref(),
            );
            s.layer.update(tree, focus)
        }
        if s.plain {
            s.presented = s.layer.plain_popup(
                picture,
                at,
                theme.colour(car_ui::theme::Token::Canvas),
                matches!(theme.appearance(), Appearance::Dark),
            )?;
        } else if let Err(e) = s.layer.show(picture, at, alpha) {
            if e.step != "UpdateLayeredWindow" {
                return Err(e);
            }
            self.actions
                .log
                .write("tray popup card window unavailable (UpdateLayeredWindow)");
            s.plain = true;
            self.dirty = true;
            return Ok(Some(Duration::ZERO));
        } else {
            s.presented = alpha > 0;
        }
        let mut wait = self.check.saturating_sub(now);
        if opening || moving {
            wait = wait.min(Duration::from_millis(16))
        } else if glow || scene || sweep.is_some() {
            wait = wait.min(BREATH)
        }
        Ok(Some(menu.map_or(wait, |d| d.min(wait))))
    }
}
pub(crate) fn opening(age: Duration, scale: f64, held: bool) -> (u8, i32, bool) {
    if held || age >= TRANSITION {
        return (255, 0, false);
    }
    let a = car_brand::ease(age.as_secs_f64() / TRANSITION.as_secs_f64());
    (
        round(255. * a) as u8,
        round(round(4. * scale).max(1) as f64 * (1. - a)),
        true,
    )
}
impl Popup for Window {
    fn visible(&self) -> bool {
        self.gate.visible
    }
    fn pending(&self) -> bool {
        self.gate.pending.is_some()
    }
    fn attention(&self) -> bool {
        self.model.field.as_ref().is_some_and(|f| f.attention)
    }
    fn openings(&self) -> u64 {
        self.gate.count
    }
    fn open(&mut self, why: Open, anchor: Option<Pixels>) -> Drawn<()> {
        self.anchor = anchor;
        self.pointer = paint::pointer();
        self.gate.open(why, self.epoch.elapsed());
        if !self.gate.visible || self.gate.pending.is_some() {
            self.reset()
        }
        Ok(())
    }
    fn hide(&mut self) {
        self.gate.hide(self.epoch.elapsed());
        self.reset()
    }
    fn settle(&mut self, clock: &Clock, icon: &Icon) {
        self.row_tick(clock);
        self.messages(icon, clock)
    }
    fn strings(&mut self, c: &Content) {
        self.c = c.clone();
        self.refresh = true
    }
    fn settings(&mut self, v: &Value) {
        self.c.settings = v.clone();
        self.refresh = true;
        if let Some(menu) = &mut self.display.menu {
            menu.window.follow_settings(v)
        }
    }
    fn snapshot(&mut self, v: &Value) {
        self.replies();
        let loading = self.visible() && self.model.field.as_ref().is_some_and(|f| !f.read);
        if self.model.display_snapshot(v) {
            if loading {
                if self.model.field.as_ref().is_some_and(|f| f.read) {
                    self.gate.count += 1;
                } else {
                    self.model.loading(&self.c.catalog);
                }
            }
            self.dirty = true;
            let view = get(v, "view");
            if view == &Value::Null || !text(view, "error").is_empty() {
                self.display.menu = None;
                self.display.native = None;
                self.display.press = Press::default();
                self.display.focus = None;
                self.display.hover = None;
                if let Some(s) = &mut self.display.surface {
                    s.shown = None;
                }
            }
        }
    }
    fn tick(&mut self, clock: &Clock, icon: &Icon) -> Drawn<(Option<Duration>, bool)> {
        self.replies();
        let now = self.epoch.elapsed();
        if self.pending() && self.model.field.as_ref().is_none_or(|f| !f.read) {
            // Give Escape and deactivation a window immediately, even before discovery.
            self.model.loading(&self.c.catalog);
            self.gate.pending = None;
            self.gate.visible = true;
            self.start(clock)?;
        } else if self.gate.present(self.model.field.as_ref(), now) {
            self.start(clock)?
        }
        if !self.visible() {
            return Ok((
                self.gate.pending.filter(|at| *at > now).map(|at| at - now),
                false,
            ));
        }
        let wait = self.render(clock, icon)?;
        let presented = self.display.surface.as_ref().is_some_and(|s| s.presented);
        Ok((
            wait,
            presented && self.model.field.as_ref().is_some_and(|f| f.read),
        ))
    }
}

#[cfg(test)]
mod ledger;
