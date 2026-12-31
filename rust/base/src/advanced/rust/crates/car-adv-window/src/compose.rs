//! Schedule editor controls. The session owns the modal loop, this form owns
//! only controls attached to this instance of the dialog. The dialog stays while Find, a file prompt or Save is under way:
//! the draft is what it holds, read from it on every pass whatever changed it, and what they change is put back into it.
use crate::{
    dropdown,
    editor::{Draft, Step, mb},
    frame::{column, wrap},
    input,
    model::*,
    pictures::Shelf,
    work::Choices,
};
use car_machine::json::Map;
use car_platform::ui::{
    text::Typesetter,
    window::{Event, Pointer},
};
use car_ui::{
    chrome::Spoken,
    clock::{Clock, Motion},
    controls::{
        self, Ability, By, Control, Input,
        button::{Button, Weight},
        choice::{Choice, Group},
        thumb::Thumb,
    },
    dialog::{Answer, Answers, Dialog, Height, Manner, Prompt, Session, Sizing},
    edit::{Editor, Field, Kind as Edit, TextField},
    layout::{Edges, Kind, Measuring, Place, Style},
    list::providers::ButtonContext,
    theme::{Role, Token},
    tree::{Change, Label, NodeId as Id},
};
use car_window::{
    display::{number, object, yes},
    header::Card,
    hero::word,
    page::{Ask, Effect},
};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Controls {
    page: Option<Id>,
    body: Option<Id>,
    edit: Option<Id>,
    count: Option<Id>,
    combos: Vec<(Id, Vec<String>)>,
    buttons: Vec<(Id, Step)>,
    down: Option<Id>,
    focus: Option<Id>,
    layer: dropdown::Layer,
    mode: Group,
    modes: Option<Id>,
    after: Option<Id>,
    warning: Option<Id>,
    said: Option<Id>,
    add: Option<Id>,
    tiles: Option<Id>,
    pictures: Vec<Tile>,
    setter: Option<Typesetter>,
    owner: isize,
}
/// A picture as it stands under the words: which one it is, its well, and what takes it away.
struct Tile {
    number: u64,
    all: Id,
    well: Id,
    remove: Id,
}
#[derive(Default)]
pub struct Form {
    controls: Rc<RefCell<Controls>>,
    words: Rc<Catalog>,
    pub shelf: RefCell<Shelf>,
}
fn button(d: &mut Dialog, p: Id, title: String, weight: Weight) -> Id {
    d.tree
        .add(
            p,
            Style::default(),
            Some(Box::new(Spoken(Button::new(title, weight)))),
        )
        .unwrap()
}
fn label(d: &mut Dialog, p: Id, title: String, role: Role, t: Token) -> Id {
    d.tree
        .add(
            p,
            Style::default(),
            Some(Box::new(Label::new(title, role, t))),
        )
        .unwrap()
}
impl Controls {
    fn combo(
        &mut self,
        d: &mut Dialog,
        m: Measuring<'_>,
        c: &Catalog,
        title: &str,
        options: Choices,
        selected: &str,
    ) {
        let r = d
            .tree
            .add(
                self.body.unwrap(),
                Style::of(Kind::Row {
                    gap: 12.,
                    place: Place::Centre,
                }),
                None,
            )
            .unwrap();
        let title = c.w(title);
        d.tree.add(
            r,
            Style::default().grow(1),
            Some(Box::new(Label::new(&title, Role::Body, Token::Ink))),
        );
        let width = match self.combos.len() {
            0 => 300.,
            1 => 220.,
            _ => 120.,
        };
        self.combos.push(dropdown::add(
            &mut d.tree,
            r,
            m,
            &c.locale,
            dropdown::Pick {
                title,
                options,
                selected,
                live: true,
                width: Some(width),
            },
        ))
    }
    fn build(&mut self, d: &mut Dialog, m: Measuring<'_>, c: &Catalog, b: &Draft, prompts: &Map) {
        let clock = Clock::new(Motion::Nothing);
        let ground = d.tree.holder(d.card).unwrap();
        d.tree.remove(d.card);
        // The buttons travel with the card. Only a Page directly under
        // the title strip can shrink when the dialog reaches the work area.
        let mut style = *d.tree.style(ground);
        style.kind = Kind::Page;
        d.tree.set_style(ground, style);
        self.page = Some(ground);
        d.card = d
            .tree
            .add(
                ground,
                column(0.).pad(Edges::all(12.)).grow(1),
                Some(Box::new(Card)),
            )
            .unwrap();
        let body = d.tree.add(d.card, column(6.).grow(1), None).unwrap();
        d.body = body;
        self.body = Some(body);
        self.combo(
            d,
            m,
            c,
            "resets.field.conversation",
            b.names.clone(),
            &b.thread,
        );
        if b.id.is_none() {
            let id = button(d, body, c.w("find.button"), Weight::Plain);
            self.buttons.push((id, Step::Find))
        }
        if b.names.is_empty() {
            label(
                d,
                body,
                c.w("resets.no_conversation"),
                Role::Body,
                Token::Secondary,
            );
        }
        let title = c.w("resets.field.words");
        label(d, body, title.clone(), Role::Heading, Token::Ink);
        let mut field = Field::new(Edit::Multi, title);
        field.limit = b.limit("words");
        field.role = Role::Reading;
        let mut edit = Editor::new(field);
        edit.load(&b.words);
        self.edit = d
            .tree
            .add(body, Style::default().least(0., 150.), Some(Box::new(edit)));
        self.count = Some(label(d, body, String::new(), Role::Body, Token::Secondary));
        if let Some(more) = c.longer(b.limit("words")) {
            label(d, body, more, Role::Body, Token::Secondary);
        }
        label(d, body, c.w("editor.images"), Role::Heading, Token::Ink);
        label(
            d,
            body,
            b.image_word(c, "editor.images.help"),
            Role::Body,
            Token::Secondary,
        );
        let kept = object(prompts, "images_kept");
        let text = c
            .fill(
                "editor.images.kept",
                "n",
                kept.map_or(0, |o| int(o, "count")),
            )
            .replace(
                "{mb}",
                &c.embed(mb(kept.map_or(0., |o| number(o, "bytes")))),
            );
        label(d, body, text, Role::Body, Token::Secondary);
        let margin = Edges {
            top: 2.,
            ..Default::default()
        };
        let line = Style::of(Kind::Wrap {
            gap: 12.,
            line_gap: 8.,
        });
        self.tiles = d.tree.add(body, line.pad(margin), None);
        let add = button(d, body, c.w("editor.images.add"), Weight::Plain);
        self.buttons.push((add, Step::File));
        self.add = Some(add);
        self.show_pictures(d, b, c);
        let mut triggers: Choices = [
            ("after_turn", "after_turn"),
            ("at_time", "at_time"),
            ("day", "daily"),
            ("week", "weekly"),
        ]
        .map(|(k, w)| (k.into(), c.w(&format!("queue.when.{w}"))))
        .to_vec();
        if b.steer {
            triggers.push(("steer".into(), c.w("editor.when.steer")))
        }
        self.combo(d, m, c, "queue.when", triggers, &b.trigger);
        self.combo(
            d,
            m,
            c,
            "queue.hour",
            (0..24)
                .map(|h| (h.to_string(), format!("{h:02}:00")))
                .collect(),
            &b.hour.to_string(),
        );
        self.combo(
            d,
            m,
            c,
            "queue.times",
            (1..=30).map(|n| (n.to_string(), n.to_string())).collect(),
            &b.times.to_string(),
        );
        self.combo(
            d,
            m,
            c,
            "queue.depends",
            ["no", "yes"]
                .map(|k| (k.into(), c.w(&format!("queue.depends.{k}"))))
                .to_vec(),
            if b.depends { "yes" } else { "no" },
        );
        label(d, body, c.w("editor.mode"), Role::Heading, Token::Ink);
        let group = d.tree.add(body, column(4.), None).unwrap();
        self.modes = Some(group);
        let choices = ["wait", "queue"].map(|k| {
            d.tree
                .add(
                    group,
                    Style::default(),
                    Some(Box::new(
                        Choice::new(c.w(&format!("editor.mode.{k}")), "").speaking(),
                    )),
                )
                .unwrap()
        });
        self.mode = Group::new(
            &mut d.tree,
            &clock,
            choices.to_vec(),
            Some(usize::from(b.queue)),
        );
        self.after = Some(label(
            d,
            body,
            c.w("editor.mode.after_turn"),
            Role::Body,
            Token::Secondary,
        ));
        self.warning = Some(label(
            d,
            body,
            c.w("editor.steer.warning"),
            Role::Body,
            Token::Danger,
        ));
        if yes(prompts, "after_turn_unproven") {
            let text = if yes(prompts, "after_turn_failed") {
                c.w("queue.unproven_failed")
            } else if let Some(local) = object(prompts, "after_turn_local") {
                c.fill("queue.local", "worked", int(local, "worked"))
                    .replace("{unknown}", &c.embed(int(local, "unknown")))
            } else {
                c.w("queue.unproven")
            };
            label(d, body, text, Role::Body, Token::Secondary);
        }
        self.said = Some(label(d, body, String::new(), Role::Body, Token::Danger));
        let actions = d
            .tree
            .add(
                d.card,
                wrap().place(Place::End).pad(Edges {
                    top: 12.,
                    ..Default::default()
                }),
                None,
            )
            .unwrap();
        d.cancel = Some(button(
            d,
            actions,
            word(&c.locale, "action.cancel"),
            Weight::Plain,
        ));
        d.accept = Some(button(d, actions, c.w("editor.save"), Weight::Primary));
        d.tree
            .add(d.card, Style::default(), Some(Box::new(self.layer.clone())));
        self.sync(d, b, c, &clock);
    }
    /// What the fields hold is what is written: keys, the input method, the edit menu and a reader all end here.
    fn read(&self, d: &Dialog, b: &mut Draft) {
        if let Some(words) = self.edit.and_then(|id| d.tree.get::<Editor>(id))
            && words.value() != b.words
        {
            b.words = words.value().to_owned();
        }
        for (i, (id, _)) in self.combos.iter().enumerate() {
            let Some(field) = d.tree.get::<dropdown::Field>(*id) else {
                continue;
            };
            let index = field.combo.borrow().selected();
            let Some(value) = index.and_then(|i| field.value_at(i)) else {
                continue;
            };
            match i {
                0 if b.id.is_none() => value.clone_into(&mut b.thread),
                1 => value.clone_into(&mut b.trigger),
                2 => b.hour = value.parse().unwrap_or(9),
                3 => b.times = value.parse().unwrap_or(1),
                4 => b.depends = value == "yes",
                _ => {}
            }
        }
        b.queue = self.mode.chosen() == Some(1);
    }
    /// A tile for each picture, in their order. Where one goes that the keyboard was on, it is on the next one's button.
    fn show_pictures(&mut self, d: &mut Dialog, b: &Draft, c: &Catalog) {
        let holder = self.tiles.unwrap();
        let same = self.pictures.iter().map(|t| t.number);
        if !same.eq(b.images.iter().map(|i| i.number)) {
            let on = d.focus.filter(|_| !self.pictures.is_empty());
            let on = self.pictures.iter().position(|t| Some(t.remove) == on);
            for tile in self.pictures.drain(..) {
                d.tree.remove(tile.all);
            }
            self.buttons
                .retain(|(_, step)| !matches!(step, Step::Remove(_)));
            for (i, image) in b.images.iter().enumerate() {
                let name = c.fill("editor.images.picture", "n", i + 1);
                let tile = d.tree.add(holder, column(4.), None).unwrap();
                let well = Some(Box::new(Thumb::new(&name)) as _);
                let start = Style::default().place(Place::Start);
                let well = d.tree.add(tile, start, well).unwrap();
                // Which one it takes away is said with it.
                let named = Some(Box::new(ButtonContext(name)) as _);
                let foot = d.tree.add(tile, column(0.), named).unwrap();
                // The number it is said by goes to the next one when it is taken away.
                d.tree.belongs(foot, image.number.to_string());
                let remove = button(d, foot, c.w("editor.images.remove"), Weight::Plain);
                self.buttons.push((remove, Step::Remove(i)));
                self.pictures.push(Tile {
                    number: image.number,
                    all: tile,
                    well,
                    remove,
                });
            }
            if let Some(i) = on {
                let next = self.pictures.get(i).or(self.pictures.last());
                d.focus = next.map(|t| t.remove).or(self.add);
            }
        }
        d.tree.show(holder, !b.images.is_empty());
        for (tile, image) in self.pictures.iter().zip(&b.images) {
            d.tree.change::<Thumb>(tile.well, |w| w.show(image.small()));
        }
    }
    /// What Find changed.
    fn write(&self, d: &mut Dialog, b: &mut Draft) {
        if std::mem::take(&mut b.found)
            && let Some(setter) = &self.setter
        {
            setter.set_scale(d.room.scale);
            let m = car_window::page::measure(setter, d.room);
            let id = self.combos[0].0;
            dropdown::offer(&mut d.tree, id, m, b.names.clone(), &b.thread);
        }
    }
    fn sync(&self, d: &mut Dialog, b: &Draft, c: &Catalog, clock: &Clock) {
        let steer = b.trigger == "steer";
        let after = b.trigger == "after_turn";
        let later = !steer && !after;
        for ((id, _), live) in self.combos.iter().zip([
            b.id.is_none(),
            true,
            later,
            matches!(b.trigger.as_str(), "day" | "week"),
            !steer,
        ]) {
            if let Some(field) = d.tree.get::<dropdown::Field>(*id) {
                field
                    .combo
                    .borrow_mut()
                    .set_ability(clock, if live { Ability::Ready } else { Ability::Off });
            }
        }
        if b.id.is_some()
            && let Some((id, _)) = self.buttons.iter().find(|p| matches!(p.1, Step::Find))
        {
            d.tree.change::<Spoken<Button>>(*id, |v| {
                let label = v.0.set_text(&format!(
                    "{} · {}",
                    c.w("resets.field.conversation"),
                    c.w("done.prompt_saved")
                ));
                v.0.set_ability(clock, Ability::Off).or(label)
            });
        }
        d.tree.show(self.modes.unwrap(), later);
        d.tree.show(self.after.unwrap(), after);
        d.tree.show(self.warning.unwrap(), steer);
        let text = c
            .fill("resets.count", "n", b.words.encode_utf16().count())
            .replace("{most}", &c.embed(b.limit("words")));
        d.tree
            .change::<Label>(self.count.unwrap(), |l| l.set_text(&text));
        let said = self.said.unwrap();
        let error = if steer && !b.images.is_empty() {
            c.w("refused.image_refused")
        } else {
            b.error.clone()
        };
        d.tree.change::<Label>(said, |l| l.set_text(&error));
        d.tree.show(said, !error.is_empty());
        let ready = b.ready() && !b.saving;
        let more = if !steer && b.images.len() < b.limit("images") {
            Ability::Ready
        } else {
            Ability::Off
        };
        d.tree
            .change::<Spoken<Button>>(self.add.unwrap(), |v| v.0.set_ability(clock, more));
        let title = c.w(if steer {
            "editor.steer.send"
        } else {
            "editor.save"
        });
        d.tree.change::<Spoken<Button>>(d.accept.unwrap(), |v| {
            let a = v.0.set_text(&title);
            v.0.set_ability(clock, if ready { Ability::Ready } else { Ability::Off })
                .or(a)
        });
        d.default = d.accept.filter(|_| ready && self.layer.open().is_none());
    }
    fn event(&mut self, d: &mut Dialog, b: &mut Draft, e: &Event, clock: &Clock) -> Option<Id> {
        let input = input::translate(e);
        let hit = match e {
            Event::Pointer(
                Pointer::Down { at, .. }
                | Pointer::Moved(at)
                | Pointer::Up { at, .. }
                | Pointer::Wheel { at, .. },
            ) => d.tree.at(*at),
            _ => d.focus,
        };
        let target = self.layer.open().or(self.down).or(hit);
        if matches!(input, Some(Input::Down(_))) {
            self.down = target;
            if let Some(id) = target {
                d.focus(clock, id, By::Pointer)
            }
        }
        if matches!(input, Some(Input::Up(_) | Input::Lost)) {
            self.down = None
        }
        let id = target?;
        // A save reply can precede this event by less than one sync pass.
        if b.id.is_some() && id == self.combos[0].0 {
            return None;
        }
        if Some(id) == self.edit {
            let taken = input::editor(&mut d.tree, id, clock, d.room, e, input, self.owner);
            if taken {
                return None;
            }
        }
        if self.combos.iter().any(|p| p.0 == id) {
            let (used, _) = self.layer.feed(&mut d.tree, id, d.room, clock, e, input);
            if used {
                return None;
            }
        }
        if let Some(input) = input {
            if let Some(i) = self.mode.position(id) {
                if let Input::KeyDown(k) = input
                    && let Some((n, to)) = self.mode.arrow(id, k)
                {
                    d.focus(clock, to, By::Keyboard);
                    self.mode.choose(&mut d.tree, clock, Some(n));
                } else if controls::tell::<Choice>(&mut d.tree, id, clock, d.room.flow, input)
                    .event
                    .is_some()
                {
                    self.mode.choose(&mut d.tree, clock, Some(i));
                }
            } else if d.tree.get::<Spoken<Button>>(id).is_some()
                && controls::tell::<Spoken<Button>>(&mut d.tree, id, clock, d.room.flow, input)
                    .event
                    .is_some()
            {
                if let Some((_, step)) = self.buttons.iter().find(|p| p.0 == id) {
                    b.next = Some(*step);
                    return None;
                }
                return Some(id);
            }
        }
        None
    }
}
/// The session tells its own buttons and the editor where the keyboard is; these are told here.
fn ring(d: &mut Dialog, clock: &Clock, id: Option<Id>, input: Input) {
    let Some(id) = id else { return };
    let flow = d.room.flow;
    controls::tell::<Spoken<Button>>(&mut d.tree, id, clock, flow, input);
    controls::tell::<Choice>(&mut d.tree, id, clock, flow, input);
    if let Some(field) = d.tree.get::<dropdown::Field>(id) {
        let at = controls::Where {
            clock,
            rect: d.tree.rect(id),
            flow,
            scale: d.room.scale,
        };
        field.combo.borrow_mut().handle(at, input);
        d.tree.mark(id);
    }
}
impl Form {
    pub fn ask(&mut self, c: &Catalog, prompts: &Map, draft: Rc<RefCell<Draft>>) -> Effect {
        self.words = Rc::new(Catalog {
            words: c.words.clone(),
            locale: c.locale.clone(),
            ..Default::default()
        });
        let c = self.words.clone();
        let controls = self.controls.clone();
        let prompts = prompts.clone();
        Effect::Ask(
            "compose",
            Ask::Dialog(Box::new(move |setter, m, room, skin| {
                let b = draft.borrow();
                let title = c.w(if b.id.is_some() {
                    "editor.title_edit"
                } else {
                    "editor.title_new"
                });
                let close = word(&c.locale, "action.close");
                let mut d = Dialog::build(
                    Prompt {
                        title: &title,
                        close: &close,
                        body: "",
                        answer: Answer::Page {
                            width: 560.,
                            height: 400.,
                            sizing: Sizing::Fixed,
                            maximise: None,
                        },
                    },
                    setter,
                    m,
                    room.flow,
                    skin,
                )?;
                d.manner = Manner {
                    answers: Answers::Open,
                    height: Height::Grown {
                        least: 240.,
                        margin: 96.,
                    },
                    files: true,
                };
                let mut state = controls.borrow_mut();
                state.setter = Some(setter.for_edit());
                state.build(&mut d, m, &c, &b, &prompts);
                let mut size = d.room;
                size.height = d.tree.tall(size.width, m).clamp(
                    (240. * size.scale) as i32,
                    (room.height - (96. * size.scale) as i32).max((240. * size.scale) as i32),
                );
                d.arrange(setter, m, size, &title)?;
                let focus = if b.id.is_some() {
                    state.edit.unwrap()
                } else {
                    state.combos[0].0
                };
                d.focus(&Clock::new(Motion::Nothing), focus, By::Keyboard);
                Ok(d)
            })),
        )
    }
    pub fn route(&self, s: &Session, e: Option<&Event>, draft: &Rc<RefCell<Draft>>) {
        self.controls.borrow_mut().owner = s.with_window(|w| w.number()).unwrap_or_default();
        let press = s.with_dialog(|d| self.pass(d, e, &mut draft.borrow_mut()));
        if let Some(id) = press.flatten() {
            s.press(id)
        }
    }
    /// Pictures pasted anywhere in the dialog, or files dropped on it.
    fn brought(&self, e: &Event, b: &mut Draft) -> bool {
        let files = match e {
            Event::Files(files) => Some(files.clone()),
            Event::Key(k) if k.down && k.held.control && k.code == 0x56 => {
                self.shelf.borrow_mut().paste()
            }
            _ => None,
        };
        if let Some(files) = &files {
            b.add(&self.words, files)
        }
        files.is_some()
    }
    /// What happened in the dialog, then the draft and what the dialog shows, each brought up to the other. The answer is
    /// the button that was pressed, for the session.
    pub fn pass(&self, d: &mut Dialog, e: Option<&Event>, b: &mut Draft) -> Option<Id> {
        let clock = Clock::new(Motion::Nothing);
        let mut state = self.controls.borrow_mut();
        state.write(d, b);
        let press = e
            .filter(|e| !self.brought(e, b))
            .and_then(|e| state.event(d, b, e, &clock));
        state.read(d, b);
        let side = Thumb::pixels(d.room.scale);
        let most = b.limit("image_bytes") as u64;
        self.shelf.borrow_mut().turn(&mut b.images, most, side);
        state.show_pictures(d, b, &self.words);
        state.sync(d, b, &self.words, &clock);
        // What is new has its place once the dialog is laid out: the keyboard comes to it then.
        if state.focus != d.focus && !d.tree.is_stale(d.room) {
            let by = if matches!(e, Some(Event::Pointer(_))) {
                By::Pointer
            } else {
                By::Keyboard
            };
            ring(d, &clock, state.focus, Input::Blur);
            ring(d, &clock, d.focus, Input::Focus(by));
            state.focus = d.focus;
            if let Some(id) = state.edit {
                d.tree.change::<Editor>(id, |edit| {
                    edit.focus(&clock, Some(id) == d.focus);
                    Some(Change::Look)
                });
            }
            if let (Some(id), Some(page)) = (d.focus, state.page) {
                let rect = d.tree.pixels(id);
                let y = rect.y - d.tree.pixels(page).y;
                d.tree.scroll(page, |p| {
                    p.reveal(&clock, y + p.target(), y + p.target() + rect.h)
                });
            }
        }
        press
    }
}

#[cfg(test)]
#[path = "compose_tests.rs"]
mod tests;
