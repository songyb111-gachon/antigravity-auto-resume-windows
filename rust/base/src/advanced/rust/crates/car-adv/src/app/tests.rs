//! A product with no pending protocol, activity reader, native engine or global card installation.
use super::{Arc, Capability, Paths, Product, Surface, Value, View, codex::QUESTIONS, for_app};
use crate::capabilities::{Code, Said, Spoke};
use crate::control::kit::{field, object, text};
use crate::registry::{CapabilityDef, Ceilings};
use crate::vocabulary::CapabilityKind;
use car_machine::app::{
    error::{Answer, FaultKind, Found, Read, ReadFault},
    evidence::*,
    ids::*,
    spec::*,
    traits::*,
};
use car_policy::plug::{Answer as Reply, Plug, Point};
use std::sync::atomic::{AtomicUsize, Ordering};

const ID: ProductId = ProductId::THIS;
const THREAD: &str = "00000000-0000-4000-8000-000000000001";

static SPEC: Spec = Spec {
    product: &ProductSpec {
        id: ID,
        name: "Orchard Resume",
        app: "Orchard",
        repository: "orchard",
    },
    identities: &IdentitySpec {
        product: ID,
        roots: &[],
        account: Some(Form::Hex(4)),
        receipt: None,
    },
    failures: &[FailureRule {
        category: UNKNOWN_CATEGORY,
        kind: FailureKind::Unknown,
        minimum: std::time::Duration::ZERO,
    }],
    quotas: &[QuotaSpec {
        pool: PoolId::lit("garden"),
        windows: &[WindowSpec {
            id: WindowId::lit("season"),
            span: None,
        }],
        paid: PaidRule::Excluded,
    }],
    kinds: &[KindSpec {
        id: KindId::lit("own"),
        watched: Some(Edition::Standard),
    }],
    routes: &[],
    features: &[
        FeatureSpec {
            id: FeatureId::lit("usage_meter"),
            edition: Edition::Advanced,
            needs: &[Ability::Meter],
            evidence: &[],
        },
        FeatureSpec {
            id: FeatureId::lit("usage_pause"),
            edition: Edition::Advanced,
            needs: &[Ability::Activity],
            evidence: &[],
        },
        FeatureSpec {
            id: FeatureId::lit("account_switch"),
            edition: Edition::Advanced,
            needs: &[Ability::Read],
            evidence: &[],
        },
        FeatureSpec {
            id: FeatureId::lit("send_now"),
            edition: Edition::Advanced,
            needs: &[Ability::Read, Ability::Send, Ability::Meter],
            evidence: &[EvidenceId::lit("route")],
        },
        FeatureSpec {
            id: FeatureId::lit("requires_account"),
            edition: Edition::Advanced,
            needs: &[],
            evidence: &[],
        },
    ],
    integration: &[],
    evidence: &[EvidenceId::lit("route")],
};

fn scope() -> Scope {
    Scope {
        surface: SurfaceId::lit("orchard"),
        root: RootId::standard(ID),
    }
}

#[derive(Default)]
struct Orchard {
    lists: AtomicUsize,
    meter: AtomicUsize,
    makes: AtomicUsize,
    missing: bool,
    words: std::path::PathBuf,
}

impl View for Orchard {}

impl Reader for Orchard {
    fn discover(&self) -> Read<Found<Instance>> {
        panic!("no discovery")
    }
    fn probe(&self, _: &Instance, _: &RouteId) -> Read<Probe> {
        panic!("no route")
    }
    fn scan(&self, _: &Scope, _: Time) -> Read<Found<Seen>> {
        panic!("no scan")
    }
    fn history(&self, _: &HistoryRequest) -> Read<History> {
        panic!("no history")
    }
    fn check(&self, _: &[CheckRequest]) -> Vec<Read<Check>> {
        panic!("no check")
    }
    fn list(&self, target: &Scope) -> Read<Found<Listing>> {
        assert_eq!(target, &scope());
        let attempt = self.lists.fetch_add(1, Ordering::SeqCst);
        let row = Listing {
            conversation: Conversation::new(scope(), ConversationId::read(ID, THREAD).unwrap())
                .unwrap(),
            project: None,
            label: SafeLabel::read("Orchard only"),
            kind: Answer::Known(KindId::lit("own")),
            eligible: Answer::Known(true),
        };
        Ok(if attempt == 0 {
            Found::whole(vec![row])
        } else {
            Found::partial(vec![row], "partial")
        })
    }
}

