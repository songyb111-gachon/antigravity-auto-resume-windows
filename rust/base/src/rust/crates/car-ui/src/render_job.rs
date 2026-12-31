//! The jobs the picture generators give a program (WINDOW-DESIGN.md 5, step W0c). There are two, and both are kept as they
//! are, so that scripts/build/make_screenshots.py, scripts/build/make_motion.py and the surfaces' picture makers read what a Rust program
//! answers as they read the C# ones':
//!
//! * **The window's** ([`window`]): a list of frames, each a state of the window, answered from canned replies; the answer
//!   is `frames.json` and the changed part of each frame as raw RGB, or a still as PNG.
//! * **The host's** ([`host`]), `car-surface-job/1`: plans laid out from a table of measured words, or a session that
//!   lays out, draws and hands back pictures, one call a line.
//!
//! Nothing here opens a window, reads this machine or knows a page: a job says the theme, the design, the scale, the
//! language, the time and every reply; the page is the caller's ([`window::Window`], [`host::Surfaces`]). The same job
//! gives the same bytes in every run.

pub mod host;
pub mod window;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

pub use serde_json::Value as Json;

/// The variable that names a job; a program that finds none is not asked for one.
pub const JOB: &str = car_brand::names::ENV_CODEX_AR_RENDER_PLAN;
/// The variable that names where a host's answer goes.
pub const ANSWER: &str = car_brand::names::ENV_CODEX_AR_RENDER_OUT;
/// The variable a window's job comes with, as every hook of the pictures does.
pub const READY: &str = car_brand::names::ENV_CODEX_AR_STILL_READY;

/// Which job this program was started for, by its environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    Window { job: PathBuf },
    Host { job: PathBuf, answer: PathBuf },
}

/// The job named by `variable` (the process's environment, or a test's), if any.
pub fn asked(variable: impl Fn(&str) -> Option<String>) -> Option<Asked> {
    let set = |name| variable(name).filter(|value: &String| !value.is_empty());
    let job = set(JOB)?;
    if set(READY).is_some() {
        return Some(Asked::Window { job: job.into() });
    }
    let answer = set(ANSWER).unwrap_or_else(|| format!("{job}.out.json"));
    Some(Asked::Host {
        job: job.into(),
        answer: answer.into(),
    })
}

/// What a job did not answer: every read of a page that found no reply.
#[derive(Clone, Debug, Default)]
pub struct Misses(Rc<RefCell<Vec<String>>>);

impl Misses {
    pub fn all(&self) -> Vec<String> {
        self.0.borrow().clone()
    }
}

/// The replies a job gives a page in place of the bridge.
#[derive(Clone, Debug, Default)]
pub struct Answers {
    given: Vec<Given>,
    misses: Misses,
}

#[derive(Clone, Debug)]
struct Given {
    command: String,
    /// None: whatever the command is asked with.
    argument: Option<Json>,
    reply: Json,
}

impl Answers {
    /// From a job's list of `{command, argument, reply}`.
    pub fn read(list: &Json, misses: &Misses) -> Answers {
        let given = |each: &Json| {
            let argument = match &each["argument"] {
                Json::Null => None,
                Json::String(text) => {
                    Some(serde_json::from_str(text).unwrap_or_else(|_| each["argument"].clone()))
                }
                other => Some(other.clone()),
            };
            Some(Given {
                command: each["command"].as_str()?.to_owned(),
                argument,
                reply: each["reply"].clone(),
            })
        };
        Answers {
            given: list
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(given)
                .collect(),
            misses: misses.clone(),
        }
    }

    /// What `command` is answered: the reply for this very argument, else the one given whatever the argument. Anything
    /// else is refused, as every command that would change something is, and noted.
    pub fn ask(&self, command: &str, argument: Option<&Json>) -> Json {
        let of = || self.given.iter().filter(|each| each.command == command);
        let found = of()
            .find(|each| each.argument.is_some() && each.argument.as_ref() == argument)
            .or_else(|| of().find(|each| each.argument.is_none()));
        if let Some(found) = found {
            return found.reply.clone();
        }
        self.misses.0.borrow_mut().push(match argument {
            None => command.to_owned(),
            Some(argument) => format!("{command} {argument}"),
        });
        serde_json::json!({"ok": false, "error": "not answered in the render"})
    }
}

