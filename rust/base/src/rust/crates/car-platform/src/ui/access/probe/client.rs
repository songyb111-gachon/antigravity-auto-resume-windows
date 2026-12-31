//! The reading side: UI Automation's own client, and each element said in one line.

use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, SAFEARRAY,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BSTR, Interface, Ref, implement};

use crate::ui::access::{Act, Step};

/// A program that reads windows, as a screen reader does.
pub(super) struct Client(IUIAutomation);

/// One element as a client holds it.
#[derive(Clone)]
pub(super) struct Found(IUIAutomationElement);

impl Client {
    pub(super) fn new() -> Client {
        // SAFETY: this thread's COM, left as it is for the life of a test program; a class of Windows' own. Free of any
        // window's thread, as Windows asks of a client that listens.
        let client = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
        };
        Client(client.expect("UI Automation"))
    }

    pub(super) fn window(&self, window: isize) -> windows::core::Result<Found> {
        // SAFETY: a number Windows looks up.
        unsafe { self.0.ElementFromHandle(HWND(window as *mut _)) }.map(Found)
    }

    /// Everything of ours under `from`, in the order it is read, with how deep it stands. What Windows itself puts in
    /// a window with a frame (its title bar, and what that holds) is left out.
    pub(super) fn walk(&self, from: &Found) -> Vec<(usize, Found)> {
        // SAFETY: calls of an object of this thread.
        let walker = unsafe { self.0.RawViewWalker() }.expect("the raw view");
        let mut found = Vec::new();
        let mut waiting = vec![(0, from.clone())];
        while let Some((depth, each)) = waiting.pop() {
            if each.is_windows_own() {
                continue;
            }
            let mut held = Vec::new();
            // SAFETY: as above; an element with nothing after it answers an error or none.
            let mut next = unsafe { walker.GetFirstChildElement(&each.0) }.ok();
            while let Some(child) = next {
                // SAFETY: as above.
                next = unsafe { walker.GetNextSiblingElement(&child) }.ok();
                held.push((depth + 1, Found(child)));
            }
            waiting.extend(held.into_iter().rev());
            found.push((depth, each));
        }
        found
    }

    /// Uses the first element with this name that can be used so - a label is called what its field is called - and what
    /// came of it; none where nothing is called so.
    pub(super) fn used(&self, window: isize, name: &str, act: &Act) -> Option<Result<(), i32>> {
        let from = self.window(window).ok()?;
        let mut last = None;
        for (_, each) in self.walk(&from) {
            if each.name() == name {
                last = Some(each.act(act));
                if last != Some(Err(0)) {
                    break;
                }
            }
        }
        last
    }

    /// The tree as text: one line an element, two spaces for each that holds it. Nothing of a window that is gone by the
    /// time it is asked for, as a card can be.
    pub(super) fn tree(&self, window: isize) -> String {
        let mut text = String::new();
        let Ok(from) = self.window(window) else {
            return text;
        };
        for (depth, each) in self.walk(&from).into_iter().skip(1) {
            let _ = writeln!(text, "{:1$}{2}", "", 2 * (depth - 1), each.said());
        }
        text
    }

    /// Writes down every event of `window` from now on, one line each.
    pub(super) fn listen(&self, window: isize) -> Heard {
        let heard = Heard::default();
        let from = self.window(window).expect("a window with a tree");
        let ear = Ear {
            heard: heard.clone(),
            // SAFETY: a question to an element this frame holds.
            process: unsafe { from.0.CurrentProcessId() }.unwrap_or_default(),
        };
        let events: IUIAutomationEventHandler = ear.into();
        let changes: IUIAutomationPropertyChangedEventHandler = events.cast().expect("one object");
        let structure: IUIAutomationStructureChangedEventHandler =
            events.cast().expect("one object");
        let focus: IUIAutomationFocusChangedEventHandler = events.cast().expect("one object");
        // SAFETY: handlers that live as long as this client keeps them.
        unsafe {
            for id in [
                UIA_LiveRegionChangedEventId,
                UIA_SelectionItem_ElementSelectedEventId,
            ] {
                let _ =
                    self.0
                        .AddAutomationEventHandler(id, &from.0, TreeScope_Subtree, None, &events);
            }
            let _ = self.0.AddPropertyChangedEventHandlerNativeArray(
                &from.0,
                TreeScope_Subtree,
                None,
                &changes,
                &[
                    UIA_NamePropertyId,
                    UIA_IsEnabledPropertyId,
                    UIA_ToggleToggleStatePropertyId,
                    UIA_ExpandCollapseExpandCollapseStatePropertyId,
                    UIA_ValueValuePropertyId,
                    UIA_RangeValueValuePropertyId,
                    UIA_ScrollVerticalScrollPercentPropertyId,
                ],
            );
            let _ = self.0.AddStructureChangedEventHandler(
                &from.0,
                TreeScope_Subtree,
                None,
                &structure,
            );
            let _ = self.0.AddFocusChangedEventHandler(None, &focus);
        }
        heard
    }
}

