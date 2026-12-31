//! The retained tree of a window (WINDOW-DESIGN.md 3.4): what is in what, where each thing stands, and which parts of
//! the surface have to be drawn again.
//!
//! A change says what it is: [`Change::Look`] marks the thing's own rectangle, [`Change::Size`] asks for a layout if
//! the thing measures otherwise than it did, and after that only what moved or changed its size is marked. A page that scrolls moves what it holds and marks itself;
//! nothing is measured again. A new theme, design or day is a look of everything; a new language, text size or screen
//! scale is a size of everything. What asked the clock for another frame while it was drawn is marked for that frame
//! by the tree itself: a widget that moves has nothing to do for it.

use std::any::Any;

use car_platform::ui::access::{self, Key, Said};
use car_platform::ui::painter::Painter;
use car_platform::ui::text::Typesetter;
use car_platform::ui::{Colour, DrawError, Pixels, Point, Rect, to_dips, to_pixels};

use crate::clock::Clock;
use crate::layout::{Asked, Flow, Kind, Measuring, Pass, Placed, Style, Widths, track};
use crate::paint::Skin;
use crate::scroll::{Extents, Scroller};
use crate::theme::TextSize;

mod apart;
mod arrange;
mod arrive;
mod label;
mod move_child;
mod whose;
pub use label::Label;

/// A node of one tree. One that was taken out stays unknown for ever, whatever stands in its place, in this tree or in
/// the one built after it: no two nodes of the program ever have the same age.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId {
    index: u32,
    age: u32,
}

fn age() -> u32 {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl NodeId {
    /// The same for the whole life of the node, and never another's: what a screen reader knows it by.
    pub fn key(self) -> Key {
        Key(u64::from(self.age) << 32 | u64::from(self.index))
    }

    /// The node a key was made of; the tree says whether it is still there.
    pub fn of(key: Key) -> NodeId {
        NodeId {
            index: key.0 as u32,
            age: (key.0 >> 32) as u32,
        }
    }
}

/// What a change means for the surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is drawn otherwise, where it stands.
    Look,
    /// It may take another room.
    Size,
}

mod backdrop;
pub use backdrop::{Backdrop, Paint};

/// Something that is seen: a label, a card, a button. What holds others draws under them.
pub trait Widget: Any {
    /// A wrapped combo shares its highlight with the owner and its providers.
    fn menus(&self, _visit: &mut dyn FnMut(&crate::menu::Menu, Rect)) {}
    fn combo(&self) -> Option<crate::combo::Shared> {
        None
    }
    /// The words a screen reader says for it, as they were given.
    fn name(&self) -> &str {
        ""
    }

    /// What it is, does and holds, for a screen reader: words, unless it says otherwise.
    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Text, self.name())
    }

    /// What its words are drawn in, for the audit to hold against what they stand on; None for no words.
    fn ink(&self, _skin: &Skin) -> Option<Colour> {
        None
    }

    fn widths(&self, _with: &Measuring<'_>) -> Widths {
        Widths::default()
    }

    /// How tall it is `width` DIPs wide.
    fn height(&self, _with: &Measuring<'_>, _width: f32) -> f32 {
        0.0
    }

    /// What it is filled with, for what it holds to stand on; None for something seen through.
    fn ground(&self, _skin: &Skin) -> Option<Colour> {
        None
    }

    /// How far past its rectangle it draws, in DIPs: its shadow, its focus ring.
    fn overhang(&self) -> f32 {
        0.0
    }

    /// A card or a note: shown in a page already on the screen it fades in (`arrive`).
    fn arrives(&self) -> bool {
        false
    }

    /// On the screen it is a window of its own over this one: an open list, a menu, a dialog and its veil. In a picture it
    /// lies over the window's own edge too.
    fn apart(&self) -> bool {
        false
    }

    /// Paints a static lift into the nearest ground before any sibling faces.
    fn paint_lift(&self, _with: &Paint<'_, '_>, _rect: Rect) {}

    /// Draws it in `rect`.
    fn paint(&self, _with: &Paint<'_, '_>, _rect: Rect) {}
}

struct Node {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    style: Style,
    widget: Option<Box<dyn Widget>>,
    whose: Option<String>,
    hidden: bool,
    /// How many frames there were before it.
    born: usize,
    reveal: Option<arrive::Reveal>,
    placed: Placed,
    page: Option<Scroller>,
}

