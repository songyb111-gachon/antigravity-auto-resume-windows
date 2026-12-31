//! The picture generators' jobs, answered by a Rust program (WINDOW-DESIGN.md 5, step W0c): their own readers take the
//! answer, two runs give the same bytes, the audit finds nothing on the pages as they are and the faults planted in them,
//! and two pictures laid over each other show what was planted.

use std::collections::BTreeMap;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use car_platform::ui::painter::{Bitmap, Ground};
use car_platform::ui::png::Picture;
use car_platform::ui::text::{Reading, Setting, Typesetter, Weight};
use car_platform::ui::{Drawing, Point, Rect};
use car_ui::audit::{audit, compare::compare, record};
use car_ui::layout::{Flow, Measuring};
use car_ui::paint::{Body, Skin};
use car_ui::render_job::window::{Look, Window};
use car_ui::render_job::{Answers, Misses, host, window};
use car_ui::theme::{Appearance, Corner, Design, Recipe, Role, TextSize, Theme, Token};
use car_ui::tree::Room;
use serde_json::{Value, json};

#[path = "../examples/window_jobs/pages.rs"]
mod pages;

const NO_WINDOW: u32 = 0x0800_0000;

/// A folder of its own for one test, gone when it ends.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Folder {
        let name = format!("car-ui-jobs-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The example program, which `cargo test` builds beside the tests.
fn program() -> PathBuf {
    let this = std::env::current_exe().unwrap();
    this.ancestors()
        .map(|folder| folder.join("examples").join("window_jobs.exe"))
        .find(|program| program.is_file())
        .expect("examples/window_jobs is built: cargo build -p car-ui --example window_jobs")
}

/// A Python that runs, and not the Store's stand-in that prints nothing.
fn python() -> &'static str {
    ["python", "python3", "py"]
        .into_iter()
        .find(|name| {
            let asked = Command::new(name)
                .args(["-c", "print(7)"])
                .creation_flags(NO_WINDOW)
                .output();
            asked.is_ok_and(|asked| asked.stdout.starts_with(b"7"))
        })
        .expect("the generators' readers are Python")
}

/// Every file under `folder`, by its name.
fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().to_string_lossy().into_owned();
        all.insert(name, fs::read(entry.path()).unwrap());
    }
    all
}

/// The first difference of two folders' pictures of one theme.
fn difference(one: &Folder, other: &Folder, theme: &str) -> Option<String> {
    let [one, other] = [one, other].map(|run| files(&run.at(theme)));
    assert!(one.len() > 10, "{:?}", one.keys());
    assert_eq!(
        one.keys().collect::<Vec<_>>(),
        other.keys().collect::<Vec<_>>()
    );
    one.iter().find_map(|(name, bytes)| {
        let second = &other[name];
        let same = bytes.len() == second.len();
        let at = bytes.iter().zip(second).position(|(a, b)| a != b);
        (!same || at.is_some()).then(|| {
            let differ = bytes.iter().zip(second).filter(|(a, b)| a != b).count();
            format!("{theme}/{name} differs in two runs, first at byte {at:?}, in {differ} bytes")
        })
    })
}

