//! Text services follow the live dialog. Windows may reenter the owner while
//! tracking its edit menu, so keep only copied entries and the control id.
use super::*;
use crate::app::editing::{self as fields, Fields, finishes};
use car_ui::{
    controls::number::Number,
    edit::Editor,
    menu::field::{self, FieldMenu},
    tree::{NodeId, Tree},
};
use ui::Point;

pub(super) struct Editing {
    fields: fields::Editing,
    request: Option<(NodeId, Option<Point>)>,
    changed: std::cell::Cell<bool>,
}
impl Fields for Session {
    fn tree<T>(&self, f: impl FnOnce(&mut Tree, Option<NodeId>, f32) -> T) -> Option<T> {
        self.with_dialog(|d| f(&mut d.tree, d.focus, d.room.scale))
    }
    fn window<T>(&self, f: impl FnOnce(&Window) -> T) -> Option<T> {
        self.with_window(f)
    }
}
impl Editing {
    pub fn new(s: &Session) -> Self {
        Self {
            fields: fields::Editing::new(s.input_method().expect("new dialog")),
            request: None,
            changed: Default::default(),
        }
    }
    pub fn follow(&self, s: &Session) {
        self.fields.follow(s);
        self.changed.set(self.changed.get() | fields::receive(s));
    }
    /// A selection held past its field's edge goes on, the pointer standing still.
    pub fn pull(&self, s: &Session, now: Duration) {
        if let Some(id) = self.fields.pull.due(s, now) {
            s.with_dialog(|d| {
                d.tree.change::<Editor>(id, |e| {
                    e.tick_drag()
                        .unwrap_or(false)
                        .then_some(car_ui::tree::Change::Look)
                })
            });
        }
    }
    /// Whether the input method put something in a field since this was asked last: the page has not read it yet.
    pub fn take_changed(&self) -> bool {
        self.changed.take()
    }
    /// What is still being composed is the field's now, as when Windows' own edit loses the keyboard.
    pub fn complete(&self, s: &Session) {
        self.fields.complete();
        self.follow(s);
    }
    pub fn before(&mut self, s: &Session, event: &Event) -> bool {
        if finishes(event) {
            self.fields.complete()
        }
        self.follow(s);
        let Event::Menu(mouse) = event else {
            return false;
        };
        self.request = s
            .with_dialog(|d| {
                let id = match mouse {
                    Some(p) => d.tree.at(*p),
                    None => d.focus,
                }?;
                if d.tree.get::<Editor>(id).is_none() && d.tree.get::<Number>(id).is_none() {
                    return None;
                }
                d.focus(&s.clock(), id, By::Pointer);
                Some((id, *mouse))
            })
            .flatten();
        self.request.is_some()
    }
    pub fn menu(&mut self, s: &Session, surface: &Surface<'_>) {
        let Some((id, point)) = self.request.take() else {
            return;
        };
        let Some(owner) = s.with_window(|w| w.number()) else {
            return;
        };
        let Some(menu) = s
            .with_dialog(|d| FieldMenu::from_tree(&mut d.tree, id, point, d.room, owner))
            .flatten()
        else {
            return;
        };
        if let Some(action) = s
            .with_window(|w| {
                menu.track(
                    w,
                    surface.skin.theme(),
                    surface.locale,
                    s.clock().for_menu(),
                )
                .ok()
                .flatten()
            })
            .flatten()
        {
            s.with_dialog(|d| field::apply(&mut d.tree, id, action, owner));
        }
    }
}
