//! Shared single-card dialog, button strip and routing for W1 controls.
use super::*;
use car_platform::ui::{
    Rect,
    clipboard::Clipboard,
    window::{Pointer, Press},
};
use car_ui::{
    chrome::Spoken,
    clock::{Clock, Motion},
    controls::{
        self, Ability, By, Control, Input as Signal,
        button::{Button, Weight},
    },
    dialog::{self, Prompt, Sizing},
    edit::{Clicks, Editor},
    layout::{Edges, Kind, Place, Style},
    theme::{Role, Token},
    tree::{Change, Label, NodeId, Paint, Tree, Widget},
};
use std::time::Duration;

pub(crate) type Id = NodeId;
pub(crate) type Face = Spoken<Button>;

pub(crate) fn add(tree: &mut Tree, parent: Id, style: Style, w: impl Widget) -> Id {
    tree.add(parent, style, Some(Box::new(w))).unwrap()
}
pub(crate) fn column() -> Style {
    Style::of(Kind::Column {
        gap: 0.,
        place: Place::Fill,
    })
}
pub(crate) fn row() -> Style {
    Style::of(Kind::Row {
        gap: 9.,
        place: Place::Centre,
    })
}
pub(crate) fn label(tree: &mut Tree, parent: Id, name: &str, ink: Token) -> Id {
    let holder = tree
        .add(parent, column().pad(Edges::of(3., 0.)), None)
        .unwrap();
    add(
        tree,
        holder,
        Style::default(),
        Label::new(name, Role::Body, ink),
    )
}
pub(crate) fn set(tree: &mut Tree, id: Id, value: &str) {
    tree.change::<Label>(id, |l| l.set_text(value))
}
pub(crate) fn button(tree: &mut Tree, parent: Id, name: &str, weight: Weight) -> Id {
    add(
        tree,
        parent,
        Style::default(),
        Spoken(Button::new(name, weight)),
    )
}
pub(crate) fn enable(tree: &mut Tree, id: Id, c: &Clock, on: bool) {
    tree.change::<Face>(id, |b| {
        b.0.set_ability(c, if on { Ability::Ready } else { Ability::Off })
    })
}