#[test]
fn the_generators_readers_take_what_a_rust_program_answers_twice_the_same() {
    let drawn = |name: &str| {
        let folder = Folder::new(name);
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/readers.py");
        let done = Command::new(python())
            .args(["-X", "utf8"])
            .arg(script)
            .arg(program())
            .arg(program().with_file_name("dashboard_job.exe"))
            .arg(&folder.0)
            .creation_flags(NO_WINDOW)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&done.stdout).into_owned();
        let failed = String::from_utf8_lossy(&done.stderr);
        assert!(done.status.success(), "{said}{failed}");
        assert_eq!(said.trim_end(), "read 22 frames and 6 surfaces");
        folder
    };
    // While another program draws the same face, DirectWrite answers the edge of one letter in one of two ways (car-installer's
    // render_job tests measured it). So two runs of a few must be the same to the byte, each theme whole.
    let mut runs = vec![drawn("one"), drawn("other")];
    let pair = |runs: &[Folder], theme: &str| {
        let last = runs.len() - 1;
        (0..last).find(|&one| difference(&runs[one], &runs[last], theme).is_none())
    };
    let mut same = ["light", "dark"].map(|theme| pair(&runs, theme).map(|one| (one, 1)));
    while same.iter().any(Option::is_none) && runs.len() < 7 {
        runs.push(drawn(&format!("again-{}", runs.len())));
        let last = runs.len() - 1;
        for (found, theme) in same.iter_mut().zip(["light", "dark"]) {
            *found = found.or_else(|| pair(&runs, theme).map(|one| (one, last)));
        }
    }
    for (found, theme) in same.into_iter().zip(["light", "dark"]) {
        let Some((one, other)) = found else {
            panic!("{:?}", difference(&runs[0], &runs[1], theme))
        };
        // The two folders compared frame by frame say so as well, and the two themes do not.
        let compared = |one: PathBuf, other: PathBuf| {
            let compared = Command::new(program())
                .arg("compare")
                .args([one, other])
                .creation_flags(NO_WINDOW)
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&compared.stdout).into_owned();
            (compared.status.code(), said)
        };
        let (code, said) = compared(runs[one].at(theme), runs[other].at(theme));
        let frames = if theme == "light" { 16 } else { 6 };
        assert_eq!(
            (code, said.matches(": the same").count()),
            (Some(0), frames)
        );
        let still = |theme| runs[0].at(theme).join("still-00000.png");
        let (code, said) = compared(still("light"), still("dark"));
        assert_eq!(code, Some(1));
        assert!(said.contains("the largest difference is"), "{said}");
    }
}

#[test]
fn the_program_refuses_what_it_does_not_know() {
    for arguments in [
        &["--help"][..],
        &["compare", "one"],
        &["compare", "a", "b", "--pass", "many"],
        &[],
    ] {
        let done = Command::new(program())
            .args(arguments)
            .env_remove("CODEX_AR_RENDER_PLAN")
            .creation_flags(NO_WINDOW)
            .output()
            .unwrap();
        assert_eq!(done.status.code(), Some(2), "{arguments:?}");
    }
}

/// A window job of `frames` and what came of it: the exit code and its frames.json.
fn asked(folder: &Folder, frames: Value) -> (i32, Value) {
    asked_at(folder, 1.0, 1.0, frames)
}

fn asked_at(folder: &Folder, scale: f32, text: f32, frames: Value) -> (i32, Value) {
    let words = json!({"strings": {}});
    let job = json!({
        "out": folder.at("out"), "theme": "light", "design": "soft", "scale": scale, "text": text,
        "forms": {"en": {"answers": [{"command": "strings", "argument": null, "reply": words}]}},
        "frames": frames,
    });
    let path = folder.at("job.json");
    fs::write(&path, job.to_string()).unwrap();
    let code = window::run(&path, &mut pages::Pages::default());
    let read = fs::read(folder.at("out/frames.json")).unwrap();
    (code, serde_json::from_slice(&read).unwrap())
}

#[test]
fn the_dashboard_job_refuses_to_guess_a_scale() {
    let folder = Folder::new("no-scale");
    let path = folder.at("job.json");
    let job = json!({"out":folder.at("out"), "theme":"light","design":"soft","frames":[]});
    fs::write(&path, job.to_string()).unwrap();
    assert_eq!(window::run(&path, &mut pages::Pages::default()), 2);
    let read: Value =
        serde_json::from_slice(&fs::read(folder.at("out/frames.json")).unwrap()).unwrap();
    assert_eq!(read["error"], "the job pins no scale");
}

#[test]
fn a_job_that_cannot_be_done_says_why() {
    let folder = Folder::new("why");
    let (code, read) = asked(&folder, json!([{"index": 0, "page": "nowhere"}]));
    assert_eq!(code, 2);
    assert_eq!(read["error"], "no page called nowhere is in this window");
    // A read nobody answered is a miss, which the generator refuses the picture for; the frame is drawn all the same.
    let (code, read) = asked(&folder, json!([{"index": 3, "hover": "nobody"}]));
    assert_eq!((code, &read["error"]), (0, &Value::Null));
    assert_eq!(read["misses"], json!(["dashboard"]));
    assert_eq!(read["notes"], json!(["no control is called nobody"]));
    assert_eq!(read["frames"][0]["index"], 3);
    assert_eq!(
        window::run(&folder.at("none.json"), &mut pages::Pages::default()),
        2
    );
}

