//! Seat engask, decision 16 (the maintainer, 2026-12-10; plans/v0627-rust/DECISIONS.md, the answers to the waiting
//! list): while the ChatGPT app runs, discovery asks it which engine it runs - the watcher's first discovery, the doctor's and status',
//! the live check's and the advanced edition's own (`car_codex::compat::probes::discover_asking_app`, which each of
//! them calls) - so every place names the app's engine from the start. With the app closed, a process list that cannot
//! be read, or an answer that fails, discovery finds what v0.6.26 found, with no engine checked that it did not check.
//!
//! Every file is a scratch file of this test (`%TEMP%\car-v0627-engask-<pid>-<name>`): the build in bin is under the
//! stand-in's `%LOCALAPPDATA%`, the app's package under the stand-in's `ProgramW6432`, the process list is the
//! stand-in's rows and the engine checks a stand-in that passes or fails by path - nothing of this PC's processes,
//! packages or engines is read or started. The inventory is module state (`pairing::reset`), so the tests run one at a
//! time under one lock.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use car_codex::compat::probes::discover_asking_app;
use car_codex::errors::{Error, Result};
use car_codex::pairing;
use car_codex::system::System;
use car_machine::json::Value;

const PUBLISHER: &str = "2p2nqsd0c76g0";

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// What the process list answers.
#[derive(Clone)]
enum Listed {
    Rows(Vec<Value>),
    Fails,
}

#[test]
fn a_running_daemon_requires_remote_support_even_when_help_omits_it() {
    let lock = ONE_AT_A_TIME.lock().unwrap();
    let home = r"C:\fixture\home";
    let daemon = format!(r"{home}\packages\app-server-daemon\releases\1\bin\codex.exe");
    let system = Arc::new(Stand {
        program_files: String::new(),
        local: String::new(),
        listed: Mutex::new(Listed::Rows(vec![row(10, 1, &daemon)])),
        listings: Mutex::new(0),
        holders: Mutex::new(Vec::new()),
    });
    let mut backend =
        car_codex::transport::Backend::new(system.clone(), home, "codex.exe", false, "1");
    pairing::reset();
    assert!(!backend.queue_ready());
    let unsupported = backend.queue_daemon_remote();
    backend.queue_remote_supported = true;
    assert!(backend.queue_ready());
    assert!(backend.queue_daemon_remote().unwrap());
    backend.queue_remote_supported = false;
    *system.listed.lock().unwrap() = Listed::Rows(vec![]);
    assert!(!backend.queue_daemon_remote().unwrap());
    *system.listed.lock().unwrap() = Listed::Fails;
    let unavailable = backend.queue_daemon_remote();
    pairing::reset();
    drop(lock);
    assert!(matches!(
        unsupported,
        Err(Error::Adapter("engine_incompatible"))
    ));
    assert!(matches!(
        unavailable,
        Err(Error::Adapter("process_inventory_unavailable"))
    ));
}

#[test]
fn removed_flags_in_prose_do_not_prove_the_queue_interface() {
    use car_codex::transport::offers;
    for flag in ["--message", "--thread"] {
        assert!(!offers("Removed options: --thread and --message", flag));
        assert!(!offers("--thread was removed\n--message was removed", flag));
        assert!(offers(
            "Usage: codex queue [--thread=<ID>] [--message=<TEXT>]",
            flag
        ));
        assert!(offers(
            "Usage: codex queue --thread <ID> --message <TEXT>",
            flag
        ));
        assert!(offers(
            "Options:\n  -t, --thread <ID>\n      --message <TEXT>",
            flag
        ));
        assert!(!offers("  --threads <ID>\n --message-file <PATH>", flag));
    }
}

#[test]
fn queue_declarations_allow_switches_and_lowercase_values() {
    use car_codex::transport::offers;
    assert!(offers("Options:\n  --remote   Use daemon", "--remote"));
    assert!(offers("  --thread id", "--thread"));
    assert!(offers("  -t, --thread=id  Thread id", "--thread"));
    assert!(offers("  --message text\tMessage to send", "--message"));
    assert!(offers("  --remote  ", "--remote"));
    assert!(offers("  --remote [<addr>]  Endpoint", "--remote"));
}

