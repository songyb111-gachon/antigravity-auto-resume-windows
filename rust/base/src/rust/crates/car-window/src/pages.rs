//! Each builder gets the empty host below the tab strip. It owns its subtree.
use crate::{data::Data, page::Page, plug::WindowPlug};
use car_ui::{
    controls::tab::{PAD, Stand, Tab},
    layout::Measuring,
    tree::Widget,
};

pub type Create = fn() -> Box<dyn Page>;
#[derive(Clone, Copy)]
pub struct PageSpec {
    pub name: &'static str,
    pub tab: &'static str,
    pub create: Create,
}

#[path = "diagnostics.rs"]
pub mod diagnostics;
#[path = "history.rs"]
pub mod history;
#[path = "overview.rs"]
pub mod overview;
#[path = "pending.rs"]
pub mod pending;
#[path = "settings/mod.rs"]
pub mod settings;
#[path = "statistics.rs"]
pub mod statistics;

pub const STANDARD: [PageSpec; 6] = [
    PageSpec {
        name: "overview",
        tab: "nav.overview",
        create: overview::create,
    },
    PageSpec {
        name: "pending",
        tab: "nav.pending",
        create: pending::create,
    },
    PageSpec {
        name: "history",
        tab: "nav.history",
        create: history::create,
    },
    PageSpec {
        name: "statistics",
        tab: "nav.statistics",
        create: statistics::create,
    },
    PageSpec {
        name: "diagnostics",
        tab: "nav.diagnostics",
        create: diagnostics::create,
    },
    PageSpec {
        name: "settings",
        tab: "nav.settings",
        create: settings::create,
    },
];

/// The tabs of the row: the standard pages', then the edition's once it has its words (`ready`), those not known yet to
/// show among them.
pub(crate) fn strip(data: &Data, locale: &str, plug: &dyn WindowPlug, ready: bool) -> Vec<Tab> {
    let edition = plug.pages().iter().chain(plug.held_tabs());
    STANDARD
        .iter()
        .chain(edition.filter(|_| ready))
        .map(|p| {
            let words = plug.tab_text(p.tab);
            Tab::new(
                words.unwrap_or_else(|| data.word(locale, p.tab)),
                Stand::Strip,
            )
        })
        .collect()
}

/// How wide the window is for `tabs` to stand in one row, each with the room it keeps beside its name, in pixels.
pub(crate) fn row(tabs: &[Tab], m: &Measuring<'_>) -> i32 {
    let px = |v: f32| (v * m.scale).round_ties_even() as i32;
    let one = |tab: &Tab| {
        let mut tab = tab.clone();
        tab.set_pad(px(PAD) as f32 / m.scale);
        m.up(tab.widths(m).ideal) + px(2.)
    };
    px(SIDES.0) + tabs.iter().map(one).sum::<i32>() + px(SIDES.1)
}
/// The width the tabs hold the window to, in pixels of `m`: none in the standard window, or before the edition's words.
pub fn needed(
    data: &Data,
    locale: &str,
    plug: &dyn WindowPlug,
    ready: bool,
    m: &Measuring<'_>,
) -> i32 {
    m.measure.set_scale(m.scale);
    let tabs = strip(data, locale, plug, ready);
    if tabs.len() > STANDARD.len() {
        row(&tabs, m)
    } else {
        0
    }
}
/// What is free before the first tab and after the last.
pub(crate) const SIDES: (f32, f32) = (14., 18.);

#[test]
fn order_is_the_released_page_order() {
    assert_eq!(STANDARD.map(|s| s.name), crate::reopen::PAGES);
}
