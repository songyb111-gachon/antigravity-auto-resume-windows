//! What a page asks the shell to run in the setup window, over this one (InstallUpdate, InstallPick).
use crate::bootstrap::Hearing;
use car_installer::{Edition, Flow, look};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Retain just one answer even if the user retries a held installation many times.
pub(crate) struct LastRun<T>(Mutex<Option<T>>);
impl<T> LastRun<T> {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new(None)))
    }

    pub(crate) fn take(&self) -> Option<T> {
        self.0.lock().ok()?.take()
    }

    pub(crate) fn complete(&self, result: T) {
        if let Ok(mut answer) = self.0.lock() {
            *answer = Some(result);
        }
    }
}

/// The run itself, on that window's worker. It answers the code the window ends on.
type Work = Arc<dyn Fn(&dyn Hearing) -> i32 + Send + Sync>;
pub struct Setup {
    pub(crate) flow: Flow,
    pub(crate) work: Work,
}
impl Setup {
    /// `edition` is the one asked for: a pick's, or none for the update of the one that is here.
    pub(crate) fn new(
        root: &Path,
        version: &str,
        edition: Option<Edition>,
        work: impl Fn(&dyn Hearing) -> i32 + Send + Sync + 'static,
    ) -> Self {
        let kept = || look::edition(&root.join(car_brand::names::APP_DIR));
        let facts = look::installed(root, edition.unwrap_or_else(kept), version.into());
        Self {
            flow: Flow::update(facts, edition.is_some()),
            work: Arc::new(work),
        }
    }
}

/// How that window closed.
#[derive(Default)]
pub struct Ended {
    /// The run's code, or nothing where the window closed before it: the bootstrap may still be at work.
    pub code: Option<i32>,
    /// The new version's Dashboard is this one's to open.
    pub dashboard: bool,
    pub log: String,
    /// Closed for another installation, which this window answers now: nothing more is said or opened here.
    pub taken: bool,
}

use super::{Book, Data, Key, Message, ResultOf};

impl Book {
    pub(super) fn note_message(&mut self, m: &Message) {
        if matches!(
            m,
            Message::Press(_)
                | Message::Access(..)
                | Message::Virtual(..)
                | Message::Input(..)
                | Message::Answered(
                    _,
                    ResultOf::Dialog(..)
                        | ResultOf::Windows(car_platform::ui::desktop::Picked::Files(_))
                )
        ) {
            self.retry = None;
        }
    }

    pub(super) fn note_input(&mut self, e: &super::Event) {
        use car_platform::ui::window::{Event, Pointer};
        if matches!(
            e,
            Event::Text(_)
                | Event::Menu(_)
                | Event::Files(_)
                | Event::Pointer(Pointer::Down { .. } | Pointer::Wheel { .. })
                | Event::Woken
        ) || matches!(e, Event::Key(k) if k.down && k.code!=0x73)
        {
            self.retry = None;
        }
    }
    pub(crate) fn check_retry(&mut self) {
        if let Some(old) = &self.retry
            && (self.composing
                || self
                    .pages
                    .iter()
                    .any(|(key, p)| p.dirty() != old.contains(key)))
        {
            self.retry = None;
        }
    }
    pub(crate) fn question_failed(&mut self) {
        self.check_retry();
        if self.retry.take().is_some() {
            self.close = true;
        } else {
            // At most one key per registered page, only after a failed close.
            self.retry = Some(
                self.pages
                    .iter()
                    .filter_map(|(&k, p)| p.dirty().then_some(k))
                    .collect(),
            );
        }
    }

    pub(crate) fn dialog_access(
        &mut self,
        page: Key,
        key: Key,
        s: &car_ui::dialog::Session,
        r: &super::DialogAction,
    ) -> bool {
        self.retry = None;
        self.pages
            .get_mut(page)
            .is_some_and(|p| p.dialog_access(key, s, r))
    }

    /// Read a save decision only after the dialog has processed its queued input.
    pub(crate) fn settle(&mut self, page: Key, key: Key, s: &car_ui::dialog::Session, held: bool) {
        if s.checking() {
            let composing = held
                || s.with_dialog(|d| {
                    d.focus
                        .and_then(|id| d.tree.get::<car_ui::edit::Editor>(id))
                        .is_some_and(|e| e.composing() || e.waiting())
                })
                .unwrap_or(true);
            if let Some(ok) = self
                .pages
                .get_mut(page)
                .and_then(|p| p.settle(key, composing))
            {
                s.reviewed(ok);
            }
        }
    }
    pub(crate) fn closes(&self) -> bool {
        self.close || self.closing
    }
    pub fn dirty(&self) -> bool {
        self.pages.values().any(|p| p.dirty())
    }

    // An editor can submit beside other calls. Its preview reads never delay Close.
    pub(crate) fn writing_draft(&self) -> bool {
        self.saving()
            || self.pending.values().any(|p| {
                // The draft may already equal the old value while its replacement is in flight.
                (p.page == "tools" && p.tag == "save")
                    || (matches!(p.work, super::Work::Action | super::Work::Beside)
                        && self
                            .pages
                            .get(p.page)
                            .is_some_and(|page| page.dirty() || page.draft_write(p.tag)))
            })
    }
    pub(crate) fn unsaved(&self, d: &Data) -> Option<(Key, String)> {
        self.next_unsaved(d, &[])
    }
    pub(crate) fn next_unsaved(&self, d: &Data, reviewed: &[Key]) -> Option<(Key, String)> {
        let locale = d
            .words
            .as_ref()
            .and_then(|w| w.language.as_str())
            .unwrap_or("en");
        self.pages
            .iter()
            .filter(|(_, page)| page.dirty())
            .map(|(&name, page)| {
                let tab = page.draft_tab();
                let name = tab.as_ref().map_or(name, |t| t.0);
                let tabs = crate::pages::STANDARD;
                let rank = tabs
                    .iter()
                    .position(|p| p.name == name)
                    .unwrap_or(tabs.len());
                let title = tabs.get(rank).map_or("diag.tools", |p| p.tab);
                (
                    rank,
                    name,
                    tab.map_or_else(|| d.word(locale, title), |t| t.1),
                )
            })
            .filter(|p| !reviewed.contains(&p.1))
            .min_by_key(|p| (p.0, p.1 == "tools", p.1))
            .map(|(_, name, title)| (name, title))
    }
    pub(crate) fn resume_edit(&mut self, page: Key, d: &Data) {
        if page != "tools" && page != d.page {
            self.effects.push_back((page, super::Effect::Show(page)));
        }
    }
    pub(super) fn offer_setup(&mut self, owner: Key, key: Key, setup: Setup, d: &Data) {
        if let Some((_, page)) = self.unsaved(d) {
            self.deliver(owner, Message::Answered(key, ResultOf::Unsaved(page)), d)
        } else {
            self.setup = Some((owner, key, setup));
        }
    }
}
