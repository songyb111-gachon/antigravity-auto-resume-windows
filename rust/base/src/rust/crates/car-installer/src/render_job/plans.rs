use super::*;

#[cfg(not(car_product_file))]
const PLANS: [&str; 2] = [
    include_str!("../../../../../../scripts/build/motion/install-en.json"),
    include_str!("../../../../../../scripts/build/motion/install-ko.json"),
];
#[cfg(not(car_product_file))]
const SCENES: &str = include_str!("../../../../../../scripts/build/motion/install-scenes.json");

#[cfg(not(car_product_file))]
fn plan(raw: &str) -> Json {
    let mut job = raw.parse::<Json>().unwrap();
    assert_eq!(job["scenes_from"], "install-scenes.json");
    let release = include_str!("../../../../../../scripts/release.json")
        .parse::<Json>()
        .unwrap();
    let archive = text(&release, "archive").replace("{version}", "0.6.29");
    let expanded = SCENES
        .replace("${archive}", &archive)
        .replace("${edition}", text(&job, "edition"))
        .parse::<Json>()
        .unwrap();
    job["events"] = expanded["events"].clone();
    job["scenes"] = expanded["scenes"].clone();
    job["targets"] = r#"["button.forward"]"#.parse::<Json>().unwrap();
    job
}

fn layout<'a>(setter: &'a Typesetter, theme: &'a Theme) -> Layout<'a> {
    Layout {
        measure: Measuring {
            measure: setter,
            text: TextSize::default(),
            scale: 1.5,
        },
        flow: Direction::LeftToRight,
        theme,
        work_height: 0,
        commands: Default::default(),
    }
}

#[cfg(not(car_product_file))]
#[test]
fn both_plans_walk_the_pages_and_hold_every_step() {
    if !car_brand::names::IS_CODEX {
        return;
    }
    let d = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    for raw in PLANS {
        let job = plan(raw);
        let setter = typesetter(&d, text(&job, "locale"), Direction::LeftToRight);
        let layout = layout(&setter, &theme);
        let mut driver = Driver::new(&job);
        let mut notes = vec![];
        let mut visited = vec![];
        let mut stages: Vec<(&str, u64)> = vec![];
        let mut frame = Json::Null;
        let mut now = 0u64;
        let mut count = 0;
        for scene in job["scenes"].as_array().unwrap() {
            for step in scene["steps"].as_array().unwrap() {
                if let Some(page) = step["set"]["page"].as_str() {
                    frame["page"] = page.into();
                    frame["moment"] = now.into();
                    let mut view = driver.put(&frame, &layout, &mut notes).unwrap();
                    if page == "finish" {
                        for delta in (16..=400).step_by(16) {
                            frame["moment"] = (now + delta).into();
                            view = driver.put(&frame, &layout, &mut notes).unwrap();
                            if view.page == Page::Finish {
                                break;
                            }
                        }
                    }
                    assert_eq!(name(view.page), page);
                    if visited.is_empty() {
                        assert_eq!(now, 0)
                    }
                    visited.push(view.page);
                }
                if let Some(range) = step["events"].as_array() {
                    assert_eq!(range[0], count + 1);
                    let start = count;
                    for i in start..range[1].as_u64().unwrap() {
                        let event = &driver.events[i as usize];
                        let before = driver.window.progress.at;
                        frame["progress"] = (i + 1).into();
                        frame["moment"] = now.into();
                        frame["light"] = now.into();
                        let view = driver.put(&frame, &layout, &mut notes).unwrap();
                        assert!(view.bar.is_some());
                        let w = &driver.window;
                        let p = &w.progress;
                        assert!(p.at >= before && p.at < 1.);
                        if let Some((key, _, _)) = crate::progress::counted(text(event, "line")) {
                            assert_eq!(key, p.step);
                            assert!(p.at > before || before == 0.99, "{event} {before}");
                        }
                        let hold = event["hold"].as_u64().unwrap();
                        if p.step != "starting" {
                            if stages.last().is_none_or(|v| v.0 != p.step) {
                                stages.push((p.step, 0))
                            }
                            stages.last_mut().unwrap().1 += hold;
                            assert_eq!(w.rows(Page::Progress)[1].text, w.words.step(p.step));
                        }
                        now += hold;
                        count += 1;
                    }
                }
                now += step["hold"].as_u64().unwrap_or(0)
                    + step["frames"].as_u64().unwrap_or(0) * step["step"].as_u64().unwrap_or(0);
            }
        }
        assert_eq!(count as usize, driver.events.len());
        assert_eq!(visited, driver.window.flow.pages());
        assert_eq!(
            stages.iter().map(|p| p.0).collect::<Vec<_>>(),
            [
                "unpack", "codex", "prepare", "files", "plugin", "setup", "check"
            ]
        );
        assert!(stages.iter().all(|p| p.1 >= 900), "{stages:?}");
        assert_eq!(driver.window.bar.shown(&driver.clock), 1.);
        assert!(notes.is_empty());
    }
}

