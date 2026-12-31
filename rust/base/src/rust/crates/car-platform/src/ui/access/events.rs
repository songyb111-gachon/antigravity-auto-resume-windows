//! What changed between two trees, and telling it. The comparison is of plain data; telling is a call into Windows,
//! made when nothing here is borrowed, because a client may ask back in the middle of it.

use std::rc::Rc;

use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    StructureChangeType_ChildrenInvalidated, UIA_AutomationFocusChangedEventId, UIA_EVENT_ID,
    UIA_LiveRegionChangedEventId, UIA_PROPERTY_ID, UIA_SelectionItem_ElementSelectedEventId,
    UiaRaiseAutomationEvent, UiaRaiseAutomationPropertyChangedEvent, UiaRaiseStructureChangedEvent,
};

use super::told::{PLACED, TOLD, placed, property};
use super::{Chosen, Kept, Key, Live, Model, Node, Said, Shared};

/// One thing to be told.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Tale {
    /// What it holds is not what it held.
    Children(Key),
    Property {
        key: Key,
        id: UIA_PROPERTY_ID,
        before: VARIANT,
        now: VARIANT,
    },
    /// It is the chosen one now.
    Chosen(Key),
    /// What it says is to be read out.
    Said(Key),
    Focus(Key),
    Text(Key),
    Caret(Key),
}

impl Tale {
    pub(super) fn tell(self, shared: &Rc<Shared>) {
        let event = |key: Key, id: UIA_EVENT_ID| {
            // SAFETY: an object this frame holds, on the window's thread.
            unsafe { UiaRaiseAutomationEvent(&shared.provider(key), id) }
        };
        // What Windows says to an event nobody waits for changes nothing here.
        let _ = match self {
            // SAFETY: as above; for this kind of change no number is passed.
            Tale::Children(key) => unsafe {
                UiaRaiseStructureChangedEvent(
                    &shared.provider(key),
                    StructureChangeType_ChildrenInvalidated,
                    std::ptr::null_mut(),
                    0,
                )
            },
            Tale::Property {
                key,
                id,
                before,
                now,
            } => {
                // SAFETY: as above, with two values this frame owns.
                unsafe {
                    UiaRaiseAutomationPropertyChangedEvent(&shared.provider(key), id, &before, &now)
                }
            }
            Tale::Chosen(key) => event(key, UIA_SelectionItem_ElementSelectedEventId),
            Tale::Said(key) => event(key, UIA_LiveRegionChangedEventId),
            Tale::Text(key) => event(
                key,
                windows::Win32::UI::Accessibility::UIA_Text_TextChangedEventId,
            ),
            Tale::Caret(key) => event(
                key,
                windows::Win32::UI::Accessibility::UIA_Text_TextSelectionChangedEventId,
            ),
            Tale::Focus(key) => event(key, UIA_AutomationFocusChangedEventId),
        };
    }
}

