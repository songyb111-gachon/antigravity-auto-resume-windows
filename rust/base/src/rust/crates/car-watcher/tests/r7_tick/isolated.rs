//! A fresh process with its own home, Registry substitute, Codex source and event queue.
use car_policy::plug::Guarded;
use car_watcher::app::{EngineMaker, Start};
use car_watcher::events::Events;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::Arc;

pub fn start(test: &str, maker: Box<dyn EngineMaker>) -> Option<Start> {
    const CHILD: &str = "CAR_R7_TICK_CHILD";
    if std::env::var(CHILD).as_deref() != Ok(test) {
        let root = std::env::temp_dir().join(format!("car-v0629-r7-{}-{test}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        for key in [
            "USERPROFILE",
            "HOME",
            "LOCALAPPDATA",
            "APPDATA",
            car_config::names::ENV_CODEX_HOME,
            car_config::names::ENV_CAR_NO_REAL_REGISTRY,
            car_config::names::ENV_CAR_NO_REAL_TOAST,
            car_config::names::ENV_DESKTOP,
        ] {
            child.env(key, root.join(key));
        }
        let output = child
            .args(["--exact", test, "--nocapture"])
            .env(CHILD, test)
            .env(car_config::names::ENV_CAR_NO_REAL_IPC, "1")
            .env(car_config::names::ENV_CAR_NO_REAL_ENGINE, "1")
            .env(car_config::names::ENV_CAR_NO_POWER_ACTION, "1")
            .env(
                car_config::names::ENV_CODEX_EXE,
                root.join("missing/codex.exe"),
            )
            .creation_flags(car_platform::spawn::CREATE_NO_WINDOW)
            .output()
            .unwrap();
        std::fs::remove_dir_all(&root).unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        return None;
    }
    car_platform::powerdown::refuse_power_actions();
    let codex_home = std::env::var(car_config::names::ENV_CODEX_HOME).unwrap();
    std::fs::create_dir_all(&codex_home).unwrap();
    let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("home");
    let project_root = home.join("app").to_string_lossy().into_owned();
    let paths = car_watcher::app::paths(Some(&home.to_string_lossy()), &project_root).unwrap();
    paths.ensure().unwrap();
    let events = Arc::new(Events::new());
    events.tray_started(true);
    events.closed();
    events.ask_stop();
    Some(Start {
        paths,
        codex_home,
        events,
        host: Arc::new(car_control::host::SystemHost::new(&project_root)),
        project_root,
        maker,
        plug: Arc::new(Guarded::null()),
        popup: car_watcher::surface::new_popup(),
    })
}
