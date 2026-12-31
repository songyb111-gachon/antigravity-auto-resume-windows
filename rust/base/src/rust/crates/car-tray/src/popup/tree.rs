use super::layout::Layout;
use crate::{
    access::{ROOT, node},
    plan::*,
    wire::*,
    words::flag,
};
use car_machine::json::Value;
use car_platform::ui::access::{
    Checked, Edit, Focus, Key, Live, Node, Press, Ready, Role, Value as SaidValue,
};
use car_surface::wire::PopupView;

// Keep a control's identity when rows move. Retire its key on removal.
#[derive(Default)]
pub(super) struct Tree {
    serial: u64,
    bindings: Vec<(Key, Value)>,
    lined: u64,
    lines: Vec<(Key, Value)>,
}
impl Tree {
    pub fn target(&self, k: Key) -> Option<Value> {
        self.bindings
            .iter()
            .find(|(id, _)| *id == k)
            .map(|(_, v)| v.clone())
    }
    pub fn build(
        &mut self,
        view: &PopupView,
        layout: &Layout,
        words: &Value,
        at: (i32, i32),
        focus: Option<&Value>,
    ) -> (Vec<Node<'static>>, Option<Key>) {
        let plan = &layout.plan;
        let title = view.title().and_then(|s| s.as_str()).unwrap_or_default();
        let mut nodes = vec![node(ROOT, Role::Dialog, title, plan.card, at)];
        nodes[0].said.help = view
            .state_text()
            .and_then(|s| s.as_str())
            .unwrap_or_default()
            .to_owned()
            .into();
        let mut binds = vec![];
        let mut selected = None;
        let mut control = |index: usize, name: &str, on: Option<bool>, busy: bool| {
            let target = &layout.keys[index];
            let id = self
                .bindings
                .iter()
                .find(|(_, v)| v == target)
                .map(|(k, _)| *k)
                .unwrap_or_else(|| {
                    self.serial += 1;
                    Key(1 + self.serial * 2)
                });
            binds.push((id, target.clone()));
            let mut n = node(
                id,
                if on.is_some() {
                    Role::Switch
                } else {
                    Role::Button
                },
                name,
                plan.targets[index].1,
                at,
            );
            n.said.checked = on.map(|v| if v { Checked::On } else { Checked::Off });
            n.said.help = text(
                words,
                match on {
                    None => "popup.a11y_press",
                    Some(true) => "popup.a11y_off",
                    Some(false) => "popup.a11y_on",
                },
            )
            .to_owned()
            .into();
            n.said.focus = Focus::Can;
            if busy {
                n.said.ready = Ready::No
            } else {
                n.said.press = Some(Press)
            }
            if focus == Some(target) {
                selected = Some(id)
            }
            n
        };
        let mut told: Vec<(Key, Value)> = vec![];
        let mut note = |role, s: &str, id: &Value, r| {
            // A line that is gone names nothing any more, as a control does.
            let line = Value::Array(vec![format!("{role:?}").into(), id.clone()]);
            let key = self
                .lines
                .iter()
                .find(|(_, v)| *v == line)
                .map(|(k, _)| *k)
                .unwrap_or_else(|| {
                    self.lined += 1;
                    Key(self.lined * 2)
                });
            told.push((key, line));
            let mut n = node(key, role, s, r, at);
            n.said.live = Live::Polite;
            n.said.quiet_value = true;
            n
        };
        let by_role =
            |role: &'static str| plan.items.iter().filter(move |i| text(i, "role") == role);
        for (a, b) in by_role("label").zip(by_role("value")) {
            let mut r = rect(a, "rect");
            let v = rect(b, "rect");
            r[0] = r[0].min(v[0]);
            r[2] = r[2].max(v[2]);
            r[3] = v[3];
            let mut n = note(Role::Text, text(a, "text"), get(a, "text"), r);
            n.said.value = SaidValue::Text(text(b, "text").to_owned().into(), Edit::ReadOnly);
            nodes.push(n)
        }
        for (i, t) in view.tasks().unwrap_or_default().iter().enumerate() {
            let name = text(t, "name");
            let mut row = note(Role::Row, name, &layout.rows[i].0, layout.rows[i].1);
            row.said.value = SaidValue::Text(text(t, "status").to_owned().into(), Edit::ReadOnly);
            row.said.help = text(t, "reason").to_owned().into();
            nodes.push(row);
            let label = [text(t, "check_label"), name]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(": ");
            nodes.push(control(
                i,
                &label,
                Some(flag(t, "checked")),
                flag(t, "busy"),
            ))
        }
        let word = |k: &str| match view.as_map().get(k) {
            Some(Value::Str(s)) => s.as_str().unwrap_or_default(),
            _ => "",
        };
        for k in [
            "more",
            if word("error").is_empty() {
                "empty"
            } else {
                "error"
            },
            "zero_note",
            "observe_note",
            "usage_note",
            "notice",
        ] {
            let s = word(k);
            if !s.is_empty()
                && let Some(i) = plan.items.iter().find(|i| text(i, "text") == s)
            {
                nodes.push(note(Role::Text, s, &k.into(), rect(i, "rect")))
            }
        }
        nodes.push(control(
            layout.rows.len(),
            word("toggle_text"),
            None,
            view.toggle_busy() == Some(true),
        ));
        nodes.push(control(
            layout.rows.len() + 1,
            word("dashboard_text"),
            None,
            false,
        ));
        self.lines = told;
        self.bindings = binds;
        (nodes, selected)
    }
}
