//! The window routes events, W1 controls own press, focus and activation.
use crate::header::{COMMANDS, Shell};
use car_platform::ui::{
    frame,
    window::{Event, Key, Pointer, Press},
};
use car_ui::{
    access::Act,
    chrome::{CaptionButton, Spoken},
    clock::Clock,
    controls::{
        By, Control, Input, Key as ButtonKey, Where,
        button::Button,
        pill::Pill,
        tab::{Stand, Tab, Tabs},
    },
    tree::NodeId,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Caption(frame::Button),
    Page(&'static str),
    Refresh,
    Content(crate::page::Key),
    Pill,
    Restore,
    Save,
}

impl Action {
    pub(super) fn queue(
        self,
        actions: &mut std::collections::VecDeque<Self>,
        book: &mut super::Book,
        data: &super::Data,
    ) {
        // Row selection changes during input, before the batch of shell actions runs.
        if let Self::Content(key) = self
            && (key.starts_with("pending.") || key.starts_with("history."))
        {
            book.send(super::Message::Press(key), data);
        } else {
            actions.push_back(self);
        }
    }
}

#[test]
fn hunt_retry_is_bound_before_the_next_selection() {
    use crate::actions::tests::{data, map, matrix, mount, view};
    use car_machine::json::Value;
    use car_surface::wire::{Part, PendingRow};
    matrix(false, |layout, _, _| {
        let mut d = data("pending");
        d.snapshot.as_mut().unwrap().pending = Part::Got(
            ["a", "b"]
                .map(|id| {
                    let mut m = map(r#"{"code":"scheduled","thread_id":"example"}"#);
                    m.insert("interruption_id".into(), id.into());
                    PendingRow::read(Value::Object(m)).unwrap()
                })
                .into(),
        );
        let mut book = super::Book::default();
        let mut shell = mount(layout, &d, &mut book);
        let list = crate::actions::table::LIST;
        shell.nodes.focused = shell.nodes.id(list);
        let mut actions = std::collections::VecDeque::new();
        Action::Content("pending.retry").queue(&mut actions, &mut book, &d);
        book.input(
            &Event::Key(Key {
                code: 40,
                held: Default::default(),
                down: true,
                again: false,
            }),
            Some(list),
            &mut view(&mut shell, &d, layout),
        );
        for a in actions {
            if let Action::Content(key) = a {
                book.send(super::Message::Press(key), &d);
            }
        }
        book.flush(&mut d, 0);
        assert_eq!(d.drain()[0].1.argument, r#"{"interruption_id":"a"}"#);
    })
}

// Platform input arrives in display DIPs. The tree uses the additional
// accessibility text factor for both layout and drawing.
pub fn to_tree(mut event: Event, factor: f32) -> Event {
    match &mut event {
        Event::Pointer(
            Pointer::Moved(at)
            | Pointer::Down { at, .. }
            | Pointer::Up { at, .. }
            | Pointer::Wheel { at, .. },
        )
        | Event::Menu(Some(at)) => {
            at.x /= factor;
            at.y /= factor;
        }
        _ => {}
    }
    event
}

#[derive(Default)]
pub struct Router {
    pub focus: Option<NodeId>,
    pub hover: Option<NodeId>,
    pub capture: Option<NodeId>,
}

fn handle<T: Control>(shell: &mut Shell, id: NodeId, clock: &Clock, input: Input) -> bool {
    let at = Where {
        clock,
        rect: shell.tree.rect(id),
        flow: shell.room.flow,
        scale: shell.room.scale,
    };
    let mut clicked = false;
    shell.tree.change::<Spoken<T>>(id, |spoken| {
        let reply = spoken.0.handle(at, input);
        clicked = reply.event.is_some();
        reply.change
    });
    clicked
}

fn enabled(s: &Shell, id: NodeId) -> bool {
    use car_ui::controls::Ability::Ready;
    let button = s.tree.get::<Spoken<Button>>(id).map(|b| b.0.touch());
    let switch = s.tree.get::<crate::pages::settings::PowerSwitch>(id);
    button
        .or(switch.map(|s| s.control.0.touch()))
        .is_none_or(|t| t.ability() == Ready)
}
fn action(s: &Shell, id: NodeId) -> Option<Action> {
    if let Some(i) = s.tabs.iter().position(|&n| n == id) {
        return Some(Action::Page(s.names[i]));
    }
    if let Some(i) = s.captions.iter().position(|&n| n == id) {
        return Some(Action::Caption(COMMANDS[i]));
    }
    if s.pill == Some(id) {
        return Some(Action::Pill);
    }
    if s.nodes.buttons.contains(&id) {
        return Some(Action::Content(s.nodes.key(id)?));
    }
    let [restore, save] = s.footer?;
    if id == restore {
        Some(Action::Restore)
    } else if id == save {
        Some(Action::Save)
    } else {
        None
    }
}
fn tell(s: &mut Shell, id: NodeId, clock: &Clock, input: Input) -> Option<Action> {
    let action = action(s, id)?;
    let click = match action {
        Action::Caption(_) => {
            car_ui::controls::tell::<CaptionButton>(&mut s.tree, id, clock, s.room.flow, input)
                .event
                .is_some()
        }
        Action::Page(_) => handle::<Tab>(s, id, clock, input),
        Action::Save | Action::Restore | Action::Content(_) => {
            handle::<Button>(s, id, clock, input)
        }
        Action::Pill => handle::<Pill>(s, id, clock, input),
        Action::Refresh => false,
    };
    click.then_some(action)
}

/// Refuse at once. W1 holds the button faces for the same interval as the cursor.
#[derive(Default)]
pub(super) struct BusyHold(Option<std::time::Duration>);
impl BusyHold {
    pub fn follow(
        &mut self,
        s: &mut Shell,
        clock: &Clock,
        busy: bool,
    ) -> Option<std::time::Duration> {
        use car_ui::{
            clock::Motion,
            controls::{Ability, touch::BUSY_HOLD},
        };
        let ability = if busy { Ability::Busy } else { Ability::Ready };
        for id in s.footer.into_iter().flatten() {
            s.tree
                .change::<Spoken<Button>>(id, |b| b.0.set_ability(clock, ability));
        }
        if !busy {
            self.0 = None;
            return None;
        }
        let start = *self.0.get_or_insert(clock.now());
        if clock.motion() == Motion::Nothing {
            return Some(std::time::Duration::ZERO);
        }
        Some((start + BUSY_HOLD).saturating_sub(clock.now()))
    }
}

impl Router {
    pub fn focus(&mut self, s: &mut Shell, clock: &Clock, id: NodeId, by: By) {
        if !enabled(s, id)
            || !s.tabs.contains(&id)
                && !s.nodes.stops.contains(&id)
                && !s.footer.is_some_and(|f| f.contains(&id))
        {
            return;
        }
        if let Some(was) = self.focus.replace(id)
            && was != id
        {
            tell(s, was, clock, Input::Blur);
        }
        s.nodes.focused = Some(id);
        if by == By::Keyboard {
            car_ui::access::show(&mut s.tree, clock, id)
        }
        tell(s, id, clock, Input::Focus(by));
    }
    pub fn accessible(
        &mut self,
        s: &mut Shell,
        clock: &Clock,
        id: NodeId,
        act: Act,
    ) -> Option<Action> {
        match act {
            Act::Focus => {
                self.focus(s, clock, id, By::Keyboard);
                None
            }
            Act::Press | Act::Choose if enabled(s, id) => action(s, id),
            _ => None,
        }
    }
    fn key(&mut self, s: &mut Shell, clock: &Clock, k: Key, current: &str) -> Option<Action> {
        if k.down && k.code == 0x74 {
            return Some(Action::Refresh);
        }
        if k.down
            && matches!(k.code, 33 | 34)
            && let Some(id) = s.nodes.scroll
        {
            s.tree.scroll(id, |p| p.page(clock, k.code == 33, false));
            return None;
        }
        if k.down && k.code == 9 {
            let index = s.names.iter().position(|n| *n == current).unwrap_or(0);
            if k.held.control {
                let len = s.tabs.len();
                let next = (index + if k.held.shift { len - 1 } else { 1 }) % len;
                return Some(Action::Page(s.names[next]));
            }
            let mut stops = s
                .tabs
                .iter()
                .copied()
                .chain(s.nodes.stops.iter().copied())
                .chain(s.footer.into_iter().flatten())
                .collect::<Vec<_>>();
            // The edition adds the shared slot last, then moves it visually to the
            // front. Its tab order remains after Cancel all and Rescan.
            if current == "pending" && s.nodes.id("pending.kind").is_some() {
                let at = |key| {
                    s.nodes
                        .id(key)
                        .and_then(|id| stops.iter().position(|n| *n == id))
                };
                if let (Some(list), Some(cancel), Some(rescan)) = (
                    at("records"),
                    at("pending.cancel_all"),
                    at("pending.rescan"),
                ) && list < cancel
                    && cancel < rescan
                {
                    stops[list + 1..=rescan].rotate_left(cancel - list - 1);
                }
            }
            // From where the keyboard is, also where that went off under it.
            let len = stops.len();
            let step = if k.held.shift { len - 1 } else { 1 };
            let from = self
                .focus
                .and_then(|id| stops.iter().position(|n| *n == id))
                .unwrap_or(if k.held.shift { 0 } else { len - 1 });
            if let Some(next) = (1..=len)
                .map(|n| stops[(from + n * step) % len])
                .find(|&id| enabled(s, id))
            {
                self.focus(s, clock, next, By::Keyboard);
                if !k.held.shift {
                    let at = Where {
                        clock,
                        scale: s.room.scale,
                        rect: s.tree.rect(next),
                        flow: s.room.flow,
                    };
                    s.tree.change::<car_ui::list::List>(next, |list| {
                        list.sortable.then(|| {
                            list.focus_heading(at, 0);
                            car_ui::tree::Change::Look
                        })
                    });
                }
            }
            return None;
        }
        let id = self.focus?;
        let key = match k.code {
            13 => ButtonKey::Enter,
            32 => ButtonKey::Space,
            27 => ButtonKey::Escape,
            37 => ButtonKey::Left,
            38 => ButtonKey::Up,
            39 => ButtonKey::Right,
            40 => ButtonKey::Down,
            _ => return None,
        };
        if k.down
            && let Some(next) = Tabs::new(s.tabs.clone(), Stand::Strip).arrow(id, key, s.room.flow)
        {
            self.focus(s, clock, next, By::Keyboard);
            return action(s, next);
        }
        tell(
            s,
            id,
            clock,
            if k.down {
                Input::KeyDown(key)
            } else {
                Input::KeyUp(key)
            },
        )
    }
    fn bar(&mut self, s: &mut Shell, clock: &Clock, e: &Event) -> bool {
        let Some(id) = s.nodes.scroll else {
            return false;
        };
        let held = self.capture == Some(id);
        if held
            && matches!(
                e,
                Event::Uncaptured
                    | Event::Focus(false)
                    | Event::Pointer(Pointer::Up {
                        press: Press::Left,
                        ..
                    })
            )
        {
            self.capture = None;
            s.tree.scroll(id, |p| p.release(false));
            return true;
        }
        let Some(track) = s.tree.track(id) else {
            return false;
        };
        let (at, down) = match e {
            Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                ..
            }) => (*at, true),
            Event::Pointer(Pointer::Moved(at)) => (*at, false),
            Event::Pointer(Pointer::Left) if self.hover == Some(id) => {
                s.tree.scroll(id, |p| p.release(false));
                self.hover = None;
                return false;
            }
            _ => return false,
        };
        let over = track.contains(at);
        let px = |v: f32| (v * s.room.scale).round_ties_even() as i32;
        let (len, y) = (px(track.h), px(at.y - track.y));
        if down && over {
            self.capture = Some(id);
            s.tree.scroll(id, |p| p.press(clock, len, y));
            return true;
        }
        if !down && (held || over || self.hover == Some(id)) {
            s.tree.scroll(id, |p| p.point(len, y, over));
            if over || held {
                if let Some(old) = self.hover.replace(id)
                    && old != id
                {
                    tell(s, old, clock, Input::Leave);
                }
                return true;
            }
        }
        false
    }
    pub fn route(
        &mut self,
        s: &mut Shell,
        clock: &Clock,
        event: Event,
        current: &str,
    ) -> Option<Action> {
        if self.bar(s, clock, &event) {
            return None;
        }
        match event {
            Event::Key(k) => return self.key(s, clock, k, current),
            Event::Caption(button, look) => {
                let id = s.captions[COMMANDS.iter().position(|&b| b == button)?];
                s.tree
                    .change::<CaptionButton>(id, |c| c.non_client(clock, look));
            }
            Event::Pointer(Pointer::Wheel {
                notches,
                across: false,
                ..
            }) => {
                if let Some(id) = s.nodes.scroll {
                    s.tree.scroll(id, |p| {
                        p.wheel(
                            clock,
                            (120. * notches) as i32,
                            car_ui::scroll::Wheel::system(),
                        )
                    });
                }
            }
            Event::Pointer(Pointer::Moved(at)) => {
                let next = self
                    .capture
                    .or_else(|| s.tree.at(at))
                    .filter(|&id| action(s, id).is_some());
                if next != self.hover
                    && let Some(was) = self.hover
                {
                    tell(s, was, clock, Input::Leave);
                }
                self.hover = next;
                tell(s, next?, clock, Input::Move(at));
            }
            Event::Pointer(Pointer::Left) => {
                if let Some(id) = self.hover.take() {
                    tell(s, id, clock, Input::Leave);
                }
            }
            Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                ..
            }) => {
                let id = s.tree.at(at)?;
                if !enabled(s, id) {
                    return None;
                }
                if action(s, id)? != Action::Pill {
                    self.capture = Some(id)
                }
                self.focus(s, clock, id, By::Pointer);
                return tell(s, id, clock, Input::Down(at));
            }
            Event::Pointer(Pointer::Up {
                at,
                press: Press::Left,
            }) => return tell(s, self.capture.take()?, clock, Input::Up(at)),
            Event::Uncaptured | Event::Focus(false) => {
                if let Some(id) = self.capture.take() {
                    tell(s, id, clock, Input::Lost);
                }
                if let Some(id) = self.hover.take() {
                    tell(s, id, clock, Input::Leave);
                }
                if event == Event::Focus(false)
                    && let Some(id) = self.focus
                {
                    tell(s, id, clock, Input::Blur);
                }
            }
            _ => {}
        }
        None
    }
}