pub(crate) struct Frame {
    pub setter: Typesetter,
    pub footer: Id,
}
/// Sample the same clock used for painting. The dialog host owns that clock.
struct Pulse(Rc<Clock>);
impl Widget for Pulse {
    fn paint(&self, p: &Paint<'_, '_>, _: Rect) {
        self.0.set_motion(p.clock.motion());
        self.0.tick(p.clock.now());
    }
}
impl Frame {
    pub fn new(
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
        (title, maximise): (&str, Option<&str>),
        locale: &str,
        size: (f32, f32),
    ) -> Drawn<(Dialog, Self)> {
        let close = crate::hero::word(locale, "action.close");
        let mut d = Dialog::build(
            Prompt {
                title,
                close: &close,
                body: "",
                answer: dialog::Answer::Page {
                    width: size.0,
                    height: size.1,
                    sizing: Sizing::Resizable {
                        minimum: (320., 240.),
                    },
                    maximise,
                },
            },
            setter,
            m,
            room.flow,
            skin,
        )?;
        let footer = add(
            &mut d.tree,
            d.card,
            row().pad(Edges {
                top: 12.,
                ..Edges::default()
            }),
            Pulse(Rc::new(Clock::new(Motion::All))),
        );
        d.tree.add(footer, Style::default().grow(1), None);
        Ok((
            d,
            Self {
                setter: setter.for_edit(),
                footer,
            },
        ))
    }
    pub fn layout(&self, d: &mut Dialog) {
        self.setter.set_scale(d.room.scale);
        let m = crate::page::measure(&self.setter, d.room);
        if d.tree.is_stale(d.room) {
            d.tree.arrange(d.room, m)
        }
    }
    pub fn ready(&self, d: &mut Dialog, id: Id) {
        self.layout(d);
        d.focus(&Clock::new(Motion::Nothing), id, By::Pointer);
    }
}
pub(crate) struct Turn<'a> {
    pub dialog: &'a mut Dialog,
    pub data: &'a Data,
    pub out: &'a mut Vec<Effect>,
    pub event: Option<&'a Event>,
    pub click: Option<Id>,
    pub now: Duration,
    pub clip: &'a mut dyn Clipboard,
    pub input: &'a Input,
    pub reply: Option<(Key, Answer)>,
    pub reading: &'a mut std::collections::HashMap<Key, bool>,
    pub saving: &'a mut bool,
    pub close: bool,
    pub cursor: Option<car_platform::ui::window::Cursor>,
}
impl Turn<'_> {
    pub fn submit(&mut self, tag: Key, c: Call, work: Work) -> bool {
        if self.reading.contains_key(tag)
            || work == Work::Action && self.data.busy.waiting()
            || work != Work::Read && *self.saving
        {
            return false;
        }
        if work != Work::Read {
            *self.saving = true
        }
        self.reading.insert(tag, true);
        self.out.push(Effect::Call(tag, c, work));
        true
    }
}
pub(crate) struct Input {
    pub clock: Rc<Clock>,
    down: Option<Id>,
    hot: Option<Id>,
    focus: Option<Id>,
    blink: Duration,
    pub activated: std::collections::VecDeque<Id>,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            clock: Rc::new(Clock::new(Motion::All)),
            down: None,
            hot: None,
            focus: None,
            blink: Duration::ZERO,
            activated: Default::default(),
        }
    }
}
impl Input {
    pub fn route(
        &mut self,
        d: &mut Dialog,
        event: Option<&Event>,
        clip: &mut dyn Clipboard,
        now: Duration,
    ) -> Option<Id> {
        if self.focus.is_none() {
            d.tree.walk(|node| {
                if let Some(p) = d.tree.get::<Pulse>(node.id) {
                    self.clock = p.0.clone()
                }
            });
        }
        let clock = &self.clock;
        let send = |d: &mut Dialog, id: Id, signal| {
            if d.tree.get::<Spoken<controls::link::Link>>(id).is_some() {
                controls::tell::<Spoken<controls::link::Link>>(
                    &mut d.tree,
                    id,
                    clock,
                    d.room.flow,
                    signal,
                )
                .event
                .map(|_| id)
            } else {
                controls::tell::<Face>(&mut d.tree, id, clock, d.room.flow, signal)
                    .event
                    .map(|_| id)
            }
        };
        if self.focus != d.focus {
            if let Some(id) = self.focus {
                send(d, id, Signal::Blur);
            }
            self.focus = d.focus;
            if let Some(id) = d.focus {
                send(d, id, Signal::Focus(By::Keyboard));
            }
        }
        let mut click = if event.is_none() {
            self.activated.pop_front()
        } else {
            None
        };
        let mut target = d.focus;
        match event {
            Some(Event::Pointer(Pointer::Down {
                press: Press::Left,
                at,
                ..
            })) => {
                self.down = d.tree.at(*at);
                target = self.down;
                if let Some(id) = target {
                    send(d, id, Signal::Down(*at));
                }
            }
            Some(Event::Pointer(Pointer::Moved(p))) => {
                target = self.down.or_else(|| d.tree.at(*p));
                if target != self.hot
                    && let Some(old) = self.hot
                {
                    send(d, old, Signal::Leave);
                }
                self.hot = target;
                if let Some(id) = target {
                    send(d, id, Signal::Move(*p));
                }
            }
            Some(Event::Pointer(Pointer::Up {
                press: Press::Left,
                at,
            })) => {
                target = self.down.take();
                if let Some(id) = target {
                    click = send(d, id, Signal::Up(*at))
                }
            }
            Some(Event::Uncaptured | Event::Focus(false) | Event::Pointer(Pointer::Left)) => {
                if let Some(old) = self.hot.take() {
                    send(d, old, Signal::Leave);
                }
                if !matches!(event, Some(Event::Pointer(Pointer::Left)))
                    && let Some(old) = self.down.take()
                {
                    send(d, old, Signal::Lost);
                }
            }
            Some(Event::Key(k)) if matches!(k.code, 13 | 32) && !k.held.control && !k.held.alt => {
                let key = if k.code == 13 {
                    controls::Key::Enter
                } else {
                    controls::Key::Space
                };
                if let Some(id) = target {
                    click = send(
                        d,
                        id,
                        if k.down {
                            Signal::KeyDown(key)
                        } else {
                            Signal::KeyUp(key)
                        },
                    );
                }
            }
            Some(Event::Text('\r'))
                if target.is_some_and(|id| {
                    d.stops().contains(&id)
                        && (d.tree.get::<Face>(id).is_some()
                            || d.tree.get::<Spoken<controls::link::Link>>(id).is_some())
                }) =>
            {
                click = target
            }
            // The dialog routes the wheel once, from the inner editor out.
            Some(Event::Pointer(Pointer::Wheel { .. })) => return None,
            _ => {}
        }
        if let Some(id) = target {
            let clicks = Clicks::system(d.room.scale);
            d.tree.change::<Editor>(id, |edit| {
                if let Some(event) = event {
                    let _ = edit.route(event, clock, &clicks, clip);
                    self.blink = now;
                }
                edit.blink((now.saturating_sub(self.blink).as_millis() / 500).is_multiple_of(2));
                Some(Change::Look)
            });
        }
        click
    }
}

pub(super) fn access(
    d: &mut Dialog,
    input: &mut Input,
    request: &crate::page::DialogAction,
) -> bool {
    use car_ui::access::Act;
    let id = request.id;
    if d.tree.get::<Editor>(id).is_some() && request.act != Act::Focus {
        d.tree.change::<Editor>(id, |e| {
            e.perform(request.act.clone())
                .unwrap_or(false)
                .then_some(Change::Look)
        });
        return true;
    }
    if request.act == Act::Press
        && Some(id) != d.accept
        && Some(id) != d.cancel
        && (d.tree.get::<Face>(id).is_some()
            || d.tree.get::<Spoken<controls::link::Link>>(id).is_some())
    {
        if d.stops().contains(&id) {
            input.activated.push_back(id);
        }
        return true;
    }
    false
}
