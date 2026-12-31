//! A small layered surface on the host STA. No inner message loop and no
//! application callbacks under a borrow, including during provider calls.
use super::*;
use crate::ui::{
    access::{Access, Key, Node, Popup, Request},
    edge::layer::Picture,
};
use std::{cell::Cell, rc::Rc};
use windows::Win32::UI::{
    Controls::WM_MOUSELEAVE,
    Input::KeyboardAndMouse::{SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Menu,
    Child,
    Tip,
    Popup,
    Card,
}
#[derive(Debug, PartialEq, Eq)]
pub enum Input {
    Move((i32, i32)),
    Leave,
    Button {
        point: (i32, i32),
        right: bool,
        down: bool,
    },
    Key(u32),
    BackTab,
    Context,
    ContextAt(i32, i32),
    Screen,
    Letter(char),
    Dismiss,
    Lost {
        to_owner: bool,
    },
    Settings,
    Hide,
}
const WAKE: u32 = WM_APP + 3;
type Tree = (Vec<Node<'static>>, Option<Key>);
struct State {
    hwnd: HWND,
    owner: Option<HWND>,
    kind: Kind,
    messages: RefCell<VecDeque<Input>>,
    access: Option<Access>,
    tree: RefCell<Tree>,
    shown: Cell<bool>,
    closing: Cell<bool>,
    body: Cell<Option<Pixels>>,
    plain: RefCell<Option<plain::Plain>>,
}

fn input(msg: u32, w: usize, l: isize, owner: Option<HWND>) -> Option<Input> {
    let point = (l as i16 as i32, (l >> 16) as i16 as i32);
    Some(match msg {
        WM_MOUSEMOVE => Input::Move(point),
        WM_MOUSELEAVE => Input::Leave,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => Input::Button {
            point,
            right: matches!(msg, WM_RBUTTONDOWN | WM_RBUTTONUP),
            down: matches!(msg, WM_LBUTTONDOWN | WM_RBUTTONDOWN),
        },
        WM_KEYDOWN if matches!(w, 13 | 32) && l & (1 << 30) != 0 => return None,
        WM_KEYDOWN => Input::Key(w as u32),
        WM_SYSKEYDOWN if matches!(w, 0x12 | 0x79) => Input::Dismiss,
        WM_CHAR => Input::Letter(char::from_u32(w as u16 as u32)?),
        WM_CLOSE | WM_CANCELMODE => Input::Dismiss,
        WM_ACTIVATE if w as u16 == 0 => Input::Lost {
            to_owner: owner.is_some_and(|v| v.0 as isize == l),
        },
        WM_ACTIVATEAPP if w == 0 => Input::Lost { to_owner: false },
        WM_SYSCOLORCHANGE | WM_SETTINGCHANGE | WM_THEMECHANGED => Input::Settings,
        WM_DISPLAYCHANGE | WM_DPICHANGED => Input::Hide,
        WM_POWERBROADCAST if matches!(w, 4 | 7 | 18) => Input::Hide,
        _ => return None,
    })
}
thread_local! { static WINDOWS:RefCell<Vec<Rc<State>>>=const{RefCell::new(Vec::new())}; }

fn popup_key(key: usize, flags: isize, shift: impl Fn() -> bool) -> Option<Input> {
    match key {
        13 | 32 if flags & (1 << 30) != 0 => None,
        9 if shift() => Some(Input::BackTab),
        0x5d => Some(Input::Context),
        0x79 if shift() => Some(Input::Context),
        _ => Some(Input::Key(key as u32)),
    }
}
unsafe extern "system" fn receive(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    car_machine::caught::catch(|| {
        let found = WINDOWS.with_borrow(|all| all.iter().find(|s| s.hwnd == hwnd).cloned());
        if let Some(s) = found {
            match msg {
                WM_PAINT if s.plain.borrow().is_some() => {
                    plain::Plain::paint(hwnd, &s.plain);
                    return LRESULT(0);
                }
                WM_NCHITTEST
                    if s.body.get().is_some_and(|r| {
                        let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
                        x < r.x || y < r.y || x >= r.x + r.w || y >= r.y + r.h
                    }) =>
                {
                    return LRESULT(-1);
                }
                WM_GETOBJECT => {
                    if let Some(a) = &s.access
                        && let Some(v) = a.get_object(w.0, l.0, || s.tree.borrow().clone())
                    {
                        return LRESULT(v);
                    }
                }
                WM_NCHITTEST if s.kind == Kind::Tip || s.closing.get() => return LRESULT(-1),
                WM_MOUSEACTIVATE if !matches!(s.kind, Kind::Menu | Kind::Popup) => {
                    return LRESULT(3);
                }
                // The first lay may move to a different monitor from the
                // creation point. No visible tip needs hiding at that time.
                WM_DPICHANGED if !s.shown.get() => return LRESULT(0),
                WAKE => return LRESULT(0),
                WM_MOUSEMOVE if s.kind != Kind::Tip => {
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        ..Default::default()
                    };
                    // SAFETY: the current window, and storage through the call.
                    let _ = unsafe { TrackMouseEvent(&mut t) };
                }
                _ => {}
            }
            let event = match (s.kind, msg) {
                (Kind::Popup, WM_KEYDOWN) => popup_key(w.0, l.0, shift_down),
                (Kind::Popup, WM_CONTEXTMENU) if l.0 as i32 == -1 => Some(Input::Context),
                (Kind::Popup, WM_CONTEXTMENU) => Some(Input::ContextAt(
                    l.0 as i16 as i32,
                    (l.0 >> 16) as i16 as i32,
                )),
                (Kind::Popup | Kind::Card, WM_DPICHANGED | WM_DISPLAYCHANGE) => Some(Input::Screen),
                (Kind::Popup, WM_ACTIVATE)
                    if w.0 as u16 == 0
                        && WINDOWS.with_borrow(|all| {
                            all.iter().any(|other| {
                                other.hwnd.0 as isize == l.0 && other.kind == Kind::Menu
                            })
                        }) =>
                {
                    return LRESULT(0);
                }
                _ => input(msg, w.0, l.0, s.owner),
            };
            if let Some(event) = event {
                let mut queue = s.messages.borrow_mut();
                if matches!(event, Input::Move(_)) && matches!(queue.back(), Some(Input::Move(_))) {
                    queue.pop_back();
                }
                queue.push_back(event);
                return LRESULT(isize::from(msg == WM_POWERBROADCAST));
            }
        }
        // SAFETY: the arguments of the message as received.
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    })
    .unwrap_or_default()
}

fn shift_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    // SAFETY: query of a virtual key on this thread.
    unsafe { GetKeyState(VK_SHIFT.0.into()) < 0 }
}