impl Default for Client {
    fn default() -> Self {
        Client::new()
    }
}

/// What a client heard, one line an event.
#[derive(Clone, Default)]
pub(super) struct Heard(Arc<Mutex<Vec<String>>>);

impl Heard {
    pub(super) fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

#[implement(
    IUIAutomationEventHandler,
    IUIAutomationPropertyChangedEventHandler,
    IUIAutomationStructureChangedEventHandler,
    IUIAutomationFocusChangedEventHandler
)]
struct Ear {
    heard: Heard,
    /// Whose window it is: the keyboard moves in every program of the session, and no other's is written down.
    process: i32,
}

impl Ear {
    fn hears(&self, what: &str, of: Ref<IUIAutomationElement>) {
        let Some(of) = of.as_ref() else { return };
        // SAFETY: a question to the element the event brought.
        if unsafe { of.CurrentProcessId() } != Ok(self.process) {
            return;
        }
        let line = format!("{what} {:?}", Found(of.clone()).name());
        self.heard
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(line);
    }
}

#[allow(non_upper_case_globals)] // Windows' names of its events
impl IUIAutomationEventHandler_Impl for Ear_Impl {
    fn HandleAutomationEvent(
        &self,
        of: Ref<IUIAutomationElement>,
        id: UIA_EVENT_ID,
    ) -> windows::core::Result<()> {
        self.hears(
            match id {
                UIA_LiveRegionChangedEventId => "said",
                _ => "chosen",
            },
            of,
        );
        Ok(())
    }
}

#[allow(non_upper_case_globals)] // Windows' names of its properties
impl IUIAutomationPropertyChangedEventHandler_Impl for Ear_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        of: Ref<IUIAutomationElement>,
        id: UIA_PROPERTY_ID,
        now: &VARIANT,
    ) -> windows::core::Result<()> {
        let what = match id {
            UIA_NamePropertyId => "name",
            UIA_IsEnabledPropertyId => "enabled",
            UIA_ToggleToggleStatePropertyId => "toggle",
            UIA_ExpandCollapseExpandCollapseStatePropertyId => "expand",
            UIA_ValueValuePropertyId => "value",
            UIA_RangeValueValuePropertyId => "range",
            _ => "scroll",
        };
        self.hears(&format!("{what}={now}"), of);
        Ok(())
    }
}

impl IUIAutomationStructureChangedEventHandler_Impl for Ear_Impl {
    fn HandleStructureChangedEvent(
        &self,
        of: Ref<IUIAutomationElement>,
        _: StructureChangeType,
        _: *const SAFEARRAY,
    ) -> windows::core::Result<()> {
        self.hears("children", of);
        Ok(())
    }
}

