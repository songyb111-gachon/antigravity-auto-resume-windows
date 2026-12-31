//! Handles belong to this one stream. The picture code cannot make a Layer,
//! look up a real monitor or request any of the watcher's actions.
use super::*;
use crate::{
    card,
    draw::{self, Frame, Interaction, MotionState},
    halo::Halo,
    layers::Layers,
    paint::Canvas,
    tip_card,
    words::flag,
};
use car_brand::{data::Num, light::Glow};
use car_platform::ui::{Colour, Drawn, edge::layer::Picture};
use car_surface::notice_card as model;
use car_ui::{
    clock::Clock,
    theme::{Appearance, Design},
};
use std::{collections::HashMap, time::Duration};

fn drawn<T>(r: Drawn<T>) -> Answer<T> {
    r.map_err(|e| format!("{} ({})", e.step, e.code))
}
fn optional(v: &Value) -> Option<Value> {
    (*v != Value::Null).then(|| v.clone())
}
fn moment(ms: f64) -> Clock {
    Clock::at_moment(Duration::try_from_secs_f64(ms / 1000.).unwrap_or_default())
}
fn appearance(args: &Value) -> Appearance {
    if flag(args, "contrast") {
        Appearance::Contrast(geometry::system(get(args, "system")))
    } else if text(args, "theme") == "dark" {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}
fn canvas(args: &Value, locale: &str, letters: &str, pinned: Option<&str>) -> Answer<Canvas> {
    drawn(Canvas::fixed(
        locale,
        appearance(args),
        Design::named(text(args, "design")).unwrap_or_default(),
        1.,
        letters,
        pinned,
    ))
}
fn glow(v: &Value) -> Option<Glow> {
    Some(Glow {
        dim: number(get(v, "dim"))?,
        opacity: number(get(v, "opacity"))?,
        spread: number(get(v, "spread"))?,
        arc: number(get(v, "arc")).map(Num::F),
    })
}
fn interaction(a: &Value) -> Interaction {
    Interaction {
        hover: optional(get(a, "hover")),
        down: optional(get(a, "pressed")),
        focus: optional(get(a, "focus")),
    }
}
fn pixels(pic: &mut Picture, files: &mut Pictures) -> Answer<Json> {
    let (w, h) = pic.size();
    files.hand(pic.bytes(), w as u32, h as u32)
}
struct Layout {
    owner: i32,
    plan: Plan,
    locale: String,
    tip: bool,
}
struct Image {
    pic: Picture,
    halo: Halo,
    plan: i32,
}
struct Renderer {
    look: Value,
    image: Option<Image>,
}
#[derive(Default)]
pub(super) struct Session {
    pub(super) pinned: Option<String>,
    next: i32,
    renderers: HashMap<i32, Renderer>,
    plans: HashMap<i32, Layout>,
    cards: HashMap<i32, Notice>,
}
fn paint(
    c: &Canvas,
    layout: &Layout,
    ui: &Interaction,
    args: &Value,
    lone: bool,
) -> Answer<Picture> {
    let plan = &layout.plan;
    let scene_ms = number(get(args, "scene_ms")).unwrap_or_default();
    let clock = moment(scene_ms);
    let mut motion = MotionState::default();
    motion.follow(&clock, plan, ui, c.skin.theme());
    motion.recorded(args)?;
    let frame = Frame {
        ui,
        motion: &motion,
        scene_ms,
        sweep: None,
        locale: &layout.locale,
        lone,
    };
    drawn(c.paint(plan, &clock, |p| {
        if layout.tip {
            tip_card::draw(c, plan, p)
        } else {
            frame.paint(c, plan, p)
        }
    }))
}
impl Session {
    fn id(&mut self) -> i32 {
        self.next += 1;
        self.next
    }
    pub(super) fn call(&mut self, name: &str, args: &Value, files: &mut Pictures) -> Answer<Json> {
        match name {
            "objects" => {
                return Ok(Json::from(
                    self.renderers.len() + self.plans.len() + self.cards.len(),
                ));
            }
            "open_renderer" => {
                let id = self.id();
                self.renderers.insert(
                    id,
                    Renderer {
                        look: args.clone(),
                        image: None,
                    },
                );
                return json(&object([("renderer", id.into())]));
            }
            "close" => {
                let id = n(get(args, "handle"));
                if self.renderers.remove(&id).is_some() {
                    self.plans.retain(|_, plan| plan.owner != id);
                }
                self.plans.remove(&id);
                self.cards.remove(&id);
                return Ok(Json::Null);
            }
            "open_card" => {
                let card = Notice::new(args, self.pinned.as_deref())?;
                let id = self.id();
                let result = object([
                    ("card", id.into()),
                    ("size", array(card.layout.plan.size)),
                    ("margin", card.layers.pad.into()),
                    ("plan", card.dump.clone()),
                    ("vm", card.vm.clone()),
                ]);
                self.cards.insert(id, card);
                return json(&result);
            }
            "card_motion" | "card_set" | "card_redraw" | "card_light" | "card_paint"
            | "card_layers" => {
                return self
                    .cards
                    .get_mut(&n(get(args, "card")))
                    .ok_or("card")?
                    .call(name, args, files);
            }
            _ => {}
        }
        let r = self
            .renderers
            .get_mut(&n(get(args, "renderer")))
            .ok_or("renderer")?;
        for key in ["theme", "design", "contrast", "lone", "letters"] {
            if let Some(val) = optional(get(args, key)) {
                set(&mut r.look, key, val)
            }
        }
        if matches!(name, "layout" | "tip_layout") {
            let locale = text(args, "locale");
            let c = canvas(
                &r.look,
                locale,
                text(&r.look, "letters"),
                self.pinned.as_deref(),
            )?;
            c.set_scale(scale(args)?);
            let tip = name == "tip_layout";
            let (plan, dump) = if tip {
                let plan = cases::tip_plan(args, &c)?;
                let dump = plan.json(true);
                (plan, dump)
            } else {
                let l = cases::popup_plan(args, &c)?;
                let dump = l.json();
                (l.plan, dump)
            };
            drawn(c.check(()))?;
            let id = self.id();
            self.plans.insert(
                id,
                Layout {
                    owner: n(get(args, "renderer")),
                    plan,
                    locale: locale.into(),
                    tip,
                },
            );
            return json(&object([("plan", id.into()), ("dump", dump)]));
        }
        if name == "pixels" {
            let mut answer = pixels(&mut r.image.as_mut().ok_or("no drawing")?.pic, files)?;
            answer["width"] = Json::Null;
            answer["height"] = Json::Null;
            return Ok(answer);
        }
        let id = n(get(args, "plan"));
        let layout = self.plans.get(&id).ok_or("plan")?;
        let c = canvas(
            &r.look,
            &layout.locale,
            text(&r.look, "letters"),
            self.pinned.as_deref(),
        )?;
        c.set_scale(layout.plan.scale);
        match name {
            "draw" | "draw_tip" | "draw_halo" | "draw_tip_light" => {
                if matches!(name, "draw" | "draw_tip") {
                    let mut pic =
                        paint(&c, layout, &interaction(args), args, flag(&r.look, "lone"))?;
                    let halo = Halo::keep(&layout.plan, &mut pic);
                    r.image = Some(Image {
                        pic,
                        halo,
                        plan: id,
                    });
                }
                let image = r
                    .image
                    .as_mut()
                    .filter(|i| i.plan == id)
                    .ok_or("no drawing for plan")?;
                image
                    .halo
                    .frame(&mut image.pic, c.skin.theme(), glow(get(args, "frame")));
                if name == "draw" {
                    Ok(Json::Null)
                } else {
                    json(&object([("rows", array(image.halo.rows()))]))
                }
            }
            "face_colours" => {
                let i = layout
                    .plan
                    .items
                    .get(n(get(args, "index")) as usize)
                    .ok_or("index")?;
                let state = text(args, "state");
                json(&tuple(
                    draw::colours(
                        c.skin.theme(),
                        flag(i, "primary"),
                        state == "busy",
                        state == "pressed",
                        state == "hover",
                    )
                    .map(rgb),
                ))
            }
            "card_still" => {
                let pic = &mut r
                    .image
                    .as_mut()
                    .filter(|i| i.plan == id)
                    .ok_or("no drawing for plan")?
                    .pic;
                let pad = number(get(args, "pad")).map(|v| v as i32);
                let mut still = drawn(crate::layers::still(&c, &layout.plan, pic, pad))?;
                pixels(&mut still, files)
            }
            _ => Err(format!("no call is named {name}")),
        }
    }
}
fn rgb(c: Colour) -> Value {
    array([c.r.into(), c.g.into(), c.b.into()])
}

struct Notice {
    vm: Value,
    dump: Value,
    canvas: Canvas,
    layout: Layout,
    ui: Interaction,
    layers: Layers,
    halo: Halo,
    idle: Option<(Picture, Halo)>,
    motion: model::CardMotion,
    born: f64,
    breathed: f64,
    edge: String,
    frame: model::Frame,
}
impl Notice {
    fn new(a: &Value, pinned: Option<&str>) -> Answer<Self> {
        let look = get(a, "drawn");
        let mut vm = get(a, "vm").clone();
        let locale = text(&vm, "locale").to_owned();
        let c = canvas(look, &locale, text(a, "letters"), pinned)?;
        let theme = c.skin.theme();
        if !theme.is_contrast()
            && theme.design() != Design::Classic
            && let Some(day) = optional(get(look, "day"))
        {
            set(&mut vm, "scene", day)
        }
        let work = bounds(get(a, "work")).ok_or("work")?;
        let screen = card::Screen {
            work,
            whole: work,
            anchor: None,
            dpi: number(get(a, "dpi")).ok_or("dpi")?,
        };
        let scale = screen.scale(number(get(look, "text")).unwrap_or(1.));
        if !(0.05..=32.).contains(&scale) {
            return Err("card scale".into());
        }
        c.set_scale(scale);
        let dump = card::layout(&vm, scale, &c).ok_or("card layout")?;
        let plan = card::plan(&dump).ok_or("card plan")?;
        let layout = Layout {
            owner: 0,
            plan,
            locale,
            tip: false,
        };
        let ui = Interaction::default();
        let mut body = paint(&c, &layout, &ui, &Value::Null, true)?;
        let halo = Halo::keep(&layout.plan, &mut body);
        let born = number(get(a, "now")).unwrap_or_default();
        let hold = if flag(a, "stays") {
            model::UNTIL_CLICKED
        } else {
            number(get(a, "hold")).unwrap_or(model::HOLD_MS)
        };
        let motion = model::CardMotion::new(born, hold, flag(look, "reduced"), None);
        halo.draw(&mut body, theme, Duration::ZERO, motion.reduced);
        let layers = drawn(Layers::new(&c, &layout.plan, body))?;
        Ok(Self {
            vm,
            dump,
            canvas: c,
            layout,
            ui,
            layers,
            halo,
            idle: None,
            motion,
            born,
            breathed: born,
            edge: "bottom".into(),
            frame: model::SETTLED,
        })
    }
    fn light(&mut self, ms: f64) {
        self.halo.draw(
            &mut self.layers.body,
            self.canvas.skin.theme(),
            Duration::try_from_secs_f64((ms - self.born) / 1000.).unwrap_or_default(),
            self.motion.reduced,
        );
    }
    fn call(&mut self, name: &str, a: &Value, files: &mut Pictures) -> Answer<Json> {
        let ms = number(get(a, "ms")).unwrap_or_default();
        match name {
            "card_motion" => {
                self.born = number(get(a, "born")).ok_or("born")?;
                let (x, y) = point(get(a, "place")).ok_or("place")?;
                self.motion = model::CardMotion::new(
                    self.born,
                    number(get(a, "hold")).ok_or("hold")?,
                    false,
                    Some(vec![x.into(), y.into()]),
                );
                if let Some(t) = number(get(a, "leave")) {
                    self.motion.retire(t, false)?
                }
            }
            "card_set" => {
                if let Value::Object(map) = a {
                    if map.contains_key("hover") {
                        self.ui.hover = optional(get(a, "hover"))
                    }
                    if map.contains_key("pressed") {
                        self.ui.down = optional(get(a, "pressed"))
                    }
                    if map.contains_key("edge") {
                        self.edge = text(a, "edge").into()
                    }
                    if let Some(t) = number(get(a, "breathed")) {
                        self.breathed = t
                    }
                }
            }
            "card_redraw" => {
                // Keep the first idle face on this card. Repainting the text when
                // the pointer leaves can change glyph edges far from the button.
                if self.ui.hover.is_none() && self.ui.down.is_none() {
                    if let Some((body, halo)) = self.idle.take() {
                        self.layers.body = body;
                        self.halo = halo;
                    }
                } else {
                    let mut body = paint(&self.canvas, &self.layout, &self.ui, &Value::Null, true)?;
                    let halo = Halo::keep(&self.layout.plan, &mut body);
                    let previous = (
                        std::mem::replace(&mut self.layers.body, body),
                        std::mem::replace(&mut self.halo, halo),
                    );
                    let _ = self.idle.get_or_insert(previous);
                }
                self.light(self.breathed);
            }
            "card_light" => {
                self.light(ms);
                let [t, b] = self.halo.rows();
                let w = self.layout.plan.size[0];
                let band = files.hand(
                    &self.layers.body.bytes()[(t * w * 4) as usize..(b * w * 4) as usize],
                    w as u32,
                    (b - t) as u32,
                )?;
                let mut result = json(&object([("rows", array([t, b]))]))?;
                result["band"] = band;
                return Ok(result);
            }
            "card_paint" => {
                let f = self.motion.frame(ms)?;
                self.frame = f;
                let pos = self.motion.place(ms).unwrap_or_else(|| vec![0, 0]);
                let (dx, dy) = model::rise_vector(&self.edge.as_str().into())?;
                let step = i64::from(round(f.offset * self.layout.plan.scale));
                let (x, y) = (pos[0] + dx * step, pos[1] + dy * step);
                drawn(
                    self.layers
                        .compose(&self.canvas, &moment(ms), &self.layout.plan, f),
                )?;
                let level = model::depth_level(f.depth);
                let alpha = (f.alpha * 1000.).round_ties_even() / 1000.;
                let scale = (f.scale * 10000.).round_ties_even() / 10000.;
                let key = format!("{x},{y},{alpha},{scale},{level}");
                return json(&object([
                    ("frame", frame(f)),
                    ("x", x.into()),
                    ("y", y.into()),
                    ("key", key.into()),
                    ("margin", self.layers.pad.into()),
                    ("gone", self.motion.gone().into()),
                ]));
            }
            "card_layers" => {
                let (mut body, mut shadow) = drawn(self.layers.split(self.frame.scale))?;
                let mut result = json(&object([]))?;
                result["body"] = pixels(&mut body, files)?;
                result["shadow"] = pixels(&mut shadow, files)?;
                return Ok(result);
            }
            _ => return Err(name.into()),
        }
        Ok(Json::Null)
    }
}
pub(super) fn frame(f: model::Frame) -> Value {
    object([
        ("alpha", f.alpha.into()),
        ("offset", f.offset.into()),
        ("scale", f.scale.into()),
        ("depth", f.depth.into()),
    ])
}