#[test]
fn a_window_opened_again_goes_on_from_where_it_was() {
    let folder = Folder::new("again");
    let frames = json!([
        {"index": 0, "moment": 0, "light": 0, "hover": "nav.pending"},
        {"index": 1, "moment": 500, "light": 0, "variant": "paused"},
        {"index": 2, "moment": 1000, "light": 0, "variant": "paused"},
    ]);
    let (code, _) = asked(&folder, frames);
    assert_eq!(code, 0);
    let read = window::read_frames(&folder.at("out")).unwrap();
    let same = |one: usize, other: usize| read[one].1 == read[other].1;
    assert!(same(0, 1), "the pointer has only just left");
    assert!(!same(1, 2), "and the button cools");
}

/// High contrast is this machine's own colours, asked of Windows by the window alone: no picture is made in them.
#[test]
fn no_job_is_drawn_in_high_contrast() {
    let folder = Folder::new("contrast");
    let path = folder.at("job.json");
    let job = |theme: &str| {
        let frames = json!([{"index": 0, "moment": 0}]);
        json!({"out": folder.at("out"), "theme": theme, "design": "soft", "scale": 1.0, "text": 1.0,
               "forms": {}, "frames": frames})
    };
    for (theme, code) in [("contrast", 2), ("system", 2), ("dark", 0)] {
        fs::write(&path, job(theme).to_string()).unwrap();
        assert_eq!(
            window::run(&path, &mut pages::Pages::default()),
            code,
            "{theme}"
        );
    }
}

#[test]
fn the_lights_moment_is_the_frames_own() {
    let folder = Folder::new("light");
    let (code, _) = asked(
        &folder,
        json!([
            {"index": 0, "moment": 500, "light": 0},
            {"index": 1, "moment": 500, "light": 2200},
            {"index": 2, "moment": 500, "light": 0},
        ]),
    );
    assert_eq!(code, 0);
    let read = window::read_frames(&folder.at("out")).unwrap();
    assert!(
        read[0].1 == read[2].1,
        "the same moment is the same picture"
    );
    let differ: Vec<usize> = read[0]
        .1
        .bytes
        .iter()
        .zip(&read[1].1.bytes)
        .enumerate()
        .filter_map(|(at, (a, b))| (a != b).then_some(at / 4))
        .collect();
    let wide = read[0].1.width as usize;
    assert!(!differ.is_empty(), "the light stood still");
    let columns = differ.iter().map(|at| at % wide);
    let (from, to) = (columns.clone().min().unwrap(), columns.max().unwrap());
    let (top, bottom) = (differ[0] / wide, differ[differ.len() - 1] / wide);
    assert!(
        to - from < 60 && bottom - top < 60,
        "only the light: {from}-{to} {top}-{bottom}"
    );
}

#[test]
fn larger_text_is_a_larger_window_like_a_denser_screen() {
    let drawn = |name: &str, scale, text| {
        let folder = Folder::new(name);
        let frames = json!([{"index": 0, "moment": 0}]);
        let (code, read) = asked_at(&folder, scale, text, frames);
        assert_eq!(code, 0);
        let frames = window::read_frames(&folder.at("out")).unwrap();
        (read["client"].clone(), frames[0].1.clone())
    };
    let larger = drawn("text", 1.0, 1.5);
    assert!(larger == drawn("dense", 1.5, 1.0));
    assert!(larger.0 != drawn("plain", 1.0, 1.0).0);
}