impl Node {
    fn clips_children(&self) -> bool {
        self.page
            .as_ref()
            .is_some_and(|page| page.extents().overflows())
    }
    fn new(parent: Option<NodeId>, style: Style, widget: Option<Box<dyn Widget>>) -> Node {
        Node {
            parent,
            children: Vec::new(),
            style,
            widget,
            whose: None,
            hidden: false,
            born: 0,
            reveal: None,
            placed: Placed::default(),
            page: style.is_page().then(Scroller::default),
        }
    }
}

struct Slot {
    age: u32,
    node: Option<Node>,
}

/// What a tree is laid out for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// Of the surface, in device pixels.
    pub width: i32,
    pub height: i32,
    pub scale: f32,
    pub flow: Flow,
}

/// One thing a walk comes by.
pub struct Seen<'a> {
    pub id: NodeId,
    pub rect: Rect,
    /// What of it the pages that hold it show.
    pub shown: Rect,
    pub widget: Option<&'a dyn Widget>,
    /// How many things hold it.
    pub depth: usize,
}

pub struct Tree {
    pub backdrop: Option<std::rc::Rc<dyn Backdrop>>,
    slots: Vec<Slot>,
    root: NodeId,
    room: Room,
    stale: bool,
    /// What may measure otherwise since the last layout, and what that one was told.
    resized: Vec<NodeId>,
    asked: Asked,
    laid: usize,
    frames: usize,
    /// What lies over the window is left out of what is painted now.
    bare: bool,
    dirty: Vec<Rect>,
    /// Why some of it could not be measured: the next [`Tree::paint`] says so.
    failed: Option<DrawError>,
}

impl Tree {
    /// A tree of one box, which is the whole surface.
    pub fn new(style: Style, widget: Option<Box<dyn Widget>>) -> Tree {
        let age = age();
        Tree {
            backdrop: None,
            slots: vec![Slot {
                age,
                node: Some(Node::new(None, style, widget)),
            }],
            root: NodeId { index: 0, age },
            room: Room {
                width: 0,
                height: 0,
                scale: 1.0,
                flow: Flow::default(),
            },
            stale: true,
            resized: Vec::new(),
            asked: Asked::default(),
            laid: 0,
            frames: 0,
            bare: false,
            dirty: Vec::new(),
            failed: None,
        }
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The surface's scale: device pixels to a DIP.
    pub fn scale(&self) -> f32 {
        self.room.scale
    }

    /// What holds a thing; None for the root and for what is gone.
    pub fn holder(&self, id: NodeId) -> Option<NodeId> {
        self.node(id)?.parent
    }

    fn node(&self, id: NodeId) -> Option<&Node> {
        let slot = self.slots.get(id.index as usize)?;
        slot.node.as_ref().filter(|_| slot.age == id.age)
    }

    fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        let slot = self.slots.get_mut(id.index as usize)?;
        slot.node.as_mut().filter(|_| slot.age == id.age)
    }

    /// Whether it is still in the tree.
    pub fn holds(&self, id: NodeId) -> bool {
        self.node(id).is_some()
    }

    /// Puts a thing in `parent`, after what is there. None when `parent` is gone.
    pub fn add(
        &mut self,
        parent: NodeId,
        style: Style,
        widget: Option<Box<dyn Widget>>,
    ) -> Option<NodeId> {
        self.node(parent)?;
        let mut node = Node::new(Some(parent), style, widget);
        node.born = self.frames;
        let free = self.slots.iter().position(|slot| slot.node.is_none());
        let index = free.unwrap_or(self.slots.len());
        if free.is_none() {
            self.slots.push(Slot { age: 0, node: None });
        }
        self.slots[index].age = age();
        let id = NodeId {
            index: u32::try_from(index).ok()?,
            age: self.slots[index].age,
        };
        self.slots[index].node = Some(node);
        self.node_mut(parent)?.children.push(id);
        self.stale = true;
        Some(id)
    }

