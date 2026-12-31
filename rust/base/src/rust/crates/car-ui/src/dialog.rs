//! SoftDialog. One tree per question, one pump for the owner and every dialog.
//! The caller supplies all words, including window-menu names.
use std::{cell::RefCell, collections::VecDeque, rc::Rc, time::Duration};

use crate::{
    access::{self, Role as Aria, Said},
    chrome::{self, CaptionButton, Spoken},
    clock::{Clock, Motion, TRANSITION},
    controls::{
        self, By, Input,
        button::{Button, Weight},
        words::{Margin, Words},
    },
    edit::{Editor, Field, Kind as EditKind, TextField},
    layout::{Edges, Flow, Kind, Measuring, Place, Style},
    paint::Skin,
    theme::{Appearance, Role, Theme, Token},
    tree::{Change, Label, NodeId, Paint, Room, Tree, Widget},
};
use car_platform::ui::{
    Colour, Drawn, Pixels, Rect,
    edge::rim::Corners,
    frame::{Button as Command, Caption, Corner, Placed, Sizes, Stance, buttons},
    text::{Align, Fit, Setting, Typesetter},
    window::{
        Key, Kind as WindowKind, Plan, Receiver, Window,
        modal::{Modal, Veil},
    },
};

/// FadeStep counts at most two 15 ms timer intervals per paint, with
/// the first complete frame at zero. A job can sample alpha directly.
#[derive(Default)]
pub struct Fade {
    last: Option<Duration>,
    elapsed: Duration,
}
impl Fade {
    pub fn step(&mut self, clock: &Clock) -> u8 {
        let now = clock.now();
        if self.last.is_none() && clock.motion() == Motion::Nothing {
            self.elapsed = TRANSITION;
        }
        self.frame(now)
    }
    fn frame(&mut self, now: Duration) -> u8 {
        if let Some(last) = self.last.replace(now) {
            self.elapsed += now.saturating_sub(last).min(Duration::from_millis(30));
        }
        Self::alpha(self.elapsed)
    }
    pub fn alpha(elapsed: Duration) -> u8 {
        if elapsed >= TRANSITION {
            return 255;
        }
        (255. * car_brand::motion::ease(elapsed.as_secs_f64() / TRANSITION.as_secs_f64()))
            .round_ties_even() as u8
    }
    pub fn moving(&self) -> bool {
        self.elapsed < TRANSITION
    }
}
/// ARGB for Stage::veil. High Contrast never dims the owner.
pub fn veil(theme: &Theme, alpha: u8) -> Option<[u8; 4]> {
    let (strength, ink) = match theme.appearance() {
        Appearance::Contrast(_) => return None,
        Appearance::Dark => (0.32_f64, Token::ShadowDark),
        Appearance::Light => (0.20, Token::Ink),
    };
    let full = (strength * 255.).round_ties_even();
    let c = theme.colour(ink);
    Some([
        (full * f64::from(alpha) / 255.).round_ties_even() as u8,
        c.r,
        c.g,
        c.b,
    ])
}
pub fn cover<R: Receiver + 'static>(
    owner: &Window,
    receiver: &Rc<RefCell<R>>,
    theme: &Theme,
) -> Drawn<Option<Veil>> {
    let Some(ink) = veil(theme, 255) else {
        return Ok(None);
    };
    if !owner.visible() {
        return Ok(None);
    }
    let at = owner.visible_frame();
    let corner = if owner.stance() == Stance::Maximised {
        Corner::Square
    } else {
        owner.corner()
    };
    if corner != Corner::Squircle
        && let Some(flat) = Veil::flat(owner, receiver, at, ink, corner == Corner::Round)?
    {
        return Ok(Some(flat));
    }
    Veil::new(owner, receiver, at, |bytes| {
        shade(bytes, (at.w, at.h), owner.dpi().scale(), theme, corner, ink)
    })
    .map(Some)
}
pub(crate) fn shade(
    bytes: &mut [u8],
    (w, h): (i32, i32),
    scale: f32,
    theme: &Theme,
    corner: Corner,
    [a, r, g, b]: [u8; 4],
) {
    let rim = (corner == Corner::Squircle)
        .then(|| Corners::default().rim(&chrome::framed(theme).look, (w, h), scale));
    let circle = (corner == Corner::Round)
        .then(|| crate::paint::shape::Mask::new(w as usize, h as usize, 8. * f64::from(scale), 0.));
    let pixel = |alpha: u8| {
        let at = |part: u8| (u16::from(part) * u16::from(alpha) / 255) as u8;
        [at(b), at(g), at(r), alpha]
    };
    bytes.as_chunks_mut::<4>().0.fill(pixel(a));
    let span = rim.as_ref().map_or_else(
        || {
            if circle.is_some() {
                (8. * scale).ceil() as i32
            } else {
                0
            }
        },
        |r| r.span(),
    );
    for y in 0..span.min(h) {
        for x in 0..span.min(w) {
            let coverage = if let Some(edge) = &rim {
                edge.outer(x, y)
            } else if let Some(mask) = &circle {
                mask.coverage(x as isize, y as isize)
            } else {
                1.
            };
            let level = (255. * coverage).round_ties_even();
            let p = pixel((level * f64::from(a) / 255.).round_ties_even() as u8);
            for row in [y, h - 1 - y] {
                for col in [x, w - 1 - x] {
                    let start = (row * w + col) as usize * 4;
                    bytes[start..start + 4].copy_from_slice(&p);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ticket(u64);
mod manner;
mod session;
pub use manner::{Answers, Height, Manner};
pub use session::Session;
#[cfg(test)]
mod orders;
#[cfg(test)]
use session::{Action, State};
impl Ticket {
    fn new() -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Self(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .expect("ticket space exhausted"),
        )
    }
}
/// A request while busy waits its turn. A completion always names its own
/// ticket, even after its window went away. T may own a Modal and its tree.
pub struct Queue<T> {
    items: VecDeque<(Ticket, T)>,
    back: Option<NodeId>,
    minimised: bool,
    closed: bool,
}
impl<T> Default for Queue<T> {
    fn default() -> Self {
        Self {
            items: VecDeque::new(),
            back: None,
            minimised: false,
            closed: false,
        }
    }
}
impl<T> Queue<T> {
    pub fn ask(&mut self, request: T, focus: Option<NodeId>) -> Option<Ticket> {
        if self.closed {
            return None;
        }
        if self.items.is_empty() && self.back.is_none() {
            self.back = focus;
        }
        let id = Ticket::new();
        self.items.push_back((id, request));
        Some(id)
    }
    pub fn front(&mut self) -> Option<(Ticket, &mut T)> {
        let (ticket, item) = self.items.front_mut()?;
        Some((*ticket, item))
    }
    pub fn minimise(&mut self, yes: bool) {
        self.minimised = yes;
    }
    pub fn visible(&self) -> bool {
        !self.minimised && !self.items.is_empty()
    }
    pub fn finish(&mut self, id: Ticket) -> bool {
        let Some(i) = self.items.iter().position(|(t, _)| *t == id) else {
            return false;
        };
        self.items.remove(i);
        true
    }
    pub fn restore(&mut self, owner: &Tree) -> Option<NodeId> {
        if self.minimised || !self.items.is_empty() {
            return None;
        }
        self.back
            .take()
            .filter(|id| keys::stops(owner).contains(id))
    }
    pub fn owner_closed(&mut self) {
        self.closed = true;
        self.items.clear();
        self.back = None;
    }
}

#[derive(Clone, Copy)]
pub enum Sizing {
    Fixed,
    Resizable { minimum: (f32, f32) },
}
#[derive(Clone, Copy)]
pub enum Answer<'a> {
    Notice,
    /// A page builds its own rows in body. Size excludes the title (SoftDialog.BuildTitle).
    Page {
        width: f32,
        height: f32,
        sizing: Sizing,
        maximise: Option<&'a str>,
    },
    Question {
        accept: &'a str,
        cancel: &'a str,
        /// DashboardActions.cs 182-207. Plain gives the accent to dismissal.
        weight: Weight,
        start_on_cancel: bool,
    },
}
pub struct Prompt<'a> {
    pub title: &'a str,
    pub close: &'a str,
    pub body: &'a str,
    pub answer: Answer<'a>,
}
struct Root(String);
impl Widget for Root {
    fn name(&self) -> &str {
        &self.0
    }
    fn said(&self) -> Said<'_> {
        Said::new(Aria::Dialog, &self.0)
    }
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Canvas))
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.painter.fill(r, p.skin.colour(Token::Canvas));
    }
}
struct Card;
impl Widget for Card {
    fn ground(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Card))
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        p.skin.card(p.painter, r);
    }
}
struct Title(Words);
impl Widget for Title {
    fn name(&self) -> &str {
        self.0.text()
    }
    fn ink(&self, s: &Skin) -> Option<Colour> {
        Some(s.colour(Token::Ink))
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        self.0.line(m, Role::Heading).height
    }
    fn paint(&self, p: &Paint<'_, '_>, r: Rect) {
        self.0
            .draw_line(p, r, Role::Heading, p.skin.colour(Token::Ink));
    }
}
fn column() -> Style {
    Style::of(Kind::Column {
        gap: 0.,
        place: Place::Fill,
    })
}
fn row() -> Style {
    Style::of(Kind::Row {
        gap: 0.,
        place: Place::Centre,
    })
}
fn add(tree: &mut Tree, parent: NodeId, style: Style, widget: impl Widget) -> NodeId {
    tree.add(parent, style, Some(Box::new(widget)))
        .expect("live dialog parent")
}

