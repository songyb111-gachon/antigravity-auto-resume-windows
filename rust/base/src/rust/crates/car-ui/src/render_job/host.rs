//! The host's job, `car-surface-job/1` (src/gui/SurfaceRender.cs, src/gui/SurfaceRenderServe.cs), answered for any surfaces that are
//! a [`Surfaces`].
//!
//! A job of `cases` is a plan each: every rectangle, text and target of a surface, laid out from the job's own table of
//! measured words, so that it is the same on a machine with other fonts. A job that says `serve` is a session: one call a
//! line, one answer a line, a picture handed over as a file beside its digest (scripts/build/surface_render.py `Session`).
//! [`Drawn`] is a session's drawing half for anything this crate lays out.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use car_platform::paths::sha256_hex;
use car_platform::ui::painter::Ground;
use car_platform::ui::text::{Extent, Fit, Setting, Style, Typesetter};
use car_platform::ui::{Drawing, Pixels, to_pixels};
use serde_json::json;

use super::window::{Look, Part, picture, setter};
use super::{Json, because, grown};
use crate::clock::Clock;
use crate::layout::{Flow, Measuring};
use crate::measure::Measure;
use crate::paint::Skin;
use crate::theme::{Appearance, Design, Role, SystemColours, TextSize, Theme};
use crate::tree::{NodeId, Room, Tree};

pub const FORMAT: &str = "car-surface-job/1";

/// The surfaces a program draws.
pub trait Surfaces {
    /// Optional UI font supplied by a still-picture job.
    fn pinned(&mut self, _face: Option<&str>) {}
    /// Named roles, ink bearings and font metrics for surface plans whose
    /// measurements cannot be distinguished by style alone.
    fn recorded(&mut self, _table: &Json) {}

    /// The plan of one case, laid out with `measure`.
    fn plan(&mut self, case: &Json, measure: &dyn Measure) -> Result<Json, String>;

    /// One call of a session. Null for a call that answers nothing.
    fn call(&mut self, name: &str, args: &Json, pictures: &mut Pictures) -> Result<Json, String>;
}

/// The two sets of DrawText flags in SurfaceFonts.cs SurfaceText.Measure.
const LINE: u32 = 0x400 | 0x800 | 0x20;
const WORDS: u32 = 0x400 | 0x800 | 0x10 | 0x2000;

/// A job's rows of role, text, room, flags, width and height. SurfaceText asks in whole pixels.
/// The example's rows use DIPs and fit 0 (line, null room), 1 (words) or 2 (ellipsis).
#[derive(Debug, Default)]
pub struct Table {
    rows: HashMap<(String, String, u32, Option<i64>), Extent>,
    scale: Cell<f32>,
    unknown: RefCell<Vec<String>>,
}

/// A room as a table has it: whole hundredths.
fn hundredths(room: f64) -> i64 {
    (room * 100.0).round() as i64
}

fn role_name(role: Role) -> String {
    format!("{role:?}").to_lowercase()
}

impl Table {
    pub fn read(table: &Json) -> Table {
        let row = |row: &Json| {
            let size = |at: usize| row[at].as_f64().map(|each| each as f32);
            let flags = u32::try_from(row[3].as_u64()?).ok()?;
            let room = match flags {
                // DT_SINGLELINE with DT_CALCRECT measures the full line at any width.
                LINE => None,
                WORDS => Some(row[2].as_i64()?),
                _ => row[2].as_f64().map(hundredths),
            };
            let key = (
                row[0].as_str()?.to_owned(),
                row[1].as_str()?.to_owned(),
                flags,
                room,
            );
            let extent = Extent {
                width: size(4)?,
                height: size(5)?,
                lines: 1,
            };
            Some((key, extent))
        };
        let rows = table["measure"].as_array().into_iter().flatten();
        Table {
            rows: rows.filter_map(row).collect(),
            scale: Cell::new(1.0),
            unknown: RefCell::default(),
        }
    }

    /// What was asked for and is not in it.
    fn unknown(&self) -> Option<String> {
        let unknown = self.unknown.borrow();
        (!unknown.is_empty()).then(|| format!("the table has no measure of {}", unknown.join(", ")))
    }
}

impl Measure for Table {
    fn set_scale(&self, scale: f32) {
        self.scale.set(scale);
    }

