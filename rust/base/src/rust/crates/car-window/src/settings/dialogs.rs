//! Page bodies inside W1's modal shell. No HWND is needed to lay one out.
use super::*;
use car_ui::{
    controls::{
        By,
        button::Button,
        check::Check,
        number::{Bounds, Number},
        words::{Margin, Words as Caption},
    },
    dialog::{Answer as Buttons, Answers, Dialog, Height, Manner, Prompt, Session, Sizing},
    edit::{Field, Kind as EditKind},
    tree::Tree,
};
use own::InputValue;
use std::collections::HashMap;

pub fn alias(w: &Words<'_>, value: String) -> Effect {
    page(
        w,
        "homes.alias",
        w.s("homes.alias"),
        w.s("action.save"),
        Some(value),
        None,
    )
}
pub fn own(w: &Words<'_>, own: &own::Own) -> Effect {
    page(
        w,
        "own",
        own.title.clone(),
        w.s("own.use"),
        None,
        Some(own.clone()),
    )
}
fn page(
    w: &Words<'_>,
    key: Key,
    title: String,
    yes: String,
    alias: Option<String>,
    own: Option<own::Own>,
) -> Effect {
    let close = w.s("action.close");
    let no = w.s("action.cancel");
    let unit = w.s("own.unit");
    let locale = w.locale.to_owned();
    let mut labels = HashMap::new();
    let mut hint = String::new();
    if let Some(o) = &own {
        hint = if o.refused {
            w.field("own.refused", "hint", &o.hint)
        } else {
            o.hint.clone()
        };
        match &o.input {
            InputValue::Time(..) => {
                for k in ["h", "m"] {
                    labels.insert(k.into(), w.s(&format!("own.unit.{k}")));
                }
            }
            InputValue::Days(days, _) => {
                for (k, _) in days {
                    labels.insert(k.clone(), w.s(&format!("day.{k}")));
                }
            }
            InputValue::Amount { units, .. } => {
                for k in units {
                    labels.insert(k.clone(), w.s(&format!("own.unit.{k}")));
                }
            }
        }
    }
    Effect::Ask(
        key,
        Ask::Dialog(Box::new(move |setter, m, room, skin| {
            // DialogBodyCard strips the old body padding. DialogCardGrowth
            // only adds the difference, not a second set of card insets.
            let px = |v: f32| (v * m.scale).round_ties_even() as i32;
            let dips = |v: i32| v as f32 / m.scale;
            let width = px(if alias.is_some() { 420. } else { 440. });
            let across = width + px(24.);
            let inner = across - 2 * (px(16.) + px(12.));
            let limit = dips(width - px(32.));
            let accept = Button::new(yes, Weight::Primary);
            let cancel = Button::new(no, Weight::Plain);
            let buttons = [&accept, &cancel].map(|b| m.up(b.widths(&m).ideal));
            let span = buttons.iter().sum::<i32>() + 2 * px(9.);
            let wrapped = span > inner;
            // SoftDialog.Gather replaces the original bottom padding with
            // ButtonsAbove and measures the row again inside the card.
            let height = if alias.is_some() {
                let extra = if wrapped && span <= across - px(16.) {
                    m.up(cancel.height(&m, dips(buttons[1])))
                } else {
                    0
                };
                dips(px(170.) + px(29.) - px(16.) + px(12.) + extra)
            } else {
                0.
            };
            let mut d = Dialog::build(
                Prompt {
                    title: &title,
                    close: &close,
                    body: "",
                    answer: Buttons::Page {
                        width: dips(across),
                        height,
                        sizing: Sizing::Fixed,
                        maximise: None,
                    },
                },
                setter,
                m,
                room.flow,
                skin,
            )?;
            let p = d.body;
            let tree = &mut d.tree;
            let mut layer = None;
            let first = if let Some(value) = alias {
                let mut field = Field::new(EditKind::Line, &title);
                field.limit = 32;
                let mut e = Editor::new(field);
                e.load(&value);
                let slot = tree
                    .add(p, column(0.).pad(pad(0., 6., 2.)).grow(1), None)
                    .unwrap();
                add(tree, slot, Style::default().least(0., 38.).grow(1), e)
            } else {
                let o = own.unwrap();
                let colour = if o.refused {
                    Token::Danger
                } else {
                    Token::Secondary
                };
                let hint_row = tree
                    .add(p, column(0.).pad(Edges::of(3., 0.)), None)
                    .unwrap();
                add(
                    tree,
                    hint_row,
                    Style::default().widest(limit),
                    Label::new(hint, Role::Body, colour),
                );
                let host = tree.add(p, column(0.).pad(pad(0., 8., 4.)), None).unwrap();
                match o.input {
                    InputValue::Time(h, min) => {
                        let line = tree.add(host, row(6.), None).unwrap();
                        let id = spin(
                            tree,
                            line,
                            format!("{title} - {}", labels["h"]),
                            h,
                            99,
                            1,
                            false,
                        );
                        add(
                            tree,
                            line,
                            Style::default(),
                            Label::new(":", Role::Body, Token::Ink),
                        );
                        spin(
                            tree,
                            line,
                            format!("{title} - {}", labels["m"]),
                            min,
                            99,
                            1,
                            false,
                        );
                        id
                    }
                    InputValue::Days(days, last) => {
                        let mut first = None;
                        let mut holder = None;
                        for (day, on) in days {
                            let line = *holder.get_or_insert_with(|| {
                                tree.add(
                                    host,
                                    Style::of(Kind::Wrap {
                                        gap: 0.,
                                        line_gap: 0.,
                                    })
                                    .widest(limit),
                                    None,
                                )
                                .unwrap()
                            });
                            // A trailing margin belongs to each check, even
                            // the last in a line or before a forced break.
                            let cell = tree
                                .add(
                                    line,
                                    column(0.).pad(Edges {
                                        end: 12.,
                                        ..Edges::of(3., 0.)
                                    }),
                                    None,
                                )
                                .unwrap();
                            let id = add(
                                tree,
                                cell,
                                Style::default(),
                                Spoken(Check::new(&labels[&day], on)),
                            );
                            first.get_or_insert(id);
                            if Some(day) == last {
                                holder = None
                            }
                        }
                        first.unwrap_or(d.close)
                    }
                    InputValue::Amount {
                        count,
                        step,
                        units,
                        selected,
                        wide,
                        ..
                    } => {
                        let line = tree.add(host, row(10.), None).unwrap();
                        let id = spin(tree, line, title.clone(), count, 999999999, step, wide);
                        if !units.is_empty() {
                            let options = units
                                .iter()
                                .map(|k| (k.clone(), labels[k].clone()))
                                .collect::<Vec<_>>();
                            let widest = options
                                .iter()
                                .map(|(_, s)| {
                                    let words = Caption::new(
                                        s,
                                        Role::Body,
                                        car_platform::ui::text::Align::Start,
                                        Margin::Kept,
                                    );
                                    m.up(words.line(&m, Role::Body).width)
                                })
                                .max()
                                .unwrap_or_default();
                            dropdown::add(
                                tree,
                                line,
                                m,
                                &locale,
                                dropdown::Pick {
                                    title: unit,
                                    options,
                                    live: true,
                                    selected: &units[selected],
                                    width: Some(dips((widest + px(12. + 34. + 4.)).max(px(120.)))),
                                },
                            );
                            layer = Some(dropdown::Layer::default());
                        }
                        id
                    }
                }
            };
            let bar = if wrapped {
                Style::of(Kind::Column {
                    gap: 0.,
                    place: Place::End,
                })
            } else {
                row(9.)
            };
            let foot = tree
                .add(d.card, bar.pad(pad(9., 12., 0.)).place(Place::End), None)
                .unwrap();
            let mut button = |b| Some(add(tree, foot, Style::default(), Spoken(b)));
            if wrapped {
                d.accept = button(accept);
                d.cancel = button(cancel);
            } else {
                d.cancel = button(cancel);
                d.accept = button(accept);
            }
            d.default = d.accept;
            if key == "own" {
                // What is typed is checked with the dialog up, and a refusal said in it.
                d.manner = Manner {
                    answers: Answers::Open,
                    height: Height::Centred,
                    files: false,
                };
            }
            if let Some(layer) = layer {
                add(tree, d.card, Style::default(), layer);
            }
            let mut r = d.room;
            r.height = tree.tall(r.width, m);
            d.arrange(setter, m, r, &title)?;
            d.focus(
                &Clock::new(car_ui::clock::Motion::Nothing),
                first,
                By::Keyboard,
            );
            Ok(d)
        })),
    )
}
fn add(tree: &mut Tree, p: Id, style: Style, widget: impl Widget) -> Id {
    tree.add(p, style, Some(Box::new(widget))).unwrap()
}
fn spin(tree: &mut Tree, p: Id, name: String, value: i64, max: i64, step: i64, wide: bool) -> Id {
    let style = if wide {
        Style::default().least(160., 0.)
    } else {
        Style::default()
    };
    add(
        tree,
        p,
        style,
        Number::new(
            name,
            value,
            Bounds {
                least: 0,
                most: max,
                step,
            },
        )
        .validate_on_save(car_machine::pytext::decimal_value),
    )
}
#[derive(Default)]
pub struct Routing {
    owner: isize,
    pub live: bool,
    down: Option<Id>,
    last: Option<Id>,
    accept: Option<Id>,
    press: Option<Id>,
}
impl Settings {
    pub fn access_editor(&mut self, key: Key, s: &Session, r: &crate::page::DialogAction) -> bool {
        use car_ui::access::Act;
        if !matches!(key, "own" | "homes.alias") || r.act == Act::Focus {
            return false;
        }
        let clock = s.clock();
        let handled = s
            .with_dialog(|d| self.access_field(key, d, &clock, r))
            .unwrap_or(false);
        if handled && key == "own" && self.own.as_mut().is_some_and(own::Own::edited) {
            s.reviewed(false);
        }
        handled
    }
    pub(super) fn access_field(
        &mut self,
        key: Key,
        d: &mut Dialog,
        clock: &Clock,
        r: &crate::page::DialogAction,
    ) -> bool {
        let id = r.id;
        if let Some(f) = d.tree.get::<dropdown::Field>(id) {
            let result = f.combo.borrow_mut().perform(
                clock,
                r.act.clone(),
                r.part.clone().and_then(crate::page::choice),
            );
            if result == Some(car_ui::combo::Event::Opened) {
                let mut layer = None;
                d.tree.walk(|n| {
                    if let Some(l) = d.tree.get::<dropdown::Layer>(n.id) {
                        layer = Some(l.clone())
                    }
                });
                if let Some(l) = layer {
                    l.show(&mut d.tree, id, d.room)
                }
            }
            d.tree.mark(id)
        } else if d.tree.get::<Editor>(id).is_some() {
            d.tree.change::<Editor>(id, |e| {
                let _ = e.perform(r.act.clone());
                Some(Change::Look)
            })
        } else if d.tree.get::<Number>(id).is_some() {
            d.tree.change::<Number>(id, |n| {
                if let Act::Write(_) = &r.act {
                    return n
                        .editor()
                        .perform(r.act.clone())
                        .unwrap_or(false)
                        .then_some(Change::Look);
                }
                Number::asked(&r.act).and_then(|to| n.set(to))
            });
        } else if d.tree.get::<Spoken<Check>>(id).is_some()
            && matches!(r.act, Act::Press | Act::Toggle)
        {
            d.tree
                .change::<Spoken<Check>>(id, |b| b.0.set_on(clock, !b.0.is_on()));
        } else {
            return false;
        }
        self.dialog_input(key, d, None, clock);
        true
    }
    pub fn route_dialog(&mut self, key: Key, session: &Session, event: Option<&Event>) {
        if !matches!(key, "own" | "homes.alias") {
            return;
        }
        let clock = session.clock();
        self.routing.owner = session.with_window(|w| w.number()).unwrap_or_default();
        session.with_dialog(|d| self.dialog_input(key, d, event, &clock));
        if let Some(id) = self.routing.press.take() {
            session.press(id)
        }
    }
    pub fn dialog_input(&mut self, key: Key, d: &mut Dialog, event: Option<&Event>, clock: &Clock) {
        let mut ids = vec![];
        d.tree.walk(|seen| ids.push(seen.id));
        let layer = ids
            .iter()
            .find_map(|id| d.tree.get::<dropdown::Layer>(*id))
            .cloned()
            .unwrap_or_default();
        let routing = &mut self.routing;
        if let Some(was) = routing.last
            && Some(was) != d.focus
        {
            input::feed(&mut d.tree, was, clock, d.room, Input::Blur);
        }
        if let Some(id) = d.focus
            && routing.last != d.focus
        {
            input::feed(&mut d.tree, id, clock, d.room, Input::Focus(By::Keyboard));
        }
        routing.last = d.focus;
        if let Some(e) = event {
            let target = match *e {
                Event::Pointer(
                    Pointer::Down { at, .. }
                    | Pointer::Moved(at)
                    | Pointer::Up { at, .. }
                    | Pointer::Wheel { at, .. },
                ) => d.tree.at(at),
                _ => d.focus,
            };
            let mut id = layer.open().or(target);
            let input = input::translate(e);
            if matches!(input, Some(Input::Down(_))) {
                routing.down = id;
                if let Some(id) = id {
                    d.focus(clock, id, By::Pointer)
                }
            }
            if matches!(input, Some(Input::Up(_) | Input::Move(_))) {
                id = routing.down.or(id)
            }
            if let Some(id) = id {
                if d.tree.get::<dropdown::Field>(id).is_some() {
                    layer.feed(&mut d.tree, id, d.room, clock, e, input);
                } else if d.tree.get::<Editor>(id).is_some() || d.tree.get::<Number>(id).is_some() {
                    input::editor(&mut d.tree, id, clock, d.room, e, input, routing.owner);
                } else if let Some(i) = input {
                    let (_, toggle) = input::feed(&mut d.tree, id, clock, d.room, i);
                    if toggle {
                        d.tree.change::<Spoken<Check>>(id, |check| {
                            check.0.set_on(clock, !check.0.is_on())
                        });
                    }
                    let clicked = car_ui::controls::tell::<Spoken<Button>>(
                        &mut d.tree,
                        id,
                        clock,
                        d.room.flow,
                        i,
                    )
                    .event
                    .is_some();
                    if clicked && matches!(e, Event::Key(_)) {
                        // Session::press is called after the tree borrow is released.
                        routing.press = Some(id);
                    }
                }
            }
            if matches!(input, Some(Input::Up(_) | Input::Lost)) {
                routing.down = None
            }
        }
        if key == "homes.alias" {
            if let Some((_, value)) = &mut self.homes.alias
                && let Some(e) = ids.iter().find_map(|id| d.tree.get::<Editor>(*id))
            {
                *value = e.value().to_owned();
                if d.accept.is_some() {
                    routing.accept = d.accept
                }
                d.accept = routing.accept.filter(|_| !value.trim().is_empty());
                d.default = d.accept;
            }
        } else if let Some(own) = &mut self.own {
            let mut values = vec![];
            own.invalid_number = None;
            for &id in &ids {
                d.tree.change::<Number>(id, |spin| {
                    let raw = spin.editor().value();
                    if let Ok(n) = raw.parse::<i64>() {
                        values.push(n);
                    } else {
                        own.invalid_number = Some(raw.to_owned());
                    }
                    None
                });
            }
            match &mut own.input {
                InputValue::Time(h, m) if values.len() == 2 => {
                    *h = values[0];
                    *m = values[1]
                }
                InputValue::Days(days, _) => {
                    let checks = ids.iter().filter_map(|id| d.tree.get::<Spoken<Check>>(*id));
                    for ((_, on), check) in days.iter_mut().zip(checks) {
                        *on = check.0.is_on()
                    }
                }
                InputValue::Amount {
                    count, selected, ..
                } => {
                    if let Some(n) = values.first() {
                        *count = *n
                    }
                    if let Some(field) =
                        ids.iter().find_map(|id| d.tree.get::<dropdown::Field>(*id))
                    {
                        *selected = field.combo.borrow().selected().unwrap_or_default()
                    }
                }
                _ => {}
            }
        }
    }
}
