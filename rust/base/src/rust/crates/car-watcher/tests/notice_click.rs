//! WADV2-1 (v0.6.29): where a click on a notice about one conversation goes, through the watcher's own App - what the
//! edition's plug adds to the icon's snapshot, then the announce the engine is given, or a card's own Don't resume. The
//! rule itself is car-surface's (`click_destination`, `with_open_codex`); until now the watcher handed it `false`.
//!
//! The presence probes, the toast's PowerShell and the openers are the test's: nothing is shown and nothing is started.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use car_machine::json::{Map, Value, from_str};
use car_policy::plug::{Answer, Guarded, Hook, Plug, Surface};
use car_store::records::Register;
use car_store::session::Store;
use car_surface::seam::{NotRun, PowerShell};
use car_watcher::app::{App, EngineMaker, Start};
use car_watcher::events::Events;
use car_watcher::join::{Announce, Bound};
use car_watcher::watchloop::{TickEngine, World};

const THREAD: &str = "0a1b2c3d-0001-7000-8000-000000000001";

/// An edition whose snapshot says what the test says now.
struct Says(Arc<Mutex<Option<Value>>>);

impl Plug for Says {
    fn surface(&self, name: Surface, _facts: &Value) -> Hook<Value> {
        let said = self.0.lock().expect("said").clone();
        Ok(match said {
            Some(said) if name == Surface::Tray => Answer::Is(said),
            _ => Answer::Defer,
        })
    }
}

/// The engine's maker: keeps the announce the App hands it, which is the one the engine calls.
struct Keeps(Rc<std::cell::RefCell<Option<Announce>>>);

impl EngineMaker for Keeps {
    fn bind(&mut self, bound: Bound) {
        *self.0.borrow_mut() = Some(bound.announce);
    }
    fn engine(
        &mut self,
        _store: &Rc<Store>,
        _values: &Map,
        _managed: &car_policy::settings::managed::Managed,
        _plug: Arc<Guarded>,
    ) -> car_watcher::fail::Res<Box<dyn TickEngine>> {
        Err(car_watcher::fail::Fault::named("EngineNotJoined", ""))
    }
}

struct NoPowerShell;

impl PowerShell for NoPowerShell {
    fn available(&self) -> bool {
        false
    }
    fn run(&self, _: &str, _: &[(&str, &str)], _: Duration) -> Result<i32, NotRun> {
        panic!("a card is shown here, never a toast")
    }
}

fn json(text: &str) -> Value {
    from_str(text).expect("JSON")
}

fn object(text: &str) -> Map {
    json(text)
        .into_object()
        .unwrap_or_else(|_| panic!("an object"))
}

struct Rig {
    home: std::path::PathBuf,
    app: App,
    store: Store,
    announce: Announce,
    events: Arc<Events>,
    says: Arc<Mutex<Option<Value>>>,
}