#[test]
fn pending_tabs_through_the_shared_slot_after_rescan() {
    use crate::actions::tests::{data, matrix, mount, view};
    matrix(false, |layout, _, _| {
        let d = data("pending");
        let mut shell = mount(layout, &d, &mut super::Book::default());
        let records = shell.nodes.id("records").unwrap();
        let cancel = shell.nodes.id("pending.cancel_all").unwrap();
        let rescan = shell.nodes.id("pending.rescan").unwrap();
        let retry = shell.nodes.id("pending.retry").unwrap();
        for button in [cancel, rescan, retry] {
            view(&mut shell, &d, layout).enable(button, true);
        }
        let mut router = Router {
            focus: Some(records),
            ..Default::default()
        };
        let tab = |router: &mut Router, s: &mut Shell, shift| {
            router.key(
                s,
                layout.clock,
                Key {
                    code: 9,
                    down: true,
                    again: false,
                    held: car_platform::ui::window::Held {
                        shift,
                        ..Default::default()
                    },
                },
                "pending",
            );
            router.focus.unwrap()
        };
        assert_eq!(tab(&mut router, &mut shell, false), retry);
        let slot = shell.nodes.id("pending.note").unwrap();
        shell.nodes.name("pending.kind", slot);
        router.focus = Some(records);
        for expected in [cancel, rescan, retry] {
            assert_eq!(tab(&mut router, &mut shell, false), expected);
        }
        for expected in [rescan, cancel, records] {
            assert_eq!(tab(&mut router, &mut shell, true), expected);
        }
    });
}