impl IUIAutomationFocusChangedEventHandler_Impl for Ear_Impl {
    fn HandleFocusChangedEvent(&self, of: Ref<IUIAutomationElement>) -> windows::core::Result<()> {
        self.hears("focus", of);
        Ok(())
    }
}

/// A control type as the tables of the tests name it.
fn kind(id: UIA_CONTROLTYPE_ID) -> &'static str {
    [
        (UIA_GroupControlTypeId, "group"),
        (UIA_WindowControlTypeId, "window"),
        (UIA_PaneControlTypeId, "pane"),
        (UIA_TextControlTypeId, "text"),
        (UIA_ImageControlTypeId, "image"),
        (UIA_ButtonControlTypeId, "button"),
        (UIA_HyperlinkControlTypeId, "link"),
        (UIA_CheckBoxControlTypeId, "check"),
        (UIA_RadioButtonControlTypeId, "radio"),
        (UIA_TabControlTypeId, "tabs"),
        (UIA_TabItemControlTypeId, "tab"),
        (UIA_ListControlTypeId, "list"),
        (UIA_ListItemControlTypeId, "row"),
        (UIA_ComboBoxControlTypeId, "combo"),
        (UIA_EditControlTypeId, "edit"),
        (UIA_SpinnerControlTypeId, "number"),
        (UIA_ProgressBarControlTypeId, "progress"),
        (UIA_MenuControlTypeId, "menu"),
        (UIA_MenuItemControlTypeId, "menuitem"),
        (UIA_SeparatorControlTypeId, "separator"),
        (UIA_ToolTipControlTypeId, "tip"),
    ]
    .into_iter()
    .find(|(each, _)| *each == id)
    .map_or("?", |(_, name)| name)
}

impl Found {
    fn is_windows_own(&self) -> bool {
        // SAFETY: a question to an element of this thread.
        let kind = unsafe { self.0.CurrentControlType() };
        kind == Ok(UIA_TitleBarControlTypeId)
    }

    pub(super) fn name(&self) -> String {
        // SAFETY: a question to an element of this thread.
        unsafe { self.0.CurrentName() }
            .map(|name| name.to_string())
            .unwrap_or_default()
    }

    /// Whether it answers that it is not available any more.
    pub(super) fn is_gone(&self) -> bool {
        // SAFETY: a question to an element of this thread.
        unsafe { self.0.CurrentControlType() }
            .is_err_and(|error| error.code().0 as u32 == UIA_E_ELEMENTNOTAVAILABLE)
    }

    /// Where it stands on the screen: left, top, width, height.
    pub(super) fn at(&self) -> (i32, i32, i32, i32) {
        // SAFETY: a question to an element of this thread.
        let at = unsafe { self.0.CurrentBoundingRectangle() }.unwrap_or_default();
        (at.left, at.top, at.right - at.left, at.bottom - at.top)
    }

    fn pattern<T: Interface>(&self, id: UIA_PATTERN_ID) -> Option<T> {
        // SAFETY: as above; an element without the pattern answers none.
        unsafe { self.0.GetCurrentPatternAs(id) }.ok()
    }

