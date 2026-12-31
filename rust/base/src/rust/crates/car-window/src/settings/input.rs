//! Translate just the field's events. The shell retains Tab, closed-field
//! wheel, the page scrollbar, and the ordinary buttons.
use super::*;
use car_platform::ui::clipboard::System;
use car_ui::{
    controls::{
        self, By, Key as ButtonKey, check::Check, choice::Choice, number::Number, switch::Switch,
        tab::Tab,
    },
    edit::{Clicks, Reply as EditReply},
    tree::{Room, Tree},
};

#[derive(Default)]
pub struct State {
    focus: Option<Id>,
    hover: Option<Id>,
    down: Option<Id>,
    access: Vec<(Key, Act)>,
    pointer: Option<Key>,
}
impl State {
    pub fn reset(&mut self) {
        self.focus = None;
        self.hover = None;
        self.down = None;
    }
    /// A control that is gone holds nothing any more; the others go on.
    pub fn sweep(&mut self, tree: &Tree) {
        for id in [&mut self.focus, &mut self.hover, &mut self.down] {
            *id = id.filter(|&id| tree.holds(id))
        }
    }
}
// The shell routes the section content's scrollbar. The navigation group
// only has its own track when the available height is less than five tabs.
fn sections(v: &mut View<'_>, event: &Event, input: Option<Input>, out: &mut Vec<Effect>) -> bool {
    use car_ui::scroll::{Hold, Wheel};
    let Some(id) = v.nodes.id("settings.sections") else {
        return false;
    };
    let Some(track) = v.tree.track(id) else {
        return false;
    };
    if let Event::Pointer(Pointer::Wheel {
        at,
        notches,
        across: false,
        ..
    }) = event
        && v.tree.rect(id).contains(*at)
    {
        v.tree.scroll(id, |p| {
            p.wheel(v.clock, (120. * notches) as i32, Wheel::system())
        });
        return true;
    }
    let Some(i) = input else { return false };
    let pointer = match i {
        Input::Down(p) | Input::Move(p) | Input::Up(p) => Some(p),
        Input::Lost | Input::Leave => None,
        _ => return false,
    };
    v.tree
        .scroll(id, |p| {
            let held = matches!(p.hold(), Hold::Pill { .. } | Hold::Groove { .. });
            let used = p.input(v.clock, track, false, v.room.flow, pointer, i);
            if used && matches!(i, Input::Down(_)) {
                out.push(Effect::Capture(true))
            }
            if held && matches!(i, Input::Up(_) | Input::Lost) {
                out.push(Effect::Capture(false))
            }
            used
        })
        .unwrap_or_default()
}
pub fn translate(e: &Event) -> Option<Input> {
    Some(match *e {
        Event::Pointer(Pointer::Down {
            at,
            press: Press::Left,
            ..
        }) => Input::Down(at),
        Event::Pointer(Pointer::Moved(at)) => Input::Move(at),
        Event::Pointer(Pointer::Up {
            at,
            press: Press::Left,
        }) => Input::Up(at),
        Event::Pointer(Pointer::Left) => Input::Leave,
        Event::Focus(false) | Event::Uncaptured => Input::Lost,
        Event::Key(k) => {
            let k2 = match k.code {
                13 => ButtonKey::Enter,
                32 => ButtonKey::Space,
                27 => ButtonKey::Escape,
                35 => ButtonKey::End,
                36 => ButtonKey::Home,
                37 => ButtonKey::Left,
                38 => ButtonKey::Up,
                39 => ButtonKey::Right,
                40 => ButtonKey::Down,
                _ => return None,
            };
            if k.down {
                Input::KeyDown(k2)
            } else {
                Input::KeyUp(k2)
            }
        }
        _ => return None,
    })
}
pub fn feed(tree: &mut Tree, id: Id, clock: &Clock, room: Room, input: Input) -> (bool, bool) {
    macro_rules! give {
        ($t:ty) => {
            if tree.get::<$t>(id).is_some() {
                let result = controls::tell::<$t>(tree, id, clock, room.flow, input);
                return (result.taken, result.event.is_some());
            }
        };
    }
    give!(Spoken<Tab>);
    give!(Spoken<Check>);
    give!(Spoken<Switch>);
    give!(Spoken<Choice>);
    if tree.get::<power::PowerSwitch>(id).is_some() {
        let at = controls::Where {
            rect: tree.rect(id),
            clock,
            flow: room.flow,
            scale: room.scale,
        };
        let mut result = (false, false);
        tree.change::<power::PowerSwitch>(id, |s| {
            let r = s.control.handle(at, input);
            result = (r.taken, r.event.is_some());
            r.change
        });
        return result;
    }
    if let Some(field) = tree.get::<dropdown::Field>(id) {
        let mut combo = field.combo.borrow_mut();
        combo.handle(
            controls::Where {
                rect: tree.rect(id),
                clock,
                flow: room.flow,
                scale: room.scale,
            },
            input,
        );
        drop(combo);
        tree.mark(id);
    }
    if let Input::Focus(_) | Input::Blur = input {
        tree.change::<Editor>(id, |e| {
            e.focus(clock, input != Input::Blur);
            Some(Change::Look)
        });
        let r = controls::tell::<Number>(tree, id, clock, room.flow, input);
        if let Some(value) = r.event {
            tree.change::<Number>(id, |n| n.set(value.0))
        }
    }
    (false, false)
}
pub fn editor(
    tree: &mut Tree,
    id: Id,
    clock: &Clock,
    room: Room,
    e: &Event,
    input: Option<Input>,
    owner: isize,
) -> bool {
    let clicks = Clicks::system(room.scale);
    let mut taken = false;
    let mut route = |edit: &mut Editor| {
        taken = matches!(
            edit.route(e, clock, &clicks, &mut System(owner)),
            // The window routes WM_CONTEXTMENU separately, including menu keys.
            Ok(EditReply::Taken)
        );
        taken.then_some(Change::Look)
    };
    if tree.get::<Editor>(id).is_some() {
        tree.change::<Editor>(id, route);
        return taken;
    }
    if tree.get::<Number>(id).is_none() {
        return false;
    }
    if let Some(i) = input {
        let reply = controls::tell::<Number>(tree, id, clock, room.flow, i);
        if let Some(set) = reply.event {
            tree.change::<Number>(id, |n| n.set(set.0));
            return true;
        }
        if reply.taken || matches!(i, Input::KeyDown(ButtonKey::Down | ButtonKey::Up)) {
            return true;
        }
    }
    if matches!(e, Event::Pointer(Pointer::Wheel { .. })) {
        return false;
    }
    tree.change::<Number>(id, |n| route(n.editor()));
    taken
}
fn typed_count(s: &str) -> Value {
    let digits: String = s
        .chars()
        .map(|c| {
            car_machine::pytext::decimal_value(c)
                .and_then(|n| char::from_digit(n, 10))
                .unwrap_or(c)
        })
        .collect();
    digits
        .parse::<i64>()
        .map_or_else(|_| Value::from(s), Value::from)
}

