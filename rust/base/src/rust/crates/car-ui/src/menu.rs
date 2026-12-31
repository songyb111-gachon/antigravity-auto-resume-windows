//! SoftMenu, SoftMenuDrop and SoftMenuRenderer. Each level is a separate
//! combo::layer. The host keeps the parent laid while its child has input.
use crate::{
    access::{self, Said},
    clock::{Clock, Glide, PRESS, TRANSITION},
    combo::{GAP, PAD},
    controls::{
        Input, Key, exact,
        words::{Margin, Words},
    },
    edit,
    layout::{Flow, Measuring, Widths},
    paint::Body,
    theme::{Corner, Recipe, Role, Token},
    tree::{Paint, Widget},
};
use car_platform::ui::{Pixels, Point, Rect, painter::Stroke, text::Align};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Edit(edit::Action),
    Command(u32),
}
#[derive(Clone, Debug)]
pub struct Item {
    pub label: String,
    pub shortcut: String,
    pub enabled: bool,
    pub marked: bool,
    pub action: Option<Action>,
    pub children: Vec<Item>,
    /// ToolStrip ImageRectangle and ArrowRectangle in item-local DIPs.
    pub image: Option<Rect>,
    pub arrow: Option<Rect>,
    source: String,
    mnemonic: Option<char>,
    start: usize,
}
impl Item {
    pub fn new(text: &str, action: Option<Action>) -> Self {
        let mut label = String::new();
        let mut mnemonic = None;
        let mut start = 0;
        let mut chars = text.chars();
        while let Some(mut c) = chars.next() {
            if c == '&' {
                let Some(next) = chars.next() else { break };
                c = next;
                if c != '&' && mnemonic.is_none() {
                    mnemonic = Some(c);
                    start = label.encode_utf16().count();
                }
            }
            label.push(c)
        }
        Self {
            label,
            action,
            image: None,
            arrow: None,
            source: text.into(),
            mnemonic,
            start,
            enabled: true,
            marked: false,
            shortcut: String::new(),
            children: vec![],
        }
    }
    pub fn rule() -> Self {
        Self::new("", None)
    }
    pub fn is_rule(&self) -> bool {
        self.label.is_empty() && self.action.is_none() && self.children.is_empty()
    }
    pub fn usable(&self) -> bool {
        self.enabled && (self.action.is_some() || !self.children.is_empty())
    }
}
pub fn editor(entries: [edit::Entry; 6]) -> Vec<Item> {
    let mut items = Vec::new();
    for entry in entries {
        if entry.rule_before {
            items.push(Item::rule())
        }
        let mut item = Item::new(&entry.label, Some(Action::Edit(entry.action)));
        item.enabled = entry.enabled;
        item.shortcut = entry.shortcut;
        items.push(item)
    }
    items
}
/// Dimensions supplied by the host's ToolStrip measurements or tray plan,
/// in DIPs. The text height excludes the item's own padding.
#[derive(Clone, Copy, Debug)]
pub struct Metrics {
    pub line: f32,
    pub separator: f32,
    pub check: f32,
    pub arrow: f32,
    pub shortcut: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reply {
    Pass,
    Changed,
    Child(usize),
    Close,
    Run(Action),
}
use std::time::Duration;
#[derive(Debug, Clone, Copy)]
pub enum Dismiss {
    Alt,
    F10,
}
pub struct Menu {
    tray: bool,
    pub delay: Duration,
    hover: Option<(usize, Duration)>,
    /// ToolStrip display rectangle relative to the card, in physical pixels.
    pub display: Option<Pixels>,
    pub cues: bool,
    name: String,
    items: Vec<Item>,
    metrics: Metrics,
    current: Option<usize>,
    held: Option<usize>,
    child: Option<usize>,
    open: bool,
    opening: u64,
    alpha: Glide<f32>,
    depart: f32,
}
impl Menu {
    pub fn new(name: impl Into<String>, items: Vec<Item>, metrics: Metrics) -> Self {
        Self {
            cues: false,
            tray: false,
            delay: Duration::from_millis(400),
            hover: None,
            display: None,
            name: name.into(),
            items,
            metrics,
            current: None,
            held: None,
            child: None,
            open: false,
            opening: 0,
            alpha: Glide::at(0.),
            depart: 0.,
        }
    }
    pub fn tray(name: impl Into<String>, mut items: Vec<Item>, line: f32) -> Self {
        for i in &mut items {
            i.label.clone_from(&i.source);
            i.mnemonic = None
        }
        let mut menu = Self::new(
            name,
            items,
            Metrics {
                line,
                separator: PAD + 1.,
                check: 24.,
                arrow: 16.,
                shortcut: 0.,
            },
        );
        menu.tray = true;
        menu
    }
    pub fn uses_native(&self, contrast: bool) -> bool {
        !self.tray && contrast
    }
    pub fn dismiss(&mut self, clock: &Clock, _: Dismiss) -> Reply {
        self.close(clock)
    }
    pub fn button(
        &mut self,
        at: crate::controls::Where<'_>,
        p: Point,
        right: bool,
        down: bool,
    ) -> Reply {
        if right && !self.tray {
            return Reply::Pass;
        }
        self.handle(at, if down { Input::Down(p) } else { Input::Up(p) })
    }
    pub fn deadline(&self) -> Option<Duration> {
        self.hover.map(|(_, when)| when)
    }
    pub fn rested(&mut self, clock: &Clock) -> Reply {
        let Some((i, when)) = self.hover else {
            return Reply::Pass;
        };
        if clock.now() < when {
            return Reply::Pass;
        }
        self.hover = None;
        if self.items[i].children.is_empty() {
            self.child = None;
            Reply::Changed
        } else {
            self.choose(clock, i)
        }
    }
    fn rule_height(&self, s: f32) -> f32 {
        if self.tray {
            exact(PAD, s) + exact(1., s)
        } else {
            exact(self.metrics.separator, s)
        }
    }
    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn current(&self) -> Option<usize> {
        self.current
    }
    pub fn child(&self) -> Option<usize> {
        self.child
    }
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Which opening of all menus this is: what stands in one is not what stood there in another.
    pub fn opening(&self) -> u64 {
        self.opening
    }
    pub fn show(&mut self, clock: &Clock, keyboard: bool) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.opening = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.cues = keyboard;
        self.open = true;
        self.hover = None;
        self.held = None;
        self.child = None;
        self.current = None;
        if keyboard && !self.tray {
            self.walk(true)
        }
        self.alpha.jump(0.);
        self.alpha.go(clock, 1., TRANSITION)
    }
    pub fn close(&mut self, clock: &Clock) -> Reply {
        if !self.open {
            return Reply::Pass;
        }
        self.open = false;
        self.hover = None;
        self.child = None;
        self.held = None;
        self.depart = 1. - self.alpha.value(clock);
        self.alpha.go(clock, 0., PRESS);
        Reply::Close
    }
    pub fn frame(&self, clock: &Clock, scale: f32) -> (u8, i32) {
        let a = self.alpha.value(clock);
        (
            (255. * a).round_ties_even() as u8,
            ((GAP * scale).round_ties_even() * if self.open { 1. - a } else { self.depart })
                .round_ties_even() as i32,
        )
    }
    pub fn child_closed(&mut self) {
        self.child = None
    }
    pub fn perform(&mut self, clock: &Clock, i: usize, act: access::Act) -> Reply {
        use access::Act;
        if !self.open || !self.items.get(i).is_some_and(Item::usable) {
            return Reply::Pass;
        }
        match act {
            Act::Press | Act::Toggle | Act::Choose | Act::Open => self.choose(clock, i),
            Act::Focus => {
                self.current = Some(i);
                Reply::Changed
            }
            Act::Close if self.child == Some(i) => {
                self.child_closed();
                Reply::Changed
            }
            _ => Reply::Pass,
        }
    }
    fn walk(&mut self, forward: bool) {
        let n = self.items.len();
        for step in 1..=n {
            let i = if forward {
                (self.current.unwrap_or(n - 1) + step) % n
            } else {
                (self.current.unwrap_or(0) + n - step) % n
            };
            if self.items[i].usable() {
                self.current = Some(i);
                self.child = None;
                break;
            }
        }
    }
    pub fn choose(&mut self, clock: &Clock, i: usize) -> Reply {
        if !self.open || !self.items.get(i).is_some_and(Item::usable) {
            return Reply::Pass;
        }
        self.hover = None;
        self.current = Some(i);
        if !self.items[i].children.is_empty() {
            self.child = Some(i);
            return Reply::Child(i);
        }
        let action = self.items[i].action.unwrap();
        self.close(clock);
        Reply::Run(action)
    }
    pub fn mnemonic(&mut self, clock: &Clock, c: char) -> Reply {
        if !self.open {
            return Reply::Pass;
        }
        let hits: Vec<_> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                (item.usable()
                    && (if self.tray {
                        item.label.trim_start().chars().next()
                    } else {
                        item.mnemonic.or_else(|| item.label.chars().next())
                    })
                    .is_some_and(|ch| !c.is_whitespace() && ch.to_lowercase().eq(c.to_lowercase())))
                .then_some(i)
            })
            .collect();
        match hits.as_slice() {
            [] => Reply::Pass,
            [only] => self.choose(clock, *only),
            _ => {
                self.current = Some(
                    hits.iter()
                        .copied()
                        .find(|&i| self.current.is_none_or(|at| i > at))
                        .unwrap_or(hits[0]),
                );
                self.child = None;
                Reply::Changed
            }
        }
    }
    pub fn handle(&mut self, at: crate::controls::Where<'_>, input: Input) -> Reply {
        if !self.open {
            return Reply::Pass;
        }
        let clock = at.clock;
        if matches!(input, Input::KeyDown(_) | Input::Cues) {
            self.hover = None;
            self.cues = true
        }
        match input {
            Input::Lost | Input::Blur | Input::KeyDown(Key::Escape) => return self.close(clock),
            Input::KeyDown(k @ (Key::Up | Key::Down | Key::Home | Key::End)) => {
                if matches!(k, Key::Home | Key::End) {
                    self.current = None
                }
                self.walk(matches!(k, Key::Down | Key::Home))
            }
            Input::KeyDown(k @ (Key::Left | Key::Right)) => {
                if (k == Key::Right) != (at.flow == Flow::LeftToRight) {
                    return if self.tray {
                        Reply::Pass
                    } else {
                        self.close(clock)
                    };
                }
                if let Some(i) = self.current
                    && !self.items[i].children.is_empty()
                {
                    return self.choose(clock, i);
                }
            }
            Input::KeyDown(Key::Space) if self.tray => return Reply::Pass,
            Input::KeyDown(Key::Enter | Key::Space) => {
                if let Some(i) = self.current {
                    return self.choose(clock, i);
                }
            }
            Input::Down(p) | Input::Move(p) | Input::Up(p) => {
                if matches!(input, Input::Down(_)) && !at.rect.contains(p) {
                    return self.close(clock);
                }
                let i = self
                    .rows(at.rect, at.scale)
                    .position(|r| r.contains(p))
                    .filter(|&i| self.items[i].usable());
                if matches!(input, Input::Move(_)) {
                    if self.hover.map(|(k, _)| k) != i {
                        self.hover = i
                            .filter(|&n| {
                                Some(n) != self.child
                                    && (self.child.is_some() || !self.items[n].children.is_empty())
                            })
                            .map(|n| (n, clock.now() + self.delay.max(Duration::from_millis(1))));
                    }
                    self.current = i.or(self.child);
                } else if matches!(input, Input::Down(_)) {
                    if !self.tray {
                        self.held = i;
                        self.current = i
                    }
                } else if (self.tray || self.held.take() == i)
                    && let Some(i) = i
                {
                    self.hover = None;
                    return self.choose(clock, i);
                }
            }
            Input::Leave => {
                self.hover = None;
                self.current = self.child
            }
            Input::Held => return self.rested(clock),
            _ => return Reply::Pass,
        }
        Reply::Changed
    }
    pub fn rows(&self, r: Rect, s: f32) -> impl Iterator<Item = Rect> + '_ {
        let pad = exact(GAP, s);
        let mut y = r.y + pad;
        self.items.iter().map(move |item| {
            let (h, m) = if item.is_rule() {
                (self.rule_height(s), 0.)
            } else {
                (exact(self.metrics.line, s) + 2. * pad, exact(1., s))
            };
            let row = Rect::new(r.x + pad, y + m, (r.w - 2. * pad).max(0.), h);
            y += h + 2. * m;
            row
        })
    }
}
impl Menu {
    /// For a submenu, anchor spans the parent card horizontally and its item vertically.
    pub fn beside(
        &self,
        area: Pixels,
        anchor: Pixels,
        size: (i32, i32),
        flow: Flow,
        s: f32,
    ) -> Pixels {
        let mut first = (GAP * s).round_ties_even() as i32;
        let margin = s.round_ties_even() as i32;
        let mut last = first + margin;
        if self.tray {
            first += margin
                + self.items.iter().take_while(|i| i.is_rule()).count() as i32
                    * (self.rule_height(s) * s).round() as i32;
        } else if let Some(display) = self.display {
            first = display.y;
            last = size.1 - display.y - display.h;
        } else {
            first += margin
        }
        let gap = if self.tray {
            0
        } else {
            (2. * s).round_ties_even() as i32
        };
        let mut y = anchor.y - first;
        if !self.tray && y + size.1 > area.y + area.h {
            y = anchor.y + anchor.h + last - size.1
        }
        position(
            area,
            size,
            (anchor.x - gap - size.0, anchor.x + anchor.w + gap),
            y,
            flow,
        )
    }
}
fn position(
    area: Pixels,
    (w, h): (i32, i32),
    (left, right): (i32, i32),
    y: i32,
    flow: Flow,
) -> Pixels {
    let prefer_left = if flow == Flow::RightToLeft {
        left >= area.x
    } else {
        right + w > area.x + area.w
    };
    let x = if prefer_left { left } else { right };
    Pixels::new(
        x.min(area.x + area.w - w).max(area.x),
        y.min(area.y + area.h - h).max(area.y),
        w,
        h,
    )
}
/// Standard SoftMenu placement. Use Menu::beside for measured or tray children.
pub fn place(
    area: Pixels,
    anchor: Pixels,
    size: (i32, i32),
    parent: Option<Pixels>,
    flow: Flow,
    s: f32,
) -> Pixels {
    let (w, h) = size;
    let gap = (2. * s).round_ties_even() as i32;
    let pad = if parent.is_some() {
        (GAP * s).round_ties_even() as i32 + s.round_ties_even() as i32
    } else {
        0
    };
    let sides = parent.map_or((anchor.x - w, anchor.x), |p| {
        (p.x - gap - w, p.x + p.w + gap)
    });
    let y = if anchor.y - pad + h <= area.y + area.h {
        anchor.y - pad
    } else {
        anchor.y + anchor.h + pad - h
    };
    position(area, size, sides, y, flow)
}
mod draw;
pub mod field;
mod native;
#[cfg(test)]
mod tests;