impl Sender for Orchard {
    fn prepare(&self, _: &PrepareRequest<'_>) -> Read<Prepared> {
        panic!("no grant")
    }
    fn drop_prepared(&self, _: Prepared) {
        panic!("nothing prepared")
    }
    fn receipt(&self, _: &Prepared, _: &WireReply<'_>) -> Answer<Receipt> {
        panic!("no send")
    }
}

impl Meter for Orchard {
    fn usage(&self, target: &Scope, quota: &QuotaKey) -> Read<Usage> {
        assert_eq!(target, &scope());
        assert_eq!(quota.pool.as_str(), "garden");
        if self.meter.fetch_add(1, Ordering::SeqCst) >= 2 {
            return Ok(Usage {
                quota: quota.clone(),
                live: Answer::Known(Live {
                    read_at: Time::new(42.0).unwrap(),
                    blocked: Answer::Known(None),
                    windows: vec![Window {
                        id: Answer::Known(WindowId::lit("season")),
                        remaining: Answer::Known(Remaining::share(0.0).unwrap()),
                        used_percent: Answer::Known(107.0),
                        length: Answer::Unknown(car_machine::app::error::Reason::NOT_LOOKED_AT),
                        reset: Answer::Known(Reset::InDays(2)),
                    }],
                }),
                last_stop: Found::whole(Vec::new()),
                paid: Answer::Known(PaidUse::Excluded),
            });
        }
        Err(ReadFault::new(FaultKind::Unavailable, "orchard_closed"))
    }
}

struct Reading(Arc<Orchard>);
impl Code for Reading {
    fn tick(&mut self, _: &dyn View) -> Spoke {
        let (target, key) = self.0.displayed_quota().unwrap();
        let result = self.0.application().meter.unwrap().usage(&target, &key);
        assert_eq!(result.unwrap_err().reason.as_str(), "orchard_closed");
        Ok(Said::Defer)
    }
}

impl Product for Orchard {
    fn spec(&self) -> &Spec {
        &SPEC
    }
    fn application(&self) -> Application<'_> {
        Application {
            reader: Some(self),
            sender: Some(self),
            meter: (!self.missing).then_some(self as &dyn Meter),
            ..Application::default()
        }
    }
    fn policy(&self) -> Result<crate::policy::Policy, crate::seam::Unavailable> {
        Ok(crate::policy::Policy {
            allowed: Some(["usage_meter".into(), "account_switch".into()].into()),
            ..crate::policy::none()
        })
    }
    fn catalogs(&self) -> crate::statement::Catalogs {
        crate::statement::Catalogs::new(&self.words, Box::new(|| "en".into()))
    }
    fn conversations(&self) -> Option<Scope> {
        Some(scope())
    }
    fn displayed_quota(&self) -> Option<(Scope, QuotaKey)> {
        Some((
            scope(),
            QuotaKey {
                pool: PoolId::lit("garden"),
                owner: Answer::Known(SPEC.identities.account(&["aaaa"]).unwrap()),
            },
        ))
    }
    fn capability(self: Arc<Self>, feature: &FeatureSpec) -> Option<Capability> {
        let id = feature.id.as_str();
        let requires = match id {
            "account_switch" => return None,
            "usage_meter" => Vec::new(),
            "requires_account" => vec!["account_switch".to_owned()],
            _ => panic!("asked for a missing ability or unproved route"),
        };
        let definition = CapabilityDef {
            id: id.to_owned(),
            kind: CapabilityKind::Route,
            points: vec![Point::Tick],
            revision: 1,
            departs_from: vec!["C4".into()],
            compat: Some("usage_probe".into()),
            ceilings: Some(Ceilings {
                per_day: 1,
                per_conversation: 1,
            }),
            journal_prefix: "orchard".into(),
            codes: vec![],
            measurements: vec![],
            options: vec![],
            rules_editor: false,
            samples: false,
            resends: false,
            requires,
            wordings: vec![],
            narrowed_by: vec![],
            sends: Some(false),
        };
        Some(Capability {
            definition,
            make: Arc::new(move |_| {
                self.makes.fetch_add(1, Ordering::SeqCst);
                Box::new(Reading(self.clone()))
            }),
        })
    }
}