impl Settings {
    pub fn access(&mut self, k: Key, a: Act, d: &Data, out: &mut Vec<Effect>) {
        match a {
            Act::Choose | Act::Press | Act::Toggle if !self.rows.combos.contains_key(k) => {
                self.press(k, d, out)
            }
            Act::Set(_) | Act::Write(_) if self.rows.names.contains_key(k) => {
                let name = &self.rows.names[k];
                if let Some(f) = self.model.field(name)
                    && text(f, "type") == Some("integer")
                {
                    let value = match a {
                        Act::Set(value) => typed_count(&value.to_string()),
                        Act::Write(s) => typed_count(&s),
                        _ => return,
                    };
                    self.model.set(name, value);
                    self.rebuild = true
                }
            }
            Act::Open | Act::Close | Act::Choose | Act::Press => self.input.access.push((k, a)),
            _ => {}
        }
    }
    /// A text of the page, written or marked by another program: in the control itself, as a person does it.
    pub fn text_access(&mut self, k: Key, a: Act, v: &mut View<'_>, out: &mut Vec<Effect>) {
        let Some(id) = v.nodes.id(k) else { return };
        // Where it is only to be looked at, the keyboard and the caret stay.
        let seen = matches!(a, Act::ShowText(..));
        let mut done = false;
        v.tree.change::<Editor>(id, |e| {
            done = e.perform(a).unwrap_or(false);
            done.then_some(Change::Look)
        });
        if done && !seen {
            self.wrote(k, id, v, out);
            out.push(Effect::Focus(k))
        }
    }
    /// What the field `id` holds now is the page's.
    fn wrote(&mut self, k: Key, id: Id, v: &mut View<'_>, out: &mut Vec<Effect>) {
        let (Some(edit), Some(c)) = (v.tree.get::<Editor>(id), &mut self.continuation) else {
            return;
        };
        let target = if k == GLOBAL {
            &mut c.global
        } else {
            &mut c.local
        };
        let changed = target.value() != edit.value();
        if changed || target.selection() != edit.selection() {
            *target = edit.clone()
        }
        if changed {
            continuation::recount(v, k, target.value());
            c.commit(&mut self.model);
            c.schedule(&self.model, out)
        }
    }
    pub fn update_controls(&mut self, v: &mut View<'_>) {
        // The shell routes its own tabs, including whether focus came from the pointer.
        let focus = v.nodes.focused.filter(|&id| v.nodes.key(id).is_some());
        if self.input.focus != focus {
            if let Some(id) = self.input.focus {
                feed(v.tree, id, v.clock, v.room, Input::Blur);
            }
            self.input.focus = focus;
            if let Some(id) = focus {
                let by = if self
                    .input
                    .pointer
                    .take()
                    .is_some_and(|key| v.nodes.id(key) == Some(id))
                {
                    By::Pointer
                } else {
                    By::Keyboard
                };
                feed(v.tree, id, v.clock, v.room, Input::Focus(by));
            }
        }
        for (key, act) in std::mem::take(&mut self.input.access) {
            if let Some(id) = v.nodes.id(key)
                && let Some(field) = v.tree.get::<dropdown::Field>(id)
            {
                let act = if matches!(act, Act::Press | Act::Choose) {
                    Act::Open
                } else {
                    act
                };
                let result = field.combo.borrow_mut().perform(v.clock, act, None);
                if result == Some(car_ui::combo::Event::Opened) {
                    self.rows.layer.show(v.tree, id, v.room)
                }
                v.tree.change_all(Change::Look)
            }
        }
        let toggle = |v: &mut View<'_>, k: Key, on| {
            if let Some(id) = v.nodes.id(k) {
                v.tree
                    .change::<Spoken<Check>>(id, |c| c.0.set_on(v.clock, on));
                v.tree
                    .change::<Spoken<Switch>>(id, |c| c.0.set_on(v.clock, on));
            }
        };
        toggle(v, "setting.__startup", self.model.startup);
        for (key, n) in &self.rows.names {
            if let Some(Value::Bool(on)) = self.model.values.get(n.as_str()) {
                toggle(v, key, *on)
            }
        }
        for (key, options) in &self.rows.combos {
            let Some(name) = self.rows.names.get(key) else {
                continue;
            };
            if let Some(id) = v.nodes.id(key)
                && let Some(i) = options.iter().position(|o| *o == self.model.get(name))
            {
                v.tree.change::<dropdown::Field>(id, |f| {
                    let mut c = f.combo.borrow_mut();
                    (!c.is_open() && c.selected() != Some(i)).then(|| {
                        c.select(Some(i));
                        Change::Look
                    })
                })
            }
        }
        if let Some(id) = v.nodes.id(power::SWITCH) {
            self.power.follow(v, id)
        }
        for (button, field) in [("clear.global", GLOBAL), ("clear.reason", LOCAL)] {
            if let (Some(id), Some(edit)) = (v.nodes.id(button), v.nodes.id(field)) {
                v.free(id, v.nodes.stops.contains(&edit));
            }
        }
        if !self.rows.stays.is_empty() {
            let chosen = list(&self.model.values, "notices_stay");
            for (&node, kind) in &self.rows.stays {
                v.tree.change::<Spoken<Check>>(node, |c| {
                    c.0.set_on(v.clock, chosen.contains(&kind.as_str()))
                });
            }
        }
        advanced::warn(v, &self.model);
        if let Some(id) = v.nodes.id("retry.preview") {
            let sentence = advanced::retry(&words(v), &self.model);
            v.tree.change::<Label>(id, |l| l.set_text(&sentence))
        }
    }
    pub fn route(
        &mut self,
        e: &Event,
        key: Option<Key>,
        v: &mut View<'_>,
        out: &mut Vec<Effect>,
    ) -> bool {
        let input = translate(e);
        let pointer = matches!(e, Event::Pointer(_) | Event::Uncaptured);
        let wheel = matches!(e, Event::Pointer(Pointer::Wheel { .. }));
        let aimed = if wheel {
            if let Event::Pointer(Pointer::Wheel { at, .. }) = e {
                v.tree.at(*at)
            } else {
                None
            }
        } else {
            key.and_then(|k| v.nodes.id(k))
        };
        let open = self.rows.layer.open();
        if open.is_none() && self.input.down.is_none() && sections(v, e, input, out) {
            return true;
        }
        let id = if matches!(e, Event::Woken) {
            // What the input method did, for the very field it was done in.
            aimed
        } else {
            open.or(if pointer { self.input.down } else { None })
                .or(aimed)
        };
        if matches!(input, Some(Input::Move(_) | Input::Leave | Input::Lost)) {
            if self.input.hover != id
                && let Some(old) = self.input.hover.take()
            {
                feed(v.tree, old, v.clock, v.room, Input::Leave);
            }
            self.input.hover = id
        }
        if matches!(input, Some(Input::Up(_) | Input::Lost)) && self.input.down.take().is_some() {
            out.push(Effect::Capture(false))
        }
        if matches!(e, Event::Focus(false)) {
            if let Some(old) = self.input.focus.take() {
                feed(v.tree, old, v.clock, v.room, Input::Blur);
            }
            if let Some(id) = open {
                feed(v.tree, id, v.clock, v.room, Input::Blur);
                v.tree.change_all(Change::Look)
            }
            return false;
        }
        let Some(id) = id else { return false };
        let Some(k) = v.nodes.key(id) else {
            return false;
        };
        if v.nodes.buttons.contains(&id) {
            return false;
        }
        let style = self.rows.styles.iter().position(|p| p.0 == k);
        if !v.nodes.stops.contains(&id)
            && !(style.is_some() && self.model.allowed("continuation_style"))
        {
            return false;
        }
        if matches!(input, Some(Input::Down(_))) {
            self.input.pointer = Some(k);
            self.input.down = Some(id);
            out.push(Effect::Focus(k));
            out.push(Effect::Capture(true));
        }
        if v.tree.get::<dropdown::Field>(id).is_some() {
            let (used, picked) = self.rows.layer.feed(v.tree, id, v.room, v.clock, e, input);
            if let Some(i) = picked {
                self.pick(k, i, v.data, out)
            }
            return used;
        }
        if v.tree.get::<Editor>(id).is_some() || v.tree.get::<Number>(id).is_some() {
            let taken = match v.edit_menu(id, e) {
                EditReply::Menu => return true,
                EditReply::Taken => true,
                EditReply::Pass => editor(v.tree, id, v.clock, v.room, e, input, v.nodes.owner),
            };
            if v.tree.get::<Editor>(id).is_some() && self.continuation.is_some() {
                self.wrote(k, id, v, out)
            } else if let Some(n) = self.rows.names.get(k) {
                v.tree.change::<Number>(id, |spin| {
                    self.model.set(n, typed_count(spin.editor().value()));
                    None
                });
            }
            return taken || matches!(input, Some(Input::Down(_) | Input::Up(_)));
        }
        let Some(i) = input else { return false };
        if let Input::KeyDown(
            key @ (ButtonKey::Up | ButtonKey::Down | ButtonKey::Left | ButtonKey::Right),
        ) = i
        {
            let back = matches!(key, ButtonKey::Up | ButtonKey::Left);
            let step = |pos: usize, n: usize| (pos + if back { n - 1 } else { 1 }) % n;
            if let Some(index) = style {
                self.press(
                    self.rows.styles[step(index, self.rows.styles.len())].0,
                    v.data,
                    out,
                );
                return true;
            }
            if let Some(index) = NAV.iter().position(|s| *s == k)
                && matches!(key, ButtonKey::Up | ButtonKey::Down)
            {
                self.press(NAV[step(index, NAV.len())], v.data, out);
                return true;
            }
        }
        let (taken, clicked) = feed(v.tree, id, v.clock, v.room, i);
        if clicked && k == STAY {
            self.toggle_stay(id);
        } else if clicked {
            self.press(k, v.data, out)
        }
        taken || clicked
    }
}

pub(super) fn blocked(m: &Message) -> bool {
    matches!(m, Message::Press(k) | Message::Access(k, _) | Message::Virtual(k, _, _) if *k != power::SWITCH)
}