/// `before` made into the tree of `nodes`, and what has to be told of the way there. Words that did not change are
/// moved over, not copied.
pub(super) fn replaced<'a>(
    mut before: Model,
    nodes: impl IntoIterator<Item = Node<'a>>,
    focus: Option<Key>,
) -> (Model, Vec<Tale>) {
    let first = before.kept.is_empty();
    let mut now = Model {
        kept: Vec::with_capacity(before.kept.len()),
        ..Model::default()
    };
    let mut tales = Vec::new();
    for node in nodes {
        // A node whose holder is not among those before it, or a second one of a key, would make a tree nobody can walk.
        let parent = match node.parent {
            None if now.kept.is_empty() => None,
            None => continue,
            Some(parent) => match now.places.get(&parent) {
                Some(place) => Some(*place),
                None => continue,
            },
        };
        let place = now.kept.len();
        if now.places.contains_key(&node.key) {
            continue;
        }
        now.places.insert(node.key, place);
        if let Some(parent) = parent {
            now.kept[parent].children.push(place);
        }
        let old = before
            .places
            .get(&node.key)
            .map(|old| std::mem::take(&mut before.kept[*old].node.said));
        let Node {
            key,
            parent: holder,
            said,
            at,
            shown,
            scroll,
        } = node;
        let said = match old {
            Some(old) if old == said => old,
            old => {
                let said = said.into_owned();
                match old {
                    Some(old) => compared(key, &old, &said, &mut tales),
                    None if said.chosen == Some(Chosen::Yes) => tales.push(Tale::Chosen(key)),
                    None if said.live != Live::Off && !said.name.is_empty() => {
                        tales.push(Tale::Said(key));
                    }
                    None => {}
                }
                said
            }
        };
        now.kept.push(Kept {
            node: Node {
                key,
                parent: holder,
                said,
                at,
                shown,
                scroll,
            },
            parent,
            children: Vec::new(),
        });
    }
    if first {
        // The tree's first asker reads it whole.
        tales.clear();
    }
    let keys = |model: &Model, each: &Kept| -> Vec<Key> {
        each.children
            .iter()
            .map(|child| model.kept[*child].node.key)
            .collect()
    };
    let mut told = Vec::new();
    for each in &now.kept {
        let Some(old) = before.get(each.node.key) else {
            continue;
        };
        if keys(&before, old) != keys(&now, each) {
            told.push(Tale::Children(each.node.key));
        }
        for id in PLACED {
            let (before, now) = (placed(&old.node, id), placed(&each.node, id));
            if before != now {
                told.push(Tale::Property {
                    key: each.node.key,
                    id,
                    before,
                    now,
                });
            }
        }
    }
    // Structure before what is in it, the keyboard last: a reader that hears of it finds the rest told.
    told.append(&mut tales);
    now.focus = focus.filter(|key| now.places.contains_key(key));
    if let Some(focus) = now.focus
        && !first
        && before.focus != now.focus
    {
        told.push(Tale::Focus(focus));
    }
    (now, told)
}

#[test]
fn sort_changes_tell_item_status_without_changing_the_name() {
    use windows::Win32::UI::Accessibility::UIA_ItemStatusPropertyId;
    let heading = |order: &'static str| Said {
        item_status: order.into(),
        ..Said::new(super::Role::Text, "State")
    };
    let mut changes = vec![];
    compared(
        Key(1),
        &heading("Ascending"),
        &heading("Descending"),
        &mut changes,
    );
    assert!(matches!(&changes[..], [Tale::Property {id, ..}] if *id == UIA_ItemStatusPropertyId));
}

#[test]
fn progress_tells_both_the_percent_description_and_the_range() {
    use super::{Edit, Role, Value};
    use windows::Win32::UI::Accessibility::{
        UIA_FullDescriptionPropertyId, UIA_RangeValueValuePropertyId,
    };
    let progress = |at: f64| Said {
        help: format!("{at}%").into(),
        value: Value::Range {
            at,
            least: 0.,
            most: 100.,
            step: 1.,
            edit: Edit::ReadOnly,
        },
        ..Said::new(Role::Progress, "Progress")
    };
    let mut changes = vec![];
    compared(Key(3), &progress(12.), &progress(12.), &mut changes);
    assert!(changes.is_empty());
    compared(Key(3), &progress(12.), &progress(13.), &mut changes);
    for property in [UIA_FullDescriptionPropertyId, UIA_RangeValueValuePropertyId] {
        assert_eq!(
            changes
                .iter()
                .filter(|t| matches!(t,Tale::Property{id,..} if *id==property))
                .count(),
            1
        );
    }
}
/// What of one element's words and states changed.
fn compared(key: Key, old: &Said<'_>, new: &Said<'_>, tales: &mut Vec<Tale>) {
    if let Some(doc) = &new.text {
        if old.value != new.value {
            tales.push(Tale::Text(key));
        }
        if old
            .text
            .as_ref()
            .is_none_or(|d| d.selection != doc.selection || d.caret != doc.caret)
        {
            tales.push(Tale::Caret(key));
        }
    }
    for id in TOLD {
        if new.quiet_value && id == windows::Win32::UI::Accessibility::UIA_ValueValuePropertyId {
            continue;
        }
        let (before, now) = (property(old, id), property(new, id));
        if before != now {
            tales.push(Tale::Property {
                key,
                id,
                before,
                now,
            });
        }
    }
    if new.chosen == Some(Chosen::Yes) && old.chosen != new.chosen {
        tales.push(Tale::Chosen(key));
    }
    if new.live != Live::Off && new.name != old.name && !new.name.is_empty() {
        tales.push(Tale::Said(key));
    }
}

