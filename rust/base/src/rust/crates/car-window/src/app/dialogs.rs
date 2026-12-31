//! One modal session over the window, and over each the one asked over it. The main pump remains in app::open.
use super::*;
use crate::page::{Ask, Key, ResultOf, measure};
use car_ui::dialog::{Outcome, Session};
use ui::window::{Pointer, Press};
mod asked;
mod editing;
mod own;
#[cfg(test)]
mod tests;
use own::{Own, Under};
#[derive(Default)]
pub(super) struct Host {
    /// From the lowest to the one in front, which alone is answered.
    live: Vec<Live>,
    exit: Exit,
    // Only tab names, at most one per dirty tab in this close attempt.
    reviewed: Vec<Key>,
}
const EXIT: Key = "dashboard.close";
#[derive(Default, PartialEq, Debug)]
enum Exit {
    #[default]
    Idle,
    /// Read edits, including any queued save reply, before deciding.
    Waiting,
    /// Flush holds the close until a stopping command succeeds or cancels it.
    Deferred,
    /// One request to the dialog pump, never stacked with another close.
    Ready,
    Asking(Key),
}
struct Live {
    page: Key,
    key: Key,
    focus: Option<car_ui::tree::NodeId>,
    control: Option<Key>,
    tab: Option<Key>,
    kind: Kind,
}
/// What every dialog of the window is shown with.
#[derive(Clone, Copy)]
struct Desk<'a> {
    owner: &'a Rc<Window>,
    clock: &'a Rc<Clock>,
    data: &'a Data,
    drawing: &'a Drawing,
    work: Pixels,
}
enum Kind {
    Native(mpsc::Receiver<desktop::Picked>, Box<dyn std::any::Any>),
    Own(Box<Own>),
}
impl Host {
    pub fn exit(&mut self, event: &Event, book: &mut Book, data: &Data, installing: bool) -> bool {
        match event {
            Event::EndSession => return true,
            Event::Close if !installing && !self.prompting() => match self.exit {
                Exit::Idle => {
                    self.reviewed.clear();
                    if let Some(Live {
                        page,
                        key,
                        kind: Kind::Own(own),
                        ..
                    }) = self.live.last()
                        && let Some(edit) = &own.editing
                    {
                        edit.complete(&own.session);
                        if edit.take_changed() {
                            book.retry = None;
                            book.dialog(page, key, &own.session, None, data);
                        }
                    }
                    if book.stopping() && !book.dirty() && !book.writing_draft() && !book.composing
                    {
                        book.close = true;
                        self.exit = Exit::Deferred;
                    } else {
                        self.exit = Exit::Waiting;
                    }
                }
                Exit::Asking(_) => self.dismiss(),
                _ => {}
            },
            _ => {}
        }
        false
    }
    pub fn reviewing(&self) -> bool {
        matches!(self.exit, Exit::Asking(_) | Exit::Ready)
    }
    fn question(&self) -> Option<&Session> {
        let Live {
            key: EXIT,
            kind: Kind::Own(own),
            ..
        } = self.live.last()?
        else {
            return None;
        };
        Some(&own.session)
    }
    pub fn foreground_question(&self, bring: impl FnOnce(&Window)) -> bool {
        self.question()
            .is_some_and(|s| s.with_window(bring).is_some())
    }
    fn dismiss(&self) {
        if let Some(s) = self.question()
            && let Some(id) = s.with_dialog(|d| d.close)
        {
            s.press(id)
        }
    }
    // Judge after this turn's commands and replies. An installer always owns its close.
    pub fn review(&mut self, book: &mut Book, install: bool) {
        book.check_retry();
        if self.exit == Exit::Idle {
            return;
        }
        if install || book.setup.is_some() {
            if install && self.exit == Exit::Waiting && !book.stopping() {
                book.close = true;
            }
            self.exit = Exit::Idle;
            self.dismiss();
            return;
        }
        if self.exit == Exit::Deferred {
            if !book.closes() {
                self.exit = Exit::Idle;
                return;
            }
            if !book.close {
                return;
            }
            book.close = false;
            self.exit = Exit::Waiting;
        }
        if book.composing || book.stopping() || book.writing_draft() {
            return;
        }
        // A dialog reads the reply on its next turn, before ask(). Its old value
        // may still compare clean in the turn that delivered the reply.
        if self.exit == Exit::Waiting && self.live.iter().any(|l| l.page == "tools") {
            self.exit = Exit::Ready;
        } else if !book.dirty() {
            book.close = true;
            self.exit = Exit::Idle;
            self.dismiss();
        } else if self.exit == Exit::Waiting {
            self.exit = Exit::Ready;
        }
    }
    fn answered(&mut self, answer: ResultOf, book: &mut Book, d: &Data) {
        let Exit::Asking(page) = std::mem::take(&mut self.exit) else {
            return;
        };
        match answer {
            ResultOf::Unavailable => book.question_failed(),
            ResultOf::Dialog(Outcome::Accept, _) => {
                self.reviewed.push(page);
                if book.next_unsaved(d, &self.reviewed).is_some() {
                    self.exit = Exit::Waiting;
                } else {
                    book.close = true;
                }
            }
            _ => {
                book.retry = None;
                book.resume_edit(page, d)
            }
        }
    }
    pub(super) fn edit_menu(&mut self, surface: &Surface<'_>) {
        if let Some(Live {
            kind: Kind::Own(own),
            ..
        }) = self.live.last_mut()
        {
            own.edit_menu(surface);
        }
    }
    /// A prompt of Windows' own is over the window itself, and its answer still to come.
    pub fn prompting(&self) -> bool {
        matches!(&self.live[..], [live] if matches!(live.kind, Kind::Native(..)))
    }
    pub fn drawing(&self) -> bool {
        self.exit == Exit::Ready
            || self.live.iter().any(|live| match &live.kind {
                Kind::Native(..) => true,
                Kind::Own(own) => own.drawing(),
            })
    }
    pub fn can_open(owner: &Window) -> bool {
        owner.free() && owner.stance() != Stance::Minimised
    }
    pub(super) fn composing(&self) -> bool {
        self.live.iter().any(|live| match &live.kind {
            Kind::Native(..) => false,
            Kind::Own(own) => own
                .session
                .with_dialog(|d| super::editing::unfinished(&d.tree, d.focus))
                .unwrap_or(false),
        })
    }
    pub fn active(&self) -> bool {
        !self.live.is_empty()
    }
    pub fn step(
        &mut self,
        owner: &Rc<Window>,
        surface: &mut Surface<'_>,
        s: &mut Scene,
        data: &Data,
        drawing: &Drawing,
        work: Pixels,
    ) -> Drawn<()> {
        let clock = s.clock.clone();
        let desk = Desk {
            owner,
            clock: &clock,
            data,
            drawing,
            work,
        };
        let ready = self.exit == Exit::Ready;
        if !ready {
            self.ask(surface, s, desk);
        }
        // The front first: what stood under it is free, and has the keyboard, by its own turn.
        for at in (0..self.live.len()).rev() {
            let held = at + 1 < self.live.len();
            if let [.., lower, upper] = &self.live[..=at]
                && let (Kind::Own(lower), Kind::Own(upper)) = (&lower.kind, &upper.kind)
            {
                upper.session.stand_on(&lower.session);
            }
            let live = &mut self.live[at];
            let answer = match &mut live.kind {
                Kind::Native(rx, _hold) => match rx.try_recv() {
                    Ok(p) => ResultOf::Windows(p),
                    Err(mpsc::TryRecvError::Empty) => continue,
                    Err(_) => ResultOf::Unavailable,
                },
                Kind::Own(own) => {
                    let name = (live.page, live.key);
                    match own.turn(name, held, surface, desk)? {
                        Some(answer) => {
                            own.end();
                            if at == 0 {
                                live.focus = own.session.restore(&s.shell.tree);
                            }
                            ResultOf::Dialog(answer, own.session.checked())
                        }
                        None => continue,
                    }
                }
            };
            // What it stood under goes with it, unanswered.
            while self.live.len() > at + 1 {
                self.close(ResultOf::Dialog(Outcome::Cancel, None), surface, s, desk);
            }
            self.close(answer, surface, s, desk);
        }
        // Let the open editor apply its save reply before asking about it.
        if ready && surface.book.dirty() {
            self.ask(surface, s, desk);
        }
        Ok(())
    }
    /// Opens what is asked next: over the window, or over the dialog in front where its page asks so.
    fn ask(&mut self, surface: &mut Surface<'_>, s: &Scene, desk: Desk<'_>) {
        let Desk { owner, data, .. } = desk;
        let focus = s.router.focus;
        if self.question().is_some() {
            return;
        }
        let exit = self.exit == Exit::Ready;
        if exit && owner.stance() == Stance::Minimised {
            owner.come_forward();
        }
        let (over, under) = match self.live.last() {
            None if Self::can_open(owner) => (None, Under::Window(owner, focus)),
            Some(Live {
                page,
                kind: Kind::Own(own),
                ..
            }) if own.free() => (Some(*page), Under::Dialog(own)),
            _ if exit => {
                // The owner could not take a dialog. Do not keep waking to retry.
                self.exit = Exit::Idle;
                surface.book.question_failed();
                return;
            }
            _ => return,
        };
        let (page, key, ask) = if exit {
            let Some((page, title)) = surface.book.next_unsaved(data, &self.reviewed) else {
                self.exit = Exit::Idle;
                surface.book.close = true;
                return;
            };
            self.exit = Exit::Asking(page);
            (
                EXIT,
                EXIT,
                crate::prompts::close_question(surface.locale, &title),
            )
        } else {
            let next = match over {
                Some(page) => surface.book.next_over(page, surface.plug),
                None => surface.book.next_dialog(surface.plug),
            };
            let Some(next) = next else { return };
            next
        };
        let kind = match ask {
            Ask::Windows(request) => prompt(request, under),
            Ask::Dialog(make) => Own::open(make, under, surface, desk)
                .map(|own| Kind::Own(Box::new(own)))
                .ok(),
        };
        let Some(kind) = kind else {
            if key == EXIT {
                self.answered(ResultOf::Unavailable, &mut surface.book, data);
                return;
            }
            surface
                .book
                .deliver(page, Message::Answered(key, ResultOf::Unavailable), data);
            return;
        };
        surface.book.retry = None;
        self.live.push(Live {
            page,
            key,
            focus,
            control: focus.and_then(|id| s.shell.nodes.key(id)),
            tab: surface.book.current(),
            kind,
        });
    }
    /// The one in front is over: the keyboard goes back, and its page is told.
    fn close(
        &mut self,
        answer: ResultOf,
        surface: &mut Surface<'_>,
        s: &mut Scene,
        desk: Desk<'_>,
    ) {
        let Desk { owner, data, .. } = desk;
        let Some(live) = self.live.pop() else { return };
        let Live {
            page,
            key,
            focus,
            control,
            tab,
            kind,
        } = live;
        drop(kind);
        if let Some(under) = self.live.last() {
            if let Kind::Own(own) = &under.kind {
                own.regain(&s.clock)
            }
        } else {
            // A resize can replace the tree while the question is up. An old NodeId
            // can name a different widget in the replacement tree.
            let restored = match control {
                Some(name) => s.shell.nodes.id(name),
                None => focus,
            };
            if let Some(id) = restored
                && tab == surface.book.current()
                && s.shell.tree.holds(id)
                && owner.foreground()
                && owner.visible()
                && owner.enabled()
            {
                s.router.focus(&mut s.shell, &s.clock, id, By::Keyboard);
            }
        }
        if key == EXIT {
            self.answered(answer, &mut surface.book, data);
        } else {
            surface
                .book
                .deliver(page, Message::Answered(key, answer), data);
        }
    }
}

/// The window under a prompt of Windows' own. The prompt switches it off and on again itself, and so leaves it in front.
fn lent(w: &Window) -> (Box<dyn std::any::Any>, isize) {
    (Box::new(w.lend_input()), w.number())
}
/// A prompt of Windows' own, on a thread of its own so that the window goes on being drawn.
fn prompt(request: desktop::Native, under: Under<'_>) -> Option<Kind> {
    let (hold, handle) = match under {
        Under::Window(owner, _) => lent(owner),
        Under::Dialog(own) => own.session.with_window(lent)?,
    };
    let (tx, rx) = mpsc::channel();
    let _ = car_machine::stack::try_spawn_deep("window picker", move || {
        if let Ok(reply) = std::panic::catch_unwind(|| request.ask(handle)) {
            let _ = tx.send(reply);
        }
    });
    Some(Kind::Native(rx, hold))
}
