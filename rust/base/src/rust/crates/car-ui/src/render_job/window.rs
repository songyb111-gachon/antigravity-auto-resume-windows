//! The window's job (src/gui/WindowRender.cs `RenderFrames`), answered for any page that is a [`Window`].
//!
//! A frame is drawn on the picture's clock: with a `moment`, every glide is where it is at that moment, each begun at the
//! frame that began it; without one, everything has arrived. The lights are at the frame's `light`. A window opened for
//! another language stands as it opens; one opened again for another state of the installation in the same language is
//! first put, arrived, where the frame before left it, and goes on from there.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use car_platform::ui::painter::{Bitmap, Ground, Stamp};
use car_platform::ui::png::Picture;
use car_platform::ui::text::{Reading, Typesetter};
use car_platform::ui::{Drawing, Pixels};
use serde_json::json;

use super::{Answers, Json, Misses, because, grown};
use crate::clock::{Clock, Motion};
use crate::layout::{Flow, Measuring};
use crate::paint::Skin;
use crate::theme::{Appearance, Design, TextSize, Theme, Token};
use crate::tree::{NodeId, Paint, Room, Tree};

/// What a window is opened with.
#[derive(Clone, Debug)]
pub struct Look {
    pub theme: Theme,
    /// The display's scale times the text size.
    pub scale: f32,
    pub locale: String,
    pub flow: Flow,
}

/// A window that is open: its page, and what a job asks of it by name.
pub struct Stage {
    pub tree: Tree,
    /// Its client area, in device pixels.
    pub size: (u32, u32),
    /// What a job calls by name (its `targets`, a frame's `hover`).
    pub named: Vec<(String, NodeId)>,
    /// The same for what is no thing of the tree: the rows of an open list.
    pub boxes: Vec<(String, Pixels)>,
    /// What a dialog lays over the window: alpha, red, green, blue.
    pub veil: Option<[u8; 4]>,
}

/// One frame's state, as the job says it.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a>(pub &'a Json);

impl<'a> Frame<'a> {
    /// Only an explicitly named day changes a picture. Never read the calendar.
    pub fn day(self) -> Result<Option<crate::theme::Day>, String> {
        use crate::theme::Day;
        if self.map("day").is_null() {
            return Ok(None);
        }
        Day::ALL
            .into_iter()
            .find(|d| Some(d.name()) == self.text("day"))
            .map(Some)
            .ok_or_else(|| "unknown day in frame".into())
    }

    pub fn index(self) -> u64 {
        self.0["index"].as_u64().unwrap_or(0)
    }

    pub fn text(self, key: &str) -> Option<&'a str> {
        self.0[key].as_str()
    }

    pub fn number(self, key: &str) -> Option<f64> {
        self.0[key].as_f64()
    }

    /// A state with more in it: `scroll`, `combo`.
    pub fn map(self, key: &str) -> &'a Json {
        &self.0[key]
    }

    /// A moment, in milliseconds; None where the job has none, or says there is none with a negative one.
    fn moment(self, key: &str) -> Option<Duration> {
        let ms = self.number(key).filter(|ms| *ms >= 0.0)?;
        Duration::try_from_secs_f64(ms / 1000.0).ok()
    }

    fn answers_of(self) -> String {
        let locale = self.locale();
        match self.text("variant") {
            None => locale.to_owned(),
            Some(variant) => format!("{locale}-{variant}"),
        }
    }

    pub fn locale(self) -> &'a str {
        self.text("locale").unwrap_or("en")
    }
}

/// How a window's outer corner is cut in a still.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    /// The window's own, with its hairline.
    Own,
    /// Windows' round one, of so many pixels.
    Round(u32),
}

/// A page as a job draws it.
pub trait Window {
    /// Opens it for `look`, with `answers` in place of the bridge.
    fn open(&mut self, look: &Look, answers: &Answers) -> Result<Stage, String>;

    /// Puts it in the state of `frame`, with the changes the window makes itself: a control's own hover, its own press. What
    /// is worth a note goes to `notes`; a page the window does not have is an error. True when it stands on another page
    /// now: that one is laid out and put in the same state.
    fn put(
        &mut self,
        stage: &mut Stage,
        look: &Look,
        frame: Frame<'_>,
        clock: &Clock,
        answers: &Answers,
        notes: &mut Vec<String>,
    ) -> Result<bool, String>;

    /// Cuts the window's outer corner into a picture of it, as the screen shows it at `dpi`. False when this window cuts
    /// none, which is noted.
    fn cut(&self, picture: &mut Picture, look: &Look, corner: Corner, dpi: u32) -> bool {
        crate::chrome::cut(picture, &look.theme, corner, dpi)
    }
}