    /// Takes a thing out, and all it holds. The root stays.
    pub fn remove(&mut self, id: NodeId) {
        let Some(parent) = self.node(id).and_then(|node| node.parent) else {
            return;
        };
        self.mark_all(id);
        if let Some(parent) = self.node_mut(parent) {
            parent.children.retain(|child| *child != id);
        }
        let mut going = vec![id];
        while let Some(next) = going.pop() {
            let slot = &mut self.slots[next.index as usize];
            if let Some(node) = slot.node.take() {
                going.extend(node.children);
            }
        }
        self.stale = true;
    }

    /// Shows a thing or not; one that is not shown takes no room.
    pub fn show(&mut self, id: NodeId, shown: bool) {
        if self.node(id).is_some_and(|node| node.hidden == shown) {
            self.mark_all(id);
            if let Some(node) = self.node_mut(id) {
                node.hidden = !shown;
            }
            self.shown(id);
            self.stale = true;
        }
    }

    pub fn set_style(&mut self, id: NodeId, style: Style) {
        if let Some(node) = self.node_mut(id)
            && node.style != style
        {
            if style.is_page() {
                node.page.get_or_insert_default();
            } else {
                node.page = None;
            }
            node.style = style;
            self.stale = true;
        }
    }

    /// The widget of a node, if it is a `T`.
    pub fn get<T: Widget>(&self, id: NodeId) -> Option<&T> {
        let widget: &dyn Any = self.node(id)?.widget.as_deref()?;
        widget.downcast_ref()
    }

    /// Changes the widget of a node, if it is a `T`; `with` says what that means for the surface, None for nothing.
    pub fn change<T: Widget>(&mut self, id: NodeId, with: impl FnOnce(&mut T) -> Option<Change>) {
        let Some(widget) = self
            .node_mut(id)
            .and_then(|node| node.widget.as_deref_mut())
        else {
            return;
        };
        let before = widget.overhang();
        let any: &mut dyn Any = widget;
        let Some(change) = any.downcast_mut().and_then(with) else {
            return;
        };
        // What it drew past its rectangle until now has to go, however far it reaches from now on.
        if widget.overhang() < before {
            self.dirty.push(self.rect(id).grown(before));
        } else {
            self.mark(id);
        }
        if change == Change::Size && !self.resized.contains(&id) {
            self.resized.push(id);
        }
    }

    /// Everything changed: the theme, or the language and with it every size.
    pub fn change_all(&mut self, change: Change) {
        self.dirty = vec![self.whole()];
        self.stale |= change == Change::Size;
    }

    /// Current layout settings, including a page's scrollable margins.
    pub fn style(&self, id: NodeId) -> &Style {
        const NONE: &Style = &Style {
            kind: Kind::Leaf,
            pad: crate::layout::Edges::all(0.0),
            grow: 0,
            least: (0.0, 0.0),
            widest: f32::INFINITY,
            place: None,
        };
        self.node(id).map_or(NONE, |node| &node.style)
    }

    pub fn widget(&self, id: NodeId) -> Option<&dyn Widget> {
        self.node(id)?.widget.as_deref()
    }

    pub(crate) fn shown_children(&self, id: NodeId) -> Vec<NodeId> {
        self.node(id).map_or_else(Vec::new, |node| {
            let shown = |child: &NodeId| self.node(*child).is_some_and(|node| !node.hidden);
            node.children.iter().copied().filter(shown).collect()
        })
    }

    /// Where a page would stand with `extents`: where it was, as far as there is page there.
    pub(crate) fn page_offset(&self, id: NodeId, extents: Extents, scale: f32) -> i32 {
        self.page(id).map_or(0, |page| {
            let mut page = page.clone();
            page.set_extents(extents, scale);
            page.target()
        })
    }

    fn dips(&self, at: Pixels) -> Rect {
        let dips = |length| to_dips(length, self.room.scale);
        Rect::new(dips(at.x), dips(at.y), dips(at.w), dips(at.h))
    }

    fn whole(&self) -> Rect {
        self.dips(Pixels::new(0, 0, self.room.width, self.room.height))
    }

    /// Where a thing stands, in DIPs that are whole device pixels.
    pub fn rect(&self, id: NodeId) -> Rect {
        self.node(id)
            .map_or_else(Rect::default, |node| self.dips(node.placed.at))
    }

    /// Where a thing stands, in device pixels.
    pub fn pixels(&self, id: NodeId) -> Pixels {
        self.node(id)
            .map_or_else(Pixels::default, |node| node.placed.at)
    }

