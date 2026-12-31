//! The menu of a page's text fields.
use super::*;

impl View<'_> {
    /// First pass asks the host to track outside the tree borrow. On return,
    /// commit through the same page logic as typing, including policy checks.
    pub fn edit_menu(&mut self, id: NodeId, event: &Event) -> car_ui::edit::Reply {
        use car_ui::{
            edit::{Action, Reply},
            menu::field::{self, FieldMenu},
        };
        let Event::Menu(mouse) = event else {
            return Reply::Pass;
        };
        if let Some((target, action)) = self.nodes.menu_choice.take() {
            if target == id {
                field::apply(self.tree, id, action, self.nodes.owner);
                if !matches!(action, Action::All | Action::Copy)
                    || self.tree.get::<car_ui::edit::Editor>(id).is_some()
                {
                    return Reply::Taken;
                }
            }
        } else if let Some(menu) =
            FieldMenu::from_tree(self.tree, id, *mouse, self.room, self.nodes.owner)
        {
            self.nodes.menu_request = Some((id, menu));
        }
        // A request or selection alone must not schedule a numeric write.
        Reply::Menu
    }
}