/// The host sends a closing event before forgetting a provider. Opening
/// follows creation, including for the first tree a client sees.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Popup {
    MenuOpened(Key),
    MenuClosed(Key),
    TipOpened(Key),
    TipClosed(Key),
}
impl Popup {
    fn message(self) -> (Key, UIA_EVENT_ID, Option<u32>) {
        use windows::Win32::UI::{
            Accessibility::*,
            WindowsAndMessaging::{EVENT_SYSTEM_MENUPOPUPEND, EVENT_SYSTEM_MENUPOPUPSTART},
        };
        match self {
            Self::MenuOpened(k) => (k, UIA_MenuOpenedEventId, Some(EVENT_SYSTEM_MENUPOPUPSTART)),
            Self::MenuClosed(k) => (k, UIA_MenuClosedEventId, Some(EVENT_SYSTEM_MENUPOPUPEND)),
            Self::TipOpened(k) => (k, UIA_ToolTipOpenedEventId, None),
            Self::TipClosed(k) => (k, UIA_ToolTipClosedEventId, None),
        }
    }
    pub(super) fn tell(self, shared: &Rc<Shared>) {
        let Some(window) = shared.window.get() else {
            return;
        };
        let (key, event, win) = self.message();
        if let Some(win) = win {
            // SAFETY: notification about the live client object, CHILDID_SELF.
            unsafe { windows::Win32::UI::Accessibility::NotifyWinEvent(win, window, -4, 0) }
        }
        if shared.window.get().is_some() && shared.model.borrow().get(key).is_some() {
            // SAFETY: a provider of this window. No model borrow survives a callback.
            let _ = unsafe { UiaRaiseAutomationEvent(&shared.provider(key), event) };
        }
    }
}
#[test]
fn popup_events_have_their_native_ids() {
    // MenuWindow.cs:213-239,305-315, SurfaceAccess.cs:300. Tips use UIA's paired events.
    let k = Key(12);
    assert_eq!(
        Popup::MenuOpened(k).message(),
        (k, UIA_EVENT_ID(20003), Some(6))
    );
    assert_eq!(
        Popup::MenuClosed(k).message(),
        (k, UIA_EVENT_ID(20007), Some(7))
    );
    assert_eq!(
        Popup::TipOpened(k).message(),
        (k, UIA_EVENT_ID(20000), None)
    );
    assert_eq!(
        Popup::TipClosed(k).message(),
        (k, UIA_EVENT_ID(20001), None)
    );
}

#[test]
fn ledger_popup_countdown() {
    use super::{Edit, Role, Value};
    for role in [Role::Row, Role::Text] {
        let mut old = Said::new(role, "Example");
        old.live = Live::Polite;
        old.quiet_value = true;
        old.value = Value::Text("0:42".into(), Edit::ReadOnly);
        let mut new = old.clone();
        new.value = Value::Text("0:41".into(), Edit::ReadOnly);
        let mut told = vec![];
        compared(Key(3), &old, &new, &mut told);
        assert!(told.is_empty(), "{told:?}");
        new.name = "Changed".into();
        compared(Key(3), &old, &new, &mut told);
        assert!(told.contains(&Tale::Said(Key(3))));
    }
}