    /// A thing's rectangle has to be drawn again, and what it draws past it.
    pub fn mark(&mut self, id: NodeId) {
        if let Some(node) = self.node(id) {
            let over = node.widget.as_ref().map_or(0.0, |widget| widget.overhang());
            let rect = self.dips(node.placed.at).grown(over);
            self.dirty.push(rect);
        }
    }

    /// A thing and all it holds: a shadow of what is inside can reach past it.
    fn mark_all(&mut self, id: NodeId) {
        let mut waiting = vec![id];
        while let Some(next) = waiting.pop() {
            self.mark(next);
            waiting.extend(self.shown_children(next));
        }
    }

    /// A part of the surface has to be drawn again, whatever stands there: what a covering window left.
    pub fn mark_area(&mut self, area: Rect) {
        self.dirty.push(area);
    }

    pub fn page(&self, id: NodeId) -> Option<&Scroller> {
        self.node(id)?.page.as_ref()
    }

    /// Moves a page: `with` turns its wheel, drags its pill, sends it somewhere.
    pub fn scroll<R>(&mut self, id: NodeId, with: impl FnOnce(&mut Scroller) -> R) -> Option<R> {
        let answer = with(self.node_mut(id)?.page.as_mut()?);
        self.mark(id);
        Some(answer)
    }

    /// Puts what every page holds where the page is by now. Called before a frame is drawn.
    pub fn settle(&mut self, clock: &Clock) {
        if let Some(backdrop) = self.backdrop.clone() {
            backdrop.prepare(self, clock);
        }
        // A page before what it holds, for one in it moves with it; none that is hidden, for nobody sees it move.
        let mut waiting = vec![self.root];
        while let Some(id) = waiting.pop() {
            let children = self.shown_children(id);
            waiting.extend(&children);
            self.reveal(id, clock);
            let Some(node) = self.node(id) else { continue };
            let Some(page) = node.page.as_ref().filter(|_| node.placed.page.is_some()) else {
                continue;
            };
            let top = node.placed.at.y + to_pixels(node.style.pad.top, self.room.scale);
            let wanted = top - page.offset(clock);
            let Some(first) = children.first() else {
                continue;
            };
            let by = wanted - self.pixels(*first).y;
            if by != 0 {
                let mut moving = children;
                while let Some(next) = moving.pop() {
                    if let Some(node) = self.node_mut(next) {
                        node.placed.at.y += by;
                        moving.extend(&node.children);
                    }
                }
                self.mark(id);
            }
        }
    }

    /// The part of a page of `at` the bar runs in.
    pub fn track(&self, id: NodeId) -> Option<Rect> {
        let node = self.node(id)?;
        let page = node.page.as_ref()?;
        page.extents()
            .overflows()
            .then(|| self.dips(track(node.placed.at, self.room.scale, self.room.flow)))
    }

