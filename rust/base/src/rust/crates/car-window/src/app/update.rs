//! WindowReopen.WatchForUpdate. Observe the manual-reset event on the
//! existing pump. Only the installer owns its signal and its reset.
use super::*;
use crate::page::Installation;
use car_platform::{paths::sha256_hex, sync::UpdateNotice};

fn name(absolute: &str) -> String {
    let spelling = absolute
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase();
    format!(
        car_brand::product_text!(close_event),
        &sha256_hex(spelling.as_bytes())[..16]
    )
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Wait,
    DismissFinish,
    Unsaved,
    Reopen,
    Close,
}

#[derive(Default)]
struct Signal {
    ordinary_close: bool,
    heard: bool,
    after_own: bool,
    refused: bool,
    retry: bool,
}

impl Signal {
    fn decide(
        &mut self,
        raised: bool,
        own: Installation,
        other_install: impl FnOnce() -> bool,
        reopening: bool,
        dirty: bool,
        close: bool,
    ) -> Decision {
        use Decision::*;
        let first = raised && !self.heard;
        self.heard = raised;
        if !raised {
            self.refused = false;
        } else if self.refused {
            // Even a fallback WM_CLOSE belongs to this installation until reset.
            return if self.retry && dirty { Unsaved } else { Wait };
        }
        if self.after_own && own != Installation::Idle {
            return Wait;
        }
        if first && own == Installation::Finished && other_install() {
            self.after_own = true;
            return DismissFinish;
        }
        if first || std::mem::take(&mut self.after_own) {
            self.after_own = false;
            if own != Installation::Idle || reopening {
                return Wait;
            }
            self.refused = dirty && raised;
            self.retry = self.refused;
            // Closed at the same moment, by the person or by the installer after ten seconds without an answer. The first
            // is not opened again; the second opens it itself.
            let closed = first && close;
            return match (dirty, closed) {
                (true, _) => Unsaved,
                (false, true) => Close,
                (false, false) => Reopen,
            };
        }
        if close { Close } else { Wait }
    }
}

/// Asked to close with an order under way, the window says at once where it was, and goes when the order is over: the
/// installer closes what does not answer in ten seconds, and opens that one again by itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Leaving {
    #[default]
    No,
    Answered,
    /// The first write failed. Try once more before agreeing to leave.
    Retry,
    Refresh,
    /// Closed meanwhile, by the person or by the installer. Nothing is left to open it by.
    Closed,
}

pub(super) struct Watch {
    event: Option<UpdateNotice>,
    signal: Signal,
    leaving: Rc<Cell<Leaving>>,
}

impl Watch {
    pub fn ordinary_close(&self) -> bool {
        self.signal.ordinary_close
    }
    pub fn new(root: &Path) -> Self {
        let event = std::path::absolute(root)
            .ok()
            .and_then(|p| UpdateNotice::listen(&name(p.to_str()?)));
        Self {
            event,
            signal: Signal::default(),
            leaving: Rc::default(),
        }
    }
    pub fn leaving(&self) -> bool {
        self.leaving.get() != Leaving::No
    }
    /// Whether the window takes what another start of the Dashboard asks for. On its way out it does not: that one opens.
    pub fn accepts(&self) -> impl Fn(&car_platform::ui::peer::Request) -> bool + 'static {
        let leaving = self.leaving.clone();
        move |ask| leaving.get() == Leaving::No && reopen::accepts(ask, true)
    }
    pub fn poll(
        &mut self,
        root: &Path,
        book: &mut Book,
        dialogs: Option<&mut dialogs::Host>,
        record: impl FnOnce() -> String,
    ) -> bool {
        let raised = self.event.as_ref().is_some_and(UpdateNotice::raised);
        let reopening = dialogs.is_none();
        if let Some(host) = dialogs {
            host.review(book, raised || self.leaving());
        }
        self.answer(
            raised,
            root,
            book,
            reopening,
            record,
            UpdateNotice::install_running,
        )
    }
    fn answer(
        &mut self,
        raised: bool,
        root: &Path,
        book: &mut Book,
        reopening: bool,
        record: impl FnOnce() -> String,
        other_install: impl FnOnce() -> bool,
    ) -> bool {
        if self.leaving() {
            return self.leave(raised, root, book, reopening, record);
        }
        let close = std::mem::take(&mut book.close);
        if !raised && !self.signal.heard && !self.signal.after_own && !close {
            return false;
        }
        match self.signal.decide(
            raised,
            book.installation(),
            other_install,
            reopening,
            // The submitted draft is still dirty until its last answer.
            // leave checks again for failures and edits made meanwhile.
            book.composing || (book.dirty() && !book.saving()),
            close,
        ) {
            Decision::Wait => false,
            Decision::DismissFinish => {
                book.dismiss_finish();
                false
            }
            Decision::Unsaved => {
                self.signal.retry = !write(root, true, "unsaved");
                false
            }
            Decision::Reopen => {
                if !write(root, false, &record()) {
                    self.leaving.set(Leaving::Retry);
                    return false;
                }
                // An order under way is no unsaved edit, and is not left behind.
                if book.stopping() {
                    self.leaving.set(Leaving::Answered);
                    return false;
                }
                true
            }
            Decision::Close => {
                self.signal.ordinary_close = !raised;
                true
            }
        }
    }
    fn leave(
        &mut self,
        raised: bool,
        root: &Path,
        book: &mut Book,
        reopening: bool,
        record: impl FnOnce() -> String,
    ) -> bool {
        let path = root
            .join(car_brand::names::STATE_DIR)
            .join(file(false, std::process::id()));
        self.signal.heard = raised;
        if book.closes() && self.leaving.replace(Leaving::Closed) != Leaving::Closed {
            let _ = std::fs::remove_file(&path);
        }
        if book.stopping() || reopening {
            return false;
        }
        let previous = self.leaving.replace(Leaving::No);
        if book.composing || book.dirty() {
            // Something was typed since: the window stays, as it would have.
            let _ = std::fs::remove_file(&path);
            self.signal.refused = raised;
            self.signal.retry = raised && !write(root, true, "unsaved");
            return false;
        }
        if previous == Leaving::Retry {
            if raised && write(root, false, &record()) {
                return true;
            }
            self.signal.refused = raised;
            self.signal.retry = false;
            return false;
        }
        if previous == Leaving::Closed {
            return true;
        }
        // Where it is now, unless the installer has read the first word and opened another in its place.
        let now = record();
        match refresh(&path, &now) {
            Ok(()) => true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(_) => {
                if previous == Leaving::Answered {
                    self.leaving.set(Leaving::Refresh);
                } else {
                    self.signal.refused = raised;
                    self.signal.retry = false;
                }
                false
            }
        }
    }
}

