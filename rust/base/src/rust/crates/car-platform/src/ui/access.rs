//! What a screen reader is told of a window drawn by us: UI Automation providers (WINDOW-DESIGN.md 3.8, step W0e).
//!
//! The window says what it holds as plain data ([`Node`], [`Said`]) in the order it is read; the providers answer from
//! the copy kept here and never touch the window's own tree, so a call that comes in the middle of anything finds
//! nothing half changed. One [`Access`] belongs to one window, on that window's thread, and owns all of it:
//!
//! * **Nothing is built until somebody asks.** The window's first WM_GETOBJECT ([`Access::get_object`]) begins it; before
//!   that [`Access::update`] does not even read the tree. After it, a change is compared with what is kept, only what
//!   changed is copied, and only that is told ([`Tale`]: focus, properties, structure, live regions).
//! * **A provider lives on the window's thread.** Windows brings every call of a client there (`UseComThreading`; the
//!   objects are not agile), and an object that is reached from another thread all the same answers as one that is gone.
//! * **What is gone says so.** A provider holds the key of its element, never the element: once the element, or the
//!   window, is gone, every call answers UIA_E_ELEMENTNOTAVAILABLE for as long as a client keeps the object.
//! * **What a client asks for is not done here.** It is queued ([`Access::take_requests`]) and the window is sent one
//!   message of its own; its router then does what the pointer or the key would have done.
//!
//! The objects are ours and not `accesskit_windows`' (the prototype's): that crate's providers are free-threaded, are
//! never disconnected from a client that keeps them, and tell no structure changes, all three of which this step has
//! to do; and it is not in the lock, while the `windows` crate is.

pub mod document;
mod events;
mod patterns;
#[cfg(any(test, feature = "access-probe"))]
pub mod probe;
mod provider;
mod text;
mod told;

use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Globalization::{LOCALE_ALLOW_NEUTRAL_NAMES, LocaleNameToLCID};
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, UiaClientsAreListening, UiaDisconnectProvider,
    UiaReturnRawElementProvider, UiaRootObjectId,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Interface, Weak};

use super::{Apartment, Drawn, Pixels};
pub use events::Popup;
use events::Tale;
use provider::Provider;

/// Which element: the same number for as long as it lives, and never another's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(pub u64);

/// What kind of thing it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Role {
    /// It holds others and is nothing itself: a card, a row of a page.
    #[default]
    Group,
    Window,
    Dialog,
    /// A page, or a part of one, that scrolls.
    Page,
    Text,
    /// A line that names what follows it: how deep, 1 to 9.
    Heading(u8),
    /// A picture that says something: the status light.
    Image,
    Button,
    Link,
    /// A setting that is on or off. The same as `Check` to Windows, as the C# window's is.
    Switch,
    /// An item picked in a list.
    Check,
    /// One of a few of which one is chosen.
    Radio,
    Tabs,
    Tab,
    List,
    Row,
    Combo,
    Edit,
    /// A number to be typed or stepped.
    Number,
    Progress,
    Menu,
    MenuItem,
    Separator,
    /// The card that shows while the pointer rests on something.
    Tip,
}

/// Whether what it holds can be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Open,
    ReadOnly,
}

/// What it holds beside its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Value<'a> {
    #[default]
    None,
    Text(Cow<'a, str>, Edit),
    /// A password: that it is one, and nothing of it.
    Secret,
    Range {
        at: f64,
        least: f64,
        most: f64,
        step: f64,
        edit: Edit,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    On,
    Off,
    /// Some of what it stands for is on.
    Mixed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Open,
    Closed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Chosen {
    Yes,
    No,
}

/// Whether it can be used at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ready {
    #[default]
    Yes,
    /// It is there, and greyed.
    No,
}

/// Whether the keyboard can stand on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Never,
    Can,
}

/// Whether a change of its name is read out although the reader is somewhere else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Live {
    #[default]
    Off,
    /// When the reader comes to rest.
    Polite,
    /// At once.
    Now,
}

/// What one element is, does and says. Each `Option` is a way to use it: None where there is none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said<'a> {
    pub role: Role,
    /// The words as they were given: nothing that is only for the screen is in them.
    pub name: Cow<'a, str>,
    /// A sentence more, read after the name.
    pub help: Cow<'a, str>,
    pub item_status: Cow<'a, str>,
    pub value: Value<'a>,
    pub press: Option<Press>,
    pub checked: Option<Checked>,
    pub opened: Option<Opened>,
    pub chosen: Option<Chosen>,
    pub ready: Ready,
    pub focus: Focus,
    pub live: Live,
    /// Retain the current value for queries without announcing each clock tick.
    pub quiet_value: bool,
    pub text: Option<Rc<document::Document>>,
    /// Which it is of how many, from 0, where those beside it that nobody sees are not told of.
    pub place: Option<(usize, usize)>,
}