    /// Has an input, read or animation invalidated any part of the surface?
    pub fn dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    /// What has to be drawn again since this was last called.
    pub fn take_dirty(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.dirty)
    }

    /// Comes by everything shown, each before what it holds, in the order it is read.
    pub fn walk<'a>(&'a self, mut visit: impl FnMut(Seen<'a>)) {
        let mut waiting = vec![(self.root, self.whole(), 0)];
        while let Some((id, clip, depth)) = waiting.pop() {
            let Some(node) = self.node(id) else { continue };
            let rect = self.rect(id);
            visit(Seen {
                id,
                rect,
                shown: rect.meet(&clip),
                widget: node.widget.as_deref(),
                depth,
            });
            let clip = if node.page.is_some() {
                rect.meet(&clip)
            } else {
                clip
            };
            for child in self.shown_children(id).into_iter().rev() {
                waiting.push((child, clip, depth + 1));
            }
        }
    }

    /// The innermost thing at `at`.
    pub fn at(&self, at: Point) -> Option<NodeId> {
        let mut found = None;
        self.walk(|seen| {
            if seen.shown.contains(at) {
                found = Some(seen.id);
            }
        });
        found
    }

    /// Draws everything that touches `area`, which the painter is clipped to. The clock's pace after it says when the
    /// next frame is wanted, and [`Tree::take_dirty`] then what of it.
    pub fn paint(&mut self, with: &Paint<'_, '_>, area: Rect) {
        if let Some(error) = self.failed.take() {
            with.painter.fail(error);
        }
        self.frames += 1;
        with.setter.set_scale(with.painter.scale());
        if let Some(backdrop) = self.backdrop.clone() {
            backdrop.paint(self, with, area);
        }
        let mut found = Found::default();
        self.paint_node(self.root, with, area, &mut found);
        let Found { pages, mut moving } = found;
        // Scrollers glide their edges as they are drawn, so they are drawn when the walk has let the tree go. A bar
        // stands in its page's gutter, where nothing the page holds is.
        for (id, clip, ground) in pages {
            let Some(place) = self.track(id).map(|track| with.painter.pixels(track)) else {
                continue;
            };
            if let Some(page) = self.node_mut(id).and_then(|node| node.page.as_mut()) {
                let (_, moves) = with.clock.asks(|| {
                    with.painter.clipped(clip, |painter| {
                        page.paint(painter, with.skin, with.clock, place, ground);
                    });
                });
                if moves {
                    moving.push(id);
                }
            }
        }
        for id in moving {
            self.mark(id);
        }
    }

    // Ground.Stamps traverses transparent containers. A filled widget or
    // scrolling viewport starts its own ground when its face is drawn.
    fn lifts(&self, children: &[NodeId], with: &Paint<'_, '_>, area: Rect) {
        for &id in children {
            let Some(node) = self.node(id) else { continue };
            if let Some(widget) = &node.widget {
                let rect = self.rect(id);
                if widget.overhang() > 0. && !rect.grown(widget.overhang()).meet(&area).is_empty() {
                    widget.paint_lift(with, rect);
                }
                if widget.ground(with.skin).is_some() {
                    continue;
                }
            }
            if !node.clips_children() && !node.children.is_empty() {
                self.lifts(&self.shown_children(id), with, area);
            }
        }
    }

    fn paint_node(&self, id: NodeId, with: &Paint<'_, '_>, area: Rect, found: &mut Found) {
        let (opacity, moves) = with.clock.asks(|| self.opacity(id, with.clock));
        if !moves {
            return self.paint_whole(id, with, area, found);
        }
        found.moving.push(id);
        with.painter.faded(opacity, |painter| {
            self.paint_whole(id, &Paint { painter, ..*with }, area, found)
        });
    }

    fn paint_whole(&self, id: NodeId, with: &Paint<'_, '_>, area: Rect, found: &mut Found) {
        let Some(node) = self.node(id) else { return };
        if self.bare && node.widget.as_ref().is_some_and(|w| w.apart()) {
            return;
        }
        let rect = self.rect(id);
        if let Some(widget) = &node.widget
            && !rect.grown(widget.overhang()).meet(&area).is_empty()
            && with.clock.asks(|| widget.paint(with, rect)).1
        {
            found.moving.push(id);
        }
        let ground = node.widget.as_ref().and_then(|each| each.ground(with.skin));
        let with = &Paint {
            ground: ground.unwrap_or(with.ground),
            ..*with
        };
        let children = self.shown_children(id);
        // Ground.SeeThrough lets the card lift reach the canvas through a page
        // that fits. A scrolling viewport still clips both content and shadow.
        if !node.clips_children() {
            if id == self.root || ground.is_some() {
                self.lifts(&children, with, area);
            }
            for child in children {
                self.paint_node(child, with, area, found);
            }
            return;
        }
        let shown = rect.meet(&area);
        if shown.is_empty() {
            return;
        }
        found.pages.push((id, shown, with.ground));
        with.painter.clipped(shown, |painter| {
            self.lifts(&children, with, shown);
            if node.style.pad.top > 0. {
                with.skin.fade_top(
                    painter,
                    Rect {
                        h: node.style.pad.top,
                        ..rect
                    },
                    with.ground,
                );
            }
            for child in children {
                self.paint_node(child, with, shown, found);
            }
        });
    }
}

/// What a walk that draws leaves to be done after it.
#[derive(Default)]
struct Found {
    /// The pages whose bars are still to be drawn: what of each shows, and what it stands on.
    pages: Vec<(NodeId, Rect, Colour)>,
    /// What asked for another frame.
    moving: Vec<NodeId>,
}

#[cfg(test)]
mod viewport;