#[test]
fn frame_clock_tracks_the_displayed_bar_and_only_finishes_once() {
    let d = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let setter = typesetter(&d, "en", Direction::LeftToRight);
    let layout = layout(&setter, &theme);
    let job = r#"{"events":[{"line":"  Copying the program files into place"}]}"#
        .parse::<Json>()
        .unwrap();
    let mut driver = Driver::new(&job);
    let mut frame = Json::Null;
    let mut last = 0.;
    let mut advances = 0;
    let mut finished = None;
    for ms in (0..=800u64).step_by(16) {
        frame["moment"] = ms.into();
        frame["progress"] = 1.into();
        frame["page"] = if ms < 400 { "progress" } else { "finish" }.into();
        let view = driver.put(&frame, &layout, &mut vec![]).unwrap();
        let b = bounds(&view, &driver.window, &driver.clock, &job);
        if view.page == Page::Finish {
            assert!(ms >= 400);
            finished.get_or_insert(ms);
            assert_eq!(driver.window.bar.shown(&driver.clock), 1.);
        } else {
            assert!(finished.is_none());
            let shown = b["bar.shown"][0].as_f64().unwrap();
            assert!(shown >= last && shown < 1.);
            if shown > last && shown < 0.5 {
                advances += 1
            }
            last = shown;
        }
    }
    assert!(advances >= 2 && finished.is_some());
    assert_eq!(driver.window.log.matches("Exit code: 0").count(), 1);
}

/// Read the same rectangles as the documentation composer, without producing a document.
#[test]
fn the_composer_rebuilds_native_deltas_and_tracks_their_inputs() {
    let dir = folder();
    let mut writer = Writer::default();
    let mut sample = Picture::of(3, 2, [3, 2, 1, 255]);
    for index in 0..3 {
        if index == 1 {
            sample.bytes[16..19].copy_from_slice(&[6, 5, 4]);
        }
        writer
            .write(&dir.path, index, Page::Welcome, Json::Null, sample.clone())
            .unwrap();
    }
    assert_eq!(writer.frames[1]["box"], Json::from([1, 1, 1, 1]));
    assert_eq!(writer.frames[2]["file"], "");
    fs::write(
        dir.path.join("entries.json"),
        Json::Array(writer.frames).to_string(),
    )
    .unwrap();
    let probe = r#"
import hashlib, json, sys, types
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path('scripts/build').resolve()))
import make_install_motion as motion
folder = Path(sys.argv[1])
entries = json.loads((folder / 'entries.json').read_text(encoding='utf8'))
frames = list(motion.pictures({'frames': entries}, folder))
first = bytes([1, 2, 3]) * 6
last = first[:12] + bytes([4, 5, 6]) + first[15:]
assert frames == [(i, (3, 2), rgb, {}) for i, rgb in enumerate((first, last, last))]

# Only the file reader is needed. Never load the capture program.
reads = set()
original = Path.open
def checked(path, *args, **kw):
    assert not path.name.endswith('.ko.md'), path
    reads.add(path)
    return original(path, *args, **kw)
def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()
shots = types.SimpleNamespace(input_digest=digest)
sys.modules['make_screenshots'] = shots
with patch.object(Path, 'open', checked):
    for name in motion.PLAN_NAMES:
        reads.clear()
        plan = motion.load(name)
        before = motion.render_input(plan)
        for source in ('view', 'render_job'):
            changed = motion.ROOT / f'src/rust/crates/car-installer/src/{source}.rs'
            assert changed in reads, changed
            with patch.object(shots, 'input_digest', lambda p: 'changed' if p == changed else digest(p)):
                assert motion.render_input(plan) != before
