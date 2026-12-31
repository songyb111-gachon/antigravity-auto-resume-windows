use super::*;
use car_platform::ui::{
    popup::{Entry, native_menu},
    window::Window,
};
fn entries(items: &[Item], actions: &mut Vec<Action>) -> Vec<Entry> {
    items
        .iter()
        .map(|item| {
            let mut title = item.source.clone();
            if !item.shortcut.is_empty() {
                title.push('\t');
                title.push_str(&item.shortcut)
            }
            let command = if let Some(action) = item.action.filter(|_| item.usable()) {
                actions.push(action);
                actions.len()
            } else {
                0
            };
            Entry {
                title,
                command,
                enabled: item.usable(),
                checked: item.marked,
                rule: item.is_rule(),
                children: entries(&item.children, actions),
            }
        })
        .collect()
}
#[test]
fn separators_and_disabled_edit_commands_cannot_be_selected() {
    let mut cut = Item::new("Cut", Some(Action::Edit(edit::Action::Cut)));
    cut.shortcut = "Ctrl+X".into();
    cut.enabled = false;
    let all = Action::Edit(edit::Action::All);
    let mut actions = vec![];
    let menu = entries(
        &[cut, Item::rule(), Item::new("All", Some(all))],
        &mut actions,
    );
    assert_eq!(menu[0].title, "Cut\tCtrl+X");
    assert!(menu[1].rule);
    assert_eq!(menu[0].command, 0);
    assert_eq!(actions, [all]);
    assert_eq!(menu[2].command, 1);
}
impl Menu {
    /// High contrast SoftMenu (SoftMenu.cs:220-262). Use instead of a Layer.
    pub fn native(&self, owner: &Window, at: (i32, i32), flow: Flow) -> Option<Action> {
        let mut actions = Vec::new();
        let entries = entries(&self.items, &mut actions);
        let id = native_menu(owner, &entries, at, flow == Flow::RightToLeft)?;
        actions.get(id.checked_sub(1)?).copied()
    }
}