/// The window that has the keyboard.
fn front() -> HWND {
    #[cfg(feature = "repeat-probe")]
    if let Some(front) = crate::ui::elsewhere::front() {
        return HWND(front as *mut _);
    }
    // SAFETY: a question without a parameter.
    unsafe { GetForegroundWindow() }
}

pub fn delay() -> std::time::Duration {
    let mut ms = 400u32;
    // SAFETY: SPI_GETMENUSHOWDELAY writes one DWORD.
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETMENUSHOWDELAY,
            0,
            Some(std::ptr::from_mut(&mut ms).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    std::time::Duration::from_millis(ms.max(1).into())
}

struct Class {
    name: HSTRING,
    instance: HINSTANCE,
}
impl Drop for Class {
    fn drop(&mut self) {
        // SAFETY: this registration belongs to this instance.
        let _ = unsafe { UnregisterClassW(&self.name, Some(self.instance)) };
    }
}
pub struct Layer {
    state: Rc<State>,
    _class: Class,
}
impl Layer {
    /// A row menu may return focus to its invoker on explicit dismissal.
    pub fn new(kind: Kind, title: &str, language: &str, remember_front: bool) -> Drawn<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let class_type = if kind == Kind::Tip { "Tip" } else { "Menu" };
        let class_type = match kind {
            Kind::Popup => "Popup",
            Kind::Card => "Card",
            _ => class_type,
        };
        let name = HSTRING::from(format!(
            car_machine::product_text!(window_class),
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
            class_type = class_type
        ));
        let _dpi = PerMonitor::enter();
        // SAFETY: unique class, static procedure, borrowed arrow cursor. The
        // window is destroyed on this thread before its class is released.
        unsafe {
            let instance = GetModuleHandleW(None).step("GetModuleHandleW")?.into();
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                hInstance: instance,
                lpszClassName: windows::core::PCWSTR(name.as_ptr()),
                lpfnWndProc: Some(receive),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(windows::core::Error::from_thread()).step("RegisterClassExW");
            }
            let registration = Class { name, instance };
            let mut style = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
            if !matches!(kind, Kind::Menu | Kind::Popup) {
                style |= WS_EX_NOACTIVATE
            }
            if kind == Kind::Tip {
                style |= WS_EX_TRANSPARENT
            }
            let owner = remember_front.then(front).filter(|w| !w.0.is_null());
            let hwnd = CreateWindowExW(
                style,
                &registration.name,
                &HSTRING::from(title),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .step("CreateWindowExW")?;
            let state = Rc::new(State {
                hwnd,
                owner,
                kind,
                messages: RefCell::default(),
                access: Access::new(hwnd.0 as isize, WAKE, language).ok(),
                tree: RefCell::default(),
                shown: Cell::new(false),
                closing: Cell::new(false),
                body: Cell::new(None),
                plain: RefCell::default(),
            });
            WINDOWS.with_borrow_mut(|all| all.push(state.clone()));
            Ok(Self {
                state,
                _class: registration,
            })
        }
    }
    /// The shadow is part of the same picture but is never a hit target.
    pub fn body(&self, screen: Pixels) {
        self.state.body.set(Some(screen))
    }
    pub fn take(&self) -> VecDeque<Input> {
        self.state.messages.take()
    }
    pub fn requests(&self) -> Vec<Request> {
        self.state
            .access
            .as_ref()
            .map(Access::take_requests)
            .unwrap_or_default()
    }
    pub fn update(&self, nodes: Vec<Node<'static>>, focus: Option<Key>) {
        let s = &self.state;
        if let Some(a) = &s.access {
            s.tree.replace((nodes, focus));
            a.update(|| s.tree.borrow().clone());
        }
    }
    fn tell(&self, opening: bool) {
        let s = &self.state;
        if let Some(a) = &s.access {
            let (nodes, focus) = s.tree.borrow().clone();
            if let Some(root) = nodes.first() {
                let k = root.key;
                let event = match (s.kind, opening) {
                    (Kind::Popup | Kind::Card, _) => return,
                    (Kind::Tip, true) => Popup::TipOpened(k),
                    (Kind::Tip, false) => Popup::TipClosed(k),
                    (_, true) => Popup::MenuOpened(k),
                    (_, false) => Popup::MenuClosed(k),
                };
                a.popup(event, &nodes, focus);
            }
        }
    }
    pub fn show(&self, picture: &Picture, at: (i32, i32), alpha: u8) -> Drawn<()> {
        let _dpi = PerMonitor::enter();
        let s = &self.state;
        picture.lay(s.hwnd, at, alpha)?;
        self.reveal()
    }
    /// Only the popup has the plain window path.
    pub fn plain_popup(
        &self,
        picture: &mut Picture,
        at: (i32, i32),
        canvas: crate::ui::Colour,
        dark: bool,
    ) -> Drawn<bool> {
        let _dpi = PerMonitor::enter();
        let s = &self.state;
        if s.kind != Kind::Popup {
            return Err(crate::ui::DrawError {
                step: "plain popup",
                code: 0,
            });
        }
        s.body.set(None);
        plain::Plain::put(s.hwnd, &s.plain, picture, at, canvas, dark)?;
        self.reveal()?;
        // SAFETY: invalidation only schedules WM_PAINT. Paint this live HWND
        // now, without holding the bitmap borrow across the window procedure.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::UpdateWindow(s.hwnd);
        }
        Ok(s.plain.borrow().as_ref().is_some_and(|p| p.copied))
    }
    fn reveal(&self) -> Drawn<()> {
        let s = &self.state;
        if !s.shown.replace(true) {
            // SAFETY: first picture in place. Only the root takes focus.
            unsafe {
                if matches!(s.kind, Kind::Menu | Kind::Popup) {
                    let _ = ShowWindow(s.hwnd, SW_SHOW);
                    let _ = SetForegroundWindow(s.hwnd);
                    let _ = SetFocus(Some(s.hwnd));
                    if s.kind == Kind::Menu && front() != s.hwnd {
                        s.shown.set(false);
                        return Err(crate::ui::DrawError {
                            step: "SetForegroundWindow",
                            code: 0,
                        });
                    }
                } else {
                    let _ = ShowWindow(s.hwnd, SW_SHOWNOACTIVATE);
                }
            }
            self.tell(true)
        }
        Ok(())
    }
    pub fn hide_card(&self) {
        let s = &self.state;
        if s.kind == Kind::Card && s.shown.replace(false) {
            self.tell(false);
            // SAFETY: the layer owns this window on the calling thread.
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_HIDE);
            }
        }
    }
    pub fn closing(&self, restore: bool) {
        let s = &self.state;
        if s.shown.get() && !s.closing.replace(true) {
            self.tell(false);
            if restore && let Some(owner) = s.owner {
                // SAFETY: do not take focus back after a switch to another app.
                unsafe {
                    if front() == s.hwnd {
                        let _ = SetForegroundWindow(owner);
                    }
                }
            }
        }
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        self.closing(false);
        let s = &self.state;
        if let Some(a) = &s.access {
            a.close()
        }
        WINDOWS.with_borrow_mut(|all| all.retain(|v| v.hwnd != s.hwnd));
        // SAFETY: Rc confines ownership to the creating thread.
        let _ = unsafe { DestroyWindow(s.hwnd) };
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_activations_are_ignored_but_traversal_and_context_work() {
        for key in [13, 32] {
            assert_eq!(popup_key(key, 0, || false), Some(Input::Key(key as u32)));
            assert_eq!(popup_key(key, 1 << 30, || false), None);
        }
        assert_eq!(popup_key(9, 1 << 30, || true), Some(Input::BackTab));
        assert_eq!(popup_key(0x79, 0, || true), Some(Input::Context));
        assert_eq!(popup_key(0x5d, 0, || false), Some(Input::Context));
    }
    #[test]
    fn tray_menu_repeat_cannot_choose_the_first_child() {
        assert_eq!(input(WM_KEYDOWN, 13, 0, None), Some(Input::Key(13)));
        assert_eq!(input(WM_KEYDOWN, 13, 1 << 30, None), None);
        assert_eq!(input(WM_KEYDOWN, 40, 1 << 30, None), Some(Input::Key(40)));
    }

    #[test]
    fn negative_points_cancel_and_resume_are_preserved() {
        assert_eq!(
            input(WM_RBUTTONUP, 0, 0xfffe_ffff, None),
            Some(Input::Button {
                point: (-1, -2),
                right: true,
                down: false
            })
        );
        assert_eq!(input(WM_SYSKEYDOWN, 0x12, 0, None), Some(Input::Dismiss));
        assert_eq!(input(WM_POWERBROADCAST, 18, 0, None), Some(Input::Hide));
        assert_eq!(input(WM_ACTIVATE, 1, 0, None), None);
    }
    #[test]
    #[ignore = "hidden layered HWNDs only, under gui_lock"]
    fn retained_provider_loses_its_card_window_on_close() {
        destroyed(Kind::Card)
    }
    #[test]
    #[ignore = "hidden layered HWNDs only, under gui_lock"]
    fn closing_a_popup_leaves_no_window_for_windows_to_restore() {
        destroyed(Kind::Popup)
    }
    fn destroyed(kind: Kind) {
        let layer = Layer::new(kind, "Example", "en", false).unwrap();
        let state = layer.state.clone();
        let access = state.access.as_ref().unwrap();
        drop(layer);
        assert_eq!(
            access.get_object(0, -25, || -> (Vec<Node<'static>>, Option<Key>) {
                panic!("read closed layer")
            }),
            None
        );
        assert!(!WINDOWS.with_borrow(|all| all.iter().any(|s| s.hwnd == state.hwnd)));
        // SAFETY: query only, a destroyed handle must not be a window.
        assert!(!unsafe { IsWindow(Some(state.hwnd)) }.as_bool());
    }
    #[test]
    #[ignore = "hidden layered HWNDs only, under gui_lock"]
    fn layers_start_hidden_and_drop_their_classes() {
        for k in [Kind::Menu, Kind::Child, Kind::Tip, Kind::Popup, Kind::Card] {
            let layer = Layer::new(k, "Example", "en", false).unwrap();
            assert!(!layer.state.shown.get());
        }
    }
}
