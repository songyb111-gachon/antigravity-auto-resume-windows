//! TextPattern over the same element as ValuePattern. Ranges retain the
//! element identity and resolve against its current document on each call.
#![allow(non_snake_case, non_upper_case_globals)]
use super::{
    Act, Edit, Value,
    document::Document,
    provider::{Provider, Provider_Impl, array, cannot, nothing, origin},
};
use crate::ui::Point;
use std::{cell::Cell, ops::Range, rc::Rc};
use windows::{
    Win32::{
        System::{
            Com::SAFEARRAY,
            Variant::{VARIANT, VT_R8, VT_UNKNOWN},
        },
        UI::Accessibility::*,
    },
    core::{BOOL, BSTR, Interface, Ref, Result, implement},
};

#[cfg(test)]
mod tests;
impl Provider {
    fn doc(&self) -> Result<Rc<Document>> {
        self.node(|node| node.said.text.clone().ok_or_else(cannot))
    }
    fn screen(&self) -> Result<Point> {
        let w = self.ask(|s, _, _| s.window.get().ok_or_else(cannot))?;
        let p = origin(w);
        Ok(Point::new(p.x as f32, p.y as f32))
    }
    fn span(&self, r: Range<usize>) -> Result<ITextRangeProvider> {
        let r = self.doc()?.whole(r);
        self.ask(|s, m, i| {
            let p = Provider::new(s, m.kept[i].node.key);
            Ok(Span {
                owner: p,
                start: r.start.into(),
                end: r.end.into(),
            }
            .into())
        })
    }
}
impl ITextProvider_Impl for Provider_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        array(
            VT_UNKNOWN,
            &[self.span(self.doc()?.selection.clone())?],
            |p| p.as_raw(),
        )
    }
    fn GetVisibleRanges(&self) -> Result<*mut SAFEARRAY> {
        let ranges = self
            .doc()?
            .visible()
            .into_iter()
            .map(|r| self.span(r))
            .collect::<Result<Vec<_>>>()?;
        array(VT_UNKNOWN, &ranges, |p| p.as_raw())
    }
    fn RangeFromChild(&self, _: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        Err(cannot())
    }
    fn RangeFromPoint(&self, p: &UiaPoint) -> Result<ITextRangeProvider> {
        let o = self.screen()?;
        let d = self.doc()?;
        let n = d.hit(Point::new(
            (p.x as f32 - o.x) / d.scale,
            (p.y as f32 - o.y) / d.scale,
        ));
        self.span(n..n)
    }
    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        self.span(0..self.doc()?.len())
    }
    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        Ok(SupportedTextSelection_Single)
    }
}