/// It does something when it is pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press;

impl<'a> Said<'a> {
    pub fn new(role: Role, name: &'a str) -> Said<'a> {
        Said {
            role,
            name: Cow::Borrowed(name),
            ..Said::default()
        }
    }

    /// Whether it says nothing to anybody: a box that only holds others.
    pub fn is_silent(&self) -> bool {
        matches!(self.role, Role::Group | Role::Text | Role::Heading(_))
            && self.name.is_empty()
            && self.value == Value::None
            && !self.can_act()
    }

    /// Whether somebody can do something with it.
    pub fn can_act(&self) -> bool {
        self.press.is_some()
            || self.checked.is_some()
            || self.opened.is_some()
            || self.chosen.is_some()
            || matches!(
                self.value,
                Value::Secret
                    | Value::Text(_, Edit::Open)
                    | Value::Range {
                        edit: Edit::Open,
                        ..
                    }
            )
    }

    /// Virtual entries can originate in a briefly borrowed control.
    pub fn into_owned(self) -> Said<'static> {
        let owned = |text: Cow<'_, str>| Cow::Owned(text.into_owned());
        Said {
            role: self.role,
            name: owned(self.name),
            help: owned(self.help),
            item_status: owned(self.item_status),
            value: match self.value {
                Value::None => Value::None,
                Value::Text(text, edit) => Value::Text(owned(text), edit),
                Value::Secret => Value::Secret,
                Value::Range {
                    at,
                    least,
                    most,
                    step,
                    edit,
                } => Value::Range {
                    at,
                    least,
                    most,
                    step,
                    edit,
                },
            },
            press: self.press,
            checked: self.checked,
            opened: self.opened,
            chosen: self.chosen,
            ready: self.ready,
            focus: self.focus,
            live: self.live,
            quiet_value: self.quiet_value,
            text: self.text,
            place: self.place,
        }
    }
}

/// How much of a page shows, and where in it, each a part of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scroll {
    /// 0 at the top, 1 at the end.
    pub at: f64,
    /// What shows of the whole.
    pub view: f64,
}

/// One element, where it stands and what holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node<'a> {
    pub key: Key,
    /// None for the window itself, which comes first.
    pub parent: Option<Key>,
    pub said: Said<'a>,
    /// In the window's client area, as it stands there: a page read from the right is already turned.
    pub at: Pixels,
    /// What of it the pages that hold it show; empty for something scrolled away.
    pub shown: Pixels,
    pub scroll: Option<Scroll>,
}

/// How far a page is asked to move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    PageBack,
    LineBack,
    LineOn,
    PageOn,
}

/// What a client asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Press,
    Toggle,
    Choose,
    Open,
    Close,
    /// Put the keyboard on it.
    Focus,
    /// Scroll the pages that hold it until it shows.
    Show,
    Write(String),
    SelectText(std::ops::Range<usize>),
    ShowText(std::ops::Range<usize>, bool),
    Set(f64),
    /// 0 for the top, 1 for the end.
    ScrollTo(f64),
    ScrollBy(Step),
}

/// What a client asked for, and of which element.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub key: Key,
    pub act: Act,
}

/// How many requests wait at most; a client that asks for more is told that it cannot be done now.
const WAITING: usize = 64;

/// An element as it is kept.
struct Kept {
    node: Node<'static>,
    parent: Option<usize>,
    children: Vec<usize>,
}

/// What was last said of the window.
#[derive(Default)]
struct Model {
    kept: Vec<Kept>,
    places: HashMap<Key, usize>,
    focus: Option<Key>,
}

impl Model {
    fn get(&self, key: Key) -> Option<&Kept> {
        self.kept.get(*self.places.get(&key)?)
    }

    fn root(&self) -> Option<Key> {
        self.kept.first().map(|each| each.node.key)
    }

    /// Every element that holds the one at `place`, from the nearest.
    fn holders(&self, place: usize) -> impl Iterator<Item = &Kept> {
        std::iter::successors(self.kept[place].parent, |each| self.kept[*each].parent)
            .map(|each| &self.kept[each])
    }
}