    fn extent(&self, text: &str, setting: &Setting) -> Extent {
        let fit = match setting.fit {
            Fit::Line => 0,
            Fit::Words => 1,
            Fit::Ellipsis => 2,
        };
        let room =
            (setting.room.is_finite() && fit != 0).then(|| hundredths(f64::from(setting.room)));
        // Several roles are set alike; the table has each text under one of them.
        let roles = Role::ALL
            .into_iter()
            .filter(|role| role.style(TextSize::default()) == setting.style)
            .map(role_name);
        let mut last = String::new();
        for role in roles {
            let key = (role, text.to_owned(), fit, room);
            if let Some(found) = self.rows.get(&key) {
                return *found;
            }
            let scale = self.scale.get();
            let pixels = match setting.fit {
                Fit::Line => Some((LINE, None)),
                Fit::Words if setting.room.is_finite() => {
                    let width = to_pixels(setting.room, scale).max(1);
                    Some((WORDS, Some(i64::from(width))))
                }
                _ => None,
            };
            if let Some((flags, width)) = pixels
                && let Some(found) = self.rows.get(&(key.0.clone(), key.1.clone(), flags, width))
            {
                return Extent {
                    width: found.width / scale,
                    height: found.height / scale,
                    lines: found.lines,
                };
            }
            last = key.0;
        }
        let asked = format!("{last} {text:?} (fit {fit}, room {:?})", setting.room);
        self.unknown.borrow_mut().push(asked);
        Extent::default()
    }

    /// The widest of its words.
    fn narrowest(&self, text: &str, style: Style) -> f32 {
        text.split_whitespace()
            .map(|word| self.extent(word, &Setting::line(style)).width)
            .fold(0.0, f32::max)
    }
}

/// Answers the job in the file `job` into `answer`: 0 when every case was laid out, 1 when one was not, 2 for a job that
/// cannot be read. A session reads its calls from `input` and answers them on `output`.
pub fn run(
    job: &Path,
    answer: &Path,
    surfaces: &mut dyn Surfaces,
    input: impl BufRead,
    output: impl Write,
) -> i32 {
    let (code, value) = match read(job) {
        Err(error) => (2, json!({"error": error})),
        Ok(job) if job["serve"] == true => match serve(&job, surfaces, input, output) {
            Ok(served) => (0, json!({"format": FORMAT, "served": served})),
            Err(error) => (2, json!({"error": error})),
        },
        Ok(job) => cases(&job, surfaces),
    };
    match fs::write(answer, value.to_string()) {
        Ok(()) => code,
        Err(_) => 2,
    }
}

fn read(job: &Path) -> Result<Json, String> {
    let unread = "the job cannot be read";
    let bytes = fs::read(job).map_err(|error| because(unread, error))?;
    let job: Json = serde_json::from_slice(&bytes).map_err(|error| because(unread, error))?;
    if job["format"] != FORMAT {
        return Err(format!("{unread}: its format is {}", job["format"]));
    }
    Ok(job)
}

fn cases(job: &Json, surfaces: &mut dyn Surfaces) -> (i32, Json) {
    let none = Json::Null;
    let mut failed = false;
    let answers: Vec<Json> = job["cases"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|case| {
            let name = case["table"].as_str().unwrap_or_default();
            let table = Table::read(job["tables"].get(name).unwrap_or(&none));
            let recorded = if case["surface"] == "paint" {
                case["of"]["table"].as_str().unwrap_or(name)
            } else {
                name
            };
            surfaces.recorded(job["tables"].get(recorded).unwrap_or(&none));
            let made = surfaces.plan(case, &table);
            // A plan made with a size nobody measured is no plan.
            match made.and_then(|plan| table.unknown().map_or(Ok(plan), Err)) {
                Ok(plan) => json!({"id": case["id"], "plan": plan}),
                Err(error) => {
                    failed = true;
                    json!({"id": case["id"], "error": error})
                }
            }
        })
        .collect();
    let answer = json!({"format": FORMAT, "cases": answers});
    (i32::from(failed), answer)
}

/// Where a session's pictures go.
pub struct Pictures {
    folder: PathBuf,
    written: usize,
}

impl Pictures {
    /// Hands a picture over: blue, green, red and alpha, premultiplied.
    pub fn hand(&mut self, bytes: &[u8], width: u32, height: u32) -> Result<Json, String> {
        let file = self.folder.join(format!("{:06}.bgra", self.written));
        fs::write(&file, bytes)
            .map_err(|error| because("a picture could not be written", error))?;
        self.written += 1;
        Ok(json!({
            "file": file.to_string_lossy(),
            "bytes": bytes.len(),
            "digest": sha256_hex(bytes),
            "width": width,
            "height": height,
        }))
    }
}

