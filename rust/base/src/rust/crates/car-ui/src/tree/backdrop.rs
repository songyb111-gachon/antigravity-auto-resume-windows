use super::*;

/// All a widget draws with.
#[derive(Clone, Copy)]
pub struct Paint<'a, 'p> {
    pub painter: &'a Painter<'p>,
    pub skin: &'a Skin,
    pub setter: &'a Typesetter,
    pub clock: &'a Clock,
    pub flow: Flow,
    pub text: TextSize,
    /// What the thing stands on: the [`Widget::ground`] of the nearest thing that holds it and has one.
    pub ground: Colour,
}

/// Optional work on the ground behind the widgets of one window.
/// Prepare marks the parts which need a frame, without touching layout.
pub trait Backdrop {
    fn stale(&self, tree: &Tree) -> bool;
    fn prepare(&self, tree: &mut Tree, clock: &Clock);
    fn paint(&self, tree: &mut Tree, with: &Paint<'_, '_>, area: Rect);
}