"#;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../..");
    // Cargo puts the folder of its programs first in PATH, and one of them is the installation's own `python.exe`.
    let ours = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| root.join("src/rust/target"))
        .canonicalize()
        .unwrap();
    let path = std::env::var_os("PATH").unwrap();
    let python = std::env::split_paths(&path)
        .filter(|folder| !folder.canonicalize().is_ok_and(|at| at.starts_with(&ours)))
        .map(|folder| folder.join("python.exe"))
        .filter(|each| each.metadata().is_ok_and(|file| file.len() > 0))
        .find(|each| {
            let asked = [each.to_str().unwrap(), "-c", "print(7)"];
            crate::contracts::ran(&asked, &root).1.starts_with('7')
        })
        .expect("the documentation's composer is Python");
    let asked = [
        python.to_str().unwrap(),
        "-I",
        "-B",
        "-X",
        "utf8",
        "-c",
        probe,
        dir.path.to_str().unwrap(),
    ];
    let (done, _, errors) = crate::contracts::ran(&asked, &root);
    assert!(done, "{errors}");
}

#[cfg(not(car_product_file))]
#[test]
fn motion_evidence_matches_the_published_bytes_and_budget() {
    let manifest = include_str!("../../../../../../assets/install-motion.json")
        .parse::<Json>()
        .unwrap();
    for raw in PLANS {
        let plan = plan(raw);
        let path = text(&plan, "output");
        let bytes = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../../..")
                .join(path),
        )
        .unwrap();
        let image = &manifest["images"][path];
        assert_eq!(image["bytes"], bytes.len());
        assert_eq!(image["sha256"], car_platform::paths::sha256_hex(&bytes));
        assert!(bytes.len() as u64 <= plan["budget"]["cap"].as_u64().unwrap());
        let proof = &manifest["fidelity"][text(&plan, "locale")];
        assert_eq!(proof["passed"], true);
        assert_eq!(proof["client"], Json::from([900, 900]));
        assert_eq!(proof["outside"], 0);
    }
}

#[cfg(not(car_product_file))]
#[test]
fn motion_controls_and_log_tail() {
    use car_ui::controls::Control;
    let d = Drawing::new().unwrap();
    let theme = Theme::new(Appearance::Light, Design::Soft, None);
    let setter = typesetter(&d, "en", Direction::LeftToRight);
    let layout = layout(&setter, &theme);
    let mut job = plan(PLANS[0]);
    job["events"] = Json::Array(
        (0..100)
            .map(|i| {
                let mut e = Json::Null;
                e["line"] = format!("line {i}").into();
                e
            })
            .collect(),
    );
    let mut driver = Driver::new(&job);
    let mut notes = vec![];
    for (key, pressed) in [("hover", false), ("pressed", true)] {
        let mut frame = Json::Null;
        frame[key] = "button.forward".into();
        let v = driver.put(&frame, &layout, &mut notes).unwrap();
        let id = v.node(Action::Forward).unwrap();
        let press = v.tree.get::<Spoken<Button>>(id).unwrap().0.touch().press();
        assert!(press.over());
        assert_eq!(press.is_down(), pressed);
        assert_eq!(
            bounds(&v, &driver.window, &driver.clock, &job)["button.forward"],
            rect(v.tree.pixels(id))
        );
    }
    let frame = r#"{"page":"progress","progress":100,"log":true}"#.parse::<Json>().unwrap();
    let mut v = driver.put(&frame, &layout, &mut notes).unwrap();
    assert!(v.node(Action::Forward).is_none());
    let c = Clock::at_moment(Duration::ZERO);
    let skin = Skin::new(&d, theme.clone());
    let _ = picture(&d, &skin, &setter, &c, &mut v).unwrap();
    let b = bounds(&v, &driver.window, &c, &job);
    assert_eq!(
        b["area.0"],
        rect(v.tree.pixels(v.node(Action::Log).unwrap()))
    );
    let scroll = &b["scroll.0"];
    let first = number(&scroll[0]);
    let total = number(&scroll[1]);
    let visible = number(&scroll[2]);
    assert!(
        total >= 100 && first > 0 && (first + visible).abs_diff(total) <= 1,
        "{b}"
    );
    assert!(driver.window.log.ends_with("line 99\r\n"));
    assert!(notes.is_empty());
}