/// Everything a job says beside its frames.
struct Job {
    theme: Theme,
    scale: f32,
    targets: Vec<String>,
    edge_dpi: u32,
    /// The still's corner and its resolution.
    still: Option<(Corner, u32)>,
}

fn number(value: &Json) -> u32 {
    value.as_f64().map_or(0, |value| value as u32)
}

impl Job {
    fn read(job: &Json) -> Result<Job, String> {
        let named = |key: &str| {
            job[key]
                .as_str()
                .ok_or_else(|| format!("the job names no {key}"))
        };
        let appearance = match named("theme")? {
            "light" => Appearance::Light,
            "dark" => Appearance::Dark,
            other => return Err(format!("no theme is called {other}")),
        };
        let design = named("design")?;
        let design =
            Design::named(design).ok_or_else(|| format!("no design is called {design}"))?;
        // The C# window falls back to this machine's scale. A picture that depends on the machine is no picture of ours.
        let scale = job["scale"]
            .as_f64()
            .filter(|scale| (0.5..=8.0).contains(scale))
            .ok_or("the job pins no scale")?;
        let still = &job["still"];
        Ok(Job {
            theme: Theme::new(appearance, design, None),
            scale: grown(scale, job),
            targets: job["targets"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect(),
            edge_dpi: number(&job["edge_dpi"]),
            still: still.is_object().then(|| {
                let corner = if still["corner"] == "squircle" {
                    Corner::Own
                } else {
                    Corner::Round(number(&still["radius"]))
                };
                (corner, number(&still["dpi"]))
            }),
        })
    }
}

fn frames(job: &Json) -> impl Iterator<Item = &Json> {
    job["frames"].as_array().into_iter().flatten()
}

/// Answers the job in the file `job`: 0 when every frame was drawn, 2 when not. What went wrong, and every read no reply
/// was given for, is in the folder's `frames.json`.
pub fn run(job: &Path, window: &mut dyn Window) -> i32 {
    let read = fs::read(job).ok();
    let Some(job) = read.and_then(|bytes| serde_json::from_slice::<Json>(&bytes).ok()) else {
        return 2;
    };
    let Some(out) = job["out"].as_str().filter(|out| !out.is_empty()) else {
        return 2;
    };
    let mut writer = Writer::new(out.into());
    if fs::create_dir_all(&writer.folder).is_err() {
        return 2;
    }
    let misses = Misses::default();
    let error = draw(&job, window, &mut writer, &misses).err();
    match writer.finish(&misses, error.as_deref()) {
        Ok(()) if error.is_none() => 0,
        _ => 2,
    }
}

/// A window that is open for the frames that come.
struct Open {
    /// Which replies it reads: its language, and the state of the installation.
    of: String,
    look: Look,
    setter: Typesetter,
    answers: Answers,
    stage: Stage,
}

/// The typesetter of `locale`, which is read as its language is.
pub(super) fn setter(drawing: &Drawing, locale: &str) -> Typesetter {
    let reading = match Flow::of(locale) {
        Flow::LeftToRight => Reading::LeftToRight,
        Flow::RightToLeft => Reading::RightToLeft,
    };
    Typesetter::new(drawing, locale, reading)
}

impl Open {
    fn new(
        drawing: &Drawing,
        job: &Job,
        forms: &Json,
        frame: Frame<'_>,
        window: &mut dyn Window,
        misses: &Misses,
    ) -> Result<Open, String> {
        let of = frame.answers_of();
        let answers = Answers::read(&forms[&of]["answers"], misses);
        let locale = frame.locale().to_owned();
        let look = Look {
            theme: job.theme.clone(),
            scale: job.scale,
            flow: Flow::of(&locale),
            locale,
        };
        Ok(Open {
            stage: window.open(&look, &answers)?,
            setter: setter(drawing, &look.locale),
            of,
            look,
            answers,
        })
    }

    /// Puts the window in a frame's state by `clock`: the window's own, or one on which everything has arrived.
    fn put(
        &mut self,
        window: &mut dyn Window,
        frame: Frame<'_>,
        clock: &Clock,
        notes: &mut Vec<String>,
    ) -> Result<(), String> {
        clock.set_light(frame.moment("light").unwrap_or_default());
        // Laid out before as well: a frame may scroll a page, which has to know its length for that. A window that turned
        // to another page is put a second time and no more.
        for _ in 0..2 {
            self.arrange();
            let (stage, answers) = (&mut self.stage, &self.answers);
            if !window.put(stage, &self.look, frame, clock, answers, notes)? {
                break;
            }
        }
        self.arrange();
        self.stage.tree.settle(clock);
        Ok(())
    }

