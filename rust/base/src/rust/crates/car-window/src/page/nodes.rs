//! Page-local control identity, tab stops and tooltips.
use super::*;
#[derive(Default)]
pub struct Nodes {
    pub owner: isize,
    pub(crate) menu_request: Option<(NodeId, car_ui::menu::field::FieldMenu)>,
    pub(crate) menu_choice: Option<(NodeId, car_ui::edit::Action)>,
    pub origin: Option<(i32, i32)>,
    pub named: Vec<(Key, NodeId)>,
    pub buttons: Vec<NodeId>,
    pub stops: Vec<NodeId>,
    pub focused: Option<NodeId>,
    pub tips: HashMap<NodeId, Tip>,
    pub scroll: Option<NodeId>,
    pub extension: Option<NodeId>,
    pub status_slot: Option<NodeId>,
    pub hover: Option<(NodeId, car_platform::ui::Point)>,
}
impl Nodes {
    pub(crate) fn tip(&mut self, id: NodeId, text: String, auto_pop: Duration, clock: &Clock) {
        if let Some(tip) = self.tips.get_mut(&id) {
            return tip.reword(text);
        }
        let mut tip = Tip::new(text, auto_pop);
        if self.hover.is_some_and(|(n, _)| n == id) {
            tip.enter(clock, car_ui::tip::DELAY)
        }
        self.tips.insert(id, tip);
    }
    pub fn key(&self, id: NodeId) -> Option<Key> {
        self.named.iter().find(|(_, node)| *node == id).map(|p| p.0)
    }
    /// Repeated controls share one role. Resolve that role to the actual
    /// event target without allocating a permanent key for each schema item.
    pub(crate) fn aim(&mut self, id: NodeId) -> Option<Key> {
        let pos = self.named.iter().position(|&(_, n)| n == id)?;
        let key = self.named[pos].0;
        if let Some(first) = self.named[..pos].iter().position(|&(k, _)| k == key) {
            self.named.swap(first, pos);
        }
        Some(key)
    }
    pub fn id(&self, key: &str) -> Option<NodeId> {
        self.named
            .iter()
            .find(|(name, _)| *name == key)
            .map(|p| p.1)
    }
    pub fn name(&mut self, key: Key, id: NodeId) {
        self.named.retain(|(k, n)| *k != key && *n != id);
        self.named.push((key, id))
    }
}
impl Nodes {
    pub fn point(&mut self, e: &Event, tree: &Tree, c: &Clock) {
        use car_platform::ui::window::Pointer;
        let next = match e {
            Event::Pointer(Pointer::Moved(at)) => tree
                .at(*at)
                .filter(|id| self.tips.contains_key(id))
                .map(|id| (id, *at)),
            Event::Pointer(Pointer::Left | Pointer::Down { .. } | Pointer::Wheel { .. })
            | Event::Focus(false) => None,
            _ => return,
        };
        if next.map(|x| x.0) != self.hover.map(|x| x.0) {
            self.leave(c);
            if let Some((id, _)) = next {
                self.tips.get_mut(&id).unwrap().enter(c, car_ui::tip::DELAY)
            }
            self.hover = next;
        }
    }
    /// The pointer is over no tip's owner any more, or the window is hidden or held by a dialog.
    pub fn leave(&mut self, c: &Clock) {
        if let Some((id, _)) = self.hover.take()
            && let Some(tip) = self.tips.get_mut(&id)
        {
            tip.leave(c);
        }
    }
    pub fn deadline(&self, c: &Clock) -> Option<Duration> {
        self.tips
            .get(&self.hover?.0)?
            .deadline()
            .map(|d| d.saturating_sub(c.now()))
    }
    /// The tip under the pointer opens, or its time is up.
    pub fn tips_turn(&mut self, c: &Clock) {
        if let Some((id, _)) = self.hover
            && let Some(tip) = self.tips.get_mut(&id)
        {
            tip.tick(c);
        }
    }
}
