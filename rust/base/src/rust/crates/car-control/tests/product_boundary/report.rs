use super::{field, option, twin_common, version_of_this_product};
use car_control::bridge::Command;
use car_control::host::Raised;
use car_control::parts::{Compatibility, Installed, Names, Parts, Reported};
use car_machine::json::{Map, Str, Value};
use car_policy::settings::os::Os;
use std::path::Path;
use std::sync::Arc;

struct Desktop;

impl Parts for Desktop {
    fn app(&self) -> &'static str {
        car_config::names::ID
    }
    fn home(&self) -> String {
        String::new()
    }
    fn names(
        &self,
        _: Arc<dyn Os + Send + Sync>,
        _: &str,
        _: Option<&str>,
    ) -> Option<Box<dyn Names>> {
        None
    }
    fn compatibility(&self) -> Option<&dyn Compatibility> {
        Some(self)
    }
    fn app_running(&self) -> Option<bool> {
        None
    }
    fn layout(&self, _: &str) -> Value {
        Value::Null
    }
}

impl Compatibility for Desktop {
    fn with_counts(&self, mut view: Value) -> Value {
        if let Value::Object(fields) = &mut view {
            assert!(fields.contains_key("local"));
            fields.insert("rows".into(), Value::from("private-display-process"));
        }
        view
    }
    fn reported(&self, view: &Value) -> Option<Reported> {
        (view == &Value::from("desktop build")).then(|| Reported {
            version: version_of_this_product(),
            checked: vec![],
        })
    }
    fn view(&self, _: &Installed<'_>, _: &Path, _: &Map) -> Value {
        Value::Null
    }
    fn live(&self, _: &Installed<'_>, _: &Path, _: &str, _: &Value) -> Result<Value, Raised> {
        unreachable!()
    }
    fn import(&self, _: &Installed<'_>, _: &Path, _: &Str, _: &Value) -> Result<Value, Raised> {
        unreachable!()
    }
    fn refresh(&self, _: &str, _: &Path) -> Result<Value, Raised> {
        unreachable!()
    }
    fn summary(&self, _: &Value) -> Option<Value> {
        None
    }
}

#[test]
fn product_report_bridge_and_bundle() {
    use car_config::names::lacks;
    let made = twin_common::made_for(
        "desktop-report",
        car_policy::plug::Guarded::null(),
        Arc::new(Desktop),
    );
    *made.host.view.lock().unwrap() = Value::from("desktop build");
    let control = &made.control;
    let run = |cmd| {
        car_control::commands::run(control, cmd, &Map::new())
            .unwrap()
            .into_value()
    };
    run(Command::Status);
    let reply = run(Command::from_name("own-report").unwrap());
    let report = field(&reply, "result");
    let version = Value::from(version_of_this_product());
    assert_eq!(
        field(field(report, "engine"), "current"),
        &version,
        "{report:?}"
    );
    let bundle = control
        .collect_bundle(&car_control::diagnostics::Redactor::new(control))
        .unwrap();
    let Value::Object(map) = &bundle else {
        panic!()
    };
    assert_eq!(map.contains_key("compatibility"), !lacks("compatibility"));
    let offered =
        (!lacks("engine") && !lacks("compatibility")) || option("own_report") == Some("yes");
    assert_eq!(map.contains_key("compatibility_report"), offered);
    if offered {
        let doc = field(field(&bundle, "compatibility_report"), "report");
        assert_eq!(field(field(doc, "engine"), "current"), &version);
    }
}

#[test]
fn card_boundary_live_and_display_fields_never_enter_bundle() {
    let made = twin_common::made_for(
        "card-boundary",
        car_policy::plug::Guarded::null(),
        Arc::new(Desktop),
    );
    *made.host.view.lock().unwrap() = Value::Object(Map::new());
    let control = &made.control;
    for live in [true, false] {
        let view = control
            .compatibility(&Map::from_iter([("live".into(), Value::Bool(live))]))
            .unwrap();
        assert_eq!(
            field(&view, "rows"),
            &Value::from("private-display-process")
        );
        let Value::Object(ref map) = view else {
            panic!()
        };
        assert_eq!(map.contains_key("folder"), live);
    }
    let Value::Object(ref report) = control.bundle_compatibility() else {
        panic!()
    };
    assert!(report.contains_key("local"));
    assert!(!report.contains_key("folder") && !report.contains_key("rows"));
    let bundle = control
        .collect_bundle(&car_control::diagnostics::Redactor::new(control))
        .unwrap();
    let printed = format!("{bundle:?}");
    assert!(
        !printed.contains("private-live-folder") && !printed.contains("private-display-process")
    );
}