    fn arrange(&mut self) {
        let (width, height) = self.stage.size;
        let room = Room {
            width: width as i32,
            height: height as i32,
            scale: self.look.scale,
            flow: self.look.flow,
        };
        let measuring = Measuring {
            measure: &self.setter,
            text: TextSize::default(),
            scale: self.look.scale,
        };
        self.stage.tree.arrange(room, measuring);
    }
}

/// What of a tree a picture is of.
#[derive(Clone, Copy)]
pub(super) enum Part<'a> {
    Whole,
    /// The window, without what lies over it.
    Bare,
    /// What lies over the window, on this picture of it.
    Over(&'a Stamp),
}

/// `tree` as it stands, drawn whole.
#[allow(clippy::too_many_arguments)] // a picture is made of all of these and nothing keeps them together
pub(super) fn picture(
    part: Part<'_>,
    drawing: &Drawing,
    tree: &mut Tree,
    size: (u32, u32),
    skin: &Skin,
    setter: &Typesetter,
    clock: &Clock,
    look: &Look,
    ground: Ground,
) -> Result<Vec<u8>, String> {
    let failed = |error| because("the picture could not be drawn", error);
    let mut bitmap =
        Bitmap::new(drawing, size.0.max(1), size.1.max(1), look.scale, ground).map_err(failed)?;
    let whole = tree.rect(tree.root());
    bitmap
        .draw(|painter| {
            // A fresh WIC target has no ground of the job's until we give it one. A tree need
            // not cover every pixel (in particular at a clipped or antialiased edge).
            painter.clear(match ground {
                Ground::Opaque => skin.colour(Token::Canvas),
                Ground::Clear => Default::default(),
            });
            let with = Paint {
                painter,
                skin,
                setter,
                clock,
                flow: look.flow,
                text: TextSize::default(),
                ground: skin.colour(Token::Canvas),
            };
            match part {
                Part::Whole => tree.paint(&with, whole),
                Part::Bare => tree.paint_bare(&with, whole),
                Part::Over(under) => {
                    let (width, height) = under.size();
                    painter.stamp(under, Pixels::new(0, 0, width as i32, height as i32));
                    tree.paint_over(&with, whole)
                }
            }
        })
        .map_err(failed)?;
    bitmap.pixels().map_err(failed)
}

fn draw(
    job: &Json,
    window: &mut dyn Window,
    writer: &mut Writer,
    misses: &Misses,
) -> Result<(), String> {
    let mut settings = Job::read(job)?;
    writer.scale = settings.scale;
    let drawing = Drawing::for_job().map_err(|error| because("Windows cannot draw", error))?;
    let mut skin = Skin::new(&drawing, settings.theme.clone());
    let mut open: Option<Open> = None;
    let mut before: Option<Frame<'_>> = None;
    // The job's own time, on which glides are, and a clock on which every glide is over.
    let (running, arrived) = (Clock::new(Motion::All), Clock::at_moment(Duration::ZERO));
    for frame in frames(job).filter(|frame| frame.is_object()).map(Frame) {
        let day = frame.day()?;
        if settings.theme.day() != day {
            settings.theme = Theme::new(settings.theme.appearance(), settings.theme.design(), day);
            skin.set_theme(settings.theme.clone());
        }
        let moment = frame.moment("moment");
        let mut clock = if moment.is_some() { &running } else { &arrived };
        let same = |open: &Open| open.of == frame.answers_of() && open.look.theme.day() == day;
        if !open.as_ref().is_some_and(same) {
            // The same window with other news goes on from where it was; a new one stands as it opens.
            let carried = open
                .take()
                .filter(|open| {
                    open.look.locale == frame.locale()
                        && moment.is_some()
                        && open.look.theme.day() == day
                })
                .and(before);
            let mut new = Open::new(&drawing, &settings, &job["forms"], frame, window, misses)?;
            match carried {
                None => clock = &arrived,
                Some(Frame(before)) => {
                    let mut before = before.clone();
                    if let Some(before) = before.as_object_mut() {
                        before.remove("answered");
                    }
                    new.put(window, Frame(&before), &arrived, &mut writer.notes)?;
                }
            }
            open = Some(new);
        }
        let Some(open) = &mut open else { continue };
        running.tick(moment.unwrap_or_default());
        open.put(window, frame, clock, &mut writer.notes)?;
        before = Some(frame);
        let (width, height) = open.stage.size;
        let (stage, setter, look) = (&mut open.stage, &open.setter, &open.look);
        let size = stage.size;
        // The window's edge first, and then what lies over the window - but a still is cut from the whole picture.
        let veil = stage.veil;
        let first = veil.is_some()
            || (settings.edge_dpi > 0 && settings.still.is_none() && stage.tree.covered());
        let mut drawn = |part: Part<'_>| {
            let tree = &mut stage.tree;
            let bytes = picture(
                part,
                &drawing,
                tree,
                size,
                &skin,
                setter,
                clock,
                look,
                Ground::Opaque,
            )?;
            Ok::<_, String>(Picture {
                width,
                height,
                bytes,
            })
        };
        let uncut = drawn(if first { Part::Bare } else { Part::Whole })?;
        let notes = &mut writer.notes;
        let mut cut = |corner, dpi| {
            let mut picture = uncut.clone();
            if !window.cut(&mut picture, &open.look, corner, dpi) {
                let note = "this window cuts no outer corner: its pictures are square".to_owned();
                if !notes.contains(&note) {
                    notes.push(note);
                }
            }
            picture
        };
        let shown = if first {
            let mut edged = if settings.edge_dpi > 0 && settings.still.is_none() {
                cut(Corner::Own, settings.edge_dpi)
            } else {
                uncut.clone()
            };
            for pixel in edged.bytes.as_chunks_mut::<4>().0 {
                // Blend straight channels with one rounding. A translucent Direct2D brush
                // rounds its premultiplied colour before it reaches the owner's hairline.
                if let Some([alpha, red, green, blue]) = veil {
                    let a = u32::from(alpha);
                    for (channel, ink) in pixel.iter_mut().zip([blue, green, red]) {
                        let sum = u32::from(ink) * a + u32::from(*channel) * (255 - a);
                        *channel = ((sum + 127) / 255) as u8;
                    }
                }
                pixel[3] = 255;
            }
            let under = Stamp::new(width, height, edged.bytes, (0, 0), (0, 0));
            drawn(Part::Over(&under.ok_or("the window has no picture")?))?
        } else if settings.edge_dpi > 0 {
            cut(Corner::Own, settings.edge_dpi)
        } else {
            uncut
        };
        let still = settings.still.map(|(corner, dpi)| {
            let mut picture = shown.clone();
            if !window.cut(&mut picture, &open.look, corner, dpi) {
                writer
                    .notes
                    .push("this window cuts no outer corner: its pictures are square".into());
            }
            (picture, dpi)
        });
        let bounds = bounds(&open.stage, &settings.targets);
        writer.write(frame.index(), shown, bounds, open.stage.veil)?;
        if let Some((still, dpi)) = still {
            let file = writer
                .folder
                .join(format!("still-{:05}.png", frame.index()));
            let dpi = if dpi > 0 { dpi } else { 96 };
            drawing
                .write_png(&file, &still, f64::from(dpi))
                .map_err(|error| because("the still could not be written", error))?;
        }
    }
    Ok(())
}

