//! One element as UI Automation asks for it. The object holds a key and the way home, and nothing else: every answer is
//! read from what is kept at that moment.

use std::mem::ManuallyDrop;
use std::rc::Rc;
use std::thread::ThreadId;

use windows::Win32::Foundation::{E_UNEXPECTED, HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayDestroy, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARENUM, VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::*;
use windows::core::{Error, HRESULT, IUnknown, IUnknownImpl, Interface, Result, implement};

use super::told::{PLACED, is_empty, placed, property};
use super::{
    Act, Focus, Kept, Key, Living, Model, Node, Ready, Request, Role, Said, Shared, Value,
};
use crate::ui::{Pixels, Point};

pub(super) fn gone() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}

pub(super) fn cannot() -> Error {
    Error::from_hresult(HRESULT(UIA_E_INVALIDOPERATION as i32))
}

/// Success with nothing to give: Windows zeroes the answer before it asks.
pub(super) fn nothing() -> Error {
    Error::empty()
}

/// What only its own thread may touch. From another one it is as if it were not there; dropped there, it is left where
/// it is rather than counted down by the wrong thread.
struct Home<T> {
    thread: ThreadId,
    held: ManuallyDrop<Rc<T>>,
}

impl<T> Home<T> {
    fn new(held: Rc<T>) -> Home<T> {
        Home {
            thread: std::thread::current().id(),
            held: ManuallyDrop::new(held),
        }
    }

    fn get(&self) -> Option<&Rc<T>> {
        (std::thread::current().id() == self.thread).then_some(&self.held)
    }
}

impl<T> Drop for Home<T> {
    fn drop(&mut self) {
        if std::thread::current().id() == self.thread {
            // SAFETY: dropped once, here, and never used after.
            unsafe { ManuallyDrop::drop(&mut self.held) };
        }
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot,
    IInvokeProvider,
    IToggleProvider,
    IValueProvider,
    ITextProvider,
    IRangeValueProvider,
    ISelectionProvider,
    ISelectionItemProvider,
    IExpandCollapseProvider,
    IScrollProvider,
    IScrollItemProvider,
    Agile = false
)]
pub(super) struct Provider {
    home: Home<Shared>,
    key: Key,
    living: Living,
}

impl Provider {
    pub(super) fn new(shared: &Rc<Shared>, key: Key) -> Provider {
        shared
            .living
            .0
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Provider {
            home: Home::new(shared.clone()),
            key,
            living: shared.living.clone(),
        }
    }

    /// Every answer goes through here: an element that is gone, a window that is closed and a thread that is not the
    /// window's all say the same, and a panic of ours stops here (D15). `answer` calls nothing of Windows' that could
    /// call back: what is kept is lent to it.
    pub(super) fn ask<R>(
        &self,
        answer: impl FnOnce(&Rc<Shared>, &Model, usize) -> Result<R>,
    ) -> Result<R> {
        car_machine::caught::caught(
            || {
                let shared = self.home.get().ok_or_else(gone)?;
                shared.window.get().ok_or_else(gone)?;
                let model = shared.model.borrow();
                let place = *model.places.get(&self.key).ok_or_else(gone)?;
                answer(shared, &model, place)
            },
            |_| Error::from_hresult(E_UNEXPECTED),
        )
    }

    pub(super) fn node<R>(&self, answer: impl FnOnce(&Node<'static>) -> Result<R>) -> Result<R> {
        self.ask(|_, model, place| answer(&model.kept[place].node))
    }

    /// Leaves `act` for the window, where `may` says that the element does such a thing at all.
    pub(super) fn act(&self, act: Act, may: impl FnOnce(&Said<'_>) -> bool) -> Result<()> {
        let shared = self.ask(|shared, model, place| {
            let said = &model.kept[place].node.said;
            if !may(said) {
                return Err(cannot());
            }
            if said.ready == Ready::No {
                return Err(Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTENABLED as i32)));
            }
            Ok(shared.clone())
        })?;
        let key = self.key;
        if shared.ask(Request { key, act }) {
            Ok(())
        } else {
            Err(cannot())
        }
    }

