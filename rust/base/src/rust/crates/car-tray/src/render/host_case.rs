//! SurfaceRenderWindows.HostSurfacesCase. The fixture supplies a clock,
//! a version-four shell accepting every request and an attached card sink.
use super::*;
use crate::{
    icon::{self, Content},
    surfaces::Life,
    words,
};
use car_platform::ui::tray::Change;

fn posted(action: Action) -> Value {
    let request = action.request();
    tuple([
        get(&request, "action").clone(),
        Value::Object(Default::default()),
    ])
}
fn label(content: &Content, now: f64) -> String {
    let (failed, unconfirmed) = content.alerts();
    words::parts(
        &content.shown(failed, unconfirmed),
        &content.catalog,
        now,
        &content.edition,
    )
    .tooltip()
}
pub(super) fn plan(task: &Value) -> Answer<Value> {
    let now = number(get(task, "now")).ok_or("now")?;
    let mut life = Life::default();
    let mut active = None;
    let mut closing = false;
    let mut steps = vec![];
    for step in list(get(task, "script")) {
        let op = string(at(step, 0));
        let mut calls = vec![];
        let mut posts = vec![];
        match op {
            "start" => {
                if life.begin() {
                    let content = Content::new(at(step, 1));
                    let tip = label(&content, now);
                    icon::recorded_add(&tip, &mut calls);
                    active = Some((content, tip));
                    posts.extend([posted(Action::CardsAttached), posted(Action::TrayStarted)]);
                }
            }
            "snapshot" | "strings" | "tick" => {
                let (content, last) = active.as_mut().ok_or("start")?;
                match op {
                    "snapshot" => content.snapshot = at(step, 1).clone(),
                    "strings" => content.strings(&object([
                        ("strings", at(step, 1).clone()),
                        ("locale", at(step, 2).clone()),
                        ("letters", at(step, 3).clone()),
                    ])),
                    _ => {
                        let tip = label(content, now);
                        if *last != tip {
                            calls.push(Change::Modify.recorded(&tip, false).into());
                            *last = tip;
                        }
                    }
                }
            }
            "close" => closing |= life.end(),
            "posted" => {
                if std::mem::take(&mut closing) && active.take().is_some() {
                    calls.push(Change::Delete.recorded("", false).into());
                    posts.extend([posted(Action::CardsDetached), posted(Action::Closed)]);
                }
            }
            _ => return Err(format!("unknown host operation {op}")),
        }
        steps.push(object([
            ("op", op.into()),
            ("calls", Value::Array(calls)),
            ("posts", Value::Array(posts)),
        ]));
    }
    Ok(object([("steps", Value::Array(steps))]))
}
#[test]
fn event_language_reaches_add_and_a_posted_close_only_detaches_once() {
    let task = decode(
        r#"{"now":0,"script":[["start",{"strings":{"tray.title":"첫째","tray.idle":"기다리는 작업 없음"}}],["strings",{"tray.title":"Second"},"en",""],["tick"],["tick"],["close"],["close"],["posted"],["posted"]]}"#,
    );
    let result = plan(&task).unwrap();
    let steps = get(&result, "steps");
    let calls = |i| get(at(steps, i), "calls");
    let posts = |i| get(at(steps, i), "posts");
    assert_eq!(
        string(at(calls(0), 0)),
        "Shell_NotifyIconW 0 135 app 첫째\\n기다리는 작업 없음"
    );
    assert_eq!(
        string(at(calls(2), 0)),
        "Shell_NotifyIconW 1 7 app Second\\nNothing waiting"
    );
    assert!(list(calls(3)).is_empty());
    assert!(list(posts(4)).is_empty());
    assert_eq!(at(posts(6), 0), &posted(Action::CardsDetached));
    assert_eq!(at(posts(6), 1), &posted(Action::Closed));
    assert!(list(posts(7)).is_empty());
}