#[test]
fn queue_declarations_end_before_prose() {
    use car_codex::transport::offers;
    for line in [
        "--thread=x was removed",
        "--thread IS removed",
        "--thread x--thread",
        "--thread= was removed",
        "--thread <id> was removed",
        "--thread is obsolete",
        "--thread-id id",
    ] {
        assert!(!offers(line, "--thread"), "{line}");
    }
}

struct Stand {
    program_files: String,
    local: String,
    listed: Mutex<Listed>,
    listings: Mutex<usize>,
    holders: Mutex<Vec<i64>>,
}

impl System for Stand {
    fn env(&self, name: &str) -> Option<String> {
        if name.eq_ignore_ascii_case("ProgramW6432") {
            return Some(self.program_files.clone());
        }
        name.eq_ignore_ascii_case("LOCALAPPDATA")
            .then(|| self.local.clone())
    }
    fn processes_named(&self, _names: &[&str], _families: &[&str]) -> Result<Vec<Value>> {
        *self.listings.lock().unwrap() += 1;
        match self.listed.lock().unwrap().clone() {
            Listed::Rows(rows) => Ok(rows),
            Listed::Fails => Err(Error::Adapter("process_inventory_unavailable")),
        }
    }
    fn resource_users(&self, paths: &[String]) -> Result<Vec<Value>> {
        assert_eq!(paths.len(), 1);
        assert!(paths[0].ends_with(r"home\state_5.sqlite"));
        self.holders
            .lock()
            .unwrap()
            .iter()
            .map(|pid| self.process_identity(&Value::from(*pid)))
            .collect()
    }
    fn process_identity(&self, pid: &Value) -> Result<Value> {
        let Listed::Rows(rows) = self.listed.lock().unwrap().clone() else {
            return Err(Error::Os);
        };
        for row in rows {
            if let Ok(mut map) = row.into_object()
                && map.get("pid") == Some(pid)
                && let Some(Value::Str(path)) = map.get("path")
            {
                let path = path.as_str().unwrap().to_lowercase();
                map.insert("path".into(), Value::from(path.as_str()));
                return Ok(Value::Object(map));
            }
        }
        Err(Error::Os)
    }
    fn signer(&self, _path: &str) -> std::result::Result<String, Option<&'static str>> {
        Err(Some("unsigned"))
    }
    fn own_pid(&self) -> i64 {
        4242
    }
    fn monotonic(&self) -> f64 {
        1000.0
    }
    fn resolve(&self, text: &str) -> Option<String> {
        Some(text.to_owned())
    }
    fn restart_manager_available(&self) -> bool {
        true
    }
    fn package_roots(&self, _family: &str) -> Result<Vec<String>> {
        Ok(Vec::new())
    }
}

#[derive(Debug)]
struct NoLinks;

impl car_config::Links for NoLinks {
    fn is_symlink(&self, _path: &Path) -> bool {
        false
    }
}