    /// Everything the tables of the tests hold it to, in one line.
    pub(super) fn said(&self) -> String {
        let mut line = String::new();
        // SAFETY (each block here): a question to an element, or a pattern of it, of this thread.
        unsafe {
            let _ = write!(
                line,
                "{} {:?}",
                self.0.CurrentControlType().map_or("?", kind),
                self.name()
            );
            let help = self.0.CurrentHelpText().unwrap_or_default();
            if !help.is_empty() {
                let _ = write!(line, " help={:?}", help.to_string());
            }
            let number = |id| {
                self.0
                    .GetCurrentPropertyValue(id)
                    .ok()
                    .and_then(|each| i32::try_from(&each).ok())
                    .unwrap_or_default()
            };
            let heading = number(UIA_HeadingLevelPropertyId) - HeadingLevel_None.0;
            if (1..=9).contains(&heading) {
                let _ = write!(line, " heading={heading}");
            }
            if number(UIA_SizeOfSetPropertyId) > 0 {
                let (at, of) = (
                    number(UIA_PositionInSetPropertyId),
                    number(UIA_SizeOfSetPropertyId),
                );
                let _ = write!(line, " {at}/{of}");
            }
            let live = number(UIA_LiveSettingPropertyId);
            if live != 0 {
                let _ = write!(line, " live={live}");
            }
            let says = |yes: windows::core::Result<windows::core::BOOL>| {
                yes.is_ok_and(|each| each.as_bool())
            };
            if !says(self.0.CurrentIsEnabled()) {
                line.push_str(" off");
            }
            if says(self.0.CurrentIsKeyboardFocusable()) {
                line.push_str(" focusable");
            }
            if says(self.0.CurrentHasKeyboardFocus()) {
                line.push_str(" FOCUSED");
            }
            if says(self.0.CurrentIsOffscreen()) {
                line.push_str(" offscreen");
            }
            if says(self.0.CurrentIsPassword()) {
                line.push_str(" secret");
            }
        }
        self.uses(&mut line);
        line
    }

