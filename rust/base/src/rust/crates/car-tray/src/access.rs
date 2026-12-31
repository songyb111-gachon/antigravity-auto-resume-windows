//! MenuPlan.AccessibleItems on the platform's UI Automation tree.
//! A key names a drawn row, including the rules, never a command id.
use crate::{plan::*, wire::text, words::flag};
use car_platform::ui::access::*;
/// Where a picture that fills its window begins in it: a node's place is in the client area, and Windows adds where that
/// stands on the screen.
pub(crate) const WHOLE: (i32, i32) = (0, 0);
pub const ROOT: Key = Key(1);
fn key(index: usize) -> Key {
    Key(index as u64 + 2)
}
pub fn index(k: Key) -> Option<usize> {
    k.0.checked_sub(2).and_then(|n| n.try_into().ok())
}
pub(crate) fn node(k: Key, role: Role, name: &str, r: BoxPx, origin: (i32, i32)) -> Node<'static> {
    let mut at = pixels(r);
    at.x += origin.0;
    at.y += origin.1;
    let mut said = Said::new(role, "");
    said.name = name.to_owned().into();
    Node {
        key: k,
        parent: (k != ROOT).then_some(ROOT),
        said,
        at,
        shown: at,
        scroll: None,
    }
}
pub fn tip(plan: &Plan, name: &str, at: (i32, i32)) -> Node<'static> {
    node(ROOT, Role::Tip, name, plan.card, at)
}
pub fn menu(
    plan: &Plan,
    title: &str,
    press: &str,
    origin: (i32, i32),
    selected: Option<usize>,
    open: Option<usize>,
) -> (Vec<Node<'static>>, Option<Key>) {
    let mut nodes = vec![node(ROOT, Role::Menu, title, plan.card, origin)];
    let mut focus = None;
    for (i, row) in plan.items.iter().enumerate() {
        let r = rect(row, "rect");
        if text(row, "kind") == "rule" {
            nodes.push(node(key(i), Role::Separator, "", r, origin));
            continue;
        }
        let mut n = node(key(i), Role::MenuItem, text(row, "text"), r, origin);
        if flag(row, "checked") {
            n.said.checked = Some(Checked::On)
        }
        if flag(row, "submenu") {
            n.said.opened = Some(if open == Some(i) {
                Opened::Open
            } else {
                Opened::Closed
            })
        }
        if flag(row, "enabled") {
            n.said.focus = Focus::Can;
            n.said.press = Some(Press);
            n.said.help = press.to_owned().into();
            if selected == Some(i) {
                focus = Some(n.key)
            }
        } else {
            n.said.ready = Ready::No
        }
        nodes.push(n)
    }
    (nodes, focus)
}
