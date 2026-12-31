//! The frames the README's motion pictures are made of, drawn by the whole job and looked at: ledger LED6, the rows of
//! tests/test_motion_fades.py, _fades_render, _veil_edge, _window and _window_sweep. Nothing is captured.
use super::*;
use car_platform::ui::png::Picture;
use car_ui::{
    render_job::Json,
    theme::{Appearance, Design, Theme, Token},
};
use std::path::PathBuf;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("car-window-motion-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
struct Job {
    said: Json,
    pictures: Vec<Picture>,
}
/// `frames` drawn by the job itself, one after another.
fn job(name: &str, head: &str, targets: &str, frames: &[String]) -> Job {
    let folder = Folder::new(name);
    let mut answers = tests::replies();
    let more = r#"[{"command":"timeline","reply":{"ok":true,"result":{"events":[{"code":"detected","at":1799990000},{"code":"claim","at":1799990060}],"receipts":[]}}},
        {"command":"retry-now","reply":{"ok":true,"result":{"usage_check":"asked"}}}]"#;
    let more: Json = more.parse().unwrap();
    let list = answers.as_array_mut().unwrap();
    list.extend(more.as_array().unwrap().iter().cloned());
    let frames: Vec<_> = frames
        .iter()
        .enumerate()
        .map(|(i, f)| format!(r#"{{"index":{i},"locale":"en","light":0,{}"#, &f[1..]))
        .collect();
    let raw = format!(
        r#"{{"design":"soft",{head},"targets":{targets},"frames":[{}]}}"#,
        frames.join(",")
    );
    let mut job: Json = raw.parse().unwrap();
    job["out"] = folder.0.join("out").to_str().unwrap().into();
    job["forms"]["en"]["answers"] = answers;
    let path = folder.0.join("job.json");
    std::fs::write(&path, job.to_string()).unwrap();
    let mut window = Dashboard {
        epoch: Some(1_800_000_000.),
        ..Default::default()
    };
    let code = window::run(&path, &mut window);
    let said = std::fs::read_to_string(folder.0.join("out/frames.json")).unwrap();
    let said: Json = said.parse().unwrap();
    assert_eq!(code, 0, "{}", said["error"]);
    assert!(
        said["notes"].as_array().unwrap().is_empty(),
        "{}",
        said["notes"]
    );
    assert!(
        said["misses"].as_array().unwrap().is_empty(),
        "{}",
        said["misses"]
    );
    let pictures = window::read_frames(&folder.0.join("out")).unwrap();
    assert_eq!(pictures.len(), frames.len());
    Job {
        said,
        pictures: pictures.into_iter().map(|(_, p)| p).collect(),
    }
}
type Box = [usize; 4];
impl Job {
    fn wide(&self) -> usize {
        self.pictures[0].width as usize
    }
    fn high(&self) -> usize {
        self.pictures[0].height as usize
    }
    fn target(&self, frame: usize, name: &str) -> Option<Box> {
        let at = &self.said["frames"][frame]["bounds"][name];
        at.is_array()
            .then(|| [0, 1, 2, 3].map(|i| at[i].as_u64().unwrap() as usize))
    }
    fn veil(&self, frame: usize) -> Option<Vec<u64>> {
        let veil = self.said["frames"][frame]["veil"].as_array()?;
        Some(veil.iter().map(|v| v.as_u64().unwrap()).collect())
    }
    /// Red, green, blue.
    fn pixel(&self, frame: usize, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.wide() + x) * 4;
        let p = &self.pictures[frame].bytes;
        [p[at + 2], p[at + 1], p[at]]
    }
    fn part(&self, frame: usize, [x, y, w, h]: Box) -> Vec<[u8; 3]> {
        (y..y + h)
            .flat_map(|y| (x..x + w).map(move |x| (x, y)))
            .map(|(x, y)| self.pixel(frame, x, y))
            .collect()
    }
    fn level(&self, frame: usize, at: Box) -> f64 {
        let part = self.part(frame, at);
        let sum: u64 = part.iter().flatten().map(|v| u64::from(*v)).sum();
        sum as f64 / (part.len() * 3) as f64
    }
    /// Part of the way through a fade: on average strictly between two frames there.
    fn between(&self, frame: usize, rest: usize, full: usize, at: Box) -> bool {
        let [part, rest, full] = [frame, rest, full].map(|i| self.level(i, at));
        let (low, high) = (rest.min(full), rest.max(full));
        high - low > 1. && low + 0.2 < part && part < high - 0.2
    }
    fn same(&self, a: usize, b: usize) -> bool {
        self.pictures[a].bytes == self.pictures[b].bytes
    }
    /// Where two frames differ: left, top, right, bottom.
    fn differ(&self, a: usize, b: usize) -> Option<Box> {
        let mut found: Option<Box> = None;
        for y in 0..self.high() {
            for x in 0..self.wide() {
                if self.pixel(a, x, y) != self.pixel(b, x, y) {
                    let [l, t, r, d] = found.unwrap_or([x, y, x, y]);
                    found = Some([l.min(x), t, r.max(x + 1), d.max(y + 1)]);
                }
            }
        }
        found
    }
}
fn frame(page: &str, more: &str) -> String {
    let own = match page {
        "pending" => r#","selected":{"pending":0}"#,
        "settings" => r#","section":"general""#,
        _ => "",
    };
    let comma = if more.is_empty() { "" } else { "," };
    format!(r#"{{"page":"{page}"{own}{comma}{more}}}"#)
}

#[test]
fn the_current_tab_glides_on_the_picture_clock() {
    let j = job(
        "tab",
        r#""theme":"light","scale":1"#,
        r#"["page.pending"]"#,
        &[
            frame("overview", r#""moment":0"#),
            frame("pending", r#""moment":1000"#),
            frame("pending", r#""moment":1080"#),
            frame("pending", r#""moment":1400"#),
        ],
    );
    let tab = j.target(1, "page.pending").unwrap();
    // The word takes its new weight immediately. The well behind it glides.
    let [x, y, _, h] = tab;
    let margin = [x, y, 8, h];
    assert!(j.part(0, margin) == j.part(1, margin));
    assert!(j.between(2, 1, 3, tab));
}

#[test]
fn a_fresh_dialog_is_at_rest_until_the_pointer_arrives() {
    let dialog = r#""dialog":{"kind":"timeline"}"#;
    let j = job(
        "rest",
        r#""theme":"light","scale":1"#,
        r#"["dialog.window"]"#,
        &[
            frame("pending", dialog),
            frame("pending", &format!(r#"{dialog},"moment":7000"#)),
        ],
    );
    assert!(j.target(1, "dialog.window").is_some() && j.same(0, 1));
}

#[test]
fn each_fresh_close_remembers_when_the_pointer_came_and_when_it_pressed() {
    for kind in ["timeline", "logs"] {
        let at = |ms, action: &str| {
            let face = if action.is_empty() {
                String::new()
            } else {
                format!(r#","{action}":"dialog.close""#)
            };
            frame(
                "pending",
                &format!(r#""dialog":{{"kind":"{kind}","waiting":true}},"moment":{ms}{face}"#),
            )
        };
        let j = job(
            kind,
            r#""theme":"light","scale":1"#,
            r#"["dialog.close"]"#,
            &[
                at(0, ""),
                at(1000, "hover"),
                at(1050, "hover"),
                at(1400, "hover"),
                at(1500, "pressed"),
                at(1520, "pressed"),
                at(1800, "pressed"),
                at(2000, ""),
                at(2100, "hover"),
            ],
        );
        let close = j.target(0, "dialog.close").unwrap();
        let face = |i| j.part(i, close);
        assert!(
            face(0) == face(1) && j.between(2, 1, 3, close),
            "{kind} hover"
        );
        assert!(
            face(3) == face(4) && j.between(5, 4, 6, close),
            "{kind} press"
        );
        assert!(face(7) == face(0) && face(8) == face(0), "{kind} return");
    }
}

#[test]
fn the_menu_the_dialog_the_answer_and_the_list_fade_as_the_window_does() {
    let pending = |more: &str| frame("pending", more);
    let settings = |more: &str| frame("settings", more);
    let list = |more: &str| {
        settings(&format!(
            r#""droplist":{{"field":"interface_language"{more}}}"#
        ))
    };
    let said = r#""answered":"retry-now""#;
    let dialog = |more: &str| pending(&format!(r#"{said},"dialog":{{"kind":"timeline"{more}}}"#));
    let j = job(
        "fades",
        r#""theme":"light","scale":1"#,
        r#"["menu.0","dialog.window","setting.interface_language","row.en","row.ko","row.none"]"#,
        &[
            pending(""),
            pending(r#""menu":{"at":"task.0","appear_ms":75}"#),
            pending(r#""menu":{"at":"task.0"}"#),
            pending(r#""menu":{"at":"task.0","close_ms":30}"#),
            pending(""),
            pending(said),
            dialog(r#","appear_ms":60"#),
            dialog(""),
            settings(""),
            list(r#","appear_ms":75"#),
            list(""),
            list(r#","close_ms":30"#),
            settings(""),
        ],
    );
    let item = j.target(2, "menu.0").unwrap();
    assert!(j.between(1, 0, 2, item) && j.between(3, 4, 2, item));
    assert!(j.same(4, 0) && !j.same(5, 4));
    // The dialog over its veil: neither the window as it was nor the dialog at rest, and the veil comes in with it.
    let window = j.target(7, "dialog.window").unwrap();
    let levels = [5, 6, 7].map(|i| j.level(i, window));
    assert!((levels[1] - levels[0]).abs() > 0.5 && (levels[1] - levels[2]).abs() > 0.5);
    assert!(j.between(6, 5, 7, [2, 2, 6, j.high() - 4]));
    // The list opens under its field, its rows named by what they choose.
    let field = j.target(10, "setting.interface_language").unwrap();
    let rows = ["row.en", "row.ko"].map(|name| j.target(10, name).unwrap());
    for [x, y, w, h] in rows {
        assert!(y >= field[1] + field[3] && x < field[0] + field[2] && x + w > field[0] && h > 0);
    }
    assert!(rows[1] != rows[0] && rows[0][3] == rows[1][3] && rows[0][0] == rows[1][0]);
    assert_eq!(j.target(10, "row.none"), None);
    for gone in [8, 11, 12] {
        assert_eq!(j.target(gone, "row.en"), None);
    }
    assert!(j.between(9, 8, 10, rows[0]) && j.between(11, 12, 10, rows[0]));
    let face = [field[0], field[1], field[2], field[3] / 2];
    assert!(j.part(10, face) != j.part(8, face), "it looks open");
    assert!(
        j.part(11, face) == j.part(12, face),
        "its closed look, arrived"
    );
}

#[test]
fn on_a_clocked_picture_the_drop_down_glides_open_and_closed_with_the_frames() {
    let at = |ms: u32, more: &str| {
        let list = if more.is_empty() {
            String::new()
        } else {
            format!(r#","droplist":{{"field":"interface_language",{more}}}"#)
        };
        frame("settings", &format!(r#""moment":{ms}{list}"#))
    };
    let j = job(
        "clock",
        r#""theme":"light","scale":1"#,
        r#"["setting.interface_language"]"#,
        &[
            at(0, ""),
            at(1000, r#""appear_ms":0"#),
            at(1080, r#""appear_ms":80"#),
            at(1400, r#""appear_ms":400"#),
            at(2000, r#""close_ms":0"#),
            at(2060, r#""close_ms":60"#),
            at(2600, ""),
        ],
    );
    let field = j.target(0, "setting.interface_language").unwrap();
    // Its chevron, at its end, and its edge.
    let face = [field[0], field[1], field[2], field[3] / 2];
    let shown = |i| j.part(i, face);
    assert!(shown(1) == shown(0), "it sets out from its closed look");
    assert!(shown(2) != shown(0) && shown(2) != shown(3), "half way");
    assert!(shown(4) == shown(3) && shown(5) != shown(3) && shown(5) != shown(6));
    assert!(shown(6) == shown(0));
}

#[test]
fn the_windows_edge_is_cut_first_and_the_veil_dims_it_with_the_rest() {
    let dialog = r#""dialog":{"kind":"timeline"}"#;
    let part = r#""dialog":{"kind":"timeline","appear_ms":60}"#;
    let frames = [
        frame("pending", ""),
        frame("pending", dialog),
        frame("pending", part),
        frame("pending", r#""menu":{"at":"task.0"}"#),
    ];
    for (theme, ink, full) in [
        (Appearance::Light, Token::Ink, 51),
        (Appearance::Dark, Token::ShadowDark, 82),
    ] {
        let name = if full == 51 { "light" } else { "dark" };
        let head = format!(r#""theme":"{name}","scale":1.5,"edge_dpi":144"#);
        let j = job(
            &format!("edge-{name}"),
            &head,
            r#"["dialog.window"]"#,
            &frames,
        );
        let ink = Theme::new(theme, Design::Soft, None).colour(ink);
        let ink = [ink.r, ink.g, ink.b];
        let said = |alpha: u64| [vec![alpha], ink.map(u64::from).to_vec()].concat();
        assert_eq!([0, 3].map(|i| j.veil(i)), [None, None]);
        assert_eq!(j.veil(1).unwrap(), said(full));
        let coming = j.veil(2).unwrap();
        assert!(coming[0] > 0 && coming[0] < full && coming[1..] == said(0)[1..]);
        let under = |rest: [u8; 3]| {
            [0, 1, 2].map(|c| {
                let (ink, rest) = (u64::from(ink[c]), u64::from(rest[c]));
                ((ink * full + rest * (255 - full) + 127) / 255) as i32
            })
        };
        let (w, h) = (j.wide(), j.high());
        let mut spots = vec![
            (w / 2, 0),
            (0, h / 2),
            (w / 2, 1),
            (w - 1, h / 2),
            (w / 2, h - 1),
        ];
        spots.extend((0..24).flat_map(|y| (0..24).map(move |x| (x, y))));
        for (x, y) in spots {
            let rest = j.pixel(0, x, y);
            if rest == [0; 3] {
                continue; // outside the corner
            }
            let veiled = j.pixel(1, x, y).map(i32::from);
            let wanted = under(rest);
            let far = (0..3).map(|c| (veiled[c] - wanted[c]).abs()).max().unwrap();
            assert!(far <= 1, "{name} {x} {y}: {rest:?} {veiled:?} {wanted:?}");
        }
        // The hairline is a line of its own, dimmed or not; a menu leaves it as it was.
        for i in [0, 1] {
            assert_ne!(j.pixel(i, 0, h / 2), j.pixel(i, 3, h / 2));
        }
        assert_eq!(j.pixel(3, 0, h / 2), j.pixel(0, 0, h / 2));
        assert_eq!(j.pixel(3, w / 2, 0), j.pixel(0, w / 2, 0));
    }
}

#[test]
fn the_sweep_moves_the_light_alone_and_the_line_comes_in_as_it_ends() {
    let sweep = |ms: f64| frame("overview", &format!(r#""sweep":{ms}"#));
    let over = car_ui::light::SWEEP.as_millis() as f64;
    let mut frames = vec![frame("overview", "")];
    frames.extend([0., 400., 835., 1050., 1265., over].map(sweep));
    let j = job(
        "sweep",
        r#""theme":"light","scale":1"#,
        r#"["overview.toggle","header.detail","header.light"]"#,
        &frames,
    );
    assert!(j.same(6, 0), "over: the window at rest");
    let light = j.target(0, "header.light").unwrap();
    let line = j.target(0, "header.detail").unwrap();
    // Before its glide the line is not there; half way through it is part way; after it only the light moves.
    let ground = j.pixel(0, line[0] + line[2] - 2, line[1] + 2);
    assert!(j.part(3, line).iter().all(|p| *p == ground) && j.part(2, line) == j.part(3, line));
    assert!(j.part(4, line) != j.part(3, line) && j.part(4, line) != j.part(0, line));
    assert!(j.part(5, line) == j.part(0, line));
    for (a, b) in [(2, 3), (0, 5), (2, 1)] {
        let [l, t, r, d] = j.differ(a, b).unwrap();
        assert!(
            l >= light[0] && t >= light[1] && r <= light[0] + light[2] && d <= light[1] + light[3],
            "{a} {b}"
        );
    }
}
