//! InstallerRender.Driver over the same Window, sheets, controls and clock.
//! Jobs supply events, never executable commands or installation paths to read.
use crate::log::Log as Editor;
use crate::{
    Edition, Facts, Flow, Page, Words,
    native::typesetter,
    view::{Layout, View},
    window::{Action, Window},
};
use car_platform::ui::{
    Drawing, Pixels,
    painter::{Bitmap, Ground},
    png::Picture,
    text::Typesetter,
};
use car_ui::{
    chrome::{self, Spoken},
    clock::{Clock, Motion},
    controls::{Input, button::Button},
    layout::{Flow as Direction, Measuring},
    paint::Skin,
    render_job::{Json, window::Corner},
    theme::{Appearance, Design, TextSize, Theme, Token},
    tree::{Change, Paint},
};
use std::{fs, path::Path, time::Duration};

fn text<'a>(j: &'a Json, key: &str) -> &'a str {
    j[key].as_str().unwrap_or_default()
}
fn ms(frame: &Json, key: &str) -> Option<Duration> {
    Duration::try_from_secs_f64(frame[key].as_f64()? / 1000.).ok()
}
fn number(j: &Json) -> u32 {
    j.as_f64().unwrap_or_default() as u32
}
fn name(page: Page) -> &'static str {
    match page {
        Page::Welcome => "welcome",
        Page::Options => "options",
        Page::Progress => "progress",
        Page::Finish => "finish",
        Page::Maintain => "maintain",
        Page::Confirm => "confirm",
        Page::Notes => "notes",
    }
}

#[cfg(test)]
mod tests;