/// Where the things a job names stand, of those that are shown.
fn bounds(stage: &Stage, targets: &[String]) -> Json {
    let mut shown = Vec::new();
    stage.tree.walk(|seen| shown.push(seen.id));
    let found = targets.iter().filter_map(|target| {
        if let Some((_, at)) = stage.boxes.iter().find(|(name, _)| name == target) {
            return Some((target.clone(), json!([at.x, at.y, at.w, at.h])));
        }
        let (_, id) = stage.named.iter().find(|(name, _)| name == target)?;
        let Pixels { x, y, w, h } = stage.tree.pixels(*id);
        shown
            .contains(id)
            .then(|| (target.clone(), json!([x, y, w, h])))
    });
    Json::Object(found.collect())
}

/// Writes each frame as the rectangle that changed since the one before, the first whole, and `frames.json` at the end.
struct Writer {
    folder: PathBuf,
    before: Option<Picture>,
    scale: f32,
    frames: Vec<String>,
    notes: Vec<String>,
}

/// The rectangle in which the colours of two pictures of one size differ: left, top, width, height.
fn changed(before: &Picture, now: &Picture) -> Option<[usize; 4]> {
    let width = now.width as usize;
    let [before, now] = [before, now].map(|each| each.bytes.as_chunks::<4>().0);
    let mut found: Option<[usize; 4]> = None;
    for (at, (one, other)) in before.iter().zip(now).enumerate() {
        if one[..3] != other[..3] {
            let (x, y) = (at % width, at / width);
            let [left, top, right, _] = found.unwrap_or([x, y, x, y]);
            found = Some([left.min(x), top, right.max(x), y]);
        }
    }
    let [left, top, right, bottom] = found?;
    Some([left, top, right - left + 1, bottom - top + 1])
}

