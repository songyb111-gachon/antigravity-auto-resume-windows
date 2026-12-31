//! Only the display probes, over a machine with no engine or installed app.
use super::*;
use car_control::parts::{Compatibility, Names, Parts};
use car_watcher::app::EngineMaker;
use car_watcher::fail::Res;
use car_watcher::parts::{AppParts, CommandLine, EngineSource, HomeReader};

struct Madeup;

impl Parts for Madeup {
    fn app(&self) -> &'static str {
        "madeup"
    }
    fn home(&self) -> String {
        "madeup".to_owned()
    }
    fn names(
        &self,
        _: Arc<dyn car_policy::settings::os::Os + Send + Sync>,
        _: &str,
        _: Option<&str>,
    ) -> Option<Box<dyn Names>> {
        None
    }
    fn compatibility(&self) -> Option<&dyn Compatibility> {
        None
    }
    fn app_running(&self) -> Option<bool> {
        None
    }
    fn layout(&self, _: &str) -> Value {
        Value::Null
    }
}
impl AppParts for Madeup {
    fn maker(&self) -> Box<dyn EngineMaker> {
        unreachable!()
    }
    fn home_reader(&self, _: &Arc<dyn Host>, _: &str, _: &str) -> Res<Box<dyn HomeReader>> {
        unreachable!()
    }
    fn source(&self, _: &Arc<dyn Host>, _: &str, _: &str) -> Res<Box<dyn EngineSource>> {
        unreachable!()
    }
    fn commands(&self) -> Option<&dyn CommandLine> {
        Some(self)
    }
    fn setup_finds_app(&self) -> bool {
        unreachable!()
    }
}

fn fixture() -> App {
    let machine = crate::roles::system_machine_for_app(car_watcher::api::null, Arc::new(Madeup));
    let root = std::env::temp_dir().join("madeup-cli");
    let paths = machine.paths(root.to_str()).unwrap();
    App {
        control: machine.control(paths.clone()),
        machine,
        paths,
        log: None,
        mark: String::new(),
        console: false,
        settings: Map::new(),
        settings_error: None,
        codex_exe_override: Some("meter".into()),
        codex_home: "madeup".into(),
    }
}

#[test]
fn product_contract_cli() {
    let app = fixture();
    let mut out = vec![];
    let mut err = vec![];
    let mut io = Io {
        out: &mut out,
        err: &mut err,
        silent: false,
    };
    let mut failures = vec![];
    status(&app.machine, &app, &mut io).unwrap();
    doctor(&app.machine, &app, &mut io, &mut failures).unwrap();
    history(&app, &mut io, &mut failures);
    for probe in [
        Report::Import(&Value::Null),
        Report::Compatibility(&Value::Null),
    ] {
        assert!(report(&app, &mut io, probe, None));
    }
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.contains("credit unknown")
            && said.contains("import refused")
            && said.contains("madeup view")
    );
    assert!(
        said.contains("madeup status") && said.contains("madeup doctor"),
        "{said}"
    );
    assert_eq!(failures, ["relay unavailable"]);
}

use car_watcher::cliengine::{Found, Pairing, Refusal};
use car_watcher::parts::{CommandApp, Lines};

impl CommandLine for Madeup {
    fn lines(&self, app: &CommandApp<'_>, report: Report<'_>) -> Option<Lines> {
        assert_eq!(app.engine, Some("meter"));
        assert_eq!(app.home, "madeup");
        let (line, problem) = match report {
            Report::Status => ("madeup status", None),
            Report::Doctor => ("madeup doctor", Some("relay unavailable".into())),
            Report::CreditSafety => ("credit unknown", None),
            Report::Import(_) => ("import refused", None),
            Report::Compatibility(_) => ("madeup view", None),
        };
        Some(vec![(line.into(), problem)])
    }
    fn backend(&self, _: &CommandApp<'_>, _: &Guarded) -> (Result<Found, Refusal>, Vec<String>) {
        unreachable!()
    }
    fn paired(&self, _: &CommandApp<'_>, _: &Guarded, _: &Found) -> (Pairing, Vec<String>) {
        unreachable!()
    }
    fn history(&self, _: &CommandApp<'_>, _: f64) -> Result<(), String> {
        unreachable!()
    }
    fn engine_word(&self, _: &CommandApp<'_>, _: &str, _: bool) -> Option<String> {
        unreachable!()
    }
    fn on_app_server(&self) -> bool {
        unreachable!()
    }
    fn official_engine(&self, _: &str) -> (bool, String) {
        unreachable!()
    }
    fn live_view(&self, _: &CommandApp<'_>, _: &str) -> Result<Value, String> {
        unreachable!()
    }
}
