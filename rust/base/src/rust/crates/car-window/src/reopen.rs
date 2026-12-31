//! The released command line and the validated application half of WM_COPYDATA.
use car_platform::ui::{Pixels, peer};

pub const PAGES: [&str; 6] = [
    "overview",
    "pending",
    "history",
    "statistics",
    "diagnostics",
    "settings",
];
pub const SECTIONS: [&str; 5] = [
    "general",
    "recovery",
    "continuation",
    "appearance",
    "advanced",
];

pub fn page(s: &str) -> bool {
    PAGES.contains(&s)
}
fn theme(s: &str) -> bool {
    matches!(s, "system" | "light" | "dark")
}

pub fn row(s: &str) -> bool {
    let mut parts = s.split(':');
    let (Some("message" | "once_words"), Some(id), Some(thread), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let hex = |b: u8| b.is_ascii_digit() || matches!(b, b'a'..=b'f');
    id.len() == 64
        && id.bytes().all(hex)
        && thread.len() == 36
        && thread.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                hex(b)
            }
        })
}

pub fn accepts(ask: &peer::Request, shown: bool) -> bool {
    shown
        && ask.page.as_deref().is_none_or(page)
        && ask
            .row
            .as_deref()
            .is_none_or(|r| ask.page.as_deref() == Some("pending") && row(r))
}