/// The scale everything is drawn at: the display's, `scale`, times the text size `asked` for (`text`). The words and what
/// holds them grow alike, as the C# windows do, so what is drawn is told the plain text size.
fn grown(scale: f64, asked: &Json) -> f32 {
    let text = asked["text"].as_f64().unwrap_or(1.0) as f32;
    scale as f32 * crate::theme::TextSize::new(text).factor()
}

/// `what` with the reason it could not be done.
fn because(what: &str, error: impl std::fmt::Display) -> String {
    format!("{what}: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn untouched_pixels_have_the_jobs_ground() {
        use crate::clock::Clock;
        use crate::layout::{Flow, Style};
        use crate::paint::Skin;
        use crate::theme::{Appearance, Design, Theme, Token};
        use crate::tree::Tree;
        use car_platform::ui::Drawing;
        use car_platform::ui::painter::Ground;

        let drawing = Drawing::new().unwrap();
        let look = window::Look {
            scale: 1.5,
            locale: "en".to_owned(),
            theme: Theme::new(Appearance::Dark, Design::Soft, None),
            flow: Flow::LeftToRight,
        };
        let skin = Skin::new(&drawing, look.theme.clone());
        let canvas = skin.colour(Token::Canvas);
        for (ground, pixel) in [
            (Ground::Opaque, [canvas.b, canvas.g, canvas.r, 255]),
            (Ground::Clear, [0; 4]),
        ] {
            let bytes = window::picture(
                window::Part::Whole,
                &drawing,
                &mut Tree::new(Style::default(), None),
                (3, 2),
                &skin,
                &window::setter(&drawing, "en"),
                &Clock::at_moment(std::time::Duration::ZERO),
                &look,
                ground,
            )
            .unwrap();
            assert_eq!(bytes, pixel.repeat(6));
        }
    }

    #[test]
    fn a_program_is_asked_only_by_the_variables() {
        let with = |set: &'static [(&str, &str)]| {
            asked(|name| {
                set.iter()
                    .find(|(each, _)| *each == name)
                    .map(|(_, value)| (*value).to_owned())
            })
        };
        assert_eq!(with(&[]), None);
        assert_eq!(with(&[(JOB, "")]), None);
        assert_eq!(with(&[(READY, "x")]), None);
        let window = Asked::Window { job: "j".into() };
        assert_eq!(with(&[(JOB, "j"), (READY, "x")]), Some(window));
        let host = |answer: &str| Asked::Host {
            job: "j".into(),
            answer: answer.into(),
        };
        assert_eq!(with(&[(JOB, "j")]), Some(host("j.out.json")));
        assert_eq!(with(&[(JOB, "j"), (ANSWER, "a")]), Some(host("a")));
    }

    #[test]
    fn a_read_gets_the_reply_for_its_argument_and_a_miss_is_noted() {
        let misses = Misses::default();
        let answers = Answers::read(
            &json!([
                {"command": "timeline", "argument": null, "reply": {"any": true}},
                {"command": "timeline", "argument": "{\"id\": 7,\"a\":1}", "reply": {"id": 7}},
                {"command": "strings", "argument": null, "reply": {"ok": true}},
            ]),
            &misses,
        );
        let asked = |argument: Json| answers.ask("timeline", Some(&argument));
        assert_eq!(asked(json!({"a": 1, "id": 7})), json!({"id": 7}));
        assert_eq!(asked(json!({"id": 8})), json!({"any": true}));
        assert_eq!(misses.all(), Vec::<String>::new());
        assert_eq!(answers.ask("pause", None)["ok"], false);
        answers.ask("save", Some(&json!({"a": 1})));
        assert_eq!(misses.all(), ["pause", "save {\"a\":1}"]);
    }
}
