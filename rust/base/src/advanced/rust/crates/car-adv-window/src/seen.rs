//! What the open card says of the window's snapshot. The page is built again where this changed and only there, so a list
//! that is open, a press that is held and the keyboard stay where they are while the Dashboard is read again.
use crate::{chat::notice, keep_on::waiting, model::*, page::Features, runs::RUNS};
use car_machine::json::{self, Map, Value};
use car_window::{
    data::{Data, Read},
    display::{Words, conversation, object},
};

fn whole(m: Option<&Map>) -> String {
    m.and_then(|m| json::to_string(&Value::Object(m.clone()), &json::Options::wire()).ok())
        .unwrap_or_default()
}
impl Features {
    pub fn seen(&self, d: &Data) -> Vec<String> {
        let c = &self.c;
        let w = Words {
            locale: &c.locale,
            data: d,
        };
        // A time is written without its date on its own day alone.
        let today = || w.when(d.now).chars().take(10).collect::<String>();
        let names = || {
            self.conversation_choices()
                .into_iter()
                .flat_map(|(a, b)| [a, b])
        };
        match c.open.as_str() {
            "send_now" => waiting(d)
                .flat_map(|r| {
                    [
                        get(r, "interruption_id").into(),
                        conversation(r),
                        w.code_label(r),
                    ]
                })
                .collect(),
            "window_anchor" | "crash_restart" => {
                let lines = c.row().map(|m| c.anchor_lines(d, m)).unwrap_or_default();
                lines.into_iter().map(|(line, _)| line).collect()
            }
            "power_after_tasks" => {
                let status = d.dashboard_status().map(|s| s.as_map());
                let view = status.and_then(|s| object(s, "power_action"));
                let mut all = vec![today(), whole(d.results.get(&Read::Power))];
                all.extend(["shown", "last"].map(|k| whole(view.and_then(|v| object(v, k)))));
                all.extend(names());
                all
            }
            "keep_going" | "reset_message" | "reset_credit" => names().collect(),
            open if RUNS.contains(&open) => {
                let mut all = vec![today()];
                for r in c.runs(d) {
                    all.extend([whole(Some(r)), c.run_name(d, get(r, "interruption_id"))])
                }
                all
            }
            _ => vec![],
        }
    }
}
/// Chat's own: the conversations it offers and where a click on a notice goes.
pub fn chat(names: &crate::work::Choices, d: &Data) -> Vec<String> {
    let mut all = vec![notice(d).to_owned()];
    all.extend(names.iter().flat_map(|(a, b)| [a.clone(), b.clone()]));
    all
}
