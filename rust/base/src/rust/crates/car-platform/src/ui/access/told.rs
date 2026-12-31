//! What an element's words, states and places are in UI Automation's own numbers and values.

use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::core::BSTR;

use super::{Checked, Chosen, Edit, Focus, Live, Node, Opened, Ready, Role, Said, Value};
use crate::ui::Pixels;

/// The properties of an element's own words and states that a client is told of when they change.
pub(super) const TOLD: [UIA_PROPERTY_ID; 15] = [
    UIA_NamePropertyId,
    UIA_ItemStatusPropertyId,
    UIA_HelpTextPropertyId,
    UIA_FullDescriptionPropertyId,
    UIA_ControlTypePropertyId,
    UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_RangeValueValuePropertyId,
    UIA_RangeValueMinimumPropertyId,
    UIA_RangeValueMaximumPropertyId,
];

/// Those of where it stands. A rectangle is not among them: a client that wants one asks, and a page that glides would
/// tell a hundred of them a frame.
pub(super) const PLACED: [UIA_PROPERTY_ID; 3] = [
    UIA_IsOffscreenPropertyId,
    UIA_ScrollVerticalScrollPercentPropertyId,
    UIA_ScrollVerticalViewSizePropertyId,
];

fn text(words: &str) -> VARIANT {
    VARIANT::from(BSTR::from(words))
}

const fn control(role: Role) -> UIA_CONTROLTYPE_ID {
    match role {
        Role::Group => UIA_GroupControlTypeId,
        Role::Window | Role::Dialog => UIA_WindowControlTypeId,
        Role::Page => UIA_PaneControlTypeId,
        Role::Text | Role::Heading(_) => UIA_TextControlTypeId,
        Role::Image => UIA_ImageControlTypeId,
        Role::Button => UIA_ButtonControlTypeId,
        Role::Link => UIA_HyperlinkControlTypeId,
        Role::Switch | Role::Check => UIA_CheckBoxControlTypeId,
        Role::Radio => UIA_RadioButtonControlTypeId,
        Role::Tabs => UIA_TabControlTypeId,
        Role::Tab => UIA_TabItemControlTypeId,
        Role::List => UIA_ListControlTypeId,
        Role::Row => UIA_ListItemControlTypeId,
        Role::Combo => UIA_ComboBoxControlTypeId,
        Role::Edit => UIA_EditControlTypeId,
        Role::Number => UIA_SpinnerControlTypeId,
        Role::Progress => UIA_ProgressBarControlTypeId,
        Role::Menu => UIA_MenuControlTypeId,
        Role::MenuItem => UIA_MenuItemControlTypeId,
        Role::Separator => UIA_SeparatorControlTypeId,
        Role::Tip => UIA_ToolTipControlTypeId,
    }
}

pub(super) const fn toggled(checked: Checked) -> ToggleState {
    match checked {
        Checked::On => ToggleState_On,
        Checked::Off => ToggleState_Off,
        Checked::Mixed => ToggleState_Indeterminate,
    }
}

pub(super) const fn expanded(opened: Opened) -> ExpandCollapseState {
    match opened {
        Opened::Open => ExpandCollapseState_Expanded,
        Opened::Closed => ExpandCollapseState_Collapsed,
    }
}

/// A property of an element's words and states; empty for one it does not have.
#[allow(non_upper_case_globals)] // Windows' names of its properties
pub(super) fn property(said: &Said<'_>, id: UIA_PROPERTY_ID) -> VARIANT {
    let given = |words: &str| (!words.is_empty()).then(|| text(words));
    let found = match id {
        UIA_ControlTypePropertyId => Some(control(said.role).0.into()),
        UIA_ItemStatusPropertyId => given(&said.item_status),
        UIA_NamePropertyId => given(&said.name),
        UIA_HelpTextPropertyId | UIA_FullDescriptionPropertyId => given(&said.help),
        UIA_IsEnabledPropertyId => Some((said.ready == Ready::Yes).into()),
        UIA_IsKeyboardFocusablePropertyId => Some((said.focus == Focus::Can).into()),
        UIA_IsPasswordPropertyId => Some((said.value == Value::Secret).into()),
        UIA_IsDialogPropertyId => Some((said.role == Role::Dialog).into()),
        // A line that only parts others is walked past.
        UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => {
            Some((said.role != Role::Separator).into())
        }
        UIA_HeadingLevelPropertyId => match said.role {
            Role::Heading(depth) => {
                Some((HeadingLevel_None.0 + i32::from(depth.clamp(1, 9))).into())
            }
            _ => None,
        },
        UIA_LiveSettingPropertyId => {
            let live = match said.live {
                Live::Off => LiveSetting::default(),
                Live::Polite => windows::Win32::UI::Accessibility::Polite,
                Live::Now => Assertive,
            };
            Some(live.0.into())
        }
        UIA_ToggleToggleStatePropertyId => said.checked.map(|each| toggled(each).0.into()),
        UIA_ExpandCollapseExpandCollapseStatePropertyId => {
            said.opened.map(|each| expanded(each).0.into())
        }
        UIA_SelectionItemIsSelectedPropertyId => {
            said.chosen.map(|each| (each == Chosen::Yes).into())
        }
        UIA_ValueValuePropertyId => match &said.value {
            Value::Text(words, _) => Some(text(words)),
            _ => None,
        },
        UIA_ValueIsReadOnlyPropertyId => match &said.value {
            Value::Text(_, edit) => Some((*edit == Edit::ReadOnly).into()),
            _ => None,
        },
        UIA_RangeValueValuePropertyId => match said.value {
            Value::Range { at, .. } => Some(at.into()),
            _ => None,
        },
        UIA_RangeValueMinimumPropertyId => match said.value {
            Value::Range { least, .. } => Some(least.into()),
            _ => None,
        },
        UIA_RangeValueMaximumPropertyId => match said.value {
            Value::Range { most, .. } => Some(most.into()),
            _ => None,
        },
        _ => None,
    };
    found.unwrap_or_default()
}

pub(super) fn is_empty(at: Pixels) -> bool {
    at.w <= 0 || at.h <= 0
}

/// How far down a page is, in hundredths; -1 for one that shows whole.
pub(super) fn percent(node: &Node<'_>) -> f64 {
    match node.scroll {
        Some(scroll) if scroll.view < 1.0 => scroll.at.clamp(0.0, 1.0) * 100.0,
        _ => UIA_ScrollPatternNoScroll,
    }
}

/// A property of where an element stands.
#[allow(non_upper_case_globals)] // Windows' names of its properties
pub(super) fn placed(node: &Node<'_>, id: UIA_PROPERTY_ID) -> VARIANT {
    match id {
        UIA_IsOffscreenPropertyId => is_empty(node.shown).into(),
        UIA_ScrollVerticalScrollPercentPropertyId if node.scroll.is_some() => percent(node).into(),
        UIA_ScrollVerticalViewSizePropertyId if node.scroll.is_some() => view(node).into(),
        _ => VARIANT::default(),
    }
}

pub(super) fn view(node: &Node<'_>) -> f64 {
    node.scroll
        .map_or(100.0, |scroll| scroll.view.clamp(0.0, 1.0) * 100.0)
}