struct Driver<'a> {
    window: Window,
    events: &'a [Json],
    delivered: usize,
    held: Option<Button>,
    over: bool,
    down: bool,
    clock: Clock,
    light_since: Duration,
}
impl<'a> Driver<'a> {
    fn new(job: &'a Json) -> Self {
        let update = job["flow"] == "update";
        let edition = Edition::named(text(job, "edition")).unwrap_or_default();
        let flow = Flow::setup(
            Facts {
                home: text(job, "home").into(),
                edition,
                installed: update.then_some(edition),
                from: if update {
                    text(job, "from").into()
                } else {
                    String::new()
                },
                version: text(job, "version").into(),
                ..Facts::default()
            },
            &[],
        );
        Self {
            window: Window::new(flow, Words::new(text(job, "locale"))),
            events: job["events"].as_array().map_or(&[], Vec::as_slice),
            delivered: 0,
            held: None,
            over: false,
            down: false,
            clock: Clock::new(Motion::All),
            light_since: Duration::ZERO,
        }
    }
    fn put(
        &mut self,
        frame: &Json,
        layout: &Layout<'_>,
        notes: &mut Vec<String>,
    ) -> Result<View, String> {
        let moment = ms(frame, "moment");
        let arrived = Clock::at_moment(ms(frame, "light").unwrap_or_default());
        let c = if moment.is_some() {
            &self.clock
        } else {
            &arrived
        };
        let w = &mut self.window;
        let old = w.state();
        let was_moving = w.bar.is_moving(c);
        let want = frame["page"].as_str().unwrap_or("welcome");
        let order = ["welcome", "options", "progress", "finish"];
        let to = order
            .iter()
            .position(|&s| s == want)
            .ok_or("unknown installer page")?;
        let at = order
            .iter()
            .position(|&s| s == name(w.page))
            .ok_or("unexpected page")?;
        let count = if frame["progress"].is_null() {
            self.delivered
        } else {
            frame["progress"].as_u64().ok_or("invalid event count")? as usize
        };
        if to < at {
            return Err(format!(
                "the window is on {} and cannot go back to {want}",
                name(w.page)
            ));
        }
        if count < self.delivered || count > self.events.len() {
            return Err("invalid installer sequence".into());
        }
        if !was_moving {
            c.tick(moment.unwrap_or_default())
        }
        for _ in at..to.min(2) {
            w.press(Action::Forward, c);
            self.held = None;
            self.down = false;
            self.over = false;
        }
        if let Some(shown) = frame["log"].as_bool()
            && shown != w.enabled(Action::Log)
        {
            if !w.enabled(Action::Toggle) {
                return Err("no log toggle on this page".into());
            }
            w.press(Action::Toggle, c);
        }
        for event in &self.events[self.delivered..count] {
            if w.page != Page::Progress || w.code.is_some() {
                return Err("events outside a run".into());
            }
            if let Some(value) = event["unpacked"].as_f64() {
                w.unpack(c, value)
            } else {
                w.hear(c, event["line"].as_str().ok_or("invalid installer event")?)
            }
        }
        self.delivered = count;
        // An already ticking C# bar consumes the pending counts before its
        // next tick. A newly moving one starts at this frame's moment.
        c.tick(moment.unwrap_or_default());
        w.tick(c);
        if want == "finish" && w.code.is_none() {
            if self.delivered != self.events.len() {
                return Err("run ended before last event".into());
            }
            w.ended(c, 0, false);
        }
        if want != name(w.page)
            && !(want == "finish" && w.page == Page::Progress && w.bar.is_moving(c))
        {
            return Err(format!("expected {want}, on {}", name(w.page)));
        }
        let light = ms(frame, "light").unwrap_or_default();
        if old != w.state() {
            self.light_since = light
        }
        let elapsed = light.saturating_sub(self.light_since);
        c.set_light(elapsed);
        let mut view = layout.build(w);
        view.tree
            .change::<Spoken<car_ui::light::Light>>(view.light, |lamp| {
                lamp.0.pin_breath(c.now(), elapsed);
                Some(Change::Look)
            });
        let pressed = frame["pressed"].as_str();
        let target = pressed.or(frame["hover"].as_str());
        let over = target == Some("button.forward");
        let down = over && pressed.is_some();
        if let Some(target) = target
            && !over
        {
            notes.push(format!("no control is called {target}"))
        }
        if let Some(id) = view.node(Action::Forward) {
            if let Some(button) = self.held.take() {
                view.tree.change::<Spoken<Button>>(id, |b| {
                    b.0 = button;
                    Some(Change::Look)
                });
            }
            let p = view.tree.rect(id).centre();
            if self.down && !down {
                view.input(Action::Forward, c, Input::Lost);
            }
            if over != self.over {
                view.input(
                    Action::Forward,
                    c,
                    if over { Input::Move(p) } else { Input::Leave },
                );
            }
            if down && !self.down {
                view.input(Action::Forward, c, Input::Down(p));
            }
            self.held = view.tree.get::<Spoken<Button>>(id).map(|b| b.0.clone());
            self.over = over;
            self.down = down;
        }
        Ok(view)
    }
}
fn picture(
    d: &Drawing,
    skin: &Skin,
    t: &Typesetter,
    clock: &Clock,
    v: &mut View,
) -> Result<Picture, String> {
    let room = v.room;
    let (width, height) = (room.width as u32, room.height as u32);
    let mut bitmap =
        Bitmap::new(d, width, height, room.scale, Ground::Opaque).map_err(|e| e.to_string())?;
    v.tree.settle(clock);
    let whole = v.tree.rect(v.tree.root());
    bitmap
        .draw(|p| {
            let ground = skin.colour(Token::Canvas);
            p.clear(ground);
            v.tree.paint(
                &Paint {
                    painter: p,
                    skin,
                    setter: t,
                    clock,
                    flow: room.flow,
                    text: TextSize::default(),
                    ground,
                },
                whole,
            )
        })
        .map_err(|e| e.to_string())?;
    Ok(Picture {
        width,
        height,
        bytes: bitmap.pixels().map_err(|e| e.to_string())?,
    })
}
fn rect(p: Pixels) -> Json {
    [p.x, p.y, p.w, p.h].into()
}
fn bounds(v: &View, w: &Window, c: &Clock, job: &Json) -> Json {
    let mut bounds = Json::Object(Default::default());
    if let Some(id) = v.node(Action::Forward)
        && job["targets"]
            .as_array()
            .is_some_and(|a| a.iter().any(|s| s == "button.forward"))
    {
        bounds["button.forward"] = rect(v.tree.pixels(id))
    }
    if v.bar.is_some() {
        bounds["bar.shown"] = [w.bar.shown(c)].into()
    }
    if let Some(id) = v.node(Action::Log).or_else(|| v.node(Action::Notes))
        && let Some(e) = v.tree.get::<Editor>(id)
    {
        let area = v.tree.pixels(id);
        bounds["area.0"] = rect(area);
        let scale = v.room.scale;
        let px = |d: f32| (scale * d).round_ties_even() as i32;
        let height = area.h - 2 * px(12.);
        bounds["scroll.0"] = e.installer_lines().into();
        bounds["native.0"] = [
            // The C# job reports where the clipped native scrollbar
            // would stand. A mirrored edit puts it before the clip.
            area.x + area.w
                - if v.room.flow == Direction::RightToLeft {
                    px(14.) + px(17.)
                } else {
                    px(6.) + px(car_ui::scroll::TRACK_WIDTH)
                },
            area.y + px(12.),
            px(17.),
            height,
        ]
        .into()
    }
    bounds
}
#[derive(Default)]
struct Writer {
    before: Option<Picture>,
    frames: Vec<Json>,
    notes: Vec<String>,
    scale: f32,
}
impl Writer {
    fn write(
        &mut self,
        out: &Path,
        index: u64,
        page: Page,
        bounds: Json,
        pic: Picture,
    ) -> Result<(), String> {
        let (w, h) = (pic.width as usize, pic.height as usize);
        let mut part = [0, 0, w, h];
        if let Some(prev) = &self.before
            && prev.width == pic.width
            && prev.height == pic.height
        {
            let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
            for (i, (a, b)) in pic
                .bytes
                .as_chunks::<4>()
                .0
                .iter()
                .zip(prev.bytes.as_chunks::<4>().0)
                .enumerate()
            {
                if a[..3] != b[..3] {
                    x0 = x0.min(i % w);
                    x1 = x1.max(i % w + 1);
                    y0 = y0.min(i / w);
                    y1 = i / w + 1;
                }
            }
            part = if x1 > 0 {
                [x0, y0, x1 - x0, y1 - y0]
            } else {
                [0; 4]
            };
        }
        let [x, y, wide, tall] = part;
        let mut file = String::new();
        if wide > 0 {
            file = format!("{index:05}.rgb");
            let mut raw = Vec::with_capacity(wide * tall * 3);
            for row in pic.bytes.chunks_exact(w * 4).skip(y).take(tall) {
                for &[b, g, r, _] in &row.as_chunks::<4>().0[x..x + wide] {
                    raw.extend([r, g, b])
                }
            }
            fs::write(out.join(&file), raw).map_err(|e| e.to_string())?;
        }
        let mut entry = Json::Null;
        entry["client"] = [w, h].into();
        entry["index"] = index.into();
        entry["page"] = name(page).into();
        entry["file"] = file.into();
        entry["bounds"] = bounds;
        entry["box"] = part.into();
        self.frames.push(entry);
        self.before = Some(pic);
        Ok(())
    }
    fn layout<'a>(&self, t: &'a Typesetter, flow: Direction, theme: &'a Theme) -> Layout<'a> {
        Layout {
            measure: Measuring {
                measure: t,
                text: TextSize::default(),
                scale: self.scale,
            },
            flow,
            theme,
            work_height: 0,
            commands: Default::default(),
        }
    }
    fn draw(&mut self, job: &Json, out: &Path) -> Result<(), String> {
        self.scale = job["scale"]
            .as_f64()
            .filter(|s| (0.5..=8.).contains(s))
            .ok_or("missing scale")? as f32;
        let appearance = match text(job, "theme") {
            "dark" => Appearance::Dark,
            "light" | "" => Appearance::Light,
            _ => return Err("unknown theme".into()),
        };
        let design =
            Design::named(job["design"].as_str().unwrap_or("soft")).ok_or("unknown design")?;
        let theme = Theme::new(appearance, design, None);
        let mut driver = Driver::new(job);
        let locale = driver.window.words.0;
        let flow = Direction::of(locale);
        let d = Drawing::for_job().map_err(|e| e.to_string())?;
        let t = typesetter(&d, locale, flow);
        let skin = Skin::new(&d, theme.clone());
        let layout = self.layout(&t, flow, &theme);
        for frame in job["frames"].as_array().ok_or("no frames")? {
            let index = frame["index"].as_u64().ok_or("no index")?;
            let mut view = driver.put(frame, &layout, &mut self.notes)?;
            let arrived = Clock::at_moment(ms(frame, "light").unwrap_or_default());
            let clock = if ms(frame, "moment").is_some() {
                &driver.clock
            } else {
                &arrived
            };
            let mut pic = picture(&d, &skin, &t, clock, &mut view)?;
            let found = bounds(&view, &driver.window, clock, job);
            let still = &job["still"];
            if still.is_object() {
                let mut picture = pic.clone();
                let corner = if still["corner"] == "squircle" {
                    Corner::Own
                } else {
                    Corner::Round(number(&still["radius"]))
                };
                let dpi = number(&still["dpi"]);
                if !chrome::cut(&mut picture, &theme, corner, dpi) {
                    return Err("corner".into());
                }
                d.write_png(
                    &out.join(format!("still-{index:05}.png")),
                    &picture,
                    f64::from(if dpi == 0 { 96 } else { dpi }),
                )
                .map_err(|e| e.to_string())?;
            }
            let edge = number(&job["edge_dpi"]);
            if edge > 0 && !chrome::cut(&mut pic, &theme, Corner::Own, edge) {
                return Err("edge".into());
            }
            self.write(out, index, driver.window.page, found, pic)?;
        }
        Ok(())
    }
}
pub fn run(path: &Path) -> i32 {
    let Some(job) = fs::read_to_string(path)
        .ok()
        .and_then(|s| s.parse::<Json>().ok())
    else {
        return 2;
    };
    let out = Path::new(text(&job, "out"));
    if out.as_os_str().is_empty() || fs::create_dir_all(out).is_err() {
        return 2;
    }
    let mut writer = Writer::default();
    let error = writer.draw(&job, out).err();
    let mut result = Json::Null;
    result["client"] = writer.before.map_or([0, 0], |p| [p.width, p.height]).into();
    result["dpi_scale"] = writer.scale.into();
    result["notes"] = writer.notes.into();
    result["misses"] = Json::Array(vec![]);
    result["error"] = error.clone().into();
    result["frames"] = Json::Array(writer.frames);
    if fs::write(out.join("frames.json"), result.to_string()).is_err() || error.is_some() {
        2
    } else {
        0
    }
}