impl Writer {
    fn new(folder: PathBuf) -> Writer {
        Writer {
            folder,
            before: None,
            scale: 1.0,
            frames: Vec::new(),
            notes: Vec::new(),
        }
    }

    fn write(
        &mut self,
        index: u64,
        picture: Picture,
        bounds: Json,
        veil: Option<[u8; 4]>,
    ) -> Result<(), String> {
        let (width, height) = (picture.width as usize, picture.height as usize);
        let part = match &self.before {
            Some(before) if (before.width, before.height) == (picture.width, picture.height) => {
                changed(before, &picture)
            }
            // A client area of another size cannot be a part of the first one's: the readers would take it for that.
            Some(_) => return Err(format!("frame {index} is of another size than the first")),
            None => Some([0, 0, width, height]),
        };
        let mut file = String::new();
        if let Some([left, top, wide, tall]) = part {
            file = format!("{index:05}.rgb");
            let mut raw = Vec::with_capacity(wide * tall * 3);
            for row in picture.bytes.chunks_exact(width * 4).skip(top).take(tall) {
                for [blue, green, red, _] in &row.as_chunks::<4>().0[left..left + wide] {
                    raw.extend([*red, *green, *blue]);
                }
            }
            fs::write(self.folder.join(&file), raw)
                .map_err(|error| because("a frame could not be written", error))?;
        }
        let mut entry = json!({
            "index": index,
            "box": part.unwrap_or_default(),
            "file": file,
            "bounds": bounds,
        });
        if let Some(veil) = veil {
            entry["veil"] = json!(veil);
        }
        self.frames.push(entry.to_string());
        self.before = Some(picture);
        Ok(())
    }

    fn finish(&self, misses: &Misses, error: Option<&str>) -> std::io::Result<()> {
        let (width, height) = self
            .before
            .as_ref()
            .map_or((0, 0), |picture| (picture.width, picture.height));
        let text = format!(
            "{{\"client\": [{width}, {height}],\n\"dpi_scale\": {},\n\"notes\": {},\n\"misses\": {},\n\"error\": {},\n\
             \"frames\": [\n{}\n]}}\n",
            self.scale,
            json!(self.notes),
            json!(misses.all()),
            json!(error),
            self.frames.join(",\n")
        );
        fs::write(self.folder.join("frames.json"), text)
    }
}

/// The pictures of a job's folder, whichever window drew them, each whole and with its index: what
/// scripts/build/motion_window.py's `pictures` gives, for two folders to be compared.
pub fn read_frames(folder: &Path) -> Result<Vec<(u64, Picture)>, String> {
    let unread = |error: String| because("the folder's frames.json cannot be read", error);
    let text = fs::read(folder.join("frames.json")).map_err(|error| unread(error.to_string()))?;
    let read: Json = serde_json::from_slice(&text).map_err(|error| unread(error.to_string()))?;
    if let Some(error) = read["error"].as_str() {
        return Err(because("the job failed", error));
    }
    let [width, height] = [0, 1].map(|at| number(&read["client"][at]));
    let mut picture = Picture::of(width, height, [0, 0, 0, 255]);
    let mut all = Vec::new();
    for entry in read["frames"].as_array().into_iter().flatten() {
        if let Some(file) = entry["file"].as_str().filter(|file| !file.is_empty()) {
            let raw = fs::read(folder.join(file)).map_err(|error| because(file, error))?;
            let [left, top, wide, tall] = [0, 1, 2, 3].map(|at| number(&entry["box"][at]) as usize);
            let fits = left + wide <= width as usize && top + tall <= height as usize;
            if !fits || raw.len() != wide * tall * 3 {
                return Err(format!("{file} is not as large as its box says"));
            }
            for (at, [red, green, blue]) in raw.as_chunks::<3>().0.iter().enumerate() {
                let (x, y) = (left + at % wide, top + at / wide);
                let to = (y * width as usize + x) * 4;
                picture.bytes[to..to + 4].copy_from_slice(&[*blue, *green, *red, 255]);
            }
        }
        all.push((entry["index"].as_u64().unwrap_or(0), picture.clone()));
    }
    Ok(all)
}