fn serve(
    job: &Json,
    surfaces: &mut dyn Surfaces,
    input: impl BufRead,
    mut output: impl Write,
) -> Result<usize, String> {
    surfaces.pinned(job["pinned"].as_str());
    let folder = job["frames"]
        .as_str()
        .ok_or("the job names no folder for its pictures")?;
    fs::create_dir_all(folder)
        .map_err(|error| because("the pictures' folder cannot be made", error))?;
    let mut pictures = Pictures {
        folder: folder.into(),
        written: 0,
    };
    let mut served = 0;
    for line in input.lines() {
        let line = line.map_err(|error| because("a call cannot be read", error))?;
        if line.trim().is_empty() {
            continue;
        }
        let answered = serde_json::from_str::<Json>(&line)
            .map_err(|error| (Json::Null, because("the call is not JSON", error)))
            .and_then(|call| {
                let id = call["id"].clone();
                let name = call["call"].as_str().unwrap_or_default();
                match surfaces.call(name, &call["args"], &mut pictures) {
                    Ok(answer) => Ok(json!({"id": id, "ok": answer})),
                    Err(error) => Err((id, error)),
                }
            });
        let answer = answered.unwrap_or_else(|(id, error)| json!({"id": id, "error": error}));
        writeln!(output, "{answer}")
            .and_then(|()| output.flush())
            .map_err(|error| because("an answer cannot be written", error))?;
        served += 1;
    }
    Ok(served)
}

/// A surface laid out: its page, how large it is, and what a caller calls by name.
pub struct Laid {
    pub tree: Tree,
    pub named: Vec<(String, NodeId)>,
}

/// What a surface is: built from its view model. It asks nothing else of anybody.
pub trait Surface {
    fn build(&mut self, vm: &Json, look: &Look) -> Result<Laid, String>;

    /// The width it is laid out in, in DIPs; its height is what it then needs.
    fn width(&self) -> f32;

    /// Gives what is called by that name its look under the pointer or held down, and takes it from what had it.
    fn face(
        &mut self,
        laid: &mut Laid,
        hover: Option<&str>,
        pressed: Option<&str>,
        clock: &Clock,
    ) -> Result<(), String>;
}

/// A picture and its size.
type Shown = (Vec<u8>, (u32, u32));

struct Plan {
    laid: Laid,
    look: Look,
    size: (u32, u32),
}

/// A session's `open_renderer`, `layout`, `draw`, `pixels` and `close`, and a job's cases, for one [`Surface`].
pub struct Drawn<S> {
    surface: S,
    drawing: Drawing,
    /// Each renderer: its look, and the picture drawn last.
    renderers: HashMap<u64, Option<Shown>>,
    plans: HashMap<u64, Plan>,
    next: u64,
}

/// High contrast's colours in a picture: those of no machine's own theme, black on white.
pub fn fixed_contrast() -> SystemColours {
    CONTRAST
}
const CONTRAST: SystemColours = {
    use car_platform::ui::Colour;
    const BLACK: Colour = Colour::rgb(0, 0, 0);
    const WHITE: Colour = Colour::rgb(255, 255, 255);
    SystemColours {
        window: WHITE,
        window_text: BLACK,
        window_frame: BLACK,
        control: WHITE,
        grey_text: Colour::rgb(96, 96, 96),
        highlight: Colour::rgb(0, 0, 128),
        highlight_text: WHITE,
    }
};

fn look_of(args: &Json) -> Result<Look, String> {
    let appearance = match args["theme"].as_str() {
        _ if args["contrast"] == true => Appearance::Contrast(CONTRAST),
        Some("dark") => Appearance::Dark,
        Some("light") | None => Appearance::Light,
        Some(other) => return Err(format!("no theme is called {other}")),
    };
    let design = args["design"].as_str().unwrap_or("soft");
    let design = Design::named(design).ok_or_else(|| format!("no design is called {design}"))?;
    let locale = args["locale"].as_str().unwrap_or("en").to_owned();
    Ok(Look {
        theme: Theme::new(appearance, design, None),
        scale: grown(args["scale"].as_f64().unwrap_or(1.0), args),
        flow: Flow::of(&locale),
        locale,
    })
}

/// A thing's rectangle as a plan has it: left, top, right, bottom.
fn corners(at: Pixels) -> Json {
    json!([at.x, at.y, at.x + at.w, at.y + at.h])
}

impl<S: Surface> Drawn<S> {
    pub fn new(surface: S) -> Result<Drawn<S>, String> {
        Ok(Drawn {
            surface,
            drawing: Drawing::new().map_err(|error| because("Windows cannot draw", error))?,
            renderers: HashMap::new(),
            plans: HashMap::new(),
            next: 1,
        })
    }

    fn lay(&mut self, vm: &Json, look: Look, measure: &dyn Measure) -> Result<Plan, String> {
        let mut laid = self.surface.build(vm, &look)?;
        let measuring = Measuring {
            measure,
            text: TextSize::default(),
            scale: look.scale,
        };
        let width = car_platform::ui::to_pixels(self.surface.width(), look.scale);
        let height = laid.tree.tall(width, measuring);
        let room = Room {
            width,
            height,
            scale: look.scale,
            flow: look.flow,
        };
        laid.tree.arrange(room, measuring);
        Ok(Plan {
            laid,
            look,
            size: (width.max(0) as u32, height.max(0) as u32),
        })
    }

