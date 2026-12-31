//! Rust twin of the pairing step in tests/test_doctor_engine_elsewhere.py (seat heldfix; tests/tag_amendments.json class
//! W-d, the first holder src/rust/crates/car-codex/tests/twin_doctor_signer.rs, the command lines
//! src/rust/crates/car-bin/tests/twin_doctor_elsewhere.rs). The tag test's doctor and status pair the app through the
//! reference's `_app_paired`: the engine found first has no server of the app's; where the engine moved (the app serving
//! from another official engine) discovery runs again and the look is taken again, on the engine the app serves from;
//! where it did not move (a named engine, never second-guessed; an engine not official) or discovery refuses, the first
//! look stands - "could not be matched". car-watcher's `pairing_of` is that sequence, its three steps stood in for here.

use car_machine::json::{Map, Str, Value};
use car_watcher::cliengine::{Found, PairingSteps, Refusal, pairing_of};

fn engine(path: &str) -> Found {
    Found {
        codex_exe: path.to_owned(),
        engine_version: "codex-cli 0.166.0".to_owned(),
    }
}

fn identity(pid: i64, server: i64) -> Value {
    let mut inner = Map::new();
    inner.insert(Str::from("pid"), Value::from(server));
    let mut outer = Map::new();
    outer.insert(Str::from("pid"), Value::from(pid));
    outer.insert(Str::from("server"), Value::Object(inner));
    Value::Object(outer)
}

/// The app serves from `served`; discovery first found `first`. `moves`: whether the engine moved (an official engine
/// elsewhere, and none named); `again`: what discovery answers the second time.
struct App {
    first: Found,
    served: Found,
    current: Found,
    moves: bool,
    again: Result<(), Refusal>,
    asked: Vec<&'static str>,
}

impl App {
    fn new(moves: bool, again: Result<(), Refusal>) -> App {
        let first = engine(r"C:\Users\ExampleUser\AppData\Local\OpenAI\Codex\bin\0123\codex.exe");
        App {
            current: first.clone(),
            first,
            served: engine(
                r"C:\Program Files\WindowsApps\OpenAI.Codex_1.0.0.0_x64__abc\app\resources\codex.exe",
            ),
            moves,
            again,
            asked: Vec::new(),
        }
    }
}

impl PairingSteps for App {
    fn identity(&mut self) -> (Option<Value>, Found, Option<&'static str>) {
        self.asked.push("identity");
        if self.current == self.served {
            (
                Some(identity(10, 20)),
                self.current.clone(),
                Some("matched"),
            )
        } else {
            (None, self.current.clone(), Some("unmatched"))
        }
    }
    fn moved(&mut self) -> bool {
        self.asked.push("moved");
        self.moves
    }
    fn again(&mut self) -> Result<(), Refusal> {
        self.asked.push("again");
        if self.again.is_ok() {
            self.current = self.served.clone();
        }
        self.again.clone()
    }
}

#[test]
fn an_app_serving_from_another_official_engine_is_looked_at_again_on_that_engine() {
    // AnotherOfficialEngineTests: the app serves from its signed package; the engine moved; discovery finds it.
    let mut app = App::new(true, Ok(()));
    let pairing = pairing_of(&mut app);
    assert_eq!(pairing.identity, Some(identity(10, 20)));
    assert_eq!(
        pairing.looked, app.served,
        "the look is the served engine's"
    );
    assert_ne!(pairing.looked, app.first);
    assert_eq!(pairing.app_look, Some("matched"));
    assert_eq!(app.asked, ["identity", "moved", "again", "identity"]);

    // The app serves from the engine found: what it always said, nothing asked again.
    let mut app = App::new(true, Ok(()));
    app.served = app.first.clone();
    let pairing = pairing_of(&mut app);
    assert_eq!(pairing.identity, Some(identity(10, 20)));
    assert_eq!(pairing.looked, app.first);
    assert_eq!(app.asked, ["identity"]);
}

#[test]
fn an_engine_that_did_not_move_or_a_refused_discovery_leaves_it_unmatched() {
    // StillAProblemTests: not signed by OpenAI, failing its engine checks, or named - the engine did not move.
    let mut app = App::new(false, Ok(()));
    let pairing = pairing_of(&mut app);
    assert_eq!(pairing.identity, None);
    assert_eq!(pairing.looked, app.first);
    assert_eq!(pairing.app_look, Some("unmatched"));
    assert_eq!(app.asked, ["identity", "moved"]);

    // Discovery refusing the second time: the first look stands.
    let mut app = App::new(
        true,
        Err(Refusal {
            class: "AdapterError".to_owned(),
            message: "the engine failed its checks".to_owned(),
        }),
    );
    let pairing = pairing_of(&mut app);
    assert_eq!(pairing.identity, None);
    assert_eq!(pairing.looked, app.first);
    assert_eq!(pairing.app_look, Some("unmatched"));
    assert_eq!(app.asked, ["identity", "moved", "again"]);
}