fn bridge(command: &str, args: Value) -> Value {
    object(vec![("command", text(command)), ("argument", args)])
}

fn listing(plug: &dyn Plug, facts: &Value, surface: Surface) -> Value {
    match plug.surface(surface, facts).unwrap() {
        Reply::Is(value) => value,
        Reply::Defer => panic!("missing answer"),
    }
}

#[test]
fn the_advanced_package_and_settings_match_the_selected_product() {
    let names = car_brand::names::THIS;
    assert_eq!(crate::product::PACKAGE, names.advanced_package);
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let home = std::env::temp_dir();
    let paths = Paths::new(Some(&home.to_string_lossy()), "", &|_| None, os).unwrap();
    assert!(std::path::Path::new(&paths.advanced_dir).ends_with(names.advanced_dir));
    assert!(std::path::Path::new(&paths.settings_file).ends_with(names.settings_file));
    assert_eq!(car_control::mcp::tools::SETTINGS_UI, names.mcp_uri);
    assert_eq!(car_config::paths::ENV_CODEX_EXE, names.env_codex_exe);
    let settings = car_policy::settings::products::THIS;
    if ID != ProductId::Codex {
        assert_eq!(settings.start, "start_with_app");
        assert!(settings.executable.is_none());
    }
}

#[test]
fn one_application_owns_the_registry_controls_and_runtime() {
    let root = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join(format!(
            "orchard-{}-{}",
            std::process::id(),
            crate::product::now().to_bits()
        ));
    std::fs::create_dir(&root).unwrap();
    let os = car_config::Os::here(false, Arc::new(car_control::host::Probe));
    let paths = Paths::new(Some(&root.to_string_lossy()), "", &|_| None, os).unwrap();
    std::fs::write(
        root.join("en.json"),
        r#"{"name.usage_meter":"Orchard meter","name.account_switch":"Hidden"}"#,
    )
    .unwrap();
    let app = Arc::new(Orchard {
        words: root.clone(),
        ..Default::default()
    });
    QUESTIONS.set(0);
    let plug = for_app(&paths, app.clone()).unwrap();
    plug.codex("unused", "unused").unwrap();
    assert!(plug.served_elsewhere().unwrap().is_empty());
    assert!(plug.made().is_none());
    let empty = || object(vec![]);
    let id = |word| object(vec![("capability", text(word))]);
    let list = bridge("advanced-list", empty());
    let mcp = object(vec![
        ("request", text("call")),
        ("tool", text("list_advanced_capabilities")),
        ("arguments", empty()),
    ]);
    let shown = listing(&plug, &list, Surface::Bridge);
    let tools = listing(&plug, &mcp, Surface::Mcp);
    let descriptions = listing(
        &plug,
        &object(vec![("request", text("tools"))]),
        Surface::Mcp,
    );
    let words = listing(
        &plug,
        &bridge("advanced-words", object(vec![("locale", text("en"))])),
        Surface::Bridge,
    );
    let labels = field(&words, "words");
    assert_eq!(field(&labels, "name.usage_meter"), text("Orchard meter"));
    assert_eq!(field(&labels, "name.account_switch"), Value::Null);
    for item in [&shown, &field(&tools, "data")] {
        let rows = field(item, "capabilities").into_array().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(field(&rows[0], "id"), text("usage_meter"));
        assert_eq!(field(&rows[0], "state"), text("off"));
    }
    for command in [
        "advanced-arm",
        "advanced-statement",
        "advanced-account-switch",
        "measure",
        "advanced-chat-send",
    ] {
        assert!(matches!(
            plug.surface(Surface::Bridge, &bridge(command, id("account_switch"))),
            Ok(Reply::Defer)
        ));
    }
    let hidden = object(vec![
        ("request", text("call")),
        ("tool", text("arm_advanced_capability")),
        ("arguments", id("account_switch")),
    ]);
    assert!(matches!(
        plug.surface(Surface::Mcp, &hidden),
        Ok(Reply::Defer)
    ));
    for name in [Surface::Tray, Surface::Status, Surface::Diagnostics] {
        let shown = listing(&plug, &empty(), name).into_object().unwrap();
        assert_eq!(shown.len(), 2);
        assert!(!shown.contains_key("meter"));
    }
    assert!(matches!(plug.records(app.as_ref()), Ok(Reply::Defer)));
    assert!(matches!(plug.tick(app.as_ref()), Ok(Reply::Defer)));
    assert!(matches!(plug.sender(&empty()), Ok(Reply::Defer)));
    let _ = plug.moved(&empty(), "turn_started").unwrap();
    assert_eq!(app.meter.load(Ordering::SeqCst), 0);
    assert_eq!(app.makes.load(Ordering::SeqCst), 0);
    let find = bridge("advanced-conversations", empty());
    let answer = listing(&plug, &find, Surface::Bridge);
    let rows = field(&answer, "conversations").into_array().unwrap();
    assert_eq!(field(&rows[0], "name"), text("Orchard only"));
    let partial = listing(&plug, &find, Surface::Bridge);
    assert_eq!(field(&partial, "refusal"), text("state_unavailable"));
    plug.runtime().enter(|runtime| {
        assert!(runtime.make("account_switch").is_err());
        let definition = runtime.registry.get("usage_meter").unwrap();
        let warnings = runtime.arming().warnings(definition, None);
        crate::seam::StatePort::move_to(
            runtime.state.as_ref(),
            "usage_meter",
            crate::vocabulary::ArmingState::Armed,
            crate::vocabulary::Actor::Dashboard,
            None,
            Some(&Value::from(1)),
            None,
            Some(&warnings),
            None,
            runtime.now(),
        )
        .unwrap();
        runtime.states(true, &[]);
    });
    let active = listing(&plug, &empty(), Surface::Status);
    assert_eq!(
        field(&field(&active, "meter"), "unknown"),
        text("orchard_closed")
    );
    assert!(matches!(plug.tick(app.as_ref()), Ok(Reply::Defer)));
    plug.runtime().enter(|runtime| {
        assert!(runtime.wants(Point::Tick));
        assert!(!runtime.arming().policy().admits("once_more_when_unsure"));
    });
    assert_eq!(app.meter.load(Ordering::SeqCst), 2);
    let over = listing(&plug, &empty(), Surface::Tray);
    drop(plug);
    let missing = for_app(
        &paths,
        Arc::new(Orchard {
            missing: true,
            ..Default::default()
        }),
    )
    .unwrap();
    assert!(matches!(
        missing.surface(Surface::Mcp, &mcp),
        Ok(Reply::Defer)
    ));
    assert!(matches!(
        missing.surface(Surface::Bridge, &list),
        Ok(Reply::Defer)
    ));
    assert!(!missing.wants(Point::Tick).unwrap());
    assert!(matches!(missing.tick(app.as_ref()), Ok(Reply::Defer)));
    assert!(matches!(
        missing.surface(Surface::Status, &empty()),
        Ok(Reply::Defer)
    ));
    assert!(matches!(
        missing.surface(Surface::Bridge, &bridge("advanced-arm", id("usage_meter"))),
        Ok(Reply::Defer)
    ));
    assert_eq!(QUESTIONS.get(), 0);
    drop(missing);
    std::fs::remove_dir_all(root).unwrap();
    let declarations = field(&descriptions, "tools").into_array().unwrap();
    assert_eq!(declarations.len(), 3);
    let Value::Str(description) = &field(&declarations[0], "description") else {
        panic!("missing tool description");
    };
    assert!(!description.as_str().unwrap().contains("sends again"));
    for item in [&shown, &field(&tools, "data")] {
        let rows = field(item, "capabilities").into_array().unwrap();
        assert_eq!(field(&rows[0], "send_again"), Value::Null);
        assert_eq!(field(&rows[0], "send_again_offered"), Value::Null);
    }
    let policy = field(&field(&shown, "policy"), "allowed");
    let windows = field(&field(&over, "meter"), "windows");
    assert_eq!(policy, Value::Array(vec![text("usage_meter")]));
    assert_eq!(
        windows,
        Value::Array(vec![object(vec![
            ("bucket", text("garden")),
            ("window", text("season")),
            ("window_minutes", Value::Null),
            ("used_percent", Value::Float(107.0)),
            ("reset_at", Value::Null),
        ])])
    );
}