#[test]
fn a_host_plans_from_the_words_a_job_measured_and_no_others() {
    let folder = Folder::new("host");
    let (job, answer) = (folder.at("job.json"), folder.at("answer.json"));
    let plan_at = |scale: f32, text: f32, rows: Value| {
        let asked = json!({
            "format": host::FORMAT,
            "tables": {"t": {"measure": rows}},
            "cases": [{"id": "card", "table": "t", "scale": scale, "text": text,
                       "vm": {"title": "Watching"}}],
        });
        fs::write(&job, asked.to_string()).unwrap();
        let mut small = host::Drawn::new(pages::Small::default()).unwrap();
        let code = host::run(&job, &answer, &mut small, std::io::empty(), std::io::sink());
        let read: Value = serde_json::from_slice(&fs::read(&answer).unwrap()).unwrap();
        (code, read["cases"][0].clone())
    };
    let plan = |rows| plan_at(2.0, 1.0, rows);
    let (code, case) = plan(json!([]));
    assert_eq!(code, 1);
    let error = case["error"].as_str().unwrap();
    assert!(
        error.contains("has no measure of title \"Watching\""),
        "{error}"
    );
    let room = 320.0 - 2.0 * 16.0 - 24.0 - 10.0;
    let rows = json!([
        ["title", "Watching", null, 0, 61.0, 21.0],
        ["title", "Watching", 61.5, 1, 61.0, 21.0],
        ["title", "Watching", room, 1, 61.0, 21.0],
    ]);
    let (code, case) = plan(rows.clone());
    assert_eq!((code, &case["error"]), (0, &Value::Null));
    assert_eq!(plan_at(1.0, 2.0, rows), (code, case.clone()));
    // SurfaceText's flags and physical pixels, including a fractional product of scale and text size.
    for (scale, text) in [(1.0, 1.0), (1.25, 1.5), (1.5, 1.25), (2.0, 1.0)] {
        let pixels = json!([
            ["title", "Watching", 400, 0x0c20, 122, 42],
            ["title", "Watching", 123, 0x2c10, 122, 42],
        ]);
        let (status, drawn) = plan_at(scale, text, pixels.clone());
        assert_eq!(status, 0, "{drawn}");
        let rect = &drawn["plan"]["items"][2]["rect"];
        assert_eq!(rect[2].as_i64().unwrap() - rect[0].as_i64().unwrap(), 123);
        let mut missing = pixels;
        missing[1][2] = json!(122);
        assert_eq!(plan_at(scale, text, missing).0, 1);
    }
    assert_eq!(case["plan"]["size"], json!([640, 2 * (14 + 24 + 14)]));
    let words = &case["plan"]["items"][2];
    assert_eq!(words["text"], "Watching");
    assert_eq!(
        words["rect"][2].as_i64().unwrap() - words["rect"][0].as_i64().unwrap(),
        123
    );
}

/// The words of one language, as the bridge's `strings` reply has them.
fn catalog(locale: &str) -> Value {
    let path = format!("../../../codex_auto_resume/locales/{locale}.json");
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

/// What the audit says of a page in `locale` at `scale`, in a window `narrower` DIPs less wide than it opens.
fn audited(page: &str, locale: &str, scale: f32, narrower: f32) -> (Vec<String>, String) {
    let drawing = Drawing::new().unwrap();
    let look = Look {
        theme: Theme::new(Appearance::Dark, Design::Soft, None),
        scale,
        locale: locale.to_owned(),
        flow: Flow::of(locale),
    };
    let replies =
        json!([{"command": "strings", "argument": null, "reply": {"strings": catalog(locale)}}]);
    let answers = Answers::read(&replies, &Misses::default());
    let mut pages = pages::Pages::default();
    let mut stage = pages.open(&look, &answers).unwrap();
    if page != "overview" {
        let frame = json!({"page": page});
        let clock = car_ui::clock::Clock::at_moment(std::time::Duration::ZERO);
        let frame = window::Frame(&frame);
        assert!(
            pages
                .put(&mut stage, &look, frame, &clock, &answers, &mut Vec::new())
                .unwrap()
        );
    }
    let reading = match look.flow {
        Flow::LeftToRight => Reading::LeftToRight,
        Flow::RightToLeft => Reading::RightToLeft,
    };
    let setter = Typesetter::new(&drawing, locale, reading);
    let measuring = Measuring {
        measure: &setter,
        text: TextSize::default(),
        scale,
    };
    let room = Room {
        width: stage.size.0 as i32 - (narrower * scale) as i32,
        height: stage.size.1 as i32,
        scale,
        flow: look.flow,
    };
    stage.tree.arrange(room, measuring);
    let place = format!("{locale}/{page}");
    let skin = Skin::new(&drawing, look.theme.clone());
    let found = audit(&place, &stage.tree, &skin, measuring, look.flow);
    (found, record(&place, &stage.tree))
}

#[test]
fn the_audit_finds_nothing_on_the_pages_and_a_page_too_narrow_for_its_words() {
    for page in ["overview", "test"] {
        for locale in ["en", "ko", "de", "ar"] {
            for scale in [1.0, 1.5] {
                let (found, record) = audited(page, locale, scale, 0.0);
                assert_eq!(found, Vec::<String>::new());
                assert!(record.starts_with(&format!("== {locale}/{page}\n/:window 0,0,")));
            }
        }
    }
    let (found, _) = audited("overview", "de", 1.0, 800.0);
    assert!(
        found.iter().any(|line| line.starts_with("de/overview/tab ")
            && line.contains("Ausstehend")
            && line.contains(" wide, has ")),
        "{found:#?}"
    );
}

/// What is drawn for the planted differences: a card, a button and a word.
#[derive(Clone, Copy)]
struct Planted {
    left: f32,
    corner: Corner,
    weight: Weight,
}

const AS_IT_IS: Planted = Planted {
    left: 24.0,
    corner: Corner::Control,
    weight: Weight::Regular,
};

fn planted(with: Planted) -> Picture {
    let drawing = Drawing::new().unwrap();
    let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Soft, None));
    let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
    let mut bitmap = Bitmap::new(&drawing, 360, 200, 1.0, Ground::Opaque).unwrap();
    bitmap
        .draw(|painter| {
            painter.fill(
                Rect::new(0.0, 0.0, 360.0, 200.0),
                skin.colour(Token::Canvas),
            );
            let body = |left, corner| {
                let body = Body {
                    corner,
                    fill: skin.colour(Token::Raised),
                    edge: skin.colour(Token::Line),
                    depth: Some(Recipe::Control),
                };
                skin.body(painter, Rect::new(left, 24.0, 90.0, 34.0), body);
            };
            body(with.left, Corner::Control);
            body(220.0, with.corner);
            let mut style = Role::Title.style(TextSize::default());
            style.weight = with.weight;
            let words = setter
                .paragraph("Watching for interruptions", &Setting::line(style))
                .unwrap();
            painter.text(&words, Point::new(24.0, 130.0), skin.colour(Token::Ink));
        })
        .unwrap();
    Picture {
        width: 360,
        height: 200,
        bytes: bitmap.pixels().unwrap(),
    }
}

