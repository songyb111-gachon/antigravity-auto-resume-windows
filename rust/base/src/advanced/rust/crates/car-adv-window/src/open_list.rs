//! A drop-down that is open stays open while its page is built again, and answers a screen reader as it does the mouse.
use crate::{dropdown, options::Fields, page::Features};
use car_ui::{
    access::Act,
    combo::{Event as Changed, Shared},
    tree::{Change, NodeId as Id},
};
use car_window::page::{Effect, Key, View};

/// The one that is open, by the name of its field, and whether it still has to be placed at the field made last.
#[derive(Default)]
pub struct Open {
    list: Option<(Key, Shared)>,
    place: bool,
}
pub fn is(v: &View<'_>, slot: Key) -> bool {
    v.nodes
        .id(slot)
        .is_some_and(|id| v.tree.get::<dropdown::Field>(id).is_some())
}
impl Features {
    pub fn pick_access(
        &mut self,
        slot: Key,
        act: Act,
        item: Option<usize>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) {
        if !v.data.busy.waiting()
            && let Some((i, value)) = self.fields.list_access(slot, act, item, v)
        {
            self.picked_from(slot, i, &value, out)
        }
    }
}
impl Fields {
    /// Whenever a field was told something.
    pub fn note_list(&mut self, v: &View<'_>, slot: Key, id: Id) {
        let open = v
            .tree
            .get::<dropdown::Field>(id)
            .map(|f| f.combo.clone())
            .filter(|c| c.borrow().is_open());
        self.open = Open {
            list: open.map(|c| (slot, c)),
            place: false,
        };
    }
    pub fn close_list(&mut self) {
        self.open = Open::default();
        self.layer.clear()
    }
    /// After the page was built again. The same choices are the same list, scrolled and marked as it was; others are opened
    /// at the choice that was marked.
    pub fn reopen(&mut self, v: &mut View<'_>) {
        let Some((slot, was)) = self.open.list.take() else {
            return;
        };
        if !was.borrow().is_open() {
            return;
        }
        let Some(id) = v.nodes.id(slot) else { return };
        let Some(now) = v.tree.get::<dropdown::Field>(id).map(|f| f.combo.clone()) else {
            return;
        };
        let same = {
            let (was, now) = (was.borrow(), now.borrow());
            was.items() == now.items() && was.selected() == now.selected()
        };
        let list = if same {
            was.borrow_mut().owner = None;
            v.tree.change::<dropdown::Field>(id, |f| {
                f.combo = was.clone();
                Some(Change::Look)
            });
            was
        } else {
            let marked = was.borrow().items().get(was.borrow().highlight()).cloned();
            {
                let mut now = now.borrow_mut();
                if now.expand(v.clock, true).is_none() {
                    return;
                }
                let at = now.items().iter().position(|i| Some(i) == marked.as_ref());
                if at.is_some() {
                    now.perform(v.clock, Act::Choose, at);
                }
            }
            now
        };
        self.open = Open {
            list: Some((slot, list)),
            place: true,
        };
    }
    /// The list stands at its field, which has its place only once the page is laid out.
    pub fn place_list(&mut self, v: &mut View<'_>) {
        if self.open.place
            && let Some(id) = self
                .open
                .list
                .as_ref()
                .and_then(|(slot, _)| v.nodes.id(slot))
            && v.tree.rect(id).h > 0.
        {
            self.open.place = false;
            self.layer.show(v.tree, id, v.room)
        }
    }
    /// Expand, Collapse and the choices, as UI Automation asks for them. What was chosen, if anything was.
    pub fn list_access(
        &mut self,
        slot: Key,
        act: Act,
        item: Option<usize>,
        v: &mut View<'_>,
    ) -> Option<(usize, String)> {
        let id = v.nodes.id(slot)?;
        let combo = v
            .tree
            .get::<dropdown::Field>(id)
            .filter(|f| f.ready())?
            .combo
            .clone();
        // Pressing the field itself opens it, as a click does.
        let act = match act {
            Act::Press | Act::Choose if item.is_none() => Act::Open,
            act => act,
        };
        let result = combo.borrow_mut().perform(v.clock, act, item);
        if result == Some(Changed::Opened) {
            self.layer.show(v.tree, id, v.room)
        }
        v.tree.change_all(Change::Look);
        self.note_list(v, slot, id);
        let (Changed::Picked(i) | Changed::Changed(i)) = result? else {
            return None;
        };
        let value = v.tree.get::<dropdown::Field>(id)?.value_at(i)?.to_owned();
        Some((i, value))
    }
}
