//! One nonactivating notification. Rebuilding after a monitor or text
//! change leaves the notice id, elapsed time and motion in its stack slot.
#[cfg(test)]
use crate::stage::Layer;
use crate::{
    access::{self, ROOT, node},
    cards::Slot,
    draw::{Frame, Interaction, MotionState},
    halo::Halo,
    icon::{self, Icon},
    layers::Layers,
    paint::{self, Canvas},
    plan::*,
    popup::layout::lines,
    pump::Actions,
    wire::*,
    words::flag,
};
use car_machine::json::Value;
#[cfg(not(test))]
use car_platform::ui::tray::layer::Layer;
use car_platform::ui::{
    access::{Act, Live, Press, Role},
    tray::{
        layer::{Input, Kind},
        notice,
    },
};
use car_surface::notice_card as model;
use car_ui::{
    clock::{BREATH, Clock},
    theme::Design,
};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Screen {
    pub work: BoxPx,
    pub whole: BoxPx,
    pub anchor: Option<BoxPx>,
    pub dpi: f64,
}
impl Screen {
    pub fn read(icon: &Icon) -> Result<Self, ()> {
        let anchor = icon.rect().or_else(notice::corner).map(edges);
        let monitor = paint::screen(anchor.unwrap_or([0, 0, 1, 1])).map_err(|_| ())?;
        Ok(Self {
            anchor,
            work: edges(monitor.work),
            whole: edges(monitor.whole),
            dpi: monitor.dpi.dots() as f64,
        })
    }
    pub fn scale(&self, text: f64) -> f64 {
        let [l, t, r, b] = self.work;
        let base = self.dpi / 96.;
        base * text
            .min((r - l) as f64 * 0.5 / (model::card_width() as f64 * base))
            .min((b - t) as f64 * 0.5 / (model::USUAL_HEIGHT as f64 * base))
            .max(1.)
    }
}
pub fn layout(view: &Value, scale: f64, m: &dyn Measure) -> Option<Value> {
    let Value::Object(map) = view else {
        return None;
    };
    let ko = text(view, "locale") == "ko";
    model::layout(map, &scale.into(), &|role, s, w, wrap| {
        let (a, b) = if ko && wrap {
            m.size(role, &lines(m, role, s, w as i32), w as i32, true)
        } else {
            m.size(role, s, w as i32, wrap)
        };
        (a.into(), b.into())
    })
    .ok()
}
pub(crate) fn plan(raw: &Value) -> Option<Plan> {
    let [w, h] = list(get(raw, "size")) else {
        return None;
    };
    let targets = list(get(raw, "targets"))
        .iter()
        .filter_map(|pair| {
            let [key, r] = list(pair) else { return None };
            let index = number(list(key).get(1)?)? as usize;
            let a = list(r);
            if a.len() != 4 {
                return None;
            }
            Some((
                index,
                std::array::from_fn(|i| number(&a[i]).unwrap_or_default() as i32),
            ))
        })
        .collect();
    Some(Plan {
        scale: number(get(raw, "scale"))?,
        size: [number(w)? as i32, number(h)? as i32],
        card: rect(raw, "card"),
        items: list(get(raw, "items")).to_vec(),
        targets,
        rtl: flag(raw, "rtl"),
    })
}
fn action(i: usize) -> Value {
    Value::Array(vec!["action".into(), (i as u64).into()])
}
fn click(vm: &Value, i: Option<usize>) -> Option<Action> {
    let uri = match i {
        Some(index) => text(list(get(vm, "actions")).get(index)?, "uri"),
        None => text(vm, "click"),
    };
    (!uri.is_empty()).then(|| Action::NoticeAction(uri.to_owned()))
}
fn tree(plan: &Plan, vm: &Value, at: (i32, i32)) -> Vec<car_platform::ui::access::Node<'static>> {
    let title = ["product", "title", "line", "origin", "chip"]
        .map(|k| text(vm, k))
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let mut root = node(ROOT, Role::Dialog, &title, plan.card, at);
    root.said.live = Live::Polite;
    if click(vm, None).is_some() {
        root.said.press = Some(Press)
    }
    let mut nodes = vec![root];
    for &(i, r) in &plan.targets {
        if let Some(a) = list(get(vm, "actions")).get(i) {
            let mut button = node(
                car_platform::ui::access::Key(i as u64 + 2),
                Role::Button,
                text(a, "label"),
                r,
                at,
            );
            button.said.press = Some(Press);
            nodes.push(button)
        }
    }
    nodes
}
#[cfg(not(test))]
fn allowed() -> bool {
    use car_surface::notice_presence::{Answers, card_allowed};
    let found = car_platform::presence::snapshot(Some(car_surface::notify::aumid()));
    let int = |v: Option<i32>| v.map_or(Value::Null, Value::from);
    let flag = |v: Option<bool>| v.map_or(Value::Null, Value::Bool);
    card_allowed(&Answers {
        setting: true.into(),
        tray_present: true.into(),
        notification_state: int(found.notification_state),
        notification_mode: int(found.notification_mode),
        app_notifications: int(found.app_notifications),
        screen_reader: flag(found.screen_reader),
        remote_session: flag(found.remote_session),
        session_locked: flag(found.session_locked),
    })
}
#[cfg(test)]
fn allowed() -> bool {
    crate::stage::presence::ALLOWED.get()
}