    /// Asks for it to be scrolled to, which something greyed can be all the same.
    pub(super) fn show(&self) -> Result<()> {
        let shared = self.ask(|shared, model, place| {
            if model.holders(place).any(scrolls) {
                Ok(shared.clone())
            } else {
                Err(cannot())
            }
        })?;
        let (key, act) = (self.key, Act::Show);
        if shared.ask(Request { key, act }) {
            Ok(())
        } else {
            Err(cannot())
        }
    }

    fn fragment(
        shared: &Rc<Shared>,
        model: &Model,
        place: usize,
    ) -> Result<IRawElementProviderFragment> {
        shared.provider(model.kept[place].node.key).cast()
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        self.living
            .0
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
        // Nor is it remembered: a window that stays open for days tells a client of something every few seconds.
        if let Some(shared) = self.home.get() {
            shared.forget(self.key);
        }
    }
}

/// Which element chooses among others: one that holds some that can be chosen.
fn chooses(model: &Model, place: usize) -> bool {
    model.kept[place]
        .children
        .iter()
        .any(|child| model.kept[*child].node.said.chosen.is_some())
}

/// Its place among those of its kind beside it, and how many they are.
fn numbered(model: &Model, place: usize) -> Option<(i32, i32)> {
    let each = &model.kept[place];
    let role = each.node.said.role;
    if !matches!(role, Role::Tab | Role::Radio | Role::Row | Role::MenuItem) {
        return None;
    }
    if let Some((at, count)) = each.node.said.place {
        return Some((i32::try_from(at + 1).ok()?, i32::try_from(count).ok()?));
    }
    let beside = model.kept[each.parent?]
        .children
        .iter()
        .filter(|child| model.kept[**child].node.said.role == role);
    let (mut at, mut count) = (0, 0);
    for child in beside {
        count += 1;
        if *child == place {
            at = count;
        }
    }
    Some((at, count))
}

pub(super) fn scrolls(kept: &Kept) -> bool {
    kept.node.scroll.is_some()
}

/// Where the client area begins on the screen.
pub(super) fn origin(window: HWND) -> POINT {
    let mut at = POINT::default();
    // SAFETY: one point of this frame. A window that went meanwhile leaves it where it is.
    let _ = unsafe { ClientToScreen(window, &mut at) };
    at
}

/// An array of Windows' own, which whoever asked for it frees.
pub(super) fn array<T>(
    kind: VARENUM,
    items: &[T],
    pointer: impl Fn(&T) -> *const core::ffi::c_void,
) -> Result<*mut SAFEARRAY> {
    let count = u32::try_from(items.len()).map_err(|_| cannot())?;
    // SAFETY: a new array of `count` items of a kind that needs no more said about it.
    let made = unsafe { SafeArrayCreateVector(kind, 0, count) };
    if made.is_null() {
        return Err(Error::from_hresult(E_UNEXPECTED));
    }
    for (at, item) in (0i32..).zip(items) {
        // SAFETY: the array made above, a place inside it, and a pointer of the shape its kind asks for (`pointer`'s
        // promise: to the number, or the object itself, of which the array takes a reference of its own).
        if let Err(error) = unsafe { SafeArrayPutElement(made, &at, pointer(item)) } {
            // SAFETY: nobody else has seen it.
            let _ = unsafe { SafeArrayDestroy(made) };
            return Err(error);
        }
    }
    Ok(made)
}