#[implement(ITextRangeProvider, Agile = false)]
struct Span {
    owner: Provider,
    start: Cell<usize>,
    end: Cell<usize>,
}
fn edge(r: Range<usize>, end: TextPatternRangeEndpoint) -> usize {
    if end == TextPatternRangeEndpoint_Start {
        r.start
    } else {
        r.end
    }
}
fn step(stops: &[usize], from: usize, count: i32) -> (usize, i32) {
    if count == 0 {
        return (from, 0);
    }
    let at = if count < 0 {
        stops.partition_point(|&x| x < from)
    } else {
        stops.partition_point(|&x| x <= from).saturating_sub(1)
    };
    let next = at
        .saturating_add_signed(count as isize)
        .min(stops.len() - 1);
    (stops[next], next as i32 - at as i32)
}
impl Span {
    fn range(&self) -> Result<Range<usize>> {
        Ok(self.owner.doc()?.whole(self.start.get()..self.end.get()))
    }
    fn other(&self, other: Ref<ITextRangeProvider>) -> Result<Range<usize>> {
        let span = other.ok()?.cast_object_ref::<Span>()?;
        if self.GetOwner()? != span.GetOwner()? {
            return Err(cannot());
        }
        span.range()
    }
    fn GetOwner(&self) -> Result<IRawElementProviderSimple> {
        self.owner
            .ask(|shared, m, i| Ok(shared.provider(m.kept[i].node.key)))
    }
    fn set(&self, r: Range<usize>) {
        self.start.set(r.start);
        self.end.set(r.end);
    }
    fn endpoint(&self, e: TextPatternRangeEndpoint, n: usize) -> Result<()> {
        let r = self.range()?;
        self.set(if e == TextPatternRangeEndpoint_Start {
            n..r.end.max(n)
        } else {
            r.start.min(n)..n
        });
        Ok(())
    }
    fn text(&self) -> Result<Vec<u16>> {
        let r = self.range()?;
        self.owner.node(|n| match &n.said.value {
            Value::Text(s, _) => Ok(s.encode_utf16().skip(r.start).take(r.len()).collect()),
            _ => Err(cannot()),
        })
    }
}
impl ITextRangeProvider_Impl for Span_Impl {
    fn Clone(&self) -> Result<ITextRangeProvider> {
        self.owner.span(self.range()?)
    }
    fn Compare(&self, other: Ref<ITextRangeProvider>) -> Result<BOOL> {
        Ok((self.range()? == self.other(other)?).into())
    }
    fn CompareEndpoints(
        &self,
        e: TextPatternRangeEndpoint,
        other: Ref<ITextRangeProvider>,
        f: TextPatternRangeEndpoint,
    ) -> Result<i32> {
        Ok(edge(self.range()?, e).cmp(&edge(self.other(other)?, f)) as i32)
    }
    fn ExpandToEnclosingUnit(&self, u: TextUnit) -> Result<()> {
        let stops = self.owner.doc()?.stops(u);
        if stops.len() < 2 {
            self.set(0..0);
            return Ok(());
        }
        let pos = self.range()?.start;
        let i = stops
            .partition_point(|&n| n <= pos)
            .saturating_sub(1)
            .min(stops.len() - 2);
        self.set(stops[i]..stops[i + 1]);
        Ok(())
    }
    fn FindAttribute(
        &self,
        _: UIA_TEXTATTRIBUTE_ID,
        _: &VARIANT,
        _: BOOL,
    ) -> Result<ITextRangeProvider> {
        Err(nothing())
    }
    fn FindText(&self, needle: &BSTR, back: BOOL, ignore: BOOL) -> Result<ITextRangeProvider> {
        let text = self.text()?;
        let n = needle.len();
        if n == 0 {
            return Err(cannot());
        }
        let same = |x: &[u16]| {
            if ignore.as_bool() {
                String::from_utf16_lossy(x).to_lowercase() == needle.to_string().to_lowercase()
            } else {
                x == &needle[..]
            }
        };
        let mut all = text.windows(n);
        let i = if back.as_bool() {
            all.rposition(same)
        } else {
            all.position(same)
        }
        .ok_or_else(nothing)?;
        let start = self.range()?.start + i;
        self.owner.span(start..start + n)
    }
    fn GetAttributeValue(&self, id: UIA_TEXTATTRIBUTE_ID) -> Result<VARIANT> {
        if id == UIA_IsReadOnlyAttributeId {
            return self
                .owner
                .node(|n| Ok(matches!(n.said.value, Value::Text(_, Edit::ReadOnly)).into()));
        }
        // SAFETY: UIA returns its own reserved sentinel, retained by VARIANT.
        Ok(unsafe { UiaGetReservedNotSupportedValue()? }.into())
    }
    fn GetBoundingRectangles(&self) -> Result<*mut SAFEARRAY> {
        let o = self.owner.screen()?;
        let d = self.owner.doc()?;
        let mut numbers = Vec::new();
        for r in d.boxes(self.range()?) {
            numbers.extend(
                [
                    o.x + r.x * d.scale,
                    o.y + r.y * d.scale,
                    r.w * d.scale,
                    r.h * d.scale,
                ]
                .map(f64::from),
            );
        }
        array(VT_R8, &numbers, |n| std::ptr::from_ref(n).cast())
    }
    fn GetEnclosingElement(&self) -> Result<IRawElementProviderSimple> {
        self.GetOwner()
    }
    fn GetText(&self, max: i32) -> Result<BSTR> {
        let mut s = self.text()?;
        if max >= 0 {
            s.truncate(self.owner.doc()?.limited(self.range()?, max as usize).len());
        }
        Ok(BSTR::from_wide(&s))
    }
    fn Move(&self, u: TextUnit, n: i32) -> Result<i32> {
        if n == 0 {
            return Ok(0);
        }
        let mut stops = self.owner.doc()?.stops(u);
        let r = self.range()?;
        if !r.is_empty() {
            self.ExpandToEnclosingUnit(u)?;
            stops.pop();
        }
        let (pos, moved) = step(&stops, self.range()?.start, n);
        self.set(pos..pos);
        if !r.is_empty() {
            self.ExpandToEnclosingUnit(u)?
        }
        Ok(moved)
    }
    fn MoveEndpointByUnit(&self, e: TextPatternRangeEndpoint, u: TextUnit, n: i32) -> Result<i32> {
        let (pos, moved) = step(&self.owner.doc()?.stops(u), edge(self.range()?, e), n);
        self.endpoint(e, pos)?;
        Ok(moved)
    }
    fn MoveEndpointByRange(
        &self,
        e: TextPatternRangeEndpoint,
        other: Ref<ITextRangeProvider>,
        f: TextPatternRangeEndpoint,
    ) -> Result<()> {
        self.endpoint(e, edge(self.other(other)?, f))
    }
    fn Select(&self) -> Result<()> {
        self.owner
            .act(Act::SelectText(self.range()?), |s| s.text.is_some())
    }
    fn AddToSelection(&self) -> Result<()> {
        Err(cannot())
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        Err(cannot())
    }
    fn ScrollIntoView(&self, top: BOOL) -> Result<()> {
        self.owner
            .act(Act::ShowText(self.range()?, top.as_bool()), |s| {
                s.text.is_some()
            })
    }
    fn GetChildren(&self) -> Result<*mut SAFEARRAY> {
        array::<ITextRangeProvider>(VT_UNKNOWN, &[], |p| p.as_raw())
    }
}
