//! FLOW-4 on the advanced edition's channels: each opens a session with Codex first, which takes seconds, so core's
//! launch guard is asked again once it is open and right before the first request - and where it refuses then, nothing
//! was written: no request, the session closed, and core told `not_started` as at a guard that refuses at once. The
//! session, the goals and the clock are fakes of this file; no Codex, registry or network is reached.

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use car_adv::capabilities::{Code, Said};
use car_adv::engine::goal::{self, GoalContinuation, GoalSeen, GoalWorld};
use car_adv::engine::markerfree::{self, Open};
use car_adv::engine::{chat, promptqueue};
use car_adv_codex::codex::session::{Channel as Session, SessionError};
use car_adv_machine::vocabulary::GoalStatus;
use car_machine::json::{Map, Str, Value};

const THREAD: &str = "11111111-1111-7111-8111-111111111111";
const CLIENT: &str = "22222222-2222-4222-8222-222222222222";

type Calls = Arc<Mutex<Vec<String>>>;

struct Fake(Calls);

impl Session for Fake {
    fn enter(&mut self) -> Result<(), SessionError> {
        self.0.lock().unwrap().push("open".into());
        Ok(())
    }
    fn submit(&mut self, method: &str, _: Option<Value>) -> Result<i64, SessionError> {
        self.0.lock().unwrap().push(method.to_owned());
        Ok(1)
    }
    fn receive(&mut self, _: &str, _: i64, _: Option<&Value>) -> Result<Value, SessionError> {
        Ok(object(&[("id", CLIENT)]))
    }
    fn drain_events(&mut self) -> Vec<Value> {
        Vec::new()
    }
    fn exit(&mut self) {
        self.0.lock().unwrap().push("close".into());
    }
}

fn object(pairs: &[(&str, &str)]) -> Value {
    let pairs = pairs.iter();
    Value::Object(
        pairs
            .map(|(key, value)| (Str::from(*key), Value::from(*value)))
            .collect::<Map>(),
    )
}

fn word<'a>(answer: &'a Value, name: &str) -> &'a str {
    match answer {
        Value::Object(map) => match map.get(name) {
            Some(Value::Str(text)) => text.as_str().unwrap_or_default(),
            _ => "",
        },
        _ => "",
    }
}

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _: &std::path::Path) -> bool {
        false
    }
}

fn paths() -> car_config::Paths {
    let home = std::env::temp_dir().join("car-v0629-fixlim-guard-nothing-is-made");
    let home = home.to_string_lossy().into_owned();
    let os = car_config::Os::here(false, Arc::new(NoLinks));
    car_config::Paths::new(Some(&home), &home, &|_| None, os).unwrap()
}

/// One send over `open`, asking `still` where it asks core.
type Send = Box<dyn Fn(Open, &dyn Fn() -> bool) -> Value>;

fn sends() -> Vec<(&'static str, Send)> {
    let words = || Str::from("Carry on.");
    let through = |mut code: Box<dyn Code>, still: &dyn Fn() -> bool| {
        let Ok(Said::Channel(channel)) = code.sender(&object(&[("record_id", "r")])) else {
            panic!("no channel");
        };
        channel.send(THREAD, &Str::from("Carry on."), Some(CLIENT), still)
    };
    vec![
        (
            "marker free",
            Box::new(move |open, still| {
                through(markerfree::make_with(&paths(), open).unwrap(), still)
            }),
        ),
        (
            "chat",
            Box::new(move |open, still| through(chat::make_with(&paths(), open).unwrap(), still)),
        ),
        (
            "pictures",
            Box::new(move |open, still| {
                let input = promptqueue::image_input(vec!["a.png".into()]);
                markerfree::send(&open, "p", THREAD, &words(), Some(CLIENT), input, still)
            }),
        ),
        (
            "goal",
            Box::new(move |open, still| {
                let world = GoalWorld {
                    open,
                    goal: Arc::new(|_| {
                        Some(GoalSeen {
                            goal_id: "goal".into(),
                            status: GoalStatus::UsageLimited.as_str().into(),
                        })
                    }),
                    ..GoalWorld::bare()
                };
                GoalContinuation::new(paths(), world).hands().send(
                    THREAD,
                    &words(),
                    Some(CLIENT),
                    None,
                    still,
                )
            }),
        ),
    ]
}

#[test]
fn a_guard_that_refuses_once_the_session_is_open_leaves_nothing_written() {
    for (name, send) in sends() {
        let calls = Calls::default();
        let opening = Arc::clone(&calls);
        let open: Open = Arc::new(Mutex::new(Box::new(move |_: &str| {
            Ok(Box::new(Fake(Arc::clone(&opening))) as Box<dyn Session>)
        })));
        // It refuses: asked once, with the session open and nothing asked of Codex.
        let asked = Cell::new(0);
        let told = send(open.clone(), &|| {
            asked.set(asked.get() + 1);
            assert_eq!(*calls.lock().unwrap(), ["open"], "{name}");
            false
        });
        assert_eq!(asked.get(), 1, "{name}");
        assert_eq!(*calls.lock().unwrap(), ["open", "close"], "{name}");
        assert_eq!(word(&told, "outcome"), "not_started", "{name}: {told:?}");
        assert_eq!(word(&told, "error_code"), "queue_consent_refused", "{name}");
        // It permits: the request goes out as before.
        calls.lock().unwrap().clear();
        send(open, &|| true);
        let first = if name == "goal" {
            goal::SET
        } else {
            markerfree::METHOD
        };
        assert_eq!(calls.lock().unwrap()[..2], ["open", first], "{name}");
    }
}