struct Picture {
    layers: Layers,
    halo: Halo,
}
pub(crate) struct Card {
    layer: Layer,
    vm: Value,
    letters: String,
    canvas: Canvas,
    plan: Plan,
    picture: Option<Picture>,
    born: f64,
    ui: Interaction,
    motion: MotionState,
    dirty: bool,
    animated: bool,
    pub reduced: bool,
    last: Option<(i32, i32, u8, i64, i32)>,
    next_light: f64,
    breath: bool,
    suspended: bool,
    reply: Option<std::sync::mpsc::Receiver<Value>>,
}
impl Card {
    pub(crate) fn suspended(&self) -> bool {
        self.suspended
    }
    pub(crate) fn suspend(&mut self) {
        self.suspended = true;
        self.layer.hide_card();
        self.last = None;
        self.dirty = true;
    }
    pub(crate) fn awaiting_reply(&self) -> bool {
        self.reply.is_some()
    }
    pub fn new(notice: &Value, screen: Screen, icon: &Icon, now: f64) -> Result<Self, ()> {
        let vm = get(notice, "view").clone();
        let letters = text(notice, "letters").to_owned();
        let (canvas, plan, reduced) = Self::prepare(&vm, screen, icon, &letters)?;
        let layer = Layer::new(
            Kind::Card,
            text(notice, "title"),
            text(&vm, "locale"),
            false,
        )
        .map_err(|_| ())?;
        Ok(Self {
            layer,
            vm,
            letters,
            canvas,
            plan,
            picture: None,
            born: now,
            ui: Interaction::default(),
            motion: MotionState::default(),
            dirty: true,
            animated: false,
            reduced,
            last: None,
            next_light: now,
            breath: false,
            suspended: false,
            reply: None,
        })
    }
    fn prepare(
        vm: &Value,
        screen: Screen,
        icon: &Icon,
        letters: &str,
    ) -> Result<(Canvas, Plan, bool), ()> {
        let c = Canvas::new(text(vm, "locale"), &icon.content.settings, letters).map_err(|_| ())?;
        let reduced = icon.content.reduced() || icon.held() || c.skin.theme().is_contrast();
        let scale = screen.scale(c.text_scale());
        c.set_scale(scale);
        let mut shown = vm.clone();
        if c.skin.theme().design() != Design::Classic
            && !c.skin.theme().is_contrast()
            && let Some(day) = icon::day()
        {
            set(&mut shown, "scene", day)
        }
        let raw = layout(&shown, scale, &c).ok_or(())?;
        let plan = plan(&raw).ok_or(())?;
        Ok((c, plan, reduced))
    }
    pub fn resize(&mut self, screen: Screen, icon: &Icon) -> Result<(), ()> {
        (self.canvas, self.plan, self.reduced) =
            Self::prepare(&self.vm, screen, icon, &self.letters)?;
        self.picture = None;
        self.last = None;
        self.dirty = true;
        self.ui = Interaction::default();
        self.motion = MotionState::default();
        Ok(())
    }
    pub fn size(&self) -> (i64, i64) {
        (self.plan.size[0].into(), self.plan.size[1].into())
    }
    fn hit(&self, p: (i32, i32)) -> Option<usize> {
        let d = self.picture.as_ref()?.layers.pad;
        self.plan.hit((p.0 - d, p.1 - d))
    }
    fn redraw(&mut self, clock: &Clock) -> Result<(), ()> {
        let frame = Frame {
            lone: false,
            ui: &self.ui,
            motion: &self.motion,
            scene_ms: 0.,
            sweep: None,
            locale: text(&self.vm, "locale"),
        };
        let mut body = self
            .canvas
            .paint(&self.plan, clock, |p| {
                frame.paint(&self.canvas, &self.plan, p)
            })
            .map_err(|_| ())?;
        let halo = Halo::keep(&self.plan, &mut body);
        if let Some(pic) = self.picture.as_mut() {
            pic.layers.body = body;
            pic.halo = halo
        } else {
            self.picture = Some(Picture {
                layers: Layers::new(&self.canvas, &self.plan, body).map_err(|_| ())?,
                halo,
            })
        }
        Ok(())
    }
}
impl Slot<Card> {
    fn clicked(&mut self, actions: &Actions, now: f64, request: Option<Action>) {
        use car_surface::notice_uris::{parse_cancel_uri, parse_power_stop_uri};
        if self.clicked || self.body.reply.is_some() {
            return;
        }
        if let Some(Action::NoticeAction(uri)) = &request {
            let value = Value::from(uri.as_str());
            if parse_cancel_uri(&value).is_some() || parse_power_stop_uri(&value).is_some() {
                let (tx, rx) = std::sync::mpsc::channel();
                self.body.reply = Some(rx);
                self.motion.hold_left = model::UNTIL_CLICKED;
                self.seen = true;
                actions.ask(Action::NoticeAction(uri.clone()), move |v| {
                    let _ = tx.send(v);
                });
                return;
            }
        }
        if self.take_click(now)
            && let Some(a) = request
        {
            actions.post(a)
        }
    }
    pub fn messages(&mut self, actions: &Actions, now: f64) -> bool {
        use std::sync::mpsc::TryRecvError;
        let mut refresh = false;
        if let Some(rx) = &self.body.reply {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                result => {
                    self.body.reply = None;
                    let reply = result.unwrap_or(Value::Null);
                    if flag(&reply, "ok")
                        && matches!(
                            text(&reply, "result"),
                            "cancelled" | "already_finished" | "stopped" | "ignored"
                        )
                    {
                        self.take_click(now);
                    } else {
                        let words = car_words::l10n::catalog(text(&self.body.vm, "locale"));
                        if let Some(line) = words.get("action.failed") {
                            set(&mut self.body.vm, "line", line.as_str());
                        }
                        refresh = true;
                    }
                }
            }
        }
        for req in self.body.layer.requests() {
            if req.act == Act::Press
                && let Some(a) = click(&self.body.vm, access::index(req.key))
            {
                self.clicked(actions, now, Some(a))
            }
        }
        for event in self.body.layer.take() {
            let c = &mut self.body;
            match event {
                Input::Settings | Input::Screen => refresh = true,
                Input::Move(p) => {
                    self.hover = true;
                    let target = c.hit(p).map(action);
                    if c.ui.hover != target {
                        c.ui.hover = target;
                        c.dirty = true
                    }
                }
                Input::Leave => {
                    self.hover = false;
                    c.ui.hover = None;
                    c.ui.down = None;
                    c.dirty = true
                }
                Input::Button {
                    right: false,
                    point,
                    down: true,
                } => {
                    c.ui.down = Some(c.hit(point).map_or(Value::Null, action));
                    c.dirty = true
                }
                Input::Button {
                    right: false,
                    point,
                    down: false,
                } => {
                    let target = c.hit(point);
                    let pressed = c.ui.down.take();
                    c.dirty = true;
                    if pressed == Some(target.map_or(Value::Null, action)) {
                        let request = click(&c.vm, target);
                        self.clicked(actions, now, request)
                    }
                }
                Input::Button {
                    right: true,
                    down: false,
                    ..
                }
                | Input::Dismiss => self.clicked(actions, now, None),
                _ => {}
            }
        }
        refresh
    }
    pub fn present(&mut self, clock: &Clock, now: f64) -> Result<Option<Duration>, ()> {
        let reduced = clock.motion() != car_ui::clock::Motion::All
            || self.body.canvas.skin.theme().is_contrast();
        if self.body.reduced != reduced {
            self.body.reduced = reduced;
            self.motion.reduced = reduced;
            self.body.dirty = true;
        }
        let frame = self.motion.frame(now).map_err(|_| ())?;
        if self.motion.gone() {
            return Ok(None);
        }
        let pos = self.motion.place(now).ok_or(())?;
        let vector = model::rise_vector(&self.edge.into()).map_err(|_| ())?;
        let c = &mut self.body;
        let offset = round(frame.offset * c.plan.scale);
        let at = (
            pos[0] as i32 + vector.0 as i32 * offset,
            pos[1] as i32 + vector.1 as i32 * offset,
        );
        let alpha = round(frame.alpha * 255.) as u8;
        let key = (
            at.0,
            at.1,
            alpha,
            model::depth_level(frame.depth),
            round(frame.scale * 10000.),
        );
        let theme = c.canvas.skin.theme();
        c.motion.follow(clock, &c.plan, &c.ui, theme);
        let moving = c.motion.moving(clock);
        let settling = std::mem::replace(&mut c.animated, moving);
        let repaint = c.dirty || moving || settling;
        if repaint {
            c.redraw(clock)?;
            c.dirty = false
        }
        let pic = c.picture.as_mut().ok_or(())?;
        let light = repaint || c.breath && now >= c.next_light;
        if light {
            c.breath = pic.halo.draw(
                &mut pic.layers.body,
                c.canvas.skin.theme(),
                Duration::from_secs_f64((now - c.born).max(0.) / 1000.),
                c.reduced,
            );
            c.next_light = now + model::BREATH_FRAME_MS as f64;
        }
        if light || c.last != Some(key) {
            pic.layers
                .compose(&c.canvas, clock, &c.plan, frame)
                .map_err(|_| ())?;
            let mut body = pixels(c.plan.card);
            body.x += at.0;
            body.y += at.1;
            c.layer.body(body);
            let pad = pic.layers.pad;
            // A delayed entrance may still be transparent when the host first paints.
            if (!self.seen || c.suspended) && alpha > 0 && !allowed() {
                return Err(());
            }
            if c.last.is_none_or(|k| (k.0, k.1) != at) {
                c.layer.update(tree(&c.plan, &c.vm, (pad, pad)), None)
            }
            c.layer
                .show(&pic.layers.joined, (at.0 - pad, at.1 - pad), alpha)
                .map_err(|_| ())?;
            c.last = Some(key);
            if alpha > 0 {
                c.suspended = false;
            }
        }
        // The last two frames can have identical rounded layer keys.
        if frame.alpha >= 1. {
            self.seen = true;
        }
        if self.motion.moving(now) || moving {
            return Ok(Some(Duration::from_millis(model::FRAME_MS as u64)));
        }
        let wait = self
            .motion
            .wait_ms(now)
            .map(|v| Duration::from_millis(v as u64 + 1));
        Ok(wait.into_iter().chain(c.breath.then_some(BREATH)).min())
    }
}

#[test]
fn only_the_chosen_uri_goes_to_the_core() {
    let vm = decode(r#"{"click":"face","actions":[{"uri":"first"},{"uri":"second"}]}"#);
    assert_eq!(click(&vm, None), Some(Action::NoticeAction("face".into())));
    assert_eq!(
        click(&vm, Some(1)),
        Some(Action::NoticeAction("second".into()))
    );
    assert_eq!(click(&vm, Some(2)), None);
}

#[cfg(test)]
mod ledger;
