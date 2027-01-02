//! The setup window over this one, while an update or another version installs. This window stays its owner, held, and
//! goes on being drawn; the setup window has the keyboard, and only its run's end or the person closes it.
use super::*;
use crate::page::{Ended, Installation, Key, ResultOf};
use car_installer::{
    Words,
    live::{Finished, Live, Over},
    window::Window as Installer,
};

/// What this window needs of the one that is up. A test's is played without a window.
trait Up {
    /// Its run is over and its finished page is all that stands.
    fn ended(&self) -> bool;
    /// Closes that page, as nothing of the run is lost by it.
    fn dismiss(&mut self);
    /// How far it may move, as this window's settings are now.
    fn moves(&mut self, motion: Motion);
    fn turn(&mut self) -> Drawn<Option<Finished>>;
}
impl Up for Live {
    fn ended(&self) -> bool {
        self.ended()
    }
    fn dismiss(&mut self) {
        self.dismiss()
    }
    fn moves(&mut self, motion: Motion) {
        self.moves(motion)
    }
    fn turn(&mut self) -> Drawn<Option<Finished>> {
        self.turn()
    }
}

#[derive(Default)]
pub(super) struct Host {
    live: Option<(Key, Key, Box<dyn Up>)>,
    taken: bool,
}
impl Host {
    pub fn active(&self) -> bool {
        self.live.is_some()
    }
    /// One pass: a run a page asked for is shown, the one that is up goes on, and its page hears how it ended.
    pub fn step(
        &mut self,
        owner: &Rc<Window>,
        surface: &mut Surface<'_>,
        quiet: Quiet,
        text: f32,
        data: &Data,
    ) {
        // Whether this window is seen is not that one's.
        let motion = Motion::of(Quiet {
            unseen: false,
            ..quiet
        });
        if self.live.is_none()
            && owner.free()
            && let Some((page, key, setup)) = surface.book.setup.take()
        {
            restored(owner);
            let window = Installer::new(setup.flow, Words::new(surface.locale));
            let over = Over {
                window: owner,
                theme: surface.skin.theme().clone(),
                motion,
                text,
            };
            let work = setup.work;
            match Live::open_repeatable(window, &over, move |_, updates| work(updates)) {
                Ok(Some(live)) => self.live = Some((page, key, Box::new(live))),
                failed => {
                    match failed {
                        Err(error) => {
                            crate::faults::note(format_args!("the setup window: {error}"))
                        }
                        Ok(_) => crate::faults::note("the setup window: no screen"),
                    }
                    tell(&mut surface.book, page, key, ResultOf::Unavailable, data)
                }
            }
        }
        if self.active() && self.turn(&mut surface.book, data, motion) {
            restored(owner)
        }
    }
    /// Whether the window that was up has closed.
    fn turn(&mut self, book: &mut Book, data: &Data, motion: Motion) -> bool {
        let Some((page, key, live)) = &mut self.live else {
            return false;
        };
        live.moves(motion);
        if std::mem::take(&mut book.dismissed) && live.ended() {
            self.taken = true;
            live.dismiss()
        }
        let (page, key) = (*page, *key);
        let ended = match live.turn() {
            Ok(None) => {
                book.shown = if live.ended() {
                    Installation::Finished
                } else {
                    Installation::Running
                };
                return false;
            }
            Ok(Some(end)) => Ended {
                code: end.code,
                dashboard: end.dashboard,
                log: end.log,
                taken: std::mem::take(&mut self.taken),
            },
            // Nothing to show it with any more. The run goes on, as when the window closes before it.
            Err(_) => Ended::default(),
        };
        self.live = None;
        tell(book, page, key, ResultOf::Setup(ended), data);
        true
    }
}
fn tell(book: &mut Book, page: Key, key: Key, answer: ResultOf, data: &Data) {
    book.shown = Installation::Idle;
    book.deliver(page, Message::Answered(key, answer), data);
}
/// Show desktop minimises this window under the setup window: it comes back for it, and once that has closed.
fn restored(owner: &Window) {
    if owner.stance() == Stance::Minimised {
        owner.show(Show::Restored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        page::{Effect, Page, View},
        pages::PageSpec,
    };
    use std::cell::Cell;

    thread_local! {
        static HEARD: RefCell<Vec<Ended>> = const { RefCell::new(vec![]) };
    }
    /// The page that asked: it answers a handover by closing, as both that install do.
    struct Asks;
    impl Page for Asks {
        fn build(&mut self, _: &mut View<'_>) {}
        fn receive(&mut self, m: Message, _: &Data, out: &mut Vec<Effect>) {
            let Message::Answered("install", ResultOf::Setup(ended)) = m else {
                panic!()
            };
            if ended.code == Some(car_installer::HANDED_OVER) {
                out.push(Effect::Close)
            }
            HEARD.with_borrow_mut(|heard| heard.push(ended))
        }
    }
    struct Play {
        ended: Rc<Cell<bool>>,
        closes: Rc<Cell<Option<i32>>>,
        dismissed: bool,
        moved: Rc<Cell<Option<Motion>>>,
    }
    impl Up for Play {
        fn moves(&mut self, motion: Motion) {
            self.moved.set(Some(motion))
        }
        fn ended(&self) -> bool {
            self.ended.get()
        }
        fn dismiss(&mut self) {
            self.dismissed = true
        }
        fn turn(&mut self) -> Drawn<Option<Finished>> {
            let code = self.closes.get().or(self.dismissed.then_some(0));
            Ok(code.map(|code| Finished {
                code: Some(code),
                dashboard: code == 0,
                log: "line".into(),
            }))
        }
    }
    type Set = (Host, Book, Rc<Cell<bool>>, Rc<Cell<Option<i32>>>);
    fn up() -> Set {
        HEARD.take();
        let mut book = Book::default();
        book.page(PageSpec {
            name: "diagnostics",
            tab: "",
            create: || Box::new(Asks),
        });
        let (ended, closes) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(None)));
        let play = Play {
            ended: ended.clone(),
            closes: closes.clone(),
            dismissed: false,
            moved: Default::default(),
        };
        let host = Host {
            live: Some(("diagnostics", "install", Box::new(play))),
            taken: false,
        };
        (host, book, ended, closes)
    }

    /// What an update asks of this window meets: nothing while its own run is up, the finished page only while another
    /// installation runs, and then this window's own answer once that page has closed.
    #[test]
    fn a_later_update_closes_only_the_finished_page_and_is_answered_after_it() {
        let data = Data::new();
        let (mut host, mut book, ended, _) = up();
        assert!(!host.turn(&mut book, &data, Motion::All));
        assert_eq!(book.installation(), Installation::Running);
        book.dismiss_finish();
        assert!(!host.turn(&mut book, &data, Motion::All) && host.active());
        ended.set(true);
        assert!(!host.turn(&mut book, &data, Motion::All));
        assert_eq!(book.installation(), Installation::Finished);
        assert!(HEARD.with_borrow(Vec::is_empty));
        book.dismiss_finish();
        assert!(host.turn(&mut book, &data, Motion::All) && !host.active());
        assert_eq!(book.installation(), Installation::Idle);
        let heard = HEARD.take();
        assert!(matches!(&heard[..], [Ended { taken: true, .. }]));
        assert!(!host.turn(&mut book, &data, Motion::All));
    }
    #[test]
    fn the_person_closing_it_is_heard_once_with_its_code_and_log_and_a_handover_closes_this_window()
    {
        for code in [0, 19, car_installer::HANDED_OVER] {
            let mut data = Data::new();
            let (mut host, mut book, _, closes) = up();
            closes.set(Some(code));
            assert!(host.turn(&mut book, &data, Motion::All) && !host.active());
            let heard = HEARD.take();
            assert_eq!(heard.len(), 1);
            assert_eq!(heard[0].code, Some(code));
            assert_eq!(heard[0].dashboard, code == 0);
            assert!(!heard[0].taken && heard[0].log == "line");
            book.flush(&mut data, 0);
            assert_eq!(book.close, code == car_installer::HANDED_OVER);
        }
    }
    /// Reduce motion, or Windows' animations, turned while it is up.
    #[test]
    fn it_moves_as_this_windows_settings_say_by_now() {
        let data = Data::new();
        let (mut host, mut book, ended, closes) = up();
        let moved = Rc::new(Cell::new(None));
        let play = Play {
            ended,
            closes,
            dismissed: false,
            moved: moved.clone(),
        };
        host.live = Some(("diagnostics", "install", Box::new(play)));
        for motion in [Motion::All, Motion::Nothing, Motion::All] {
            assert!(!host.turn(&mut book, &data, motion));
            assert_eq!(moved.get(), Some(motion));
        }
    }
    /// What a page asks for waits on the book for the shell, which shows one at a time and takes each once.
    #[test]
    fn a_run_that_is_asked_for_is_taken_once() {
        struct Runs;
        impl Page for Runs {
            fn build(&mut self, _: &mut View<'_>) {}
            fn receive(&mut self, _: Message, _: &Data, out: &mut Vec<Effect>) {
                let setup = crate::page::Setup::new("".as_ref(), "2", None, |_| 0);
                out.push(Effect::Setup("versions", setup))
            }
        }
        let mut data = Data::new();
        let mut book = Book::default();
        book.page(PageSpec {
            name: "tools",
            tab: "",
            create: || Box::new(Runs),
        });
        book.deliver("tools", Message::Tick, &data);
        book.flush(&mut data, 0);
        let asked = book.setup.take();
        assert!(matches!(asked, Some(("tools", "versions", _))));
        book.flush(&mut data, 0);
        assert!(book.setup.is_none());
    }
}

#[cfg(test)]
#[test]
fn only_the_bootstrap_start_line_can_identify_a_setup_window() {
    use car_installer::lines::handed_folder;
    for drive in ["C", "d"] {
        let root = format!(
            r"{drive}:\Users\Example User\AppData\Local\Temp\codex-auto-resume-0123456789abcdef0123456789abcdef\unpacked"
        );
        let start = format!(r"setup: start {root}\payload\app\bin\codex-auto-resume-setup.exe");
        for args in [
            "-Handover update -Edition standard",
            "-Handover another -Edition advanced -SkipStartup",
        ] {
            let good = format!("{start} {args}");
            assert_eq!(handed_folder(&good), Some(root.as_str()));
            for bad in [
                format!("[ok] {good}"),
                good.replace("abcdef0", "abcde0"),
                good.replace("unpacked", "other"),
                good.replace(&format!("{drive}:"), ""),
            ] {
                assert_eq!(handed_folder(&bad), None, "{bad}");
            }
        }
        assert_eq!(handed_folder(&format!("{start} -Silent")), None);
    }
    assert_eq!(handed_folder("setup: start "), None);
    assert_eq!(handed_folder(""), None);
}
