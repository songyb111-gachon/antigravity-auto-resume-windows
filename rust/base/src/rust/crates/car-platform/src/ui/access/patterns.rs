//! The ways an element is used: each is a pattern of UI Automation's, answered from what the element says of itself.

use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::VT_UNKNOWN;
use windows::Win32::UI::Accessibility::*;
use windows::core::{BOOL, BSTR, Error, IUnknown, Interface, PCWSTR, Result};

use super::provider::{Provider, Provider_Impl, array, cannot, nothing};
use super::told::{expanded, percent, toggled, view};
use super::{Act, Chosen, Edit, Node, Role, Step, Value};

impl IInvokeProvider_Impl for Provider_Impl {
    fn Invoke(&self) -> Result<()> {
        self.act(Act::Press, |said| said.press.is_some())
    }
}

impl IToggleProvider_Impl for Provider_Impl {
    fn Toggle(&self) -> Result<()> {
        self.act(Act::Toggle, |said| said.checked.is_some())
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.node(|node| node.said.checked.map(toggled).ok_or_else(cannot))
    }
}

impl IExpandCollapseProvider_Impl for Provider_Impl {
    fn Expand(&self) -> Result<()> {
        self.act(Act::Open, |said| said.opened.is_some())
    }

    fn Collapse(&self) -> Result<()> {
        self.act(Act::Close, |said| said.opened.is_some())
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        self.node(|node| node.said.opened.map(expanded).ok_or_else(cannot))
    }
}

impl IValueProvider_Impl for Provider_Impl {
    fn SetValue(&self, words: &PCWSTR) -> Result<()> {
        // SAFETY: Windows hands a string that ends, for the length of this call.
        let words = if words.is_null() {
            String::new()
        } else {
            unsafe { words.to_string() }.map_err(|_| cannot())?
        };
        self.act(Act::Write(words), |said| {
            matches!(said.value, Value::Text(_, Edit::Open) | Value::Secret)
        })
    }

    fn Value(&self) -> Result<BSTR> {
        self.node(|node| match &node.said.value {
            Value::Text(words, _) => Ok(BSTR::from(&**words)),
            Value::Secret => Ok(BSTR::new()),
            _ => Err(cannot()),
        })
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.node(|node| match &node.said.value {
            Value::Text(_, edit) => Ok((*edit == Edit::ReadOnly).into()),
            Value::Secret => Ok(false.into()),
            _ => Err(cannot()),
        })
    }
}

/// (where it stands, the least, the most, a step, whether it can be changed)
fn range(node: &Node<'_>) -> Result<(f64, f64, f64, f64, Edit)> {
    match node.said.value {
        Value::Range {
            at,
            least,
            most,
            step,
            edit,
        } => Ok((at, least, most, step, edit)),
        _ => Err(cannot()),
    }
}

impl IRangeValueProvider_Impl for Provider_Impl {
    fn SetValue(&self, to: f64) -> Result<()> {
        let (_, least, most, ..) = self.node(range)?;
        if !(least..=most).contains(&to) {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        self.act(Act::Set(to), |said| {
            matches!(
                said.value,
                Value::Range {
                    edit: Edit::Open,
                    ..
                }
            )
        })
    }

    fn Value(&self) -> Result<f64> {
        self.node(range).map(|each| each.0)
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.node(range)
            .map(|each| (each.4 == Edit::ReadOnly).into())
    }

    fn Maximum(&self) -> Result<f64> {
        self.node(range).map(|each| each.2)
    }

    fn Minimum(&self) -> Result<f64> {
        self.node(range).map(|each| each.1)
    }

    fn LargeChange(&self) -> Result<f64> {
        self.node(range).map(|each| each.3)
    }

    fn SmallChange(&self) -> Result<f64> {
        self.node(range).map(|each| each.3)
    }
}

impl ISelectionProvider_Impl for Provider_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let chosen = self.ask(|shared, model, place| {
            model.kept[place]
                .children
                .iter()
                .filter(|child| model.kept[**child].node.said.chosen == Some(Chosen::Yes))
                .map(|child| shared.provider(model.kept[*child].node.key).cast())
                .collect::<Result<Vec<IUnknown>>>()
        })?;
        array(VT_UNKNOWN, &chosen, |each| each.as_raw())
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        self.node(|_| Ok(false.into()))
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        self.node(|node| Ok((node.said.role == Role::Tabs).into()))
    }
}

impl ISelectionItemProvider_Impl for Provider_Impl {
    fn Select(&self) -> Result<()> {
        self.act(Act::Choose, |said| said.chosen.is_some())
    }

    /// One of them is chosen at a time: to add one is only possible where it is the one already.
    fn AddToSelection(&self) -> Result<()> {
        self.node(|node| match node.said.chosen {
            Some(Chosen::Yes) => Ok(()),
            _ => Err(cannot()),
        })
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        self.node(|node| match node.said.chosen {
            Some(Chosen::No) => Ok(()),
            _ => Err(cannot()),
        })
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.node(|node| {
            let chosen = node.said.chosen.ok_or_else(cannot)?;
            Ok((chosen == Chosen::Yes).into())
        })
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.ask(|shared, model, place| {
            let holder = model.kept[place].parent.ok_or_else(nothing)?;
            Ok(shared.provider(model.kept[holder].node.key))
        })
    }
}

#[allow(non_upper_case_globals)] // Windows' names of its amounts
impl IScrollProvider_Impl for Provider_Impl {
    fn Scroll(&self, across: ScrollAmount, down: ScrollAmount) -> Result<()> {
        if across != ScrollAmount_NoAmount {
            return Err(cannot());
        }
        let step = match down {
            ScrollAmount_LargeDecrement => Step::PageBack,
            ScrollAmount_SmallDecrement => Step::LineBack,
            ScrollAmount_LargeIncrement => Step::PageOn,
            ScrollAmount_SmallIncrement => Step::LineOn,
            _ => return self.node(|_| Ok(())),
        };
        self.scroll(Act::ScrollBy(step))
    }

    fn SetScrollPercent(&self, across: f64, down: f64) -> Result<()> {
        if across != UIA_ScrollPatternNoScroll {
            return Err(cannot());
        }
        if down == UIA_ScrollPatternNoScroll {
            return self.node(|_| Ok(()));
        }
        if !(0.0..=100.0).contains(&down) {
            return Err(Error::from_hresult(E_INVALIDARG));
        }
        self.scroll(Act::ScrollTo(down / 100.0))
    }

    fn HorizontalScrollPercent(&self) -> Result<f64> {
        self.node(|_| Ok(UIA_ScrollPatternNoScroll))
    }

    fn VerticalScrollPercent(&self) -> Result<f64> {
        self.node(|node| Ok(percent(node)))
    }

    fn HorizontalViewSize(&self) -> Result<f64> {
        self.node(|_| Ok(100.0))
    }

    fn VerticalViewSize(&self) -> Result<f64> {
        self.node(|node| Ok(view(node)))
    }

    fn HorizontallyScrollable(&self) -> Result<BOOL> {
        self.node(|_| Ok(false.into()))
    }

    fn VerticallyScrollable(&self) -> Result<BOOL> {
        self.node(|node| Ok((view(node) < 100.0).into()))
    }
}

impl Provider {
    fn scroll(&self, act: Act) -> Result<()> {
        self.node(|node| {
            if view(node) < 100.0 {
                Ok(())
            } else {
                Err(cannot())
            }
        })?;
        self.act(act, |_| true)
    }
}

impl IScrollItemProvider_Impl for Provider_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        self.show()
    }
}