/// Puts this thread into its COM apartment for as long as it lives. Windows brings a client's calls to the thread through
/// it and without one takes no provider at all. It is never left: a thread that left it with its last window and came
/// back with the next made Windows, now and then, tell clients of no window's parts any more, those of other threads
/// included, until the process ended. Windows lets go of it with the thread.
fn settle() -> Drawn<()> {
    thread_local!(static SETTLED: Cell<bool> = const { Cell::new(false) });
    if !SETTLED.get() {
        std::mem::forget(Apartment::enter()?);
        SETTLED.set(true);
    }
    Ok(())
}

/// What a window's providers answer from. It outlives the window for as long as a client keeps one of them.
struct Shared {
    /// The window; none once it is closed, and from then on every provider answers that it is gone.
    window: Cell<Option<HWND>>,
    /// The window's own message that says requests wait.
    wake: u32,
    culture: i32,
    model: RefCell<Model>,
    waiting: RefCell<Vec<Request>>,
    /// The providers clients hold, so that one element has one object and all can be let go of.
    made: RefCell<HashMap<Key, Weak<IRawElementProviderSimple>>>,
    living: Living,
}

impl Shared {
    fn provider(self: &Rc<Self>, key: Key) -> IRawElementProviderSimple {
        let found = self.made.borrow().get(&key).and_then(Weak::upgrade);
        if let Some(found) = found {
            return found;
        }
        let new: IRawElementProviderSimple = Provider::new(self, key).into();
        let mut made = self.made.borrow_mut();
        // What a client let go of on another thread is still listed: it goes as the list grows, so that it is never much
        // longer than what lives.
        if made.len() >= 64 && made.len() >= 2 * self.living.count() {
            made.retain(|_, each| each.upgrade().is_some());
        }
        if let Ok(weak) = new.downgrade() {
            made.insert(key, weak);
        }
        new
    }

    /// What was made for `key` has gone. Left for the next sweep where the list is being read.
    fn forget(&self, key: Key) {
        if let Ok(mut made) = self.made.try_borrow_mut()
            && made.get(&key).is_some_and(|each| each.upgrade().is_none())
        {
            made.remove(&key);
        }
    }

    fn ask(&self, request: Request) -> bool {
        let Some(window) = self.window.get() else {
            return false;
        };
        let mut waiting = self.waiting.borrow_mut();
        if waiting.len() >= WAITING {
            return false;
        }
        waiting.push(request);
        drop(waiting);
        // SAFETY: a message with no pointer in it, to a window of this thread; one that was destroyed meanwhile is
        // refused by Windows.
        let told = unsafe { PostMessageW(Some(window), self.wake, WPARAM(0), LPARAM(0)) }.is_ok();
        if !told {
            // The client hears that it cannot be done, so nobody does it later.
            self.waiting.borrow_mut().pop();
        }
        told
    }
}

/// How many provider objects of one window live, wherever they are held. It can be asked after the window is gone.
#[derive(Clone, Default)]
pub struct Living(Arc<AtomicUsize>);