struct World {
    root: PathBuf,
    stand: Stand,
    /// X: the build in `%LOCALAPPDATA%\OpenAI\Codex\bin`.
    bin: String,
    /// Y: the engine in the app's own package, which the app runs.
    package: String,
    /// The app's main.
    main: String,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn file(path: &Path, bytes: &str) -> String {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
    path.to_string_lossy().into_owned()
}

fn world(name: &str) -> World {
    let root = std::env::temp_dir().join(format!("car-v0627-engask-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    // The long spelling, never TEMP's 8.3 one: discovery resolves the builds in bin.
    let long = std::fs::canonicalize(&root).unwrap();
    let long = long.to_string_lossy();
    let root = PathBuf::from(long.strip_prefix(r"\\?\").unwrap_or(&long));
    let local = root.join("local");
    file(&root.join("home").join("state_5.sqlite"), "");
    let bin = file(
        &local
            .join("OpenAI")
            .join("Codex")
            .join("bin")
            .join("0123456789abcdef")
            .join("codex.exe"),
        "MZ-bin",
    );
    let program_files = root.join("pf");
    let folder = program_files
        .join("WindowsApps")
        .join(format!("OpenAI.Codex_26.1209.1000.0_x64__{PUBLISHER}"));
    let main = file(&folder.join("app").join("ChatGPT.exe"), "MZ-main");
    let package = file(
        &folder.join("app").join("resources").join("codex.exe"),
        "MZ-package",
    );
    pairing::reset();
    World {
        stand: Stand {
            program_files: program_files.to_string_lossy().into_owned(),
            local: local.to_string_lossy().into_owned(),
            listed: Mutex::new(Listed::Rows(Vec::new())),
            listings: Mutex::new(0),
            holders: Mutex::new(Vec::new()),
        },
        root,
        bin,
        package,
        main,
    }
}

fn row(pid: i64, parent: i64, path: &str) -> Value {
    car_codex::system::object(vec![
        ("pid", Value::from(pid)),
        ("parent", Value::from(parent)),
        ("path", Value::from(path)),
        ("created", Value::from(pid * 10)),
    ])
}

impl World {
    fn list(&self, listed: Listed) {
        pairing::reset();
        *self.stand.listed.lock().unwrap() = listed;
    }

    /// The app main, running its server from its own package.
    fn app_serves_its_package(&self) {
        self.list(Listed::Rows(vec![
            row(10, 1, &self.main),
            row(20, 10, &self.package),
        ]));
    }

    /// What discovery finds, and whether it asked the app: as the watcher's first discovery and the doctor call it
    /// (`ask_app_if_none`) or as the live check does (not), the engines in `failing` failing their checks; every
    /// engine checked is written down in `checked`.
    fn discover(
        &self,
        explicit: Option<&str>,
        if_none: bool,
        failing: &[&str],
        checked: &Mutex<Vec<String>>,
    ) -> (std::result::Result<String, String>, bool) {
        let local = self.stand.local.clone();
        let env = move |name: &str| (name == "LOCALAPPDATA").then(|| local.clone());
        let compatible = |path: &str| -> std::result::Result<(), String> {
            checked.lock().unwrap().push(path.to_lowercase());
            if failing.iter().any(|each| each.eq_ignore_ascii_case(path)) {
                Err("codex_binary_unavailable".to_owned())
            } else {
                Ok(())
            }
        };
        let os = car_config::Os::here(false, Arc::new(NoLinks));
        let (chosen, asked) = discover_asking_app(
            (&self.stand, &self.root.join("home").to_string_lossy()),
            explicit,
            &compatible,
            false,
            if_none,
            &env,
            &os,
        );
        (chosen.map_err(|error| format!("{error:?}")), asked)
    }

    fn found(&self, if_none: bool, failing: &[&str]) -> (String, bool, Vec<String>) {
        let checked = Mutex::new(Vec::new());
        let (chosen, asked) = self.discover(None, if_none, failing, &checked);
        (chosen.unwrap(), asked, checked.into_inner().unwrap())
    }
}

fn same(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

#[test]
fn the_engine_the_running_app_serves_is_found_first_not_the_one_in_bin() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("serves");
    world.app_serves_its_package();
    // The watcher's first discovery and the doctor (ask_app_if_none), and the live check (not): all name Y.
    for if_none in [true, false] {
        let (found, asked, _) = world.found(if_none, &[]);
        assert!(same(&found, &world.package), "if_none {if_none}: {found}");
        assert!(asked, "the app was asked");
    }
}

#[test]
fn with_the_app_closed_the_build_in_bin_is_found_as_before() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("closed");
    world.list(Listed::Rows(Vec::new()));
    for if_none in [true, false] {
        let (found, asked, checked) = world.found(if_none, &[]);
        assert!(same(&found, &world.bin), "{found}");
        assert!(!asked, "a closed app is not asked");
        assert_eq!(checked, vec![world.bin.to_lowercase()]);
    }
}

#[test]
fn a_process_list_that_cannot_be_read_finds_the_build_in_bin_as_before() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("unread");
    world.list(Listed::Fails);
    let (found, asked, checked) = world.found(true, &[]);
    assert!(same(&found, &world.bin), "{found}");
    assert!(!asked);
    assert_eq!(checked, vec![world.bin.to_lowercase()]);
}

#[test]
fn an_answer_that_fails_leaves_the_build_in_bin_and_checks_nothing_more() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("fails");
    // The app runs, but which main is its own cannot be told (two mains): its answer fails.
    world.list(Listed::Rows(vec![
        row(10, 1, &world.main),
        row(11, 1, &world.main),
        row(20, 10, &world.package),
    ]));
    let (found, asked, checked) = world.found(true, &[]);
    assert!(same(&found, &world.bin), "{found}");
    assert!(!asked, "an answer that failed adds nothing to ask");
    assert_eq!(
        checked,
        vec![world.bin.to_lowercase()],
        "no engine more is checked: today's time"
    );
    // The app serves its package, but that engine fails its checks: the build in bin, as before.
    world.app_serves_its_package();
    let (found, asked, _) = world.found(true, &[&world.package]);
    assert!(same(&found, &world.bin), "{found}");
    assert!(asked);
}

#[test]
fn a_named_engine_is_never_second_guessed_and_no_process_list_is_read() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("named");
    world.app_serves_its_package();
    *world.stand.listings.lock().unwrap() = 0;
    let checked = Mutex::new(Vec::new());
    let (found, asked) = world.discover(Some(&world.bin), true, &[], &checked);
    assert!(same(&found.unwrap(), &world.bin));
    assert!(!asked);
    assert_eq!(*world.stand.listings.lock().unwrap(), 0);
}

#[test]
fn different_engine_paths_are_resolved_only_by_the_homes_unique_desktop_holder() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("split");
    world.list(Listed::Rows(vec![
        row(10, 1, &world.main),
        row(11, 10, &world.main),
        row(20, 11, &world.package),
        row(21, 10, &world.bin),
    ]));
    for holders in [vec![], vec![20, 21]] {
        *world.stand.holders.lock().unwrap() = holders;
        let (chosen, _) = world.discover(None, true, &[], &Mutex::default());
        assert!(chosen.unwrap_err().contains("ambiguous"));
    }
    for (pid, expected) in [(20, &world.package), (21, &world.bin)] {
        *world.stand.holders.lock().unwrap() = vec![pid];
        let (found, asked, checked) = world.found(true, &[]);
        assert!(asked && same(&found, expected));
        assert!(checked.contains(&expected.to_lowercase()));
    }
}

#[test]
fn recovery_can_reach_the_lock_and_rediscover_its_build_without_overriding_a_pin() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|p| p.into_inner());
    let world = world("writer");
    world.list(Listed::Rows(vec![
        row(10, 1, &world.main),
        row(20, 10, &world.bin),
        row(21, 10, &world.package),
    ]));
    let local = world.stand.local.clone();
    let env = |name: &str| (name == "LOCALAPPDATA").then(|| local.clone());
    let os = car_config::Os::here(false, Arc::new(NoLinks));
    let choose = |explicit: Option<&str>, desired: Option<&str>| {
        car_codex::compat::probes::discover_for_recovery(
            (&world.stand, &world.root.join("home").to_string_lossy()),
            explicit,
            &|_| Ok(()),
            desired,
            &env,
            &os,
        )
        .0
        .unwrap()
    };
    let first = choose(None, None);
    assert!(same(&first, &world.bin) || same(&first, &world.package));
    for path in [&world.bin, &world.package] {
        assert!(same(&choose(None, Some(&path.to_lowercase())), path));
    }
    assert!(same(
        &choose(Some(&world.bin), Some(&world.package)),
        &world.bin
    ));
}
