//! The command line of a program for another app (`roles::system_machine_for_app`), in process and in scratch folders.
//! One test in a file of its own: it sets this process's environment first. The parts of the made-up app panic where a
//! command line has no business, and Codex's folder is named but not there.

use std::sync::{Arc, Mutex};

use car_bin::cli::Io;
use car_control::host::Host;
use car_control::parts::{Compatibility, Names, Parts};
use car_machine::json::Value;
use car_watcher::app::EngineMaker;
use car_watcher::fail::Res;
use car_watcher::parts::{AppParts, CommandLine, EngineSource, HomeReader};

#[derive(Default)]
struct Madeup(Mutex<Vec<&'static str>>);

impl Parts for Madeup {
    fn app(&self) -> &'static str {
        "madeup"
    }
    fn home(&self) -> String {
        std::env::var("MADEUP_HOME").unwrap()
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
        self.0.lock().unwrap().push("app_running");
        None
    }
    fn layout(&self, _: &str) -> Value {
        Value::Null
    }
}

impl AppParts for Madeup {
    fn maker(&self) -> Box<dyn EngineMaker> {
        panic!("no watcher runs here")
    }
    fn home_reader(&self, _: &Arc<dyn Host>, _: &str, _: &str) -> Res<Box<dyn HomeReader>> {
        panic!("nothing is checked here")
    }
    fn source(&self, _: &Arc<dyn Host>, _: &str, _: &str) -> Res<Box<dyn EngineSource>> {
        panic!("nothing is judged here")
    }
    fn commands(&self) -> Option<&dyn CommandLine> {
        self.0.lock().unwrap().push("commands");
        None
    }
    fn setup_finds_app(&self) -> bool {
        self.0.lock().unwrap().push("setup");
        true
    }
}

#[test]
fn a_command_line_asks_the_other_app_and_says_what_it_has_not() {
    let place = std::env::temp_dir().join(format!("car-other-product-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&place);
    std::fs::create_dir_all(place.join("madeup")).unwrap();
    // SAFETY: this file's one test, before anything else runs; nothing else reads the environment meanwhile.
    unsafe {
        for name in [
            car_config::names::ENV_CAR_NO_REAL_ENGINE,
            car_config::names::ENV_CAR_NO_REAL_IPC,
            car_config::names::ENV_CAR_NO_POWER_ACTION,
        ] {
            std::env::set_var(name, "1");
        }
        for (name, guard) in [
            ("POWER", car_config::names::ENV_CAR_NO_REAL_POWER),
            ("LAUNCH", car_config::names::ENV_CAR_NO_REAL_LAUNCH),
            ("TOAST", car_config::names::ENV_CAR_NO_REAL_TOAST),
            ("REGISTRY", car_config::names::ENV_CAR_NO_REAL_REGISTRY),
        ] {
            std::env::set_var(guard, place.join(name));
        }
        for name in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "HOME"] {
            std::env::set_var(name, &place);
        }
        std::env::set_var("CODEX_HOME", place.join("no codex"));
        std::env::set_var("MADEUP_HOME", place.join("madeup"));
        std::env::set_var("CODEX_AUTO_RESUME_HOME", place.join("home"));
    }
    assert_eq!(car_platform::registry::private_for_this_process(), Ok(true));
    let parts = Arc::new(Madeup::default());
    let machine =
        car_bin::roles::system_machine_for_app(car_watcher::api::null, Arc::clone(&parts) as _);
    assert_eq!(
        machine.host.codex_home(),
        place.join("madeup").to_string_lossy()
    );
    let run = |words: &[&str]| {
        let words: Vec<String> = words.iter().map(|each| (*each).to_owned()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            silent: false,
        };
        let args = car_bin::argparse::parse_args(
            car_bin::parsers_gen::PARSERS,
            car_bin::parsers_gen::CLI,
            &words,
        )
        .unwrap_or_else(|_| panic!("{words:?}"));
        let code = car_bin::cli::run(&machine, &args, &mut io);
        let said = String::from_utf8_lossy(&out).into_owned() + &String::from_utf8_lossy(&err);
        (code, said.replace("\r\n", "\n"))
    };

    let (code, said) = run(&["status"]);
    assert_eq!(code, 0, "{said}");
    assert!(
        said.contains("this app has no compatibility data"),
        "{said}"
    );
    assert!(said.contains("not offered for this app"), "{said}");
    let (code, said) = run(&["doctor"]);
    assert_ne!(code, 0, "a doctor without an engine is not well: {said}");

    // An engine is asked of the parts, and a look that was never taken is no answer.
    assert_eq!(machine.outside.app_running_now(), None);
    assert!(machine.outside.setup_finds_app());
    let asked = parts.0.lock().unwrap().clone();
    for each in ["app_running", "commands", "setup"] {
        assert!(asked.contains(&each), "{each}: {asked:?}");
    }
    let _ = std::fs::remove_dir_all(&place);
}
