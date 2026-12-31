//! Same offscreen host as dashboard_job. Only the edition plug differs.
#![forbid(unsafe_code)]
#[path = "../../../../../rust/crates/car-window/examples/dashboard_job/canned.rs"]
mod canned;
include!("../../../../../rust/crates/car-window/examples/dashboard_job/driver.rs");
fn main() {
    run(car_adv_window::Advanced::job)
}

#[test]
fn the_job_uses_recorded_preferences_and_keeps_the_commands_below_both_panes() {
    use car_ui::{
        clock::Motion,
        render_job::{Json, Misses},
        theme::{Appearance, Design, Theme},
    };
    let Json::Array(mut rows) = canned::replies(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../../../tests/golden/bridge"),
    ) else {
        unreachable!()
    };
    for row in &mut rows {
        if matches!(row["command"].as_str(), Some("dashboard" | "status")) {
            row["reply"]["status"]["advanced"] =
                r#"{"feed":{"word":"outage"},"fleet_on":true,"early_check":{}}"#
                    .parse::<Json>()
                    .unwrap();
        }
    }
    let extra = r#"[
        {"command":"advanced-fleet","argument":{},"reply":{"ok":true,"result":{"done":true,"peers":[{"alias":"Example PC"}]}}},
        {"command":"advanced-words","argument":{"locale":"system"},"reply":{"ok":true,"result":{"done":true,"words":{"page.feed.label":"Feed","page.feed.outage":"Outage","page.early.none":"No checks","page.fleet.title":"Other PCs","page.nav":"Advanced features","page.turn_on":"Turn on","page.col_feature":"Feature","page.col_state":"State"}}}},
        {"command":"advanced-list","argument":{},"reply":{"ok":true,"result":{"done":true,"capabilities":[{"id":"usage_meter","state":"off"}]}}},
        {"command":"advanced-statement","argument":{"capability":"usage_meter","locale":"system"},"reply":{"ok":true,"result":{"done":true,"capability":"usage_meter","fields":[{"title":"What","text":"Description"}]}}},
        {"command":"advanced-watch-log","argument":{"capability":"usage_meter"},"reply":{"ok":true,"result":{"done":true}}}
    ]"#;
    let Json::Array(extra) = extra.parse::<Json>().unwrap() else {
        unreachable!()
    };
    rows.extend(extra);
    let misses = Misses::default();
    let answers = Answers::read(&Json::Array(rows), &misses);
    let mut job = Dashboard {
        factory: Some(car_adv_window::Advanced::job),
        epoch: Some(1800000000.),
        ..Default::default()
    };
    let look = Look {
        theme: Theme::new(Appearance::Light, Design::Soft, None),
        scale: 1.5,
        locale: "en".into(),
        flow: Flow::LeftToRight,
    };
    let mut stage = job.open(&look, &answers).unwrap();
    let mut usage = String::new();
    job.form.as_ref().unwrap().plug.usage_note(&mut usage);
    assert_eq!(usage, "No checks");
    let mut notes = vec![];
    let clock = Clock::new(Motion::All);
    for page in ["overview", "advanced", "overview", "advanced"] {
        let mut f = Json::Null;
        f["page"] = page.into();
        job.put(&mut stage, &look, Frame(&f), &clock, &answers, &mut notes)
            .unwrap();
        let node = |key: &str| stage.named.iter().find(|(k, _)| k == key).unwrap().1;
        let tab = stage
            .tree
            .get::<Spoken<Tab>>(node("page.advanced"))
            .unwrap();
        assert_eq!(tab.0.is_chosen(), page == "advanced");
        if page == "overview" {
            use car_ui::tree::Widget;
            let mut feed = false;
            stage.tree.walk(|entry| {
                if let Some(label) = stage.tree.get::<Label>(entry.id) {
                    feed |= label.name() == "Outage"
                }
            });
            assert!(feed);
            let peers = stage
                .tree
                .get::<car_ui::list::List>(node("other.pcs"))
                .unwrap();
            assert_eq!(peers.rows()[0].key, "Example PC");
        }
        if page == "advanced" {
            let id = node("advanced.list");
            assert!(stage.tree.get::<car_ui::list::List>(id).unwrap().left_chips);
            let list = stage.tree.pixels(id);
            let scroll = stage.tree.pixels(node("advanced.scroll"));
            let command = stage.tree.pixels(node("turn_on"));
            assert_eq!(scroll.x + scroll.w, stage.size.0 as i32);
            assert!(list.w > 0 && list.h > 0 && list.y + list.h <= command.y);
            assert!(scroll.h > 0 && scroll.y + scroll.h <= command.y);
        }
    }
    assert!(notes.is_empty(), "{notes:?}");
    assert!(misses.all().is_empty(), "{:?}", misses.all());
}
