//! AdvancedSchedule.cs, FitKindButtons and SpreadKindButtons: under Pending's list the buttons of the chosen row's kind - a
//! recovery's four, a message's three, a rule's two - share one slot as wide as the widest of them, so Cancel all, Rescan
//! and Schedule... after it never move as another row is chosen.
use car_ui::{layout::Style, tree::NodeId};
use car_window::page::{Key, View};

pub const SLOT: Key = "pending.kind";
const RECOVERY: [Key; 4] = [
    "pending.retry",
    "pending.cancel_recovery",
    "pending.timeline",
    "pending.thread",
];
pub const MESSAGE: [Key; 3] = ["schedule.edit", "schedule.go", "schedule.cancel"];
const GAP: f32 = 6.;

/// `shown` of a message's buttons stand in the slot. They share its width, each as wide as it asks and the rest dealt out
/// evenly, so that the gap after the slot is the gap between any two. A recovery's own stand as they are.
pub fn spread(v: &mut View<'_>, slot: NodeId, shown: &[Key]) {
    let m = v.measure;
    let near = |dips: f32| (dips * m.scale).round_ties_even() as i32;
    let dips = |pixels: i32| pixels as f32 / m.scale;
    let gaps = |n: usize| near(GAP) * n.saturating_sub(1) as i32;
    // The words, and for the conversation's switch the longer of the two it says.
    let asks = |v: &View<'_>, key: Key, held: bool| {
        let Some(id) = v.nodes.id(key) else { return 0 };
        let words = v.tree.widget(id).map_or(0, |w| m.up(w.widths(&m).ideal));
        if held {
            words.max(near(v.tree.style(id).least.0))
        } else {
            words
        }
    };
    let across = |keys: &[Key], held| {
        keys.iter().map(|&key| asks(v, key, held)).sum::<i32>() + gaps(keys.len())
    };
    let widest = across(&RECOVERY, true).max(across(&MESSAGE, false));
    let mut widths: Vec<_> = shown.iter().map(|&key| asks(v, key, false)).collect();
    let rest = (widest - widths.iter().sum::<i32>() - gaps(shown.len())).max(0);
    let count = shown.len() as i32;
    for (i, width) in widths.iter_mut().enumerate() {
        *width += rest / count
            + if i + 1 == shown.len() {
                rest % count
            } else {
                0
            };
    }
    for (&key, width) in shown.iter().zip(widths) {
        let id = v.nodes.id(key).unwrap();
        v.tree
            .set_style(id, Style::default().least(dips(width), 0.));
    }
    let style = v.tree.style(slot).least(dips(widest), 0.);
    v.tree.set_style(slot, style);
}