impl Living {
    pub fn count(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

/// The access tree of one window. It is dropped with the window, or closed before ([`Access::close`]).
pub struct Access {
    shared: Rc<Shared>,
    /// Whether anybody ever asked: from then on the tree is kept.
    asked: Cell<bool>,
    /// Whether Windows was ever handed a provider of this window, hidden since or not: it is told when the window goes.
    handed: Cell<bool>,
}

impl Access {
    /// For the window `window` (its HWND, of this thread), whose words are in `language`. `wake` is the message, one of
    /// the window's own (WM_APP and up), it is posted when a client asked for something.
    pub fn new(window: isize, wake: u32, language: &str) -> Drawn<Access> {
        settle()?;
        // SAFETY: a string of this frame; an unknown name answers 0.
        let culture = unsafe {
            LocaleNameToLCID(&HSTRING::from(language), LOCALE_ALLOW_NEUTRAL_NAMES).cast_signed()
        };
        Ok(Access {
            shared: Rc::new(Shared {
                window: Cell::new(Some(HWND(window as *mut _))),
                wake,
                culture,
                model: RefCell::default(),
                waiting: RefCell::default(),
                made: RefCell::default(),
                living: Living::default(),
            }),
            asked: Cell::new(false),
            handed: Cell::new(false),
        })
    }

    /// Whether anybody has asked for the tree, so that a change has to be told.
    pub fn is_asked(&self) -> bool {
        self.asked.get() && self.shared.window.get().is_some()
    }

    /// The window's answer to WM_GETOBJECT: None where the question is not ours, which goes to DefWindowProc. `read`
    /// gives the elements and which one has the keyboard; it is asked only when nothing is kept yet.
    pub fn get_object<'a, I>(
        &self,
        wparam: usize,
        lparam: isize,
        read: impl FnOnce() -> (I, Option<Key>),
    ) -> Option<isize>
    where
        I: IntoIterator<Item = Node<'a>>,
    {
        // The high half of the number is not said to be the sign's.
        if lparam as i32 != UiaRootObjectId {
            return None;
        }
        let window = self.shared.window.get()?;
        self.asked.set(true);
        self.handed.set(true);
        if self.shared.model.borrow().kept.is_empty() {
            let (nodes, focus) = read();
            self.keep(nodes, focus);
        }
        let root = self.shared.model.borrow().root()?;
        let root = self.shared.provider(root);
        // SAFETY: the message's own numbers, on the window's thread, with an object this frame holds; no borrow of ours
        // is open while Windows may call back.
        let answer =
            unsafe { UiaReturnRawElementProvider(window, WPARAM(wparam), LPARAM(lparam), &root) };
        Some(answer.0)
    }

    /// The window is otherwise than it was: what changed is kept, and told to whoever listens. Nothing is read when
    /// nobody ever asked.
    pub fn update<'a, I>(&self, read: impl FnOnce() -> (I, Option<Key>))
    where
        I: IntoIterator<Item = Node<'a>>,
    {
        if !self.is_asked() {
            return;
        }
        let (nodes, focus) = read();
        let tales = self.keep(nodes, focus);
        // SAFETY: a plain question.
        if !tales.is_empty() && unsafe { UiaClientsAreListening() }.as_bool() {
            for tale in tales {
                tale.tell(&self.shared);
            }
        }
    }

    fn keep<'a>(&self, nodes: impl IntoIterator<Item = Node<'a>>, focus: Option<Key>) -> Vec<Tale> {
        let mut model = self.shared.model.borrow_mut();
        let (next, tales) = events::replaced(std::mem::take(&mut *model), nodes, focus);
        *model = next;
        tales
    }

    /// One popup transition. A listening client can need the first opening
    /// before it ever sends WM_GETOBJECT. A closing always uses the old tree.
    pub fn popup<'a>(&self, event: Popup, nodes: &[Node<'a>], focus: Option<Key>) {
        if self.shared.window.get().is_none() {
            return;
        }
        if matches!(event, Popup::MenuOpened(_) | Popup::TipOpened(_)) {
            // SAFETY: asks only whether UI Automation has any clients.
            if unsafe { UiaClientsAreListening() }.as_bool() {
                self.asked.set(true);
                self.update(|| (nodes.iter().cloned(), focus));
            }
        }
        event.tell(&self.shared);
    }

    /// What clients asked for since this was last called, in order.
    pub fn take_requests(&self) -> Vec<Request> {
        std::mem::take(&mut self.shared.waiting.borrow_mut())
    }

    /// A handle to the count of this window's living providers.
    pub fn living(&self) -> Living {
        self.shared.living.clone()
    }

    /// The window is hidden: nothing is kept until somebody asks again. What a client holds answers that it is gone.
    pub fn forget(&self) {
        self.asked.set(false);
        self.let_go();
    }

    /// The window goes (WM_DESTROY): Windows is told to let go of every provider, and what a client keeps all the same
    /// answers that it is gone.
    pub fn close(&self) {
        let Some(window) = self.shared.window.get() else {
            return;
        };
        if self.asked.get() || self.handed.get() {
            // SAFETY: the documented way to say that this window has no provider any more: no message's numbers, no
            // object.
            unsafe {
                UiaReturnRawElementProvider(
                    window,
                    WPARAM(0),
                    LPARAM(0),
                    None::<&IRawElementProviderSimple>,
                )
            };
        }
        self.let_go();
        self.shared.window.take();
    }

    /// Windows finds what it is to let go of by asking it who it is, so what is kept goes last.
    fn let_go(&self) {
        let made = self.shared.made.take();
        for provider in made.into_values().filter_map(|each| each.upgrade()) {
            // SAFETY: an object this frame holds, on its own thread. One no client ever had is refused, which changes
            // nothing.
            let _ = unsafe { UiaDisconnectProvider(&provider) };
        }
        *self.shared.model.borrow_mut() = Model::default();
        self.shared.waiting.borrow_mut().clear();
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests;