    fn keep(&mut self) -> u64 {
        self.next += 1;
        self.next - 1
    }

    fn setter(&self, look: &Look) -> Typesetter {
        setter(&self.drawing, &look.locale)
    }
}

impl Plan {
    fn dump(&self) -> Json {
        let tree = &self.laid.tree;
        let mut items = Vec::new();
        tree.walk(|seen| {
            let Some(widget) = seen.widget else { return };
            let said = widget.said();
            let mut item = json!({
                "kind": format!("{:?}", said.role).to_lowercase(),
                "text": said.name,
                "rect": corners(tree.pixels(seen.id)),
            });
            if let Some((name, _)) = self.laid.named.iter().find(|(_, id)| *id == seen.id) {
                item["target"] = json!(name);
            }
            items.push(item);
        });
        let targets: Vec<Json> = self
            .laid
            .named
            .iter()
            .map(|(name, id)| json!([name, corners(tree.pixels(*id))]))
            .collect();
        json!({
            "size": [self.size.0, self.size.1],
            "items": items,
            "targets": targets,
        })
    }
}

fn handle(args: &Json, key: &str) -> Result<u64, String> {
    args[key]
        .as_u64()
        .ok_or_else(|| format!("the call names no {key}"))
}

impl<S: Surface> Surfaces for Drawn<S> {
    fn plan(&mut self, case: &Json, measure: &dyn Measure) -> Result<Json, String> {
        Ok(self.lay(&case["vm"], look_of(case)?, measure)?.dump())
    }

    fn call(&mut self, name: &str, args: &Json, pictures: &mut Pictures) -> Result<Json, String> {
        match name {
            "open_renderer" => {
                let id = self.keep();
                self.renderers.insert(id, None);
                Ok(json!({"renderer": id}))
            }
            "layout" => {
                let look = look_of(args)?;
                let setter = self.setter(&look);
                let plan = self.lay(&args["vm"], look, &setter)?;
                let (id, dump) = (self.keep(), plan.dump());
                self.plans.insert(id, plan);
                Ok(json!({"plan": id, "dump": dump}))
            }
            "draw" => {
                let of = handle(args, "plan")?;
                let mut plan = self.plans.remove(&of).ok_or("no such plan")?;
                let drawn = self.draw(&mut plan, args);
                self.plans.insert(of, plan);
                let drawn = drawn?;
                let renderer = self.renderers.get_mut(&handle(args, "renderer")?);
                *renderer.ok_or("no such renderer")? = Some(drawn);
                Ok(Json::Null)
            }
            "pixels" => {
                let drawn = self.renderers.get(&handle(args, "renderer")?);
                let (bytes, (width, height)) = drawn
                    .and_then(Option::as_ref)
                    .ok_or("nothing was drawn by this renderer")?;
                pictures.hand(bytes, *width, *height)
            }
            "close" => {
                let id = handle(args, "handle")?;
                self.renderers.remove(&id);
                self.plans.remove(&id);
                Ok(Json::Null)
            }
            other => Err(format!("no call is named {other}")),
        }
    }
}

impl<S: Surface> Drawn<S> {
    /// A plan as a picture: its look is the renderer's of now, its light where the scene is.
    fn draw(&mut self, plan: &mut Plan, args: &Json) -> Result<Shown, String> {
        // What a surface cannot be put in is refused: a picture without it would pass for one with it.
        for given in ["frame", "focus", "glides", "faces"] {
            let none = args[given].is_null() || args[given].as_array().is_some_and(Vec::is_empty);
            if !none {
                return Err(format!("this surface is not drawn with its {given} yet"));
            }
        }
        let scene = args["scene_ms"].as_f64().unwrap_or(0.0).max(0.0);
        let clock =
            Clock::at_moment(Duration::try_from_secs_f64(scene / 1000.0).unwrap_or_default());
        let theme = look_of(args)?.theme;
        let skin = Skin::new(&self.drawing, theme);
        let named = |key: &str| match &args[key] {
            Json::Null => Ok(None),
            Json::String(name) => Ok(Some(name.as_str())),
            other => Err(format!("nothing is called {other}")),
        };
        let (hover, pressed) = (named("hover")?, named("pressed")?);
        self.surface.face(&mut plan.laid, hover, pressed, &clock)?;
        plan.laid.tree.settle(&clock);
        let bytes = picture(
            Part::Whole,
            &self.drawing,
            &mut plan.laid.tree,
            plan.size,
            &skin,
            &self.setter(&plan.look),
            &clock,
            &plan.look,
            Ground::Clear,
        )?;
        Ok((bytes, plan.size))
    }
}
