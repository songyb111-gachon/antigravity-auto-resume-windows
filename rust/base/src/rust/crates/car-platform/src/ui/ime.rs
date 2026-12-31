//! IMM32 for the window's current edit. No private input context. Complete
//! before changing focus and before moving the selection with a mouse press.
use super::{Rect, r#loop::Waker, to_pixels, window::Window};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};
mod inbox;
pub use inbox::Inbox;
use windows::Win32::{
    Foundation::{HWND, LPARAM, POINT, RECT},
    UI::WindowsAndMessaging::*,
};

#[derive(Default, Debug, PartialEq)]
pub struct Update {
    pub result: Option<String>,
    pub preedit: Option<String>,
    pub cursor: Option<usize>,
    pub attributes: Option<Vec<u8>>,
    pub clauses: Option<Vec<usize>>,
}
pub enum Message {
    Cancel,
    Start,
    Change(Update),
    End,
    Complete,
    Feed(bool),
    Confirm(Range<usize>),
}
#[derive(Clone)]
pub struct Feed {
    pub text: String,
    pub target: Range<usize>,
}

impl Feed {
    // RECONVERTSTRING counts lengths in units, offsets from the string in bytes.
    fn bytes(&self) -> Vec<u8> {
        let text: Vec<u16> = self.text.encode_utf16().collect();
        let n = text.len() as u32;
        let start = self.target.start.min(text.len()) as u32;
        let len = (self.target.len() as u32).min(n - start);
        let mut out: Vec<_> = [32 + 2 * (n + 1), 0, n, 32, len, 2 * start, len, 2 * start]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        out.extend(text.into_iter().chain([0]).flat_map(u16::to_le_bytes));
        out
    }
}

#[repr(C)]
struct Candidate {
    index: u32,
    style: u32,
    point: POINT,
    exclude: RECT,
}
#[repr(C)]
struct Composition {
    style: u32,
    point: POINT,
    area: RECT,
}

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmAssociateContext(w: HWND, c: isize) -> isize;
    fn ImmGetContext(w: HWND) -> isize;
    fn ImmReleaseContext(w: HWND, c: isize) -> i32;
    fn ImmGetCompositionStringW(c: isize, what: u32, p: *mut u8, size: u32) -> i32;
    fn ImmSetCandidateWindow(c: isize, form: *const Candidate) -> i32;
    fn ImmSetCompositionWindow(c: isize, form: *const Composition) -> i32;
    fn ImmNotifyIME(c: isize, action: u32, index: u32, value: u32) -> i32;
}
struct Context(HWND, isize);
impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: returned by ImmGetContext on this thread.
        unsafe {
            ImmReleaseContext(self.0, self.1);
        }
    }
}
impl Context {
    fn get(w: HWND) -> Option<Self> {
        // SAFETY: window of this thread.
        let c = unsafe { ImmGetContext(w) };
        (c != 0).then(|| Self(w, c))
    }
    fn read(&self, flags: u32) -> Update {
        let size = |what| {
            // SAFETY: no buffer for size or cursor queries.
            unsafe { ImmGetCompositionStringW(self.1, what, std::ptr::null_mut(), 0) }
        };
        let take = |what| {
            if flags & what == 0 {
                return None;
            }
            let n = usize::try_from(size(what)).ok()?;
            let mut bytes = vec![0; n];
            if n != 0 {
                // SAFETY: writable buffer of n bytes, checked again after copy.
                let got =
                    unsafe { ImmGetCompositionStringW(self.1, what, bytes.as_mut_ptr(), n as u32) };
                if got < 0 || got as usize > n {
                    return None;
                }
                bytes.truncate(got as usize);
            }
            Some(bytes)
        };
        let string = |what| {
            take(what).map(|b| {
                String::from_utf16_lossy(
                    &b.as_chunks::<2>()
                        .0
                        .iter()
                        .copied()
                        .map(u16::from_le_bytes)
                        .collect::<Vec<_>>(),
                )
            })
        };
        Update {
            result: string(0x800),
            preedit: string(8),
            cursor: (flags & 0x80 != 0)
                .then(|| usize::try_from(size(0x80)).ok())
                .flatten(),
            attributes: take(0x10),
            clauses: take(0x20).map(|b| {
                b.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|&x| u32::from_le_bytes(x) as usize)
                    .collect()
            }),
        }
    }
}
fn candidate(r: Rect, scale: f32) -> Candidate {
    let px = |x| to_pixels(x, scale);
    let (left, top) = (px(r.x), px(r.y));
    let exclude = RECT {
        left,
        top,
        right: px(r.end_x()).max(left + 1),
        bottom: px(r.end_y()).max(top + 1),
    };
    Candidate {
        index: 0,
        style: 0x80,
        point: POINT {
            x: left,
            y: exclude.bottom,
        },
        exclude,
    }
}
pub fn place(window: &Window, r: Rect, scale: f32) {
    if let Some(c) = Context::get(window.handle()) {
        let form = candidate(r, scale);
        let inline = Composition {
            style: 2,
            point: POINT {
                x: form.exclude.left,
                y: form.exclude.top,
            },
            area: RECT::default(),
        };
        // SAFETY: both input records live until their synchronous calls return.
        unsafe {
            ImmSetCompositionWindow(c.1, &inline);
            ImmSetCandidateWindow(c.1, &form);
        }
    }
}