#[allow(non_upper_case_globals)] // Windows' names of its patterns and properties
impl IRawElementProviderSimple_Impl for Provider_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.ask(|_, model, place| {
            let each = &model.kept[place];
            let said = &each.node.said;
            let has = match id {
                UIA_InvokePatternId => said.press.is_some(),
                UIA_TogglePatternId => said.checked.is_some(),
                UIA_ExpandCollapsePatternId => said.opened.is_some(),
                UIA_SelectionItemPatternId => said.chosen.is_some(),
                UIA_SelectionPatternId => chooses(model, place),
                UIA_TextPatternId => said.text.is_some() && matches!(said.value, Value::Text(..)),
                UIA_ValuePatternId => matches!(said.value, Value::Text(..) | Value::Secret),
                UIA_RangeValuePatternId => matches!(said.value, Value::Range { .. }),
                UIA_ScrollPatternId => scrolls(each),
                UIA_ScrollItemPatternId => model.holders(place).any(scrolls),
                _ => false,
            };
            if has { Ok(()) } else { Err(nothing()) }
        })?;
        self.to_interface::<IRawElementProviderSimple>().cast()
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.ask(|shared, model, place| {
            let node = &model.kept[place].node;
            Ok(match id {
                UIA_HasKeyboardFocusPropertyId => (model.focus == Some(node.key)).into(),
                UIA_CulturePropertyId if shared.culture != 0 => shared.culture.into(),
                UIA_PositionInSetPropertyId | UIA_SizeOfSetPropertyId => {
                    match numbered(model, place) {
                        Some((at, _)) if id == UIA_PositionInSetPropertyId => at.into(),
                        Some((_, count)) => count.into(),
                        None => VARIANT::default(),
                    }
                }
                _ if PLACED.contains(&id) => placed(node, id),
                _ => property(&node.said, id),
            })
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        let window = self.ask(|shared, model, place| {
            if model.kept[place].parent.is_none() {
                shared.window.get().ok_or_else(gone)
            } else {
                Err(nothing())
            }
        })?;
        // SAFETY: a window of this thread.
        unsafe { UiaHostProviderFromHwnd(window) }
    }
}

#[allow(non_upper_case_globals)] // Windows' names of its directions
impl IRawElementProviderFragment_Impl for Provider_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.ask(|shared, model, place| {
            let each = &model.kept[place];
            let beside = |by: isize| {
                let row = &model.kept[each.parent?].children;
                let at = row.iter().position(|child| *child == place)?;
                row.get(at.checked_add_signed(by)?).copied()
            };
            let to = match direction {
                NavigateDirection_Parent => each.parent,
                NavigateDirection_FirstChild => each.children.first().copied(),
                NavigateDirection_LastChild => each.children.last().copied(),
                NavigateDirection_NextSibling => beside(1),
                NavigateDirection_PreviousSibling => beside(-1),
                _ => None,
            };
            Provider::fragment(shared, model, to.ok_or_else(nothing)?)
        })
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.ask(|_, model, place| {
            // The window's own number is Windows' to give.
            if model.kept[place].parent.is_none() {
                return Ok(std::ptr::null_mut());
            }
            // And Windows puts the window's before the element's.
            let key = self.key.0;
            let number = [
                UiaAppendRuntimeId as i32,
                (key >> 32) as u32 as i32,
                key as u32 as i32,
            ];
            array(VT_I4, &number, |each| std::ptr::from_ref(each).cast())
        })
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (window, at) = self.ask(|shared, model, place| {
            let node = &model.kept[place].node;
            let at = if is_empty(node.shown) {
                node.at
            } else {
                node.shown
            };
            Ok((shared.window.get().ok_or_else(gone)?, at))
        })?;
        let from = origin(window);
        Ok(UiaRect {
            left: f64::from(from.x + at.x),
            top: f64::from(from.y + at.y),
            width: f64::from(at.w),
            height: f64::from(at.h),
        })
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        self.node(|_| Ok(std::ptr::null_mut()))
    }

    fn SetFocus(&self) -> Result<()> {
        self.act(Act::Focus, |said| said.focus == Focus::Can)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        self.ask(|shared, model, _| shared.provider(model.root().ok_or_else(gone)?).cast())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Provider_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let window = self.ask(|shared, _, _| shared.window.get().ok_or_else(gone))?;
        let from = origin(window);
        let at = Point::new(
            (x - f64::from(from.x)) as f32,
            (y - f64::from(from.y)) as f32,
        );
        self.ask(|shared, model, _| {
            // The last one there is: what is held comes after what holds it, and is drawn over it.
            let found = model.kept.iter().rposition(|each| {
                let Pixels { x, y, w, h } = each.node.shown;
                (x as f32..(x + w) as f32).contains(&at.x)
                    && (y as f32..(y + h) as f32).contains(&at.y)
            });
            Provider::fragment(shared, model, found.ok_or_else(nothing)?)
        })
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        self.ask(|shared, model, _| {
            let focus = model.focus.and_then(|key| model.places.get(&key));
            Provider::fragment(shared, model, *focus.ok_or_else(nothing)?)
        })
    }
}
