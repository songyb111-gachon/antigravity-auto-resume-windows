use super::input::*;
use crate::{plan::list, surfaces::Open, wire::*};
use car_machine::json::Value;
use car_surface::wire::NotReady;
use std::time::Duration;
fn ms(t: u64) -> Duration {
    Duration::from_millis(t)
}
fn snapshot(read: bool) -> Value {
    let mut v = decode(
        r#"{"view":{"paused":false,"tasks":[{"interruption_id":"a","thread_id":"t","checked":true}]},"menus":[],"attention":false}"#,
    );
    crate::plan::set(&mut v, "read", read);
    v
}
const SELECT: Open = Open::Select { keyboard: false };
#[test]
fn a_completed_read_without_status_withdraws_rows_and_switch() {
    for already_open in [true, false] {
        let mut m = Model::default();
        let mut g = Gate::default();
        g.open(SELECT, ms(0));
        if already_open {
            m.display_snapshot(&snapshot(true));
            assert!(g.present(m.field.as_ref(), ms(10)));
        }
        assert!(m.display_snapshot(&decode(
            r#"{"read":true,"attention":false,"view":null,"menus":[]}"#
        )));
        assert!(g.visible || g.present(m.field.as_ref(), ms(301)));
        let view = m.overlay(None, None).unwrap();
        assert!(view.paused().is_none() && view.tasks().is_none_or(|v| v.is_empty()));
        assert!(action_for(&view, &decode(r#"["toggle"]"#)).is_none());
        assert!(action_for(&view, &decode(r#"["check","a"]"#)).is_none());
        let empty = super::layout::layout(&view, 1., "en", &Measure);
        assert!(empty.rows.is_empty());
        m.display_snapshot(&snapshot(true));
        assert_eq!(m.overlay(None, None).unwrap().paused(), Some(false));
    }
}
#[test]
fn no_view_after_first_timer_waits_for_real_snapshot() {
    let mut m = Model::default();
    let mut g = Gate::default();
    g.open(SELECT, ms(0));
    assert!(!g.present(None, ms(300)));
    m.snapshot(&decode(
        r#"{"read":true,"attention":false,"view":null,"menus":[]}"#,
    ));
    assert!(!g.present(m.field.as_ref(), ms(450)));
    m.snapshot(&snapshot(true));
    assert!(g.present(m.field.as_ref(), ms(470)));
    assert!(!g.present(m.field.as_ref(), ms(480)));
    assert_eq!(g.count, 1);
}
#[test]
fn never_read_waits_only_three_hundred_and_a_cancel_wins() {
    let mut m = Model::default();
    m.snapshot(&snapshot(false));
    assert_eq!(m.field.as_ref().unwrap().ready(), Err(NotReady::NeverRead));
    let mut g = Gate::default();
    g.open(SELECT, ms(0));
    assert!(!g.present(m.field.as_ref(), ms(299)));
    assert!(g.present(m.field.as_ref(), ms(300)));
    g.hide(ms(310));
    g.open(SELECT, ms(809));
    assert!(g.pending.is_none());
    g.open(SELECT, ms(810));
    g.open(SELECT, ms(811));
    m.snapshot(&snapshot(true));
    assert!(!g.present(m.field.as_ref(), ms(812)));
}
#[test]
fn a_failed_read_can_be_shown_without_enabling_a_missing_status() {
    let mut m = Model::default();
    let mut g = Gate::default();
    g.open(SELECT, ms(0));
    m.snapshot(&decode(
        r#"{"view":{"error":"Example"},"menus":[],"read":true,"attention":false}"#,
    ));
    assert_eq!(m.field.as_ref().unwrap().ready(), Err(NotReady::ReadFailed));
    assert!(g.present(m.field.as_ref(), ms(1)));
    let vm = m.overlay(None, None).unwrap();
    assert!(action_for(&vm, &decode(r#"["toggle"]"#)).is_none());
    assert!(action_for(&vm, &decode(r#"["dashboard"]"#)).is_some());
}
#[test]
fn double_click_and_repeated_enter_only_open_once() {
    let mut g = Gate::default();
    let mut m = Model::default();
    m.snapshot(&snapshot(true));
    g.open(Open::Double, ms(1));
    assert!(g.present(m.field.as_ref(), ms(1)));
    assert_eq!(g.count, 1);
    g.open(SELECT, ms(600));
    assert!(g.visible);
    g.open(SELECT, ms(601));
    assert!(!g.visible);
    let key = Open::Select { keyboard: true };
    g.open(key, ms(1200));
    g.open(key, ms(1499));
    assert!(g.present(m.field.as_ref(), ms(1600)));
    g.open(key, ms(1799));
    assert!(!g.visible);
    assert_eq!(g.count, 2);
}
#[test]
fn pressed_row_cannot_be_retargeted_to_its_replacement() {
    let mut m = Model::default();
    m.snapshot(&snapshot(true));
    let a = decode(r#"["check","a"]"#);
    let b = decode(r#"["check","b"]"#);
    let order = [a.clone(), b.clone()];
    assert_eq!(next(&order, None, true), Some(b.clone()));
    assert_eq!(next(&order, Some(&b), false), Some(a.clone()));
    let shown = m.overlay(None, None).unwrap();
    let mut p = Press::at(&shown, Some(a.clone()));
    assert!(p.release(Press::at(&shown, Some(b))).is_none());
    assert!(p.release(Press::at(&shown, Some(a.clone()))).is_none());
    m.snapshot(&decode(
        r#"{"view":{"tasks":[]},"menus":[],"read":true,"attention":false}"#,
    ));
    assert_eq!(
        action_for(&shown, &a).unwrap(),
        list(&decode(r#"["recovery","a","t",false]"#))
    );
    assert!(action_for(&m.overlay(None, None).unwrap(), &a).is_none());
}
#[test]
fn every_outcome_keeps_busy_until_the_next_snapshot() {
    for reply in [
        r#"{"ok":true}"#,
        r#"{"ok":false,"error":"refused"}"#,
        "null",
    ] {
        let mut m = Model::default();
        m.snapshot(&snapshot(true));
        let target = decode(r#"["check","a"]"#);
        let parts = action_for(&m.overlay(None, None).unwrap(), &target).unwrap();
        let c = m.begin(&parts).unwrap();
        assert_eq!(
            c.action.request(),
            decode(
                r#"{"action":"popup","call":"set_interruption_recovery","args":["a","t",false]}"#
            )
        );
        m.snapshot(&snapshot(true));
        assert!(m.begin(&parts).is_none());
        let msg = m.finish(c.key, &c.kind, &decode(reply));
        assert_eq!(msg.is_none(), reply.contains("true"));
        assert!(action_for(&m.overlay(None, None).unwrap(), &target).is_none());
        assert!(m.begin(&parts).is_none());
        m.snapshot(&snapshot(true));
        assert!(m.begin(&parts).is_some());
    }
}
#[test]
fn row_calls_share_one_lock_and_dialog_requests_keep_the_payload() {
    let mut m = Model::default();
    for (i, (kind, name)) in [
        ("postpone", "postpone"),
        ("unpostpone", "unpostpone"),
        ("release", "release_hold"),
        ("tier", "set_thread_tier"),
        ("project", "set_project_rule"),
        ("unsay", "set_once_words"),
    ]
    .into_iter()
    .enumerate()
    {
        let parts = [Value::from(kind), "a".into(), "b".into()];
        assert_eq!(
            text(&fields(&parts).unwrap().action.request(), "call"),
            name
        );
        assert_eq!(m.begin(&parts).is_some(), i == 0)
    }
    assert!(m.begin(&["enabled".into(), true.into()]).is_some());
    for d in ["once_words", "message"] {
        let v = fields(&["dashboard_row".into(), d.into(), "a".into(), "b".into()])
            .unwrap()
            .action
            .request();
        assert_eq!(text(&v, "page"), "pending");
        assert_eq!(list(get(&v, "row"))[0], Value::from(d))
    }
    assert!(fields(&["unknown".into()]).is_none())
}
#[test]
fn aside_needs_seven_close_presses_and_respects_still() {
    for still in [true, false] {
        let mut a = Aside::default();
        a.press(0, still);
        for _ in 0..6 {
            a.press(2000, still)
        }
        assert!(!a.shown(3000));
        a.press(2000, still);
        assert_eq!(a.shown(2000), still);
        assert_eq!(a.sweep(2010).is_some(), !still);
        assert!(a.shown(2850));
        assert!(!a.shown(7000))
    }
}

#[test]
fn opening_ends_at_home_and_holds_do_not_fade() {
    use super::window::opening;
    assert_eq!(opening(ms(0), 1.5, false), (0, 6, true));
    assert_eq!(opening(ms(160), 1.5, false), (255, 0, false));
    assert_eq!(opening(ms(1), 1.5, true), (255, 0, false));
    let mut alpha = 0;
    let mut below = 6;
    for t in 0..=160 {
        let (a, b, _) = opening(ms(t), 1.5, false);
        assert!(a >= alpha && b <= below);
        alpha = a;
        below = b
    }
}
pub(super) struct Measure;
impl crate::plan::Measure for Measure {
    fn size(&self, _: &str, s: &str, w: i32, _: bool) -> (i32, i32) {
        (w.min(s.len() as i32 * 5), 15)
    }
    fn metrics(&self, _: &str) -> (f64, f64) {
        unreachable!()
    }
    fn ink(&self, _: &str, _: &str) -> (i32, i32) {
        unreachable!()
    }
}
#[test]
fn a_busy_switch_is_named_and_a_removed_provider_key_cannot_hit_another_row() {
    use car_platform::ui::access::{Ready, Role};
    let mut tree = super::tree::Tree::default();
    let mut m = Model::default();
    m.snapshot(&snapshot(true));
    m.begin(&["recovery".into(), "a".into(), "t".into(), false.into()]);
    let mut vm = m.overlay(None, None).unwrap().into_value();
    crate::plan::set(
        &mut vm,
        "tasks",
        decode(r#"[{"name":"name","interruption_id":"a","check_label":"label","busy":true}]"#),
    );
    crate::plan::set(&mut vm, "state_text", "Example");
    let view = car_surface::wire::PopupView::read(vm).unwrap();
    let l = super::layout::layout(&view, 1., "en", &Measure);
    let (nodes, focus) = tree.build(&view, &l, &Value::Null, (30, 50), l.keys.first());
    assert_eq!(nodes[0].said.help, "Example");
    let switch = nodes.iter().find(|n| n.said.role == Role::Switch).unwrap();
    assert_eq!(switch.said.name, "label: name");
    assert_eq!(switch.said.ready, Ready::No);
    assert_eq!(focus, Some(switch.key));
    assert_eq!(tree.target(switch.key).as_ref(), l.keys.first());
    let row = nodes.iter().find(|n| n.said.role == Role::Row).unwrap().key;
    let new = car_surface::wire::PopupView::read(decode(r#"{"tasks":[{"interruption_id":"b"}]}"#))
        .unwrap();
    let (next, _) = tree.build(
        &new,
        &super::layout::layout(&new, 1., "en", &Measure),
        &Value::Null,
        (0, 0),
        None,
    );
    assert!(next.iter().all(|n| n.key != row), "nor its line another's");
    assert_eq!(tree.target(switch.key), None);
}

#[test]
fn a_matching_snapshot_and_reply_unlock_in_either_order() {
    for first in [false, true] {
        let mut m = Model::default();
        let mut v = snapshot(true);
        m.snapshot(&v);
        let parts = ["enabled".into(), false.into()];
        let c = m.begin(&parts).unwrap();
        crate::plan::set(&mut v, "revision", 7);
        m.snapshot(&v);
        crate::plan::set(&mut v, "revision", 8);
        if first {
            m.snapshot(&v);
        }
        assert!(m.begin(&parts).is_none());
        m.finish(c.key, &c.kind, &decode(r#"{"ok":true,"revision":8}"#));
        if !first {
            assert!(m.begin(&parts).is_none());
            m.snapshot(&v);
        }
        assert!(m.begin(&parts).is_some());
    }
}

#[test]
fn popup_clock_advances_from_one_snapshot_even_on_reopen() {
    let mut m = Model::default();
    let snapshot = decode(
        r#"{
        "view":{"notice":"Failed","notice_until":105,"next_at":110,
            "zero_text":"Checking","counts":[[],[],["Next","10s"]],
            "tasks":[{"status":"Retry · 10s","pattern":"Retry · {time}","due":110},{"status":"Held"}]},
        "menus":[],"attention":false,"read":true
    }"#,
    );
    assert!(m.display_snapshot(&snapshot));
    let draw = |now| m.overlay_at(None, None, now).unwrap().into_value();
    let first = draw(102.);
    assert_eq!(text(&first, "notice"), "Failed");
    assert_eq!(get(&first, "zero_note"), &Value::Null);
    assert_eq!(text(&list(get(&first, "tasks"))[0], "status"), "Retry · 8s");
    let later = draw(112.);
    assert_eq!(get(&later, "notice"), &Value::Null);
    assert_eq!(text(&later, "zero_note"), "Checking");
    assert_eq!(list(&list(get(&later, "counts"))[2])[1], Value::from("0s"));
    let tasks = list(get(&later, "tasks"));
    assert_eq!(text(&tasks[0], "status"), "Retry · 0s");
    assert_eq!(text(&tasks[1], "status"), "Held");
    // A snapshot taken at zero can still be on screen when the wall clock moves back.
    let mut zero = snapshot;
    if let Value::Object(fields) = &mut zero {
        fields.insert("view".into(), later);
    }
    assert!(m.display_snapshot(&zero));
    let back = m.overlay_at(None, None, 102.).unwrap().into_value();
    assert_eq!(get(&back, "zero_note"), &Value::Null);
    assert_eq!(text(&list(get(&back, "tasks"))[0], "status"), "Retry · 8s");
}