/// Empty for a non-editor. Password fields explicitly detach the input context.
#[derive(Clone, Default)]
pub enum Target {
    #[default]
    None,
    Password,
    Field(Inbox),
}
#[derive(Default)]
struct Binding {
    target: RefCell<Target>,
    detached: Cell<Option<isize>>,
}
/// Whether this window has the keyboard. The input context is the thread's, shared by every window of ours: only the one
/// that is typed in may end a composition or say where its candidates stand.
pub fn has_keyboard(window: &Window) -> bool {
    typed_in(window.handle())
}
fn typed_in(w: HWND) -> bool {
    // SAFETY: a comparison only.
    unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() == w }
}
pub struct Session {
    window: HWND,
    waker: Waker,
    binding: Rc<Binding>,
    _kept: Option<Rc<Window>>,
}
impl Session {
    fn finish(&self, q: &Inbox) {
        if typed_in(self.window) {
            complete_context(self.window, q)
        } else {
            q.owner().deliver(Message::Complete)
        }
    }
    pub fn focus(&self, to: Target) {
        let w = self.window;
        let old = self.binding.target.borrow().clone();
        if let Target::Field(q) = old {
            if matches!(&to,Target::Field(t) if q.same(t)) {
                return;
            }
            let open = q.active().is_some();
            self.finish(&q);
            if open && let Target::Field(next) = &to {
                next.retire();
            }
            self.waker.wake();
        }
        let secret = matches!(to, Target::Password);
        *self.binding.target.borrow_mut() = to;
        // SAFETY: only this window, restore exactly the context that was
        // associated before entering the password field.
        unsafe {
            if secret && self.binding.detached.get().is_none() {
                self.binding.detached.set(Some(ImmAssociateContext(w, 0)));
            } else if !secret && let Some(c) = self.binding.detached.take() {
                ImmAssociateContext(w, c);
            }
        }
    }
    pub fn complete(&self) {
        let target = self.binding.target.borrow().clone();
        if let Target::Field(q) = target {
            self.finish(&q);
            self.waker.wake();
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.focus(Target::None);
    }
}

fn request(q: &Inbox, op: usize, lp: LPARAM) -> isize {
    if op == 5 && lp.0 != 0 {
        // SAFETY: IMR_CONFIRMRECONVERTSTRING passes a RECONVERTSTRING and
        // its following buffer. Read the header first, then only dwSize.
        unsafe {
            let ptr = lp.0 as *const u8;
            let size = ptr.cast::<u32>().read_unaligned() as usize;
            if Some(size) != q.offer_size() {
                return 0;
            }
            return q.confirm(std::slice::from_raw_parts(ptr, size)) as isize;
        }
    }
    let Some(feed) = q.feed(op == 4) else {
        return 0;
    };
    let data = feed.bytes();
    if lp.0 != 0 {
        // SAFETY: IMR_RECONVERTSTRING and IMR_DOCUMENTFEED provide a
        // writable record whose declared size is checked before copying.
        unsafe {
            let dst = lp.0 as *mut u8;
            if dst.cast::<u32>().read_unaligned() < data.len() as u32 {
                return 0;
            }
            dst.copy_from_nonoverlapping(data.as_ptr(), data.len());
        }
    }
    data.len() as isize
}

/// Keep this session for the window lifetime, and let it go before the
/// window. The hook never borrows the receiver. The window drains each
/// field on Woken and before routing input.
pub fn attach(window: &Window) -> Session {
    Session {
        window: window.handle(),
        waker: window.waker(),
        binding: bind(window),
        _kept: None,
    }
}

/// The modal lives across loop turns, so the binding must retain the window
/// through its final completion and restoration of the input context.
pub fn attach_dialog(window: Rc<Window>) -> Session {
    let mut session = attach(&window);
    session._kept = Some(window);
    session
}

fn bind(window: &Window) -> Rc<Binding> {
    let w = window.handle();
    let binding = Rc::new(Binding::default());
    let state = binding.clone();
    let wake = window.waker();
    window.answer_with(Box::new(move |m, wp, lp| {
        let target = state.target.borrow().clone();
        if matches!(target, Target::Password) {
            return matches!(
                m,
                WM_IME_STARTCOMPOSITION
                    | WM_IME_COMPOSITION
                    | WM_IME_ENDCOMPOSITION
                    | WM_IME_CHAR
                    | WM_IME_REQUEST
                    | WM_IME_SETCONTEXT
                    | WM_IME_NOTIFY
            )
            .then_some(0);
        }
        let Target::Field(q) = target else {
            return None;
        };
        match m {
            WM_KEYDOWN | WM_IME_KEYDOWN => {
                q.input();
                return None;
            }
            WM_IME_SETCONTEXT => {
                // SAFETY: same message without ISC_SHOWUICOMPOSITIONWINDOW.
                let result = unsafe { DefWindowProcW(w, m, wp, LPARAM(lp.0 & !0x80000000isize)) };
                return Some(result.0);
            }
            WM_IME_STARTCOMPOSITION => q.post(Message::Start),
            WM_IME_ENDCOMPOSITION => q.post(Message::End),
            WM_IME_COMPOSITION if lp.0 == 0 => q.post(Message::Cancel),
            WM_IME_COMPOSITION => {
                let owner = q.owner();
                let data = Context::get(w)?.read(lp.0 as u32);
                if data != Update::default() {
                    owner.deliver(Message::Change(data));
                }
            }
            WM_IME_REQUEST if matches!(wp.0, 4 | 5 | 7) => {
                let result = request(&q, wp.0, lp);
                if wp.0 == 5 && result != 0 {
                    wake.wake();
                }
                return Some(result);
            }
            WM_KILLFOCUS | WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                complete_context(w, &q);
                wake.wake();
                return None;
            }
            _ => return None,
        }
        wake.wake();
        Some(0)
    }));
    binding
}
fn complete_context(w: HWND, q: &Inbox) {
    let owner = q.owner();
    if let Some(c) = Context::get(w) {
        // SAFETY: NI_COMPOSITIONSTR, CPS_COMPLETE, no pointer arguments.
        unsafe {
            ImmNotifyIME(c.1, 0x15, 1, 0);
        }
    }
    owner.deliver(Message::Complete);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclusion_and_feed_units() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let c = candidate(Rect::new(20., 40., 1., 16.), scale);
            assert_eq!(c.point.y, (56. * scale) as i32);
            assert_eq!(c.exclude.left, (20. * scale) as i32);
        }
        let b = Feed {
            text: "😀 한국".into(),
            target: 3..5,
        }
        .bytes();
        assert_eq!(b.len(), 44);
        assert_eq!(b[20], 6);
        assert_eq!(b[24], 2);
    }
    #[test]
    #[ignore = "hidden window under gui_lock"]
    fn password_detaches_and_restores_the_shared_context() {
        use crate::ui::window::{
            Kind,
            tests::{alone, made, send},
        };
        let _lock = alone();
        let (w, _book) = made(Kind::Main, false);
        let session = attach(&w);
        let before = Context::get(w.handle()).map(|c| c.1);
        session.focus(Target::Password);
        assert!(Context::get(w.handle()).is_none());
        assert_eq!(send(&w, WM_IME_CHAR, 0xD55C, 0), 0);
        session.focus(Target::None);
        assert_eq!(Context::get(w.handle()).map(|c| c.1), before);
    }
    #[test]
    #[ignore = "hidden window under gui_lock"]
    fn reconversion_size_and_buffer() {
        use crate::ui::window::{
            Kind,
            tests::{alone, made, send},
        };
        let _lock = alone();
        let (w, _) = made(Kind::Main, false);
        let session = attach(&w);
        let q = Inbox::default();
        q.watch("한", 0..1);
        session.focus(Target::Field(q));
        for op in [4, 7] {
            let size = send(&w, WM_IME_REQUEST, op, 0);
            assert_eq!(size, 36);
            let mut buf = [0u32; 9];
            buf[0] = 36;
            assert_eq!(
                send(&w, WM_IME_REQUEST, op, buf.as_mut_ptr() as isize),
                size
            );
            assert_eq!(buf[8], '한' as u32);
        }
    }
}