fn refresh(path: &Path, now: &str) -> std::io::Result<()> {
    use std::io::Write;
    if std::fs::read_to_string(path)? != now {
        // Never recreate an answer that setup has already consumed.
        let mut file = std::fs::File::options()
            .write(true)
            .truncate(true)
            .open(path)?;
        file.write_all(now.as_bytes())?;
        file.sync_all()?;
    }
    Ok(())
}

fn file(unsaved: bool, pid: u32) -> String {
    let stem = if unsaved {
        car_brand::names::UNSAVED_STEM
    } else {
        car_brand::names::REOPEN_STEM
    };
    format!("{stem}-{pid}.txt")
}
fn write(root: &Path, unsaved: bool, text: &str) -> bool {
    let dir = root.join(car_brand::names::STATE_DIR);
    use std::io::Write;
    dir.is_dir()
        && std::fs::File::create(dir.join(file(unsaved, std::process::id())))
            .and_then(|mut f| {
                f.write_all(text.as_bytes())?;
                f.sync_all()
            })
            .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decision::*;
    #[test]
    fn lifecycle_failed_unsaved_write_retries_and_vetoes_close_until_reset() {
        let mut s = Signal::default();
        assert_eq!(s.decide(true, Idle, || false, false, true, false), Unsaved);
        // No acknowledgement of the write. Even the fallback WM_CLOSE must wait.
        assert_eq!(s.decide(true, Idle, || false, false, true, true), Unsaved);
        s.retry = false;
        assert_eq!(s.decide(true, Idle, || false, false, true, true), Wait);
        assert_eq!(s.decide(false, Idle, || false, false, true, true), Close);
    }

    /// Whether recovery is on is on its way to the core, and nothing is typed anywhere.
    struct Pauses(bool);
    impl crate::page::Page for Pauses {
        fn build(&mut self, _: &mut crate::page::View<'_>) {}
        fn dirty(&self) -> bool {
            self.0
        }
        fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<crate::page::Effect>) {
            if !matches!(m, Message::Tick) {
                return;
            }
            let call = crate::bridge::Call::read("enabled");
            out.push(crate::page::Effect::Call(
                "pause",
                call,
                crate::page::Work::Action,
            ))
        }
    }
    struct Bench {
        root: std::path::PathBuf,
        book: Book,
        data: Data,
        watch: Watch,
    }
    impl Bench {
        /// A Dashboard with an order just given.
        fn new(name: &str) -> Self {
            let name = format!("car-update-{name}-{}", std::process::id());
            let root = std::env::temp_dir().join(name);
            std::fs::create_dir_all(root.join("config")).unwrap();
            let (mut book, mut data) = (Book::default(), Data::new());
            book.page(crate::pages::PageSpec {
                name: "test",
                tab: "",
                create: || Box::new(Pauses(false)),
            });
            book.deliver("test", Message::Tick, &data);
            book.flush(&mut data, 0);
            assert!(book.stopping());
            let watch = Watch {
                event: None,
                signal: Signal::default(),
                leaving: Rc::default(),
            };
            Self {
                root,
                book,
                data,
                watch,
            }
        }
        /// One turn of the window, and whether it goes.
        fn turn(&mut self, raised: bool, page: &str) -> bool {
            self.book.flush(&mut self.data, 0);
            let record = || format!("--page={page}");
            self.watch.answer(
                raised,
                &self.root,
                &mut self.book,
                false,
                record,
                || panic!(),
            )
        }
        fn done(&mut self, good: bool) {
            let Read::Page(id) = self.data.drain().pop().unwrap().0 else {
                panic!()
            };
            let answer = if good {
                Ok(car_surface::wire::Reply::Ok(Default::default()))
            } else {
                Err(crate::bridge::Error::Lost)
            };
            self.book.reply(id, answer, &mut self.data);
        }
        fn there(&self, unsaved: bool) -> Option<String> {
            let name = file(unsaved, std::process::id());
            std::fs::read_to_string(self.root.join("config").join(name)).ok()
        }
        fn read(&self) {
            let name = file(false, std::process::id());
            std::fs::remove_file(self.root.join("config").join(name)).unwrap()
        }
        fn accepts(&self) -> bool {
            self.watch.accepts()(&Default::default())
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_clean_window_retries_before_closing_and_stays_on_persistent_failure() {
        for pending in [false, true] {
            for denied in [false, true] {
                let mut b = Bench::new(&format!("write-{pending}-{denied}"));
                let path = b.root.join("config").join(file(false, std::process::id()));
                std::fs::create_dir(&path).unwrap();
                if !pending {
                    b.done(true);
                }
                assert!(!b.turn(true, "overview"));
                if pending {
                    b.done(true);
                }
                if !denied {
                    std::fs::remove_dir(&path).unwrap();
                }
                assert_eq!(b.turn(true, "history"), !denied);
                if denied {
                    std::fs::remove_dir(&path).unwrap();
                    assert!(!b.turn(true, "history"));
                    assert!(!b.turn(false, "history"));
                    assert!(b.turn(true, "history"));
                }
                assert_eq!(b.there(false).as_deref(), Some("--page=history"));
            }
        }
    }

    #[test]
    fn a_failed_refresh_does_not_approve_an_outdated_page() {
        use std::os::windows::fs::OpenOptionsExt;
        for closed in [false, true] {
            let mut b = Bench::new("refresh");
            assert!(!b.turn(true, "overview"));
            let path = b.root.join("config").join(file(false, std::process::id()));
            let held = std::fs::File::options()
                .read(true)
                .share_mode(1)
                .open(path)
                .unwrap();
            b.done(true);
            assert!(!b.turn(true, "history"));
            drop(held);
            b.book.close = closed;
            assert!(b.turn(true, "history"));
            assert_eq!(
                b.there(false).as_deref(),
                (!closed).then_some("--page=history")
            );
        }
    }

    /// Setup closes what has not answered in ten seconds and opens it again itself; what is still there after thirty it
    /// opens by the record alone. So the record is there from the first moment, however long the order takes.
    #[test]
    fn an_order_under_way_is_waited_for_and_answered_at_once() {
        for (name, good) in [("order", true), ("failed", false)] {
            let mut b = Bench::new(name);
            assert!(b.accepts());
            assert!(!b.turn(true, "overview"));
            assert_eq!(b.there(false).as_deref(), Some("--page=overview"));
            // Ten seconds, thirty seconds, and setup no longer asks.
            for raised in [true, true, false, false] {
                assert!(!b.turn(raised, "history"));
            }
            assert!(!b.accepts(), "another start opens a window of its own");
            assert!(b.watch.leaving());
            b.done(good);
            assert!(b.turn(false, "history"));
            assert_eq!(b.there(false).as_deref(), Some("--page=history"));
            assert_eq!(b.there(true), None);
        }
    }
    #[test]
    fn a_window_whose_record_was_read_already_leaves_no_second_one() {
        let mut b = Bench::new("read");
        assert!(!b.turn(true, "overview"));
        b.read();
        assert!(!b.turn(false, "overview"));
        b.done(true);
        assert!(b.turn(false, "overview"));
        assert_eq!(b.there(false), None);
    }
    /// By the person, or by setup, which then opens it from its own list: a record beside that would open a second.
    #[test]
    fn a_window_that_is_closed_while_its_order_runs_is_not_opened_by_a_record() {
        for good in [true, false] {
            let mut b = Bench::new(if good { "closed" } else { "closed-failed" });
            assert!(!b.turn(true, "overview"));
            b.book.close = true;
            assert!(!b.turn(true, "overview"));
            assert_eq!(b.there(false), None);
            b.done(good);
            assert!(b.turn(true, "overview"));
            assert_eq!(b.there(false), None);
        }
    }
    /// The window was away for longer than setup waits, and finds its question and its close in one turn.
    #[test]
    fn a_window_that_is_asked_and_closed_in_one_turn_is_not_opened_by_a_record() {
        let mut normal = Bench::new("ordinary-close");
        normal.done(true);
        normal.book.close = true;
        assert!(normal.turn(false, "overview"));
        assert!(normal.watch.ordinary_close());
        let mut b = Bench::new("late");
        b.done(true);
        b.book.close = true;
        assert!(b.turn(true, "overview"));
        assert!(!b.watch.ordinary_close());
        assert_eq!(b.there(false), None);
    }
    #[test]
    fn what_was_typed_while_the_order_ran_keeps_the_window() {
        let mut b = Bench::new("typed");
        assert!(!b.turn(true, "settings"));
        b.book.page(crate::pages::PageSpec {
            name: "typed",
            tab: "",
            create: || Box::new(Pauses(true)),
        });
        b.done(true);
        assert!(!b.turn(true, "settings"));
        assert_eq!(b.there(false), None);
        assert_eq!(b.there(true).as_deref(), Some("unsaved"));
        assert!(b.accepts() && !b.watch.leaving());
        assert!(!b.turn(true, "settings"));
        // An edit that was there from the start is said at once, order or not.
        let mut b = Bench::new("edited");
        b.book.page(crate::pages::PageSpec {
            name: "typed",
            tab: "",
            create: || Box::new(Pauses(true)),
        });
        assert!(!b.turn(true, "settings"));
        assert_eq!(b.there(true).as_deref(), Some("unsaved"));
        assert_eq!(b.there(false), None);
    }

    use Installation::*;

    #[test]
    fn unsaved_and_unanswered_wait_for_reset() {
        let mut s = Signal::default();
        let mut ask = |raised, own, reopening, dirty| {
            s.decide(raised, own, || panic!(), reopening, dirty, false)
        };
        assert_eq!(ask(true, Running, false, true), Wait);
        assert_eq!(ask(true, Idle, false, false), Wait);
        assert_eq!(ask(false, Idle, false, false), Wait);
        assert_eq!(ask(true, Idle, true, true), Wait);
        assert_eq!(ask(false, Idle, false, false), Wait);
        assert_eq!(ask(true, Idle, false, true), Unsaved);
        assert_eq!(ask(true, Idle, false, false), Wait);
        assert_eq!(ask(false, Idle, false, false), Wait);
        assert_eq!(ask(true, Idle, false, false), Reopen);
    }

    #[test]
    fn watch_dismisses_finish_only_while_another_installer_owns_the_lock() {
        let mut b = Bench::new("finish");
        b.book.shown = Finished;
        for running in [false, true] {
            assert!(
                !b.watch
                    .answer(true, &b.root, &mut b.book, false, || panic!(), || running)
            );
            assert_eq!(b.book.dismissed, running);
            assert!(!b.watch.leaving());
            assert!(!b.turn(false, "test"));
            assert!(b.there(false).is_none());
        }
    }

    #[test]
    fn an_actual_install_may_dismiss_a_finished_page_and_answer_only_after_close() {
        for dirty in [true, false] {
            let mut s = Signal::default();
            assert_eq!(
                s.decide(true, Finished, || false, false, dirty, false),
                Wait
            );
            assert_eq!(
                s.decide(false, Finished, || panic!(), false, dirty, false),
                Wait
            );
            assert_eq!(
                s.decide(true, Finished, || true, false, dirty, false),
                DismissFinish
            );
            assert_eq!(
                s.decide(true, Finished, || panic!(), false, dirty, false),
                Wait
            );
            assert_eq!(
                s.decide(false, Idle, || panic!(), false, dirty, true),
                if dirty { Unsaved } else { Reopen }
            );
            assert_eq!(
                s.decide(false, Idle, || panic!(), false, false, false),
                Wait
            );
        }
        let mut s = Signal::default();
        assert_eq!(
            s.decide(false, Idle, || panic!(), false, false, true),
            Close
        );
    }
    #[test]
    fn update_event_and_records_are_per_installation_and_per_process() {
        assert_eq!(
            name(r"C:\Example\Home\"),
            r"Local\CodexAutoResume.CloseForUpdate.51abc64520856793"
        );
        assert_eq!(file(false, 123), "reopen-after-update-123.txt");
        assert_eq!(file(true, 456), "update-unsaved-456.txt");
    }
}

#[cfg(test)]
mod save_tests;
