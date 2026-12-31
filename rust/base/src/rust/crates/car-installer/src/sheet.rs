//! Place and Lay. Measure each element just once, then give up one device
//! pixel per step at a time. Hidden log space stays in the calculation.
use crate::log::Log as Editor;
use crate::{
    Page,
    pages::{Item, Row},
    window::{Action, Window},
};
use car_brand::{checkbox::LAYOUT, scale::SPACING};
use car_platform::ui::{Pixels, Rect, text::Setting};
use car_ui::{
    access::{self, Said},
    callout::Callout,
    chrome::Spoken,
    combo::Combo,
    controls::{
        self, Control,
        check::Check,
        choice::Choice,
        link::Link,
        step::{Stage, Step},
        switch::Switch,
    },
    edit::{Field, Kind},
    layout::{Flow, Measuring},
    theme::{self, Role, Token},
    tree::{Label, Paint, Widget},
};
use car_words::l10n;

// Welcome's StepMark.Extent uses the label font's metrics. A full
// paragraph line can be one pixel taller at the same scale.
struct Disc(Step);
impl Disc {
    fn side(m: &Measuring<'_>) -> i32 {
        let space = |k| (SPACING.at(k).f() as f32 * m.scale).round_ties_even() as i32;
        space("xl").max(m.up(m.measure.font_height(Role::Label.style(m.text))) + space("s"))
    }
}
impl Widget for Disc {
    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Image, self.0.name())
    }
    fn widths(&self, m: &Measuring<'_>) -> car_ui::layout::Widths {
        let side = Self::side(m) as f32 / m.scale;
        car_ui::layout::Widths {
            least: side,
            ideal: side,
        }
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        Self::side(m) as f32 / m.scale
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.0.paint(p, r)
    }
}

// In the reference Cyrillic run TextBoxControl uses the very end when
// just one letter would enter the overhang. Keep the original accessible
// name, including that letter, and split only the drawn paragraph.
struct PointHelp(String, Label);
impl PointHelp {
    fn new(words: String, m: &Measuring<'_>, flow: Flow, width: i32) -> Self {
        let mut visible = words.clone();
        let line = Setting::line(Role::Body.style(m.text));
        let span = |s: &str| m.up(m.measure.extent(s, &line).width);
        let (a, b) = car_ui::measure::padding(m.measure.extent("Ag", &line).height, m.scale);
        let room = width - m.up(a + b);
        if span(&words) > room && flow == Flow::LeftToRight {
            for (n, _) in words.match_indices(' ') {
                let end = span(&words[..n]);
                if end <= room {
                    continue;
                }
                if end <= width
                    && let Some((at, ch)) = words[..n].char_indices().next_back()
                    && matches!(ch, '\u{0400}'..='\u{04ff}')
                    && ch.is_alphabetic()
                    && span(&words[..at]) <= room
                {
                    visible.insert(at, '\n');
                }
                break;
            }
        }
        Self(words, Label::new(visible, Role::Body, Token::Secondary))
    }
}
impl Widget for PointHelp {
    fn name(&self) -> &str {
        &self.0
    }
    fn widths(&self, m: &Measuring<'_>) -> car_ui::layout::Widths {
        self.1.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        self.1.height(m, width)
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.1.paint(p, r)
    }
    fn ink(&self, s: &car_ui::paint::Skin) -> Option<car_platform::ui::Colour> {
        self.1.ink(s)
    }
}

// SoftLink puts the odd spare pixel *below* the text. Only the paint
// rectangle rounds down. The full measured box remains clickable.
pub(crate) struct SheetLink(Spoken<Link>);
impl Widget for SheetLink {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn said(&self) -> Said<'_> {
        self.0.said()
    }
    fn widths(&self, m: &Measuring<'_>) -> car_ui::layout::Widths {
        self.0.widths(m)
    }
    fn height(&self, m: &Measuring<'_>, w: f32) -> f32 {
        self.0.height(m, w)
    }
    fn overhang(&self) -> f32 {
        self.0.overhang()
    }
    fn paint(&self, p: &Paint<'_, '_>, mut r: Rect) {
        let scale = p.painter.scale();
        r.h -= ((6. * scale).round_ties_even() % 2.) / scale;
        self.0.paint(p, r)
    }
}
impl Control for SheetLink {
    type Event = <Link as Control>::Event;
    fn handle(
        &mut self,
        at: controls::Where<'_>,
        input: controls::Input,
    ) -> controls::Reply<Self::Event> {
        self.0.handle(at, input)
    }
    fn access(&self) -> controls::Access<'_> {
        self.0.access()
    }
    fn touch(&self) -> &controls::Touch {
        self.0.touch()
    }
    fn set_ability(
        &mut self,
        clock: &car_ui::clock::Clock,
        a: controls::Ability,
    ) -> Option<car_ui::tree::Change> {
        self.0.set_ability(clock, a)
    }
}