    #[allow(non_upper_case_globals)] // Windows' names of its states
    fn uses(&self, line: &mut String) {
        // SAFETY (each block here): a question to a pattern of an element of this thread.
        unsafe {
            if self
                .pattern::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                .is_some()
            {
                line.push_str(" press");
            }
            if let Some(each) = self.pattern::<IUIAutomationTogglePattern>(UIA_TogglePatternId) {
                let _ = write!(
                    line,
                    " toggle={}",
                    match each.CurrentToggleState() {
                        Ok(ToggleState_On) => "on",
                        Ok(ToggleState_Off) => "off",
                        _ => "mixed",
                    }
                );
            }
            if let Some(each) =
                self.pattern::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
            {
                let open = each.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded);
                line.push_str(if open { " open" } else { " closed" });
            }
            if let Some(each) =
                self.pattern::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
            {
                let chosen = each.CurrentIsSelected().is_ok_and(|each| each.as_bool());
                line.push_str(if chosen { " chosen" } else { " not-chosen" });
            }
            if let Some(each) =
                self.pattern::<IUIAutomationSelectionPattern>(UIA_SelectionPatternId)
                && let Ok(chosen) = each.GetCurrentSelection()
            {
                let names: Vec<String> = (0..chosen.Length().unwrap_or(0))
                    .filter_map(|at| chosen.GetElement(at).ok())
                    .map(|each| Found(each).name())
                    .collect();
                let _ = write!(line, " selection={names:?}");
            }
            if let Some(each) = self.pattern::<IUIAutomationValuePattern>(UIA_ValuePatternId) {
                let value = each.CurrentValue().unwrap_or_default().to_string();
                let read_only = each.CurrentIsReadOnly().is_ok_and(|each| each.as_bool());
                let _ = write!(
                    line,
                    " value={value:?}{}",
                    if read_only { " read-only" } else { "" }
                );
            }
            if let Some(each) =
                self.pattern::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
            {
                let _ = write!(
                    line,
                    " range={}..{}..{}",
                    each.CurrentMinimum().unwrap_or(f64::NAN),
                    each.CurrentValue().unwrap_or(f64::NAN),
                    each.CurrentMaximum().unwrap_or(f64::NAN)
                );
            }
            if let Some(each) = self.pattern::<IUIAutomationScrollPattern>(UIA_ScrollPatternId) {
                let _ = write!(
                    line,
                    " scroll={:.0}% of {:.0}%",
                    each.CurrentVerticalScrollPercent().unwrap_or(f64::NAN),
                    each.CurrentVerticalViewSize().unwrap_or(f64::NAN)
                );
            }
        }
    }

    /// Uses it as a client does; the error is Windows' number for it.
    pub(super) fn act(&self, act: &Act) -> Result<(), i32> {
        let missing = 0;
        let used = match act {
            Act::Press => {
                let each: IUIAutomationInvokePattern =
                    self.pattern(UIA_InvokePatternId).ok_or(missing)?;
                // SAFETY (each block here): one call of a pattern of an element of this thread.
                unsafe { each.Invoke() }
            }
            Act::Toggle => {
                let each: IUIAutomationTogglePattern =
                    self.pattern(UIA_TogglePatternId).ok_or(missing)?;
                unsafe { each.Toggle() }
            }
            Act::Choose => {
                let each: IUIAutomationSelectionItemPattern =
                    self.pattern(UIA_SelectionItemPatternId).ok_or(missing)?;
                unsafe { each.Select() }
            }
            Act::Open | Act::Close => {
                let each: IUIAutomationExpandCollapsePattern =
                    self.pattern(UIA_ExpandCollapsePatternId).ok_or(missing)?;
                if *act == Act::Open {
                    unsafe { each.Expand() }
                } else {
                    unsafe { each.Collapse() }
                }
            }
            Act::Focus => unsafe { self.0.SetFocus() },
            Act::Show => {
                let each: IUIAutomationScrollItemPattern =
                    self.pattern(UIA_ScrollItemPatternId).ok_or(missing)?;
                unsafe { each.ScrollIntoView() }
            }
            Act::SelectText(r) | Act::ShowText(r, _) => {
                let each: IUIAutomationTextPattern =
                    self.pattern(UIA_TextPatternId).ok_or(missing)?;
                // SAFETY: ranges and their strings belong to this test client.
                unsafe {
                    let doc = each.DocumentRange().map_err(|e| e.code().0)?;
                    let text = doc.GetText(-1).map_err(|e| e.code().0)?;
                    let stops = crate::ui::text::breaks(&text, false);
                    let count = |n| stops.partition_point(|&i| i < n) as i32;
                    let start = TextPatternRangeEndpoint_Start;
                    let end = TextPatternRangeEndpoint_End;
                    doc.MoveEndpointByRange(end, &doc, start)
                        .map_err(|e| e.code().0)?;
                    doc.MoveEndpointByUnit(end, TextUnit_Character, count(r.end))
                        .map_err(|e| e.code().0)?;
                    doc.MoveEndpointByUnit(start, TextUnit_Character, count(r.start))
                        .map_err(|e| e.code().0)?;
                    if let Act::ShowText(_, top) = act {
                        doc.ScrollIntoView(*top)
                    } else {
                        doc.Select()
                    }
                }
            }
            Act::Write(words) => {
                let each: IUIAutomationValuePattern =
                    self.pattern(UIA_ValuePatternId).ok_or(missing)?;
                unsafe { each.SetValue(&BSTR::from(words.as_str())) }
            }
            Act::Set(to) => {
                let each: IUIAutomationRangeValuePattern =
                    self.pattern(UIA_RangeValuePatternId).ok_or(missing)?;
                unsafe { each.SetValue(*to) }
            }
            Act::ScrollTo(to) => {
                let each: IUIAutomationScrollPattern =
                    self.pattern(UIA_ScrollPatternId).ok_or(missing)?;
                unsafe { each.SetScrollPercent(UIA_ScrollPatternNoScroll, to * 100.0) }
            }
            Act::ScrollBy(step) => {
                let each: IUIAutomationScrollPattern =
                    self.pattern(UIA_ScrollPatternId).ok_or(missing)?;
                let down = match step {
                    Step::PageBack => ScrollAmount_LargeDecrement,
                    Step::LineBack => ScrollAmount_SmallDecrement,
                    Step::LineOn => ScrollAmount_SmallIncrement,
                    Step::PageOn => ScrollAmount_LargeIncrement,
                };
                unsafe { each.Scroll(ScrollAmount_NoAmount, down) }
            }
        };
        used.map_err(|error| error.code().0)
    }
}
