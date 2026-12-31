//! What a screen reader is told of a [`Tree`]: read from the same walk that draws it, so that what is said is what is
//! shown, in the order it is read (WINDOW-DESIGN.md 3.8, step W0e). The providers behind it are car-platform's
//! ([`car_platform::ui::access`]).
//!
//! A widget says what it is with [`Widget::said`]; a box without one, or one that says nothing, is not there for a
//! reader, and what it holds is held by the next thing that is. A page always is there: it can be scrolled.
//!
//! A window keeps an [`Access`] beside its tree. WM_GETOBJECT goes to [`Access::get_object`], a changed tree to
//! [`Access::update`] and the window's wake message to [`Access::take_requests`], each of which it hands to
//! [`perform`]: that scrolls, and gives back everything else for the window's own router, which does what the pointer
//! or a key would have done. There is no second way to press a button.
//!
//! [`Widget::said`]: crate::tree::Widget::said

pub use car_platform::ui::access::document::{Content, Document, Part};
pub use car_platform::ui::access::{
    Access, Act, Checked, Chosen, Edit, Focus, Key, Live, Living, Node, Opened, Press, Ready,
    Request, Role, Said, Scroll, Step, Value,
};
use car_platform::ui::{Pixels, Rect, to_pixels};

use crate::clock::Clock;
use crate::scroll::Wheel;
use crate::tree::{NodeId, Tree};

pub mod kept;

/// One notch of a wheel, as Windows counts it.
const NOTCH: i32 = 120;

/// Everything `tree` says, the window first, and which of it has the keyboard. `title` is the window's own name, said
/// where the widget of the tree's root says nothing.
pub fn read<'a>(
    tree: &'a Tree,
    clock: &Clock,
    title: &'a str,
    focus: Option<NodeId>,
) -> (Vec<Node<'a>>, Option<Key>) {
    let mut nodes = Vec::new();
    // Who holds what comes next: how deep each stands, from the window on.
    let mut holders: Vec<(usize, Key)> = Vec::new();
    tree.walk(|seen| {
        let page = tree.page(seen.id);
        let said = seen.widget.map(|widget| widget.said());
        let mut said = match said.filter(|said| !said.is_silent()) {
            Some(said) => said,
            None if seen.depth == 0 => Said::new(Role::Window, title),
            None if page.is_some() => Said::new(Role::Page, ""),
            None => return,
        };
        // Of what is written in it, no more shows than of the field itself.
        if let Some(text) = &mut said.text {
            let clip = text.clip.meet(&seen.shown);
            if clip != text.clip {
                std::rc::Rc::make_mut(text).clip = clip
            }
        }
        while holders
            .last()
            .is_some_and(|(depth, _)| *depth >= seen.depth)
        {
            holders.pop();
        }
        let key = seen.id.key();
        nodes.push(Node {
            key,
            parent: holders.last().map(|(_, key)| *key),
            said,
            at: tree.pixels(seen.id),
            shown: whole_pixels(seen.shown, tree.scale()),
            scroll: page.map(|page| {
                let extents = page.extents();
                let share = |part: i32, of: i32| f64::from(part) / f64::from(of.max(1));
                Scroll {
                    at: share(page.offset(clock), extents.range()),
                    view: if extents.overflows() {
                        share(extents.viewport, extents.extent)
                    } else {
                        1.0
                    },
                }
            }),
        });
        holders.push((seen.depth, key));
    });
    (nodes, focus.map(NodeId::key))
}

fn whole_pixels(rect: Rect, scale: f32) -> Pixels {
    if rect.is_empty() {
        return Pixels::default();
    }
    let pixels = |length| to_pixels(length, scale);
    Pixels::new(
        pixels(rect.x),
        pixels(rect.y),
        pixels(rect.w),
        pixels(rect.h),
    )
}

/// Does of `request` what is the tree's: scrolling. The rest is given back for the window's router, with the node it is
/// meant for; None also where that node is gone by now.
pub fn perform(tree: &mut Tree, clock: &Clock, request: Request) -> Option<(NodeId, Act)> {
    let id = NodeId::of(request.key);
    if !tree.holds(id) {
        return None;
    }
    match request.act {
        Act::Show => show(tree, clock, id),
        Act::ScrollTo(share) => {
            tree.scroll(id, |page| {
                let to = share.clamp(0.0, 1.0) * f64::from(page.extents().range());
                page.go(clock, to.round() as i32);
            });
        }
        Act::ScrollBy(step) => {
            tree.scroll(id, |page| match step {
                Step::PageBack => page.page(clock, true, false),
                Step::PageOn => page.page(clock, false, false),
                Step::LineBack => {
                    page.wheel(clock, NOTCH, Wheel::Lines(1));
                }
                Step::LineOn => {
                    page.wheel(clock, -NOTCH, Wheel::Lines(1));
                }
            });
        }
        act => return Some((id, act)),
    }
    None
}

/// Scrolls every page that holds a thing until it shows: where the keyboard goes, and where a reader asks to look.
pub fn show(tree: &mut Tree, clock: &Clock, id: NodeId) {
    let at = tree.pixels(id);
    // The page's own first thing says where the page began when it was last settled.
    let mut below = id;
    while let Some(holder) = tree.holder(below) {
        if tree.page(holder).is_some() {
            let start = tree
                .shown_children(holder)
                .first()
                .map_or(at.y, |first| tree.pixels(*first).y);
            let top = at.y - start;
            tree.scroll(holder, |page| page.reveal(clock, top, top + at.h));
        }
        below = holder;
    }
}

#[cfg(test)]
mod tests;