#[test]
fn two_pictures_show_a_moved_box_another_radius_and_another_weight() {
    let one = planted(AS_IT_IS);
    assert!(compare(&one, &planted(AS_IT_IS), 0).unwrap().is_same());
    // Where each stands, with its shadow: the first button, the second, the words.
    let areas = [(0, 0, 190, 100), (190, 0, 170, 100), (0, 110, 360, 60)];
    let plants = [
        (
            0,
            Planted {
                left: 25.0,
                ..AS_IT_IS
            },
        ),
        (
            1,
            Planted {
                corner: Corner::Card,
                ..AS_IT_IS
            },
        ),
        (
            2,
            Planted {
                weight: Weight::Strong,
                ..AS_IT_IS
            },
        ),
    ];
    let mut shares = Vec::new();
    for (area, with) in plants {
        let found = compare(&one, &planted(with), 0).unwrap();
        assert!(!found.is_same() && found.most > 20, "{area}: {found}");
        let (x, y, w, h) = areas[area];
        for place in &found.places {
            let inside = place.x >= x
                && place.y >= y
                && place.x + place.w <= x + w
                && place.y + place.h <= y + h;
            assert!(inside, "{area}: {found}");
        }
        shares.push(found.share());
    }
    assert!(shares.iter().all(|share| *share < 0.1), "{shares:?}");
    // Every planted difference at once is three places.
    let all = Planted {
        left: 25.0,
        corner: Corner::Card,
        weight: Weight::Strong,
    };
    let found = compare(&one, &planted(all), 20).unwrap();
    for (x, y, w, h) in areas {
        assert!(
            found
                .places
                .iter()
                .any(|place| place.x >= x && place.x < x + w && place.y >= y && place.y < y + h),
            "{found}"
        );
    }
}

#[test]
fn a_picture_written_and_read_again_is_the_same() {
    let folder = Folder::new("png");
    let drawing = Drawing::new().unwrap();
    let mut picture = planted(AS_IT_IS);
    // A corner cut out of it, half clear, as a still has.
    for (at, alpha) in [(0, 0), (4, 128)] {
        picture.bytes[at..at + 4].copy_from_slice(&[if alpha == 0 { 0 } else { 90 }, 0, 0, alpha]);
    }
    let file = folder.at("one.png");
    drawing.write_png(&file, &picture, 144.0).unwrap();
    let read = drawing.read_png(&file).unwrap();
    assert!(compare(&picture, &read, 0).unwrap().is_same());
}
