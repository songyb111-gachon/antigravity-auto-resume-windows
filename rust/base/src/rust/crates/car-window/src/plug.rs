//! The edition's partial methods. No second edition is linked by the standard program.
use crate::{hero::Hero, pages::PageSpec, reopen::Request};
use car_surface::wire::{Dashboard, PendingRow};
use car_ui::tree::Tree;

pub enum ListKind {
    Pending,
    History,
}
pub trait ListExt {
    fn parts(&self) -> Option<PageSpec> {
        None
    }
    fn join(&self, _rows: &mut Vec<PendingRow>) {}
    fn cells(&self, _row: &PendingRow, _cells: &mut Vec<String>) {}
    fn open(&self, _row: &PendingRow) -> bool {
        false
    }
    fn clear(&self) -> bool {
        false
    }
}
pub trait WindowPlug {
    /// State owned by this window, shared by the edition's page factories only.
    fn page_state(&self) -> Option<std::rc::Rc<dyn std::any::Any>> {
        None
    }
    /// Tabs not yet visible whose translated widths still count in HoldTabs.
    fn held_tabs(&self) -> &[PageSpec] {
        &[]
    }
    /// A fresh successful capability listing can settle a held tab, even
    /// while the Overview extension is the only reader.
    fn adopt_listing(&self, _result: &car_machine::json::Map) {}
    fn pages(&self) -> &[PageSpec] {
        &[]
    }
    /// A validated, one-shot selection for a page created by a plain function pointer.
    fn take_target(&self, _page: &str) -> Option<String> {
        None
    }
    /// A tab whose words arrive in a separate edition catalog.
    fn adopt_catalog(&self, _locale: &str, _words: &car_machine::json::Map) {}
    fn catalog(&self) -> Option<car_machine::json::Map> {
        None
    }
    /// The window opens in this installation; never a picture's.
    fn opens(&self, _root: &std::path::Path) {}
    /// The catalog as it was answered last time, for the first frame; it is kept for what it was answered for alone.
    fn kept_catalog(&self, _locale: &str) -> Option<car_machine::json::Map> {
        None
    }
    fn keep_catalog(&self, _locale: &str, _words: &car_machine::json::Map) {}
    fn forget_catalog(&self) {}
    fn diagnostics_cards(&self) -> Option<PageSpec> {
        None
    }
    /// Drain a read requested by a list during View::update.
    fn take_read(&self) -> Option<crate::bridge::Call> {
        None
    }
    /// Place a split page flush with the tab strip and trailing edge.
    fn split_page(&self, _page: &str) -> bool {
        false
    }
    fn tab_text(&self, _key: &str) -> Option<String> {
        None
    }
    /// Per-window signals shared between independently mounted page instances.
    fn shared_flag(&self, _key: &str) -> Option<std::rc::Rc<std::cell::Cell<bool>>> {
        None
    }
    /// Keep the current window while an edition operation is outstanding.
    fn hold_reopen(&self) -> bool {
        false
    }
    fn built(&self, _tree: &mut Tree) {}
    fn snapshot(&self, _data: Option<&Dashboard>) {}
    fn usage_asked(&self) {}
    fn overview_cards(&self) -> Option<PageSpec> {
        None
    }
    /// Supply the edition label even before the first status names it.
    fn hero(&self, _hero: &mut Hero) {}
    fn usage_note(&self, _note: &mut String) {}
    fn list_ext(&self, _list: ListKind) -> Option<&dyn ListExt> {
        None
    }
    fn timeline_line(&self, _row: &PendingRow, _text: &mut String) {}
    fn argument(&self, _arg: &str, _request: &mut Request) -> bool {
        false
    }
    fn reopen_arguments(&self, _request: &Request) -> Vec<String> {
        vec![]
    }
    /// Transient view state for a live replacement only, never installer arguments.
    fn replacement_state(&self) -> Option<String> {
        None
    }
    fn restore_view(&self, _state: &str) {}
    fn render_state(&self, _name: &str) -> bool {
        false
    }
}
pub struct NoPlug;
impl WindowPlug for NoPlug {}