pub struct Choice<'a> {
    pub label: &'a str,
    pub checked: bool,
    pub when_checked: &'a str,
}
pub struct Dialog {
    ink_cache: measure::Ink,
    pub choice: Option<NodeId>,
    messages: Option<[String; 2]>,
    pub tree: Tree,
    pub strip: NodeId,
    pub title: NodeId,
    pub close: NodeId,
    minimise: Option<NodeId>,
    pub maximise: Option<NodeId>,
    pub card: NodeId,
    pub body: NodeId,
    pub accept: Option<NodeId>,
    pub cancel: Option<NodeId>,
    pub default: Option<NodeId>,
    pub focus: Option<NodeId>,
    pub room: Room,
    pub sizing: Sizing,
    pub manner: Manner,
    pub(crate) wants_max: bool,
    skin: Skin,
    keys: Vec<(char, NodeId)>,
}

impl Dialog {
    /// DirectWrite's first ink, in place of the GDI bitmap scan. Use the
    /// same reading direction and scale as the layout pass.
    pub fn build(
        prompt: Prompt<'_>,
        setter: &Typesetter,
        m: Measuring<'_>,
        flow: Flow,
        skin: &Skin,
    ) -> Drawn<Self> {
        Self::with_choice(prompt, None, setter, m, flow, skin)
    }
    pub fn with_choice(
        prompt: Prompt<'_>,
        choice: Option<Choice<'_>>,
        setter: &Typesetter,
        m: Measuring<'_>,
        flow: Flow,
        skin: &Skin,
    ) -> Drawn<Self> {
        let theme = skin.theme();
        let sizing = match prompt.answer {
            Answer::Page { sizing, .. } => sizing,
            _ => Sizing::Fixed,
        };
        let factor = m.text.factor();
        let scale = m.scale;
        setter.set_scale(scale);
        m.measure.set_scale(scale);
        let exact = |v| controls::exact(v * factor, scale);
        let px = |v: f32| (v * factor * scale).round_ties_even() as i32;
        let dips = |n: i32| n as f32 / scale;
        let check = choice
            .as_ref()
            .map(|v| Spoken(controls::check::Check::new(v.label, v.checked)));
        let text = choice
            .as_ref()
            .filter(|v| v.checked)
            .map_or(prompt.body, |v| v.when_checked);
        let other = choice.as_ref().map_or(prompt.body, |v| v.when_checked);
        let label = Label::new(text, Role::Body, Token::Ink);
        let inner = measure::message(prompt.body, m)
            .max(measure::message(other, m))
            .max(check.as_ref().map_or(0., |b| b.widths(&m).ideal));
        let (width, extra, max_word) = match prompt.answer {
            Answer::Page {
                width,
                height,
                maximise,
                ..
            } => (px(width), px(height), maximise),
            _ => (
                (inner * scale - 0.0001).ceil() as i32 + 2 * px(16.) + px(24.),
                0,
                None,
            ),
        };
        let tall = [prompt.body, other]
            .into_iter()
            .map(|s| {
                Label::new(s, Role::Body, Token::Ink)
                    .height(&m, dips(width - 2 * px(16.) - 2 * px(12.)))
            })
            .fold(0., f32::max);
        let mut tree = Tree::new(column(), Some(Box::new(Root(prompt.title.into()))));
        let root = tree.root();
        let heading = Role::Heading.style(m.text);
        let line = m
            .measure
            .font_height(heading)
            .max(m.measure.extent("Ag", &Setting::line(heading)).height);
        let strip = tree
            .add(root, column().pad(Edges::of(exact(8.), 0.)), None)
            .unwrap();
        let words = Words::new(prompt.title, Role::Heading, Align::Start, Margin::Kept);
        let from = px(16.) + px(6.);
        let end = px(16.) + px(buttons::INSET.1) + px(buttons::WIDTH) + px(8.);
        let gap = px(buttons::GAP);
        let bw = px(buttons::WIDTH);
        let inset = px(buttons::INSET.1);
        let band = row()
            .pad(Edges {
                start: dips(from),
                end: dips(inset),
                ..Edges::default()
            })
            .least(0., line.max(exact(buttons::HEIGHT)));
        let band = tree.add(strip, band, None).unwrap();
        let title = add(
            &mut tree,
            band,
            Style::default().grow(1).place(Place::Fill),
            Title(words),
        );
        tree.add(
            band,
            Style::default().least(dips(end - bw - inset), 0.),
            None,
        );
        let button = |cmd, name| CaptionButton::new(cmd, name, theme);
        let leaf = Style::default();
        // Windows keeps both places when only Maximise is available.
        let minimise = max_word.map(|_| {
            let mut disabled = button(Command::Minimise, "Minimize");
            controls::Control::set_ability(
                &mut disabled,
                &Clock::new(Motion::Nothing),
                controls::Ability::Off,
            );
            let id = add(&mut tree, band, leaf, disabled);
            tree.add(band, leaf.least(dips(gap), 0.), None);
            id
        });
        let maximise = max_word.map(|word| {
            let id = add(&mut tree, band, leaf, button(Command::Maximise, word));
            tree.add(band, leaf.least(dips(gap), 0.), None);
            id
        });
        let close = add(&mut tree, band, leaf, button(Command::Close, prompt.close));
        let pad = Edges {
            bottom: exact(17.),
            ..Edges::all(exact(16.))
        };
        let ground = tree
            .add(root, column().pad(pad).least(0., dips(extra)).grow(1), None)
            .unwrap();
        let card = add(
            &mut tree,
            ground,
            column().pad(Edges::all(exact(12.))).grow(1),
            Card,
        );
        let body = if matches!(prompt.answer, Answer::Page { .. }) {
            tree.add(card, column().grow(1), None).unwrap()
        } else if tall > exact(240.) {
            let mut field = Field::new(EditKind::Log, prompt.title);
            field.limit = prompt.body.len().max(other.len()).max(field.limit);
            let mut editor = Editor::new(field);
            editor.load(text);
            add(
                &mut tree,
                card,
                Style::default().least(0., exact(240.)).grow(1),
                editor,
            )
        } else {
            add(
                &mut tree,
                card,
                Style::default().least(0., tall).grow(1),
                label,
            )
        };
        let (mut accept, mut cancel, mut default) = (None, None, None);
        let mut keys = vec![];
        let above = |gap| Edges {
            top: exact(gap),
            ..Edges::default()
        };
        let messages = choice.map(|_| [prompt.body.to_owned(), other.to_owned()]);
        let choice = check.map(|c| {
            let row = tree.add(card, column().pad(above(8.)), None).unwrap();
            add(&mut tree, row, Style::default(), c)
        });
        match prompt.answer {
            Answer::Question {
                accept: yes,
                cancel: no,
                weight,
                start_on_cancel,
            } => {
                let careful = weight != Weight::Primary;
                let safe = if careful {
                    Weight::Primary
                } else {
                    Weight::Plain
                };
                let (dismiss, no_key) = AnswerButton::new(no, safe, false);
                let (affirm, yes_key) = AnswerButton::new(yes, weight, true);
                let width_of =
                    |b: &AnswerButton| (b.widths(&m).ideal * scale - 0.0001).ceil() as i32;
                let (a, b) = (width_of(&affirm), width_of(&dismiss));
                let available = width - 2 * px(16.) - 2 * px(12.);
                let margin = px(9.);
                // DashboardActions.cs 187-201. Advance from the trailing edge
                // toward the start, keeping insertion and Tab order intact.
                let style = if a + b + 2 * margin > available {
                    Style::of(Kind::Column {
                        gap: 0.,
                        place: Place::End,
                    })
                    .pad(Edges {
                        start: dips(margin),
                        ..above(12.)
                    })
                } else {
                    Style::of(Kind::Row {
                        gap: dips(-a - b - margin),
                        place: Place::Centre,
                    })
                    .pad(Edges {
                        start: dips(available - a),
                        ..above(12.)
                    })
                };
                let foot = tree.add(card, style, None).unwrap();
                accept = Some(add(&mut tree, foot, Style::default(), affirm));
                cancel = Some(add(&mut tree, foot, Style::default(), dismiss));
                keys.extend(yes_key.zip(accept));
                keys.extend(no_key.zip(cancel));
                default = if careful || start_on_cancel {
                    cancel
                } else {
                    accept
                };
            }
            Answer::Notice | Answer::Page { .. } => {}
        }
        let room = Room {
            width,
            height: tree.tall(width, m),
            scale,
            flow,
        };
        tree.arrange(room, m);
        let mut dialog = Self {
            ink_cache: Default::default(),
            choice,
            messages,
            tree,
            strip,
            title,
            close,
            minimise,
            maximise,
            card,
            body,
            accept,
            cancel,
            default,
            keys,
            focus: default,
            room,
            sizing,
            manner: Manner::default(),
            wants_max: max_word.is_some(),
            skin: Skin::new(skin.drawing(), theme.clone()),
        };
        dialog.arrange(setter, m, room, prompt.title)?;
        if dialog.focus.is_none() {
            dialog.focus = dialog.stops().first().copied();
        }
        dialog.activation(&Clock::new(Motion::Nothing), true);
        Ok(dialog)
    }
    pub fn caption(&self) -> Caption {
        Caption {
            mirrored: self.room.flow == Flow::RightToLeft,
            minimise: self.minimise.map(|id| Placed {
                at: self.tree.pixels(id),
                on: false,
            }),
            maximise: self.maximise.map(|id| Placed {
                at: self.tree.pixels(id),
                on: true,
            }),
            close: Some(Placed {
                at: self.tree.pixels(self.close),
                on: true,
            }),
            solid: vec![self.tree.pixels(self.card)],
        }
    }
    /// Returns a hidden pair. Keep it while minimised, drop on owner close.
    fn windows<R: Receiver + 'static>(
        &mut self,
        owner: &Window,
        receiver: &Rc<RefCell<R>>,
        work: Pixels,
        theme: &Theme,
    ) -> Drawn<Modal> {
        let Room {
            width,
            height,
            scale,
            ..
        } = self.room;
        let size = (width as f32 / scale, height as f32 / scale);
        let plan = Plan {
            kind: WindowKind::Dialog {
                owner,
                sizable: matches!(self.sizing, Sizing::Resizable { .. }),
                holds: true,
            },
            title: self.tree.get::<Root>(self.tree.root()).unwrap().name(),
            at: car_platform::ui::window::modal::centred(
                owner.visible_frame(),
                work,
                (width, height),
            ),
            sizes: Sizes::new(
                size,
                match self.sizing {
                    Sizing::Fixed => size,
                    Sizing::Resizable { minimum } => minimum,
                },
            ),
            framed: Some(chrome::framed(theme)),
        };
        let modal = Modal::new(plan, receiver, work, None)?;
        for id in [Some(self.close), self.maximise, self.minimise]
            .into_iter()
            .flatten()
        {
            self.tree.change::<CaptionButton>(id, |b| {
                b.refresh(&modal.dialog);
                Some(Change::Look)
            });
        }
        modal
            .dialog
            .set_dark(theme.appearance() == Appearance::Dark);
        modal.dialog.set_caption(self.caption());
        Ok(modal)
    }
}
mod button;
mod keys;
mod measure;
pub use button::AnswerButton;
pub use keys::tab;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Accept,
    Cancel,
}