impl Rig {
    /// A watcher over a scratch home. `click` is the choice saved on the Chat page.
    fn new(name: &str, plugged: bool, click: &str) -> Rig {
        car_platform::powerdown::refuse_power_actions();
        let home = std::env::temp_dir().join(format!("car-click-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a scratch home");
        let root = home.join("app").to_string_lossy().into_owned();
        let paths = car_watcher::app::paths(Some(&home.to_string_lossy()), &root).expect("paths");
        paths.ensure().expect("its folders");
        std::fs::write(
            &paths.settings_file,
            format!(r#"{{"notice_click": "{click}"}}"#),
        )
        .expect("the settings");
        let host = Arc::new(car_control::host::SystemHost::new(&root));
        let store = Store::open_with(
            std::path::Path::new(&paths.state_dir),
            car_store::Options::new(Arc::new(car_watcher::app::Probe)),
        )
        .expect("a store");
        let says = Arc::new(Mutex::new(None));
        let kept = Rc::new(std::cell::RefCell::new(None));
        let events = Arc::new(Events::new());
        events.attach_cards();
        let plug = if plugged {
            Guarded::new(Box::new(Says(Arc::clone(&says))))
        } else {
            Guarded::null()
        };
        let app = App::new(Start {
            plug: Arc::new(plug),
            paths,
            project_root: root,
            codex_home: home.join("codex").to_string_lossy().into_owned(),
            host,
            events: Arc::clone(&events),
            maker: Box::new(Keeps(Rc::clone(&kept))),
            popup: car_watcher::surface::new_popup(),
        });
        let announce = kept.borrow_mut().take().expect("the App hands it on");
        Rig {
            home,
            app,
            store,
            announce,
            events,
            says,
        }
    }

    /// One look of the watcher at what the edition says.
    fn look(&mut self, said: Option<&str>) {
        *self.says.lock().expect("said") = said.map(json);
        self.app.edition_surface(&self.store);
    }

    /// The card the host is handed: all of it but its number.
    fn card(&self) -> Map {
        let Some(Value::Object(event)) = &self.events.next(Duration::from_secs(5)) else {
            panic!("no card")
        };
        let Some(Value::Object(card)) = event.get("notice") else {
            panic!("not a card: {event:?}")
        };
        let mut card = card.clone();
        card.shift_remove("id");
        card
    }

    fn told(&self) -> Map {
        let detail = object(&format!(
            r#"{{"thread_id": "{THREAD}", "state": "resumed"}}"#
        ));
        let shown = (self.announce)("result", &detail, &|| Value::Null);
        assert_eq!(shown.map_err(|failed| failed.class().to_owned()), Ok(true));
        self.card()
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

fn click(card: &Map) -> String {
    let Some(Value::Object(view)) = card.get("view") else {
        panic!("a card has a view")
    };
    match view.get("click") {
        Some(Value::Str(click)) => click.as_str().expect("text").to_owned(),
        other => panic!("{other:?}"),
    }
}

fn card_after_cancel(rig: &Rig) -> Map {
    let mut detection = object(&format!(
        r#"{{"thread_id": "{THREAD}", "turn_id": "0a1b2c3d-0002-7000-8000-000000000002",
            "completed_at": 110.0, "started_at": 105.0, "ordinal": 2, "reset_at": 150.0,
            "limit_type": "codex.primary", "uncertain": false, "category": "usage_limit"}}"#
    ));
    let key = "a".repeat(64);
    detection.insert("interruption_id".into(), Value::from(key.as_str()));
    rig.store
        .register(&detection, 100.0, &Register::default())
        .expect("a record");
    let paths = rig.app.paths.clone();
    let control = car_control::Control::new(
        paths.clone(),
        Arc::new(car_control::host::SystemHost::new(&paths.home)),
        Arc::new(Guarded::null()),
    );
    let press = car_watcher::surface::Press {
        log: &|_line: &str| {},
        events: &rig.events,
        open_dashboard: &|_, _| panic!("no Dashboard is opened"),
        open_chat: &|_, _| panic!("no chat is opened"),
    };
    let uri = Value::from(format!("{}:cancel?i={key}", car_config::names::SLUG).as_str());
    let word = car_watcher::surface::activate_with(&press, &control, &paths, &uri);
    assert_eq!(word, "cancelled");
    rig.card()
}

/// One test, because the stand-ins are the process's.
#[test]
fn a_click_goes_where_the_edition_and_the_person_say() {
    car_watcher::notices::stand_in(Some(car_watcher::notices::StandIn {
        presence: Arc::new(|| {
            Ok(json(
                r#"{"notification_state": 5, "notification_mode": 0, "app_notifications": 0,
                    "screen_reader": false, "remote_session": false, "session_locked": false}"#,
            ))
        }),
        powershell: Arc::new(NoPowerShell),
        clock: None,
    }));
    // The standard edition, whatever the settings hold.
    let standard = Rig::new("standard", false, "codex");
    let page = standard.told();
    assert_eq!(
        click(&page),
        format!("{}:open?page=history", car_config::names::SLUG)
    );
    let app = format!("{}{THREAD}", car_config::names::CHAT_PREFIX);
    let chat = format!("{}{THREAD}", car_config::names::CHAT_LINK);
    let cancelled = card_after_cancel(&standard);

    // The advanced edition: nothing on, then "Open Codex on a notice", then off again.
    let mut rig = Rig::new("button", true, "page");
    rig.look(Some("{}"));
    assert_eq!(rig.told(), page);
    rig.look(Some(r#"{"notice": {"open_codex": true}}"#));
    assert_eq!(click(&rig.told()), app.as_str());
    assert_eq!(click(&card_after_cancel(&rig)), app.as_str());
    rig.look(None);
    assert_eq!(rig.told(), page);

    // The Chat page's "A click on a notice opens": read only while the chat is on.
    for (chosen, goes) in [
        ("chat", chat.as_str()),
        ("codex", app.as_str()),
        ("page", click(&page).as_str()),
    ] {
        let mut rig = Rig::new(chosen, true, chosen);
        rig.look(Some("{}"));
        assert_eq!(rig.told(), page, "{chosen}");
        rig.look(Some(r#"{"notice": {"chat": true}}"#));
        assert_eq!(click(&rig.told()), goes, "{chosen}");
    }
    // Both on: the person's own choice of the chat wins.
    let mut rig = Rig::new("both", true, "chat");
    rig.look(Some(r#"{"notice": {"chat": true, "open_codex": true}}"#));
    assert_eq!(click(&rig.told()), chat.as_str());
    drop(rig);
    let mut quiet = Rig::new("quiet", true, "chat");
    quiet.look(Some("{}"));
    assert_eq!(card_after_cancel(&quiet), cancelled);
    car_watcher::notices::stand_in(None);
}