struct Rule;
impl Widget for Rule {
    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Separator, "")
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.painter.fill(r, p.skin.colour(Token::Line))
    }
}

pub(crate) struct Cell {
    pub rect: Pixels,
    pub widget: Box<dyn Widget>,
    pub action: Option<Action>,
}
struct Band {
    cells: Vec<Cell>,
    gap: i32,
    height: i32,
    floor: i32,
    beside_steps: bool,
    log: bool,
}
impl Band {
    fn add(&mut self, r: Pixels, widget: impl Widget, action: Option<Action>) {
        self.height = self.height.max(r.y + r.h);
        self.cells.push(Cell {
            rect: r,
            widget: Box::new(widget),
            action,
        })
    }
}
pub(crate) struct Sheet {
    bands: Vec<Band>,
    gap_floor: i32,
    log_wanted: i32,
    limit: i32,
}
impl Sheet {
    fn used(&self, tight: i32) -> i32 {
        self.bands
            .iter()
            .map(|b| {
                let gap = if b.beside_steps {
                    (b.gap - tight).max(self.gap_floor)
                } else {
                    b.gap
                };
                gap + (b.height - tight).max(b.floor)
            })
            .sum()
    }
    pub fn least(&self) -> i32 {
        self.used(self.limit)
    }
    pub fn place(self, room: Pixels) -> Vec<Cell> {
        // Prefer four full lines at the step mark's pitch in the well.
        // A smaller typeface can still fit in its measured minimum.
        let spare = self
            .bands
            .iter()
            .find(|b| b.log)
            .map_or(0, |b| (self.log_wanted - b.height).max(0));
        let available = (room.h - spare).max(self.least());
        let tight = (0..self.limit)
            .find(|&n| self.used(n) <= available)
            .unwrap_or(self.limit);
        let extra = (room.h - self.used(tight)).max(0);
        let mut y = room.y;
        let mut cells = vec![];
        for b in self.bands {
            y += if b.beside_steps {
                (b.gap - tight).max(self.gap_floor)
            } else {
                b.gap
            };
            let h = (b.height - tight).max(b.floor) + if b.log { extra } else { 0 };
            for mut cell in b.cells {
                let r = &mut cell.rect;
                if b.log || b.floor < b.height && r.x > 0 {
                    r.h = h
                }
                r.y += y;
                r.x += room.x;
                cells.push(cell)
            }
            y += h;
        }
        cells
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Measures<'a> {
    pub m: Measuring<'a>,
    pub flow: Flow,
    pub width: i32,
}
impl Measures<'_> {
    pub fn px(self, dip: i32) -> i32 {
        (dip as f32 * self.m.scale).round_ties_even() as i32
    }
    pub fn line(self, role: Role) -> i32 {
        let style = role.style(self.m.text);
        self.m.up(self
            .m
            .measure
            .font_height(style)
            .max(self.m.measure.extent("Ag", &Setting::line(style)).height))
    }
    fn height(self, w: &dyn Widget, width: i32) -> i32 {
        self.m.up(w.height(&self.m, width as f32 / self.m.scale))
    }
    pub fn sheet(self, window: &Window, page: Page) -> Sheet {
        let mut bands = vec![];
        for Row { gap, text, item } in window.rows(page) {
            let mut b = Band {
                height: 0,
                floor: 0,
                gap: self.px(gap),
                log: false,
                beside_steps: false,
                cells: vec![],
            };
            let width = self.width;
            let px = |n| self.px(n);
            let space = |key| px(SPACING.at(key).f() as i32);
            let full = |h| Pixels::new(0, 0, width, h);
            let label = |text, role, ink| Label::new(text, role, ink);
            let body = |text| label(text, Role::Body, Token::Secondary);
            let mut floor = None;
            let mut single = |widget: Box<dyn Widget>, action| {
                let rect = full(self.height(widget.as_ref(), width));
                b.height = rect.h;
                b.cells.push(Cell {
                    widget,
                    rect,
                    action,
                });
            };
            match item {
                Item::Label(role, ink) => single(Box::new(label(text, role, ink)), None),
                Item::Link(a) => {
                    single(Box::new(SheetLink(Spoken(Link::new(text)))), Some(a));
                    b.beside_steps = a == Action::Toggle && page == Page::Progress;
                }
                Item::Bar => b.add(full(px(10)), Spoken(window.bar.clone()), None),
                Item::Rule => b.add(
                    full((theme::hairline(self.m.scale) * self.m.scale).round() as i32),
                    Rule,
                    None,
                ),
                Item::Check(a, on) => {
                    if a == Action::SignIn {
                        single(Box::new(Spoken(Switch::new(text, on))), Some(a))
                    } else {
                        single(Box::new(Spoken(Check::new(text, on))), Some(a))
                    }
                }
                Item::Choice(a, help) => single(Box::new(Choice::new(text, help)), Some(a)),
                Item::Callout => {
                    let mut note = Callout::new(text);
                    note.current_width = width as f32 / self.m.scale;
                    note.mirrored = self.flow == Flow::RightToLeft;
                    single(Box::new(note), None);
                }
                Item::Picker => {
                    let names = l10n::offered_endonyms()
                        .into_iter()
                        .map(|(_, n)| n.to_owned())
                        .collect();
                    let mut picker = Combo::new(
                        text,
                        names,
                        l10n::OFFERED.iter().position(|&s| s == window.words.0),
                    );
                    picker.locale = window.words.0.into();
                    let h = self.height(&picker, width);
                    b.add(
                        Pixels::new(0, 0, width.min(px(260)), h),
                        picker,
                        Some(Action::Language),
                    );
                }
                Item::Area(a) => {
                    b.log = a == Action::Log;
                    b.height = match page {
                        Page::Progress => 4 * self.line(Role::Body) + 2 * px(12),
                        Page::Finish => px(150),
                        Page::Notes => px(220),
                        _ => px(140),
                    };
                    if page == window.page {
                        let key = if b.log {
                            "installer.log.name"
                        } else {
                            "installer.update.whats_new"
                        };
                        let mut e = Editor::new(Field::new(Kind::Log, window.words.say(key)));
                        // Reserve the same minimum when hidden so toggling the log
                        // cannot change the step pitch. Only copy a visible log.
                        b.height = b.height.max(self.height(&e, width));
                        if !b.log || window.log_shown {
                            e.append(if b.log { &window.log } else { &text });
                            if !b.log {
                                e.select(0, 0)
                            }
                            b.add(full(b.height), e, Some(a));
                        }
                    }
                }
                Item::Pair(help) => {
                    let name = label(text, Role::Name, Token::Ink);
                    let what = body(help);
                    let a = self.m.up(name.widths(&self.m).ideal);
                    let z = self.m.up(what.widths(&self.m).ideal);
                    if a + space("m") + z <= width {
                        b.add(Pixels::new(0, 0, a, self.height(&name, a)), name, None);
                        b.add(
                            Pixels::new(width - z, 0, z, self.height(&what, z)),
                            what,
                            None,
                        );
                    } else {
                        b.add(full(self.height(&name, width)), name, None);
                        b.add(
                            Pixels::new(0, b.height + px(2), width, self.height(&what, width)),
                            what,
                            None,
                        );
                    }
                }
                Item::Point(n, help) => {
                    let name = label(text, Role::Name, Token::Ink);
                    let side = Disc::side(&self.m);
                    let x = side + space("m");
                    let h = self.height(&name, width - x);
                    let what = PointHelp::new(help, &self.m, self.flow, width - x);
                    let rest = self.height(&what, width - x);
                    b.add(Pixels::new(x, 0, width - x, h), name, None);
                    // Lay first reserves the disc beside the title's first line.
                    // Only then is the disc centred over the completed block.
                    let next = h.max((self.line(Role::Name) - side) / 2 + side);
                    b.add(Pixels::new(x, next, width - x, rest), what, None);
                    let number = n.to_string();
                    b.add(
                        Pixels::new(0, (next + rest - side) / 2, side, side),
                        Disc(Step::new(number.clone(), number, Stage::Number)),
                        None,
                    );
                }
                Item::Step(stage, status) => {
                    b.beside_steps = gap == 12;
                    let (role, ink) = match stage {
                        Stage::Now => (Role::Name, Token::Ink),
                        Stage::Done => (Role::Body, Token::Secondary),
                        _ => (Role::Body, Token::Muted),
                    };
                    let name = label(text, role, ink);
                    let side = px(LAYOUT.at("check_size").f() as i32);
                    let x = side + px(LAYOUT.at("check_gap").f() as i32);
                    // WrapLabel reserves a full row even when the ink is shorter.
                    // Only the single-line rows yield space to the log.
                    let measured = self.height(&name, width - x);
                    let h = measured.max(px(21));
                    let line = self.line(role);
                    b.add(Pixels::new(x, 0, width - x, h), name, None);
                    let top = (line - side) / 2;
                    b.add(
                        Pixels::new(0, top, side, side),
                        Spoken(Step::new(status, "", stage)),
                        None,
                    );
                    if h < 2 * line {
                        floor = Some(measured.min(line + px(1)).max(px(17)).max(top + side))
                    }
                }
            }
            b.floor = floor.unwrap_or(b.height);
            bands.push(b);
        }
        Sheet {
            bands,
            gap_floor: self.px(6),
            log_wanted: 4 * self.px(18) + 2 * self.px(12),
            limit: self.px(12),
        }
    }
}
