use super::*;

/// A launcher world on a scratch folder: a watcher of this home that runs on (the probe says so), a plug that
/// answers SUPERVISE then RESTART, children that end at once, and a host stop asked after `stop_after` sleeps
/// (None: never).
struct Stopped {
    here: PathBuf,
    stop_after: Option<usize>,
    slept: usize,
    children: usize,
    ran: bool,
}

impl Stopped {
    fn new(name: &str, stop_after: Option<usize>) -> Stopped {
        let here =
            std::env::temp_dir().join(format!("car-launcher-stop-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&here);
        std::fs::create_dir_all(here.join("app").join("bin")).expect("scratch");
        std::fs::write(
            here.join("app").join("bin").join("CodexAutoResume.exe"),
            b"",
        )
        .expect("host");
        let home = car_machine::json::to_string(
            &Value::from(here.to_string_lossy().as_ref()),
            &car_machine::json::Options::new(),
        )
        .expect("text");
        std::fs::write(here.join(CONFIG_NAME), format!("{{\"home\": {home}}}")).expect("runtime");
        Stopped {
            here,
            stop_after,
            slept: 0,
            children: 0,
            ran: false,
        }
    }
}

struct Ended;

impl Child for Ended {
    fn pid(&self) -> u32 {
        7
    }
    fn wait(&mut self) -> i32 {
        9
    }
}

impl LauncherWorld for Stopped {
    fn here(&self) -> PathBuf {
        self.here.clone()
    }
    fn pid(&self) -> u32 {
        1
    }
    fn env(&self, _name: &str) -> Option<String> {
        None
    }
    fn take_env(&mut self, name: &str) -> Option<String> {
        (name == AFTER_STOP_MARK).then(|| "1".to_owned())
    }
    fn sleep(&mut self, _seconds: f64) {
        self.slept += 1;
    }
    fn stop_asked(&mut self) -> bool {
        self.stop_after.is_some_and(|after| self.slept >= after)
    }
    fn monotonic(&mut self) -> f64 {
        self.slept as f64 * AFTER_STOP_POLL
    }
    fn stamp(&self) -> String {
        String::new()
    }
    fn usable(&self, root: &Path) -> bool {
        root.join("bin").join("CodexAutoResume.exe").is_file()
    }
    fn codex_home(&self) -> PathBuf {
        self.here.join("codex")
    }
    fn supervise(&mut self, _home: &Path, facts: &Value) -> Option<String> {
        let ended = matches!(facts, Value::Object(map) if text(map, "phase") == Some(PHASE_ENDED));
        Some(if ended { RESTART } else { SUPERVISE }.to_owned())
    }
    fn plug_is_null(&mut self, _home: &Path) -> bool {
        true
    }
    fn supervise_held(&mut self, _home: &Path) -> Value {
        Value::Null
    }
    fn ended_cleanly(&mut self, _home: &Path) -> Option<bool> {
        None
    }
    fn probe_available(&mut self, _home: &Path) -> bool {
        true
    }
    fn watcher_running(&mut self, _home: &Path) -> Option<bool> {
        // The followed watcher ends after the tenth look.
        Some(self.slept < 10)
    }
    fn run_watcher(&mut self, _home: &Path, _command: &[String]) -> i32 {
        self.ran = true;
        0
    }
    fn child_program(&self) -> Option<PathBuf> {
        Some(
            self.here
                .join("app")
                .join("bin")
                .join("CodexAutoResume.exe"),
        )
    }
    fn start_child(&mut self, _arguments: &[String]) -> Result<Box<dyn Child>, String> {
        self.children += 1;
        assert!(
            self.children <= 5,
            "the launcher started children after the stop"
        );
        // A stop asked while the child runs (its own host stops it): asked from here on.
        if self.children == 3 {
            self.stop_after = Some(0);
        }
        Ok(Box::new(Ended))
    }
    fn relaunch(&mut self, _arguments: &[String]) -> Result<(), String> {
        Ok(())
    }
}

#[test]
fn ownership_before_first_log() {
    let world = Stopped::new("owner", None);
    let logs = world.here.join("logs");
    std::fs::create_dir_all(logs.join(car_config::paths::OWNER_MARKER)).unwrap();
    note(&world, &world.here, "starting");
    complain(&world, &world.here, "failed");
    let untouched = !logs.join(LAUNCH_LOG).exists() && !logs.join("errors.log").exists();
    std::fs::remove_dir_all(&world.here).unwrap();
    assert!(untouched);
}

fn log(world: &Stopped) -> String {
    std::fs::read_to_string(world.here.join("logs").join(LAUNCH_LOG)).unwrap_or_default()
}

/// REVRACE F1: a stop asked while the launcher follows another watcher's stop ends that wait, and nothing starts.
#[test]
fn a_stop_asked_while_following_a_stop_starts_nothing() {
    let mut world = Stopped::new("follow", Some(3));
    assert_eq!(main(&mut world, &[]), 0);
    assert_eq!((world.slept, world.children, world.ran), (3, 0, false));
    assert!(
        log(&world).contains(STOPPED_BEFORE_START),
        "{}",
        log(&world)
    );
    let _ = std::fs::remove_dir_all(&world.here);
}

/// Without a stop the same launcher waits the followed watcher out, then starts its supervised child, again on
/// each RESTART - until a stop is asked: the child that ended then is not started again.
#[test]
fn a_supervised_child_is_not_started_again_after_a_stop() {
    let mut world = Stopped::new("supervised", None);
    assert_eq!(main(&mut world, &[]), 9);
    assert_eq!((world.slept, world.children, world.ran), (10, 3, false));
    let _ = std::fs::remove_dir_all(&world.here);
}
