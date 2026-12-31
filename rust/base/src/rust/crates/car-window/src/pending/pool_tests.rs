use super::*;
use crate::{
    actions::tests::{data, map, matrix, mount, view},
    data::Read,
    page::Book,
};
use car_machine::json::{self, Value};
use car_surface::wire::Reply;

#[test]
fn product_contract_weekly_warning_belongs_to_the_blocked_pool() {
    if include!("../../../car-brand/src/product.in").id != "antigravity" {
        return;
    }
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        let raw = r#"{"ok":true,"status":{"enabled":true,"watcher_running":true,"watcher":{"usage":{
            "read_at":1799999999,"windows":[
                {"bucket":"gemini","window":"secondary","window_minutes":10080,"used_percent":100,"reset_at":1800003600},
                {"bucket":"claude_gpt","window":"secondary","window_minutes":10080,"used_percent":34,"reset_at":1800001234}
            ]}}},"pending":[],"week":{},"history":[]}"#;
        let reply = Reply::read(json::from_str(raw).unwrap()).unwrap();
        d.complete(Read::Dashboard, Ok(reply), 1);
        d.now = 1800000000.;
        let mut shell = mount(layout, &d, &mut Book::default());
        let v = view(&mut shell, &d, layout);
        let w = Words {
            locale: "en",
            data: &d,
        };
        for pool in ["claude_gpt", "unknown", "", "gemini"] {
            let mut row = map(
                r#"{"interruption_id":"a","thread_id":"t","code":"waiting_reset","category":"usage_limit","gates":{}}"#,
            );
            row.insert("blocked_pool".into(), Value::from(pool));
            let body = Checks::read(&v, Some(&row)).body;
            assert_eq!(
                body.contains(&w.s("usage.weekly_credit")),
                pool == "gemini",
                "{pool}: {body}"
            );
            if matches!(pool, "gemini" | "claude_gpt") {
                let label = d
                    .lookup("en", &format!("usage.pool.{pool}"))
                    .unwrap_or_else(|| pool.into());
                assert!(w.code_label(&row).contains(&label));
                assert!(body.contains(&label), "{body}");
                assert!(!body.contains(if pool == "gemini" { "66%" } else { "0%" }));
            }
        }
    });
}