pub fn focus(s: &str) -> bool {
    matches!(s, "save" | "restore" | "close" | "start")
        || s.strip_prefix("page.").is_some_and(page)
        || s.strip_prefix("section.")
            .is_some_and(|k| SECTIONS.contains(&k))
        || s.strip_prefix("setting.").is_some_and(|k| {
            (1..=64).contains(&k.len())
                && k.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

fn four(s: &str, frame: bool) -> Option<[i32; 4]> {
    let mut parts = s.split(',');
    let mut values = [0; 4];
    for value in &mut values {
        let part = parts.next()?;
        let digits = if frame {
            part
        } else {
            part.strip_prefix('-').unwrap_or(part)
        };
        if digits.is_empty()
            || part.len() > if frame { 2 } else { 6 }
            || !digits.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *value = part.parse().ok()?;
    }
    parts.next().is_none().then_some(values)
}

fn bounds(s: &str) -> Option<Pixels> {
    let [x, y, w, h] = four(s, false)?;
    ([x, y, w, h].iter().all(|&v| i16::try_from(v).is_ok()) && w > 0 && h > 0)
        .then_some(Pixels::new(x, y, w, h))
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Request {
    pub page: Option<String>,
    pub section: Option<String>,
    pub theme: Option<String>,
    pub design: Option<String>,
    pub bounds: Option<Pixels>,
    pub maximized: bool,
    pub generation: u8,
    pub late_words: bool,
    pub frame: [i32; 4],
    pub focus: Option<String>,
    pub row: Option<String>,
    pub after_update: bool,
}

impl Request {
    // Invalid values of a known switch leave the last good value in place.
    pub(crate) fn take(&mut self, arg: &str) -> bool {
        match arg {
            "" | "--outside" => {}
            "--settings" => self.page = Some("settings".into()),
            "--maximized" => self.maximized = true,
            "--late-words" => self.late_words = true,
            "--after-update" => self.after_update = true,
            _ => {
                let Some((key, v)) = arg.split_once('=') else {
                    return false;
                };
                match key {
                    "--page" => {
                        if page(v) {
                            self.page = Some(v.into())
                        }
                    }
                    "--section" => {
                        if SECTIONS.contains(&v) {
                            self.section = Some(v.into())
                        }
                    }
                    "--theme" => {
                        if theme(v) {
                            self.theme = Some(v.into())
                        }
                    }
                    "--design" => {
                        if car_brand::design_name(Some(v)).is_ok() {
                            self.design = Some(v.into())
                        }
                    }
                    "--bounds" => {
                        if let Some(b) = bounds(v) {
                            self.bounds = Some(b)
                        }
                    }
                    "--frame" => {
                        if let Some(f) = four(v, true) {
                            self.frame = f
                        }
                    }
                    "--reopened" => {
                        if let [d @ b'1'..=b'9'] = v.as_bytes() {
                            self.generation = d - b'0'
                        }
                    }
                    "--focus" => {
                        if focus(v) {
                            self.focus = Some(v.into())
                        }
                    }
                    "--dialog" => {
                        if row(v) {
                            self.row = Some(v.into())
                        }
                    }
                    _ => return false,
                }
            }
        }
        true
    }

    pub fn behind(&self, capture: bool) -> bool {
        self.after_update && !capture
    }
    pub fn front(&self, capture: bool) -> bool {
        self.generation == 0 && !capture
    }

    pub fn arguments(&self, edition: &[String], stuck: bool, for_late_words: bool) -> Vec<String> {
        let mut out = vec![];
        if let Some(p) = self.page.as_deref().filter(|p| page(p)) {
            out.push(format!("--page={p}"))
        }
        if let Some(s) = self.section.as_deref().filter(|s| SECTIONS.contains(s)) {
            out.push(format!("--section={s}"))
        }
        if let Some(Pixels { x, y, w, h }) = self.bounds {
            let text = format!("{x},{y},{w},{h}");
            if bounds(&text).is_some() {
                out.push(format!("--bounds={text}"))
            }
        }
        if self.maximized {
            out.push("--maximized".into())
        }
        let [l, t, r, b] = self.frame;
        if self.frame != [0; 4] && self.frame.iter().all(|n| (0..=99).contains(n)) {
            out.push(format!("--frame={l},{t},{r},{b}"))
        }
        let theme = self
            .theme
            .as_deref()
            .filter(|v| theme(v))
            .unwrap_or("system");
        let design = car_brand::design_name(self.design.as_deref()).unwrap_or("soft");
        out.push(format!("--theme={theme}"));
        out.push(format!("--design={design}"));
        out.push(format!("--reopened={}", self.generation.clamp(1, 9)));
        if let Some(name) = self.focus.as_deref().filter(|s| focus(s)) {
            out.push(format!("--focus={name}"))
        }
        // ReopenArgumentsWritten inserts the edition page first, but appends its focus.
        for arg in edition {
            if arg.starts_with("--page=") {
                out.insert(0, arg.clone());
            } else {
                out.push(arg.clone());
            }
        }
        if stuck {
            out.push("--outside".into())
        }
        if for_late_words {
            out.push("--late-words".into())
        }
        out
    }
}

pub fn place(wanted: Pixels, area: Pixels, minimum: (i32, i32), [l, t, r, b]: [i32; 4]) -> Pixels {
    car_platform::ui::screen::placed(
        wanted,
        minimum,
        car_platform::ui::frame::Edges {
            left: l,
            top: t,
            right: r,
            bottom: b,
        },
        area,
    )
}

pub fn scaled(mut current: Pixels, size: (i32, i32), drawn: f64, now: f64) -> Pixels {
    if size != (0, 0) {
        (current.w, current.h) = size
    }
    if drawn > 0. && now > 0. {
        let length = |v: i32| ((f64::from(v) * (now / drawn)).round_ties_even() as i32).max(1);
        current.w = length(current.w);
        current.h = length(current.h);
    }
    current
}

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Keep,
    AfterSave,
    Defer,
    Adopt,
    Reopen,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Look {
    pub language: Option<String>,
    pub theme: Option<String>,
    pub design: Option<String>,
}
#[derive(Default)]
pub struct Check {
    pub opened: Look,
    pub declined: Option<Look>,
    pub dirty: bool,
    pub minimized: bool,
    pub busy: bool,
    pub holds: u32,
    pub disabled: bool,
    pub generation: u8,
    pub late: bool,
}

impl Check {
    fn ready(&self) -> Decision {
        if self.dirty {
            Decision::AfterSave
        } else if self.minimized || self.busy || self.holds > 0 || self.disabled {
            Decision::Defer
        } else {
            Decision::Reopen
        }
    }

    pub fn look(&self, new: &Look, first: bool) -> Decision {
        let changed = |a: &Option<String>, b: &Option<String>| a.is_some() && b.is_some() && a != b;
        let old = &self.opened;
        if self.declined.as_ref() == Some(new)
            || !(changed(&old.language, &new.language)
                || changed(&old.theme, &new.theme)
                || changed(&old.design, &new.design))
        {
            Decision::Keep
        } else if !self.dirty && first && !self.late && self.generation >= 2 {
            Decision::Adopt
        } else {
            self.ready()
        }
    }

    pub fn scale(&self, drawn: f64, now: f64) -> Decision {
        if now <= 0. || drawn <= 0. || (now - drawn).abs() < 0.005 {
            Decision::Keep
        } else {
            self.ready()
        }
    }

    pub fn next(&self, first: bool) -> u8 {
        if first {
            self.generation.saturating_add(1).min(9)
        } else {
            1
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Handoff {
    Hold(u64),
    Resume,
    Close,
}

/// AwaitWindow polls the new process every 50 ms. A timeout with a live
/// process passes ownership, an early exit returns it to the old window.
pub fn await_frame(elapsed_ms: u64, has_window: bool, held_off: bool, exited: bool) -> Handoff {
    if has_window && !held_off {
        Handoff::Close
    } else if exited {
        Handoff::Resume
    } else if elapsed_ms >= 10_000 {
        Handoff::Close
    } else {
        Handoff::Hold(50)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start::{Start, hand_over, parse};
    use car_platform::handover::*;
    #[test]
    fn only_a_shown_dashboard_accepts_its_six_pages_or_no_page() {
        for page in [
            "overview",
            "pending",
            "history",
            "statistics",
            "diagnostics",
            "settings",
            "",
        ] {
            let ask = peer::Request::read(page);
            assert_eq!(ask.page.as_deref(), (!page.is_empty()).then_some(page));
            assert!(accepts(&ask, true), "{page}");
            assert!(!accepts(&ask, false), "{page}");
        }
        for bad in ["advanced", "Pending", "--page=pending", "x", "<null>"] {
            assert!(!accepts(&peer::Request::read(bad), true), "{bad}");
        }
    }

    #[test]
    fn released_peer() {
        assert_eq!(
            (OPEN_REQUEST_MARK, OPEN_REQUEST_TAKEN, ANSWER_MILLISECONDS),
            (0x43415250, 0x4f50454e, 3000)
        );
        let id = format!(
            "once_words:{}:12345678-abcd-0000-1111-222222222222",
            "a".repeat(64)
        );
        let args = vec![format!("--dialog={id}"), "--settings".into()];
        let Start::Window(r) = parse(&args).unwrap() else {
            panic!()
        };
        let ask = hand_over(&args, &r, false).unwrap();
        let text = request_text(ask.page.as_deref(), ask.row.as_deref());
        assert_eq!(text, format!("pending\n{id}"));
        assert!(accepts(&peer::Request::read(&text), true));
        assert!(!accepts(&ask, false));
        assert!(accepts(&peer::Request::read(""), true));
        for bad in [
            text.to_uppercase(),
            format!("history\n{id}"),
            format!("{text} "),
            format!("pending\n{}", id.replace('a', "A")),
            "pending\n".into(),
            "other".into(),
        ] {
            assert!(!accepts(&peer::Request::read(&bad), true));
        }
    }
    #[test]
    fn released_order_and_limits() {
        let line = "--page=settings --section=appearance --bounds=-32768,32767,800,420 --maximized --frame=1,2,99,0 --theme=dark --design=plain --reopened=9 --focus=setting.one_2 --outside --late-words";
        let mut args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        args.extend(
            [
                "--bounds=-32769,1,2,3",
                "--bounds=0,0,0,4",
                "--bounds=+1,2,3,4",
                "--frame=1,2,100,0",
                "--focus=setting.A",
                "--reopened=10",
                "--design=bad",
                "--theme=bad",
            ]
            .map(String::from),
        );
        let Start::Window(r) = parse(&args).unwrap() else {
            panic!()
        };
        assert_eq!(r.arguments(&[], true, true).join(" "), line);
        assert!(
            !r.arguments(&[], false, false)
                .contains(&"--late-words".into())
        );
    }

    #[test]
    fn moving_back_uses_the_drawn_size_once_even_after_windows_resized_the_frame() {
        let down = Pixels::new(3900, 120, 1015, 701);
        let back = Pixels::new(200, 90, 1522, 1052);
        assert_eq!(scaled(down, (1522, 1052), 1.5, 1.), down);
        assert_eq!(scaled(back, (1015, 701), 1., 1.5), back);
        assert_eq!(
            scaled(down, (0, 0), 1.5, 1.),
            Pixels::new(3900, 120, 677, 467)
        );
        assert_eq!(
            scaled(Pixels::new(10, 20, 1022, 720), (0, 0), 1., 2.),
            Pixels::new(10, 20, 2044, 1440)
        );
    }
    #[test]
    fn only_a_setup_reopen_stands_behind_the_active_window() {
        for (line, probe, want) in [
            (
                "--page=settings --section=continuation --bounds=10,20,1000,618 --reopened=1 --after-update",
                false,
                true,
            ),
            ("--page=pending --reopened=1 --after-update", false, true),
            ("--page=pending --reopened=1 --after-update", true, false),
            ("--page=pending --reopened=1", false, false),
            ("", false, false),
            ("--page=history", false, false),
            ("--outside --page=pending", false, false),
        ] {
            let args = line
                .split_whitespace()
                .map(String::from)
                .collect::<Vec<_>>();
            let Start::Window(request) = parse(&args).unwrap() else {
                panic!()
            };
            assert_eq!(request.behind(probe), want, "{line}");
        }
    }
    #[test]
    fn frame_and_scale() {
        let a = Pixels::new(-1000, 0, 1000, 700);
        assert_eq!(
            place(Pixels::new(1, -20, 20, 900), a, (800, 420), [5, 2, 5, 2]),
            Pixels::new(-795, -2, 800, 704)
        );
        assert_eq!(
            scaled(a, (801, 421), 1., 1.5),
            Pixels::new(-1000, 0, 1202, 632)
        );
        assert_eq!(await_frame(500, true, true, false), Handoff::Hold(50));
        assert_eq!(await_frame(500, true, false, false), Handoff::Close);
        assert_eq!(await_frame(10000, false, false, true), Handoff::Resume);
        assert_eq!(await_frame(10000, false, false, false), Handoff::Close);
    }
    #[test]
    fn settings_and_dialog_hold_reopen() {
        let mut c = Check {
            generation: 2,
            ..Check::default()
        };
        c.opened.language = Some("en".into());
        let new = Look {
            language: Some("ko".into()),
            ..Look::default()
        };
        assert_eq!(c.look(&new, true), Decision::Adopt);
        c.late = true;
        assert_eq!(c.look(&new, true), Decision::Reopen);
        c.dirty = true;
        assert_eq!(c.look(&new, true), Decision::AfterSave);
        c.dirty = false;
        c.disabled = true;
        assert_eq!(c.scale(1., 1.25), Decision::Defer);
        assert_eq!(c.look(&new, false), Decision::Defer);
        c.declined = Some(new.clone());
        assert_eq!(c.look(&new, false), Decision::Keep);
        assert_eq!((c.next(true), c.next(false)), (3, 1));
    }
}

#[cfg(test)]
mod appearance;
