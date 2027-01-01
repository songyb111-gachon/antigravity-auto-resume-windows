//! Parity tests for 0.1.4 checkup, rescan, bridge compatibility, and diagnostics redaction.
use crate::{
    app::EVENING,
    control::{control_at, field},
    evening::{Evening, Rig, text},
    world::Scene,
};
use aar_product::Antigravity;
use car_control::{
    Control,
    diagnostics::Redactor,
    host::{Event, Host, SystemHost},
    parts::Parts,
};
use car_machine::{
    json::{self, Map, Value},
    pyval,
};
use car_policy::plug::Guarded;
use car_watcher::{checkhost::WatcherHost, parts::AppParts};
use serde_json::json as sjson;
use std::{
    fs,
    path::Path,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

const CONFIG: &str = "config";

struct ClockHost {
    inner: Arc<dyn Host>,
    now: f64,
    online: bool,
    wakes: AtomicUsize,
}
impl car_store::open::Windows for ClockHost {
    fn install_in_progress(&self) -> Option<bool> {
        self.inner.install_in_progress()
    }
    fn watcher_mutex(
        &self,
        dir: &Path,
    ) -> Result<Box<dyn std::any::Any>, car_store::open::AdapterError> {
        self.inner.watcher_mutex(dir)
    }
    fn links(&self) -> Arc<dyn car_store::session::Links> {
        self.inner.links()
    }
}
impl Host for ClockHost {
    fn now(&self) -> f64 {
        self.now
    }
    fn os(&self) -> Arc<dyn car_policy::settings::os::Os + Send + Sync> {
        self.inner.os()
    }
    fn version(&self) -> String {
        self.inner.version()
    }
    fn codex_home(&self) -> String {
        self.inner.codex_home()
    }
    fn local_clock(&self) -> Box<dyn car_policy::classify::clock::LocalClock> {
        self.inner.local_clock()
    }
    fn managed(&self) -> car_policy::settings::managed::Managed {
        self.inner.managed()
    }
    fn environ(&self, name: &str) -> Option<String> {
        self.inner.environ(name)
    }
    fn windows_languages(&self) -> Vec<String> {
        vec!["en-US".into()]
    }
    fn watcher_running(&self, dir: &Path) -> Option<bool> {
        self.inner.watcher_running(dir)
    }
    fn startup_value(&self) -> Option<String> {
        self.inner.startup_value()
    }
    fn boot(&self) -> car_control::host::Boot {
        self.inner.boot()
    }
    fn compat_view(&self, dir: &Path, s: &Map) -> Value {
        self.inner.compat_view(dir, s)
    }
    fn state_access(&self, p: &Path) -> String {
        self.inner.state_access(p)
    }
    fn edition_name(&self) -> String {
        self.inner.edition_name()
    }
    fn superseded(&self) -> bool {
        self.inner.superseded()
    }
    fn installed(&self) -> bool {
        self.inner.installed()
    }
    fn account_codex_home(&self) -> Option<String> {
        self.inner.account_codex_home()
    }
    fn app_homes(&self) -> Vec<car_machine::json::Str> {
        self.inner.app_homes()
    }
    fn is_symlink(&self, p: &Path) -> bool {
        self.inner.is_symlink(p)
    }
    fn file_id(&self, p: &Path) -> Option<u128> {
        self.inner.file_id(p)
    }
    fn read_file(&self, p: &Path) -> std::io::Result<Vec<u8>> {
        self.inner.read_file(p)
    }
    fn open_file(&self, p: &Path) -> std::io::Result<fs::File> {
        self.inner.open_file(p)
    }
    fn create_file(&self, p: &Path) -> std::io::Result<fs::File> {
        self.inner.create_file(p)
    }
    fn replace(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        self.inner.replace(a, b)
    }
    fn rename(&self, a: &Path, b: &Path) -> std::io::Result<()> {
        self.inner.rename(a, b)
    }
    fn lock(
        &self,
        name: &str,
        timeout: f64,
    ) -> Result<Box<dyn std::any::Any>, car_store::open::AdapterError> {
        self.inner.lock(name, timeout)
    }
    fn internet(&self) -> Result<Option<bool>, car_control::host::Raised> {
        if self.online {
            Ok(Some(true))
        } else {
            self.inner.internet()
        }
    }
    fn signal(&self, event: Event, dir: &Path) -> Result<bool, car_control::host::Raised> {
        if self.online {
            if matches!(event, Event::Wake) {
                self.wakes.fetch_add(1, Ordering::SeqCst);
            }
            Ok(true)
        } else {
            self.inner.signal(event, dir)
        }
    }
    fn parts(&self) -> Arc<dyn Parts> {
        self.inner.parts()
    }
    fn host_app(&self, pid: Option<u32>, started: Option<f64>) -> Value {
        self.inner.host_app(pid, started)
    }
    fn rescan_judge(
        &self,
        home: &Path,
    ) -> Result<Box<dyn car_control::host::Judge>, car_control::host::Raised> {
        self.inner.rescan_judge(home)
    }
}

fn control_at_time(
    root: &Path,
    desktop: &Path,
    now: f64,
    online: bool,
) -> (Control, Arc<ClockHost>) {
    let root_s = root.to_str().unwrap();
    let product = Arc::new(Antigravity::keeping_data_in(desktop));
    let sys = Arc::new(SystemHost::for_app(root_s, product.clone()));
    let clock_host = Arc::new(ClockHost {
        inner: sys,
        now,
        online,
        wakes: AtomicUsize::new(0),
    });
    let plug = Arc::new(Guarded::null());
    let wh = Arc::new(
        WatcherHost::system(clock_host.clone(), plug.clone(), root_s)
            .with_parts(product as Arc<dyn AppParts>),
    );
    let paths = car_watcher::app::paths(Some(root_s), root_s).unwrap();
    (Control::new(paths, wh, plug), clock_host)
}

fn control_for(evening: &Rc<Evening>) -> Control {
    control_at_time(
        &evening.files.scene.root,
        &evening.files.home(),
        EVENING + 60.0,
        false,
    )
    .0
}

/// Detection check reports a desktop stop, refuses missing home as unknown, and surfaces measured refusal flags.
#[test]
fn detection_check_reports_stop_missing_home_and_measured_refusals() {
    let evening = Evening::new("parity-checkup");
    let mut rig = Rig::open(&evening, CONFIG);
    rig.tick();
    assert_eq!(rig.state(), "waiting_reset");
    let control = control_for(&evening);
    let result = control.detection_check().unwrap();
    assert_eq!(field(&result, "summary"), &"taken".into(), "{result:?}");
    let Value::Array(rows) = field(&result, "conversations") else {
        panic!("{result:?}")
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(field(&rows[0], "brought"), &Value::Bool(true));
    assert_eq!(field(&rows[0], "category"), &"usage_limit".into());
    assert_eq!(
        field(&rows[0], "records"),
        &Value::Array(vec!["waiting_reset".into()])
    );
    assert!(
        !format!("{result:?}").contains(evening.talk.borrow().id.as_str()),
        "conversation UUID must be aliased"
    );

    // Missing desktop home -> unknown, empty conversations, never claims "none recent".
    let (missing, _) = control_at_time(
        &evening.files.scene.root,
        &evening.files.scene.root.join("unused"),
        EVENING + 60.0,
        false,
    );
    let unknown = missing.detection_check().unwrap();
    assert_eq!(field(&unknown, "summary"), &"unknown".into());
    assert_eq!(field(&unknown, "conversations"), &Value::Array(vec![]));
    let none_recent = car_words::l10n::text("check.none_recent", "en", &[("hours", "24".into())])
        .unwrap_or_default();
    assert!(!format!("{unknown:?}").contains(&none_recent));

    // Measured summary flags (not_fully_idle, background_tasks, interrupted_app_resumes) are reported as refusals.
    for (reason, edit) in [
        (
            "not_fully_idle",
            Box::new(|t: &mut crate::app::Talk| {
                t.over = sjson!({"not_fully_idle": 1, "workspace_uris": "[]"});
            }) as Box<dyn Fn(&mut crate::app::Talk)>,
        ),
        (
            "background_tasks",
            Box::new(|t: &mut crate::app::Talk| {
                t.over = sjson!({"workspace_uris": "[]"});
                t.summary[3] = Some(2);
            }),
        ),
        (
            "interrupted_app_resumes",
            Box::new(|t: &mut crate::app::Talk| {
                t.over = sjson!({"killed": 1, "workspace_uris": "[]"});
            }),
        ),
    ] {
        let ev = Evening::new(&format!("parity-flag-{reason}"));
        edit(&mut ev.talk.borrow_mut());
        ev.files
            .put_summary(&ev.files.summaries(), &ev.talk.borrow());
        drop(Rig::open(&ev, CONFIG));
        let res = control_for(&ev).detection_check().unwrap();
        assert_eq!(field(&res, "summary"), &reason.into(), "{reason}: {res:?}");
        let Value::Array(convs) = field(&res, "conversations") else {
            panic!()
        };
        assert_eq!(field(&convs[0], "status"), &"failed".into());
        assert_eq!(field(&convs[0], "brought"), &Value::Bool(false));
        assert_eq!(field(&convs[0], "reason"), &reason.into());
    }
}

/// Rescan keeps next_retry_at unchanged and asks for a quota check when internet is available.
#[test]
fn rescan_schedule_and_quota_request() {
    let evening = Evening::new("parity-rescan-quota");
    evening.talk.borrow_mut().over = sjson!({"workspace_uris": "[]"});
    evening
        .files
        .put_summary(&evening.files.summaries(), &evening.talk.borrow());
    let mut rig = Rig::open(&evening, CONFIG);
    rig.tick();
    let key = text(&rig.records()[0], "interruption_id");
    let scheduled = rig.records()[0]["next_retry_at"].clone();

    let (control, host) = control_at_time(
        &evening.files.scene.root,
        &evening.files.home(),
        EVENING + 60.0,
        true,
    );

    let result = control.rescan("gui", true).unwrap();
    assert_eq!(field(&result, "rechecked"), &1.into(), "{result:?}");
    assert_eq!(field(&result, "usage_check"), &"asked".into());
    assert_eq!(field(&result, "usage_asked"), &1.into());
    assert_eq!(field(&result, "woke"), &Value::Bool(true));
    assert_eq!(host.wakes.load(Ordering::SeqCst), 1);
    assert_eq!(
        rig.store.get(&key).unwrap().unwrap()["next_retry_at"],
        scheduled
    );
    let asked = rig.store.usage_checks_asked(EVENING + 60.0).unwrap();
    assert!(asked.contains_key(key.as_str()), "{asked:?}");
}

/// Bridge compatibility validation, ignored Codex reports, old codex_homes, diagnostics bundle and JSON redaction.
#[test]
fn bridge_compat_validation_ignores_codex_report_and_redacts_bundle() {
    let scene = Scene::new("parity-bridge");
    let product = scene.root.join("product");
    let desktop = scene.root.join("desktop");
    fs::create_dir_all(product.join("config")).unwrap();
    fs::create_dir_all(&desktop).unwrap();
    // Saved Codex compatibility.json must never leak into the Antigravity compatibility view.
    fs::write(
        product.join("config/compatibility.json"),
        r#"{"format":"codex-auto-resume-compat-report/1","capabilities":{"engine_present":{"state":"VERIFIED"}},"engine":{"version":"codex-cli 0.155.0"}}"#,
    )
    .unwrap();
    // Old configured codex_homes in settings.json must be ignored cleanly by status.
    fs::write(
        product.join("config/settings.json"),
        r#"{"config_version":2,"codex_homes":[{"alias":"Old home","path":"C:\\Users\\Example User\\.codex"}]}"#,
    )
    .unwrap();
    let control = control_at(&product, &desktop);

    let view = control.compatibility(&Map::new()).unwrap();
    let Value::Object(map) = &view else { panic!() };
    assert_eq!(map["relay"], "off".into());
    assert_eq!(map["relay_reachable"], Value::Bool(false));
    assert_eq!(map["compatibility"], "UNKNOWN".into());
    assert!(!map.contains_key("capabilities"));
    assert!(!format!("{view:?}").contains("codex-cli"));

    // live validation refuses non-bool values.
    for bad in [
        Value::from("true"),
        Value::from(1),
        Value::Null,
        Value::Array(vec![]),
    ] {
        let mut payload = Map::new();
        payload.insert("live".into(), bad.clone());
        assert!(control.compatibility(&payload).is_err(), "{bad:?}");
    }
    // compat-import refuses missing/empty/non-string path, and reports unreadable for absent file.
    for bad in [
        Map::new(),
        Map::from_iter([("path".into(), Value::from(3))]),
        Map::from_iter([("path".into(), Value::from(""))]),
    ] {
        assert!(control.compat_import(&bad).is_err(), "{bad:?}");
    }
    let missing = control
        .compat_import(&Map::from_iter([(
            "path".into(),
            Value::from(scene.root.join("missing.json").to_str().unwrap()),
        )]))
        .unwrap();
    assert_eq!(field(&missing, "imported"), &Value::Bool(false));
    assert_eq!(field(&missing, "reason"), &"unreadable".into());

    // Status succeeds with old codex_homes and omits it from settings.
    let status = control.get_status().unwrap();
    let Value::Object(st) = field(&status, "settings") else {
        panic!()
    };
    assert!(!st.contains_key("codex_homes"));

    // Diagnostics bundle carries compatibility (and reported) with no home, identity, or local path leak.
    let redact = Redactor::with_key(&control, &[0; 16]);
    let bundle = control.collect_bundle(&redact).unwrap();
    let compat = field(&bundle, "compatibility");
    let Value::Object(cmap) = compat else {
        panic!()
    };
    assert!(!cmap.contains_key("home"));
    assert!(!cmap.contains_key("identity"));
    assert!(cmap.contains_key("reported"));
    let dumped = json::to_string(compat, &json::Options::wire()).unwrap();
    assert!(!dumped.contains(product.to_str().unwrap()));
    assert!(!dumped.contains(desktop.to_str().unwrap()));

    // MCP schema never exposes experimental, windows, or advanced settings, nor compat/refresh/import tools.
    for tool in car_control::mcp::tools::tools() {
        let name = pyval::text(field(&tool, "name")).unwrap();
        for forbidden in ["compat", "registry", "refresh", "import", "fetch"] {
            assert!(!name.contains(forbidden), "{name}");
        }
        if name == "update_settings" {
            let Value::Object(props) = field(field(&tool, "inputSchema"), "properties") else {
                panic!()
            };
            for key in props.keys().filter_map(|k| k.as_str()) {
                assert!(!key.starts_with("experimental"), "{key}");
            }
        }
    }

    // JSON lines in redaction_table.json stay valid JSON after redaction.
    let table: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../tests/data/redaction_table.json"
    ))
    .unwrap();
    let mut checked = 0usize;
    for row in table["lines"].as_array().unwrap() {
        let line = row[1].as_str().unwrap();
        if serde_json::from_str::<serde_json::Value>(line).is_ok() {
            let hidden = redact.text(line);
            assert!(
                serde_json::from_str::<serde_json::Value>(&hidden).is_ok(),
                "{line} -> {hidden}"
            );
            checked += 1;
        }
    }
    assert!(checked > 8);
}
