//! The fields stay usable on both lines. Only using one changes the active line.
use super::*;
#[cfg(test)]
#[path = "period_gaps.rs"]
mod gaps;
#[cfg(test)]
#[test]
fn reversed_dates_refuse_without_moving_the_footer() {
    use crate::actions::tests::*;
    use car_ui::audit::Checks;
    let d = data("history");
    matrix(true, |layout, setter, skin| {
        let w = Words {
            locale: layout.locale,
            data: &d,
        };
        let (editor, Effect::Ask(_, Ask::Dialog(make))) = ask(&w, &Filter::default()) else {
            panic!()
        };
        let mut q = make(setter, layout.measure, layout.room, skin).unwrap();
        let mut editor = editor.borrow_mut();
        let p = editor.as_mut().unwrap();
        assert_eq!(
            p.valid(),
            Some(Period::Last {
                count: 3,
                hours: false
            })
        );
        assert_eq!(q.focus, Some(p.number));
        assert_eq!(
            q.tree.pixels(p.number).w,
            (76. * layout.room.scale).round_ties_even() as i32
        );
        for i in 0..3 {
            let field = q.tree.pixels(p.fields.id(i));
            let card = q.tree.pixels(p.cards[usize::from(i > 0)].1);
            assert!(
                field.y + field.h / 2 >= card.y && field.y + field.h / 2 < card.y + card.h,
                "{field:?} {card:?}"
            );
            assert!(
                field.w as f32
                    >= p.fields.combo(i).widths(&layout.measure).ideal * layout.room.scale
            );
        }
        check_dialog(&q, setter, skin, layout.measure);
        let apply = q.accept.unwrap();
        let before = q.tree.pixels(apply);
        p.fields.combo(1).select(Some(30));
        p.fields.combo(2).select(Some(0));
        q.focus(&p.clock, p.fields.id(2), By::Keyboard);
        p.sync(&mut q);
        assert_eq!(p.group.chosen(), Some(0));
        p.choose(&mut q, 1);
        assert!(p.valid().is_none());
        assert_eq!(
            q.tree.get::<Refusal>(p.refusal).unwrap().name(),
            w.s("history.filter.range_refused")
        );
        assert!(!q.stops().contains(&apply));
        q.tree.arrange(q.room, layout.measure);
        check_dialog(&q, setter, skin, layout.measure);
        let mut checks = Checks::new(q.room.scale, q.room.flow);
        checks.stable(before, q.tree.pixels(apply));
        assert!(checks.lines.is_empty());
        let mut fault = before;
        fault.y += 3;
        checks.stable(before, fault);
        assert!(!checks.lines.is_empty());
        p.fields.combo(1).select(Some(0));
        p.choose(&mut q, 1);
        assert!(matches!(p.valid(),Some(Period::Range{first,last}) if first==last));
        assert!(q.stops().contains(&apply));
    });
}
use crate::page::Ask;
use car_platform::ui::{
    clipboard::System,
    window::{Pointer, Press},
};
use car_ui::{
    access,
    clock::{Clock, Motion},
    controls::{
        Ability, By, Control, Input, Where,
        choice::{Choice, Group},
        number::{Bounds, Number, Set},
    },
    dialog::{Answer, AnswerButton, Dialog, Prompt},
    edit::{Clicks, TextField},
    layout::Place,
};
use std::{cell::RefCell, rc::Rc};

// The period control keeps DashboardData's 76 DIP slot. All editing,
// stepping, measuring the height and painting still belong to Number.
struct Spin(Number);
impl Widget for Spin {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn said(&self) -> access::Said<'_> {
        self.0.said()
    }
    fn height(&self, m: &car_ui::layout::Measuring<'_>, w: f32) -> f32 {
        self.0.height(m, w)
    }
    fn overhang(&self) -> f32 {
        self.0.overhang()
    }
    fn paint(&self, p: &car_ui::tree::Paint<'_, '_>, r: car_platform::ui::Rect) {
        self.0.paint(p, r)
    }
}

struct Refusal(Label);
impl Widget for Refusal {
    fn name(&self) -> &str {
        self.0.name()
    }
    fn said(&self) -> access::Said<'_> {
        let mut s = self.0.said();
        s.live = access::Live::Polite;
        s
    }
    fn height(&self, m: &car_ui::layout::Measuring<'_>, w: f32) -> f32 {
        self.0.height(m, w)
    }
    fn ink(&self, s: &car_ui::paint::Skin) -> Option<car_platform::ui::Colour> {
        self.0.ink(s)
    }
    fn paint(&self, p: &car_ui::tree::Paint<'_, '_>, r: car_platform::ui::Rect) {
        self.0.paint(p, r)
    }
}

struct Radio(String, bool);
impl Widget for Radio {
    fn said(&self) -> access::Said<'_> {
        let mut s = access::Said::new(access::Role::Radio, &self.0);
        if self.1 {
            s.focus = access::Focus::Can
        }
        s.chosen = Some(if self.1 {
            access::Chosen::Yes
        } else {
            access::Chosen::No
        });
        s
    }
}

pub(super) struct Editor {
    fields: Fields,
    group: Group,
    cards: Vec<(NodeId, NodeId)>,
    number: NodeId,
    refusal: NodeId,
    reason: String,
    count: i64,
    focus: Option<NodeId>,
    clock: Rc<Clock>,
}

fn day_list(name: String, mut days: Vec<String>, chosen: String) -> Combo {
    let index = days.binary_search(&chosen).unwrap_or_else(|at| {
        days.insert(at, chosen);
        at
    });
    Combo::new(name, days, Some(index))
}

pub(super) type State = Rc<RefCell<Option<Editor>>>;
pub(super) fn ask(w: &Words<'_>, f: &Filter) -> (State, Effect) {
    let title = w.s("history.filter.period");
    let close = w.s("action.close");
    let apply = w.s("history.filter.apply");
    let cancel = w.s("action.cancel");
    let reason = w.s("history.filter.range_refused");
    let choices = ["history.filter.last", "history.filter.range"].map(|k| Choice::new(w.s(k), ""));
    let name = w.s("history.filter.count");
    let days = model::days(w, f.oldest.as_deref());
    let (count, hours) = match &f.custom {
        Some(Period::Last { count, hours }) => (*count, *hours),
        _ => (3, false),
    };
    let (range, first, last) = match &f.custom {
        Some(Period::Range { first, last }) => (true, first.clone(), last.clone()),
        _ => (
            false,
            days.iter().rev().nth(6).cloned().unwrap_or_default(),
            days.last().cloned().unwrap_or_default(),
        ),
    };
    let mut combos = [
        Combo::new(
            w.s("own.unit"),
            vec![w.s("own.unit.h"), w.s("history.filter.days")],
            Some(usize::from(!hours)),
        ),
        day_list(w.s("history.filter.from"), days.clone(), first),
        day_list(w.s("history.filter.to"), days, last),
    ];
    for c in &mut combos {
        c.locale = w.locale.into()
    }
    let state = State::default();
    let target = state.clone();
    let factory = Box::new(
        move |setter: &car_platform::ui::text::Typesetter,
              m: car_ui::layout::Measuring<'_>,
              room: car_ui::tree::Room,
              skin: &car_ui::paint::Skin| {
            let clock = Clock::new(Motion::Nothing);
            let mut d = Dialog::build(
                Prompt {
                    title: &title,
                    close: &close,
                    body: "",
                    answer: Answer::Question {
                        accept: &apply,
                        cancel: &cancel,
                        weight: Weight::Primary,
                        start_on_cancel: false,
                    },
                },
                setter,
                m,
                room.flow,
                skin,
            )?;
            let dash = Label::new("–", Role::Body, Token::Ink);
            let card = choices
                .iter()
                .map(|c| c.widths(&m).ideal.ceil() + 4.)
                .fold(0., f32::max);
            let widths = std::array::from_fn::<_, 3, _>(|i| {
                fields::width(&combos[i], m, if i == 0 { 110. } else { 130. })
            });
            let inputs =
                (76. + 8. + widths[0]).max(widths[1] + 12. + dash.widths(&m).ideal + widths[2]);
            let scale = m.scale;
            let px = |v: f32| (v * scale).round_ties_even() as i32;
            d.room.width = px((card + 12. + inputs + 36.).max(440.)) + px(24.);
            let available = d.room.width - 2 * px(16.) - 2 * px(12.);
            let width = |id| {
                (d.tree.get::<AnswerButton>(id).unwrap().widths(&m).ideal * scale - 0.0001).ceil()
                    as i32
            };
            let (a, b) = (width(d.accept.unwrap()), width(d.cancel.unwrap()));
            let foot = d.tree.holder(d.accept.unwrap()).unwrap();
            let line = |gap| {
                Style::of(Kind::Row {
                    gap,
                    place: Place::Centre,
                })
            };
            d.tree.set_style(
                foot,
                line((-a - b - px(9.)) as f32 / scale).pad(Edges {
                    start: (available - a) as f32 / scale,
                    top: 12.,
                    ..Default::default()
                }),
            );
            d.tree.set_style(d.body, table::column().grow(1));
            let row = d
                .tree
                .add(
                    d.body,
                    Style::of(Kind::Wrap {
                        gap: 12.,
                        line_gap: 8.,
                    }),
                    None,
                )
                .unwrap();
            let mut cards = vec![];
            let mut rows = vec![];
            for (i, c) in choices.into_iter().enumerate() {
                let slot = d
                    .tree
                    .add(
                        row,
                        table::column().least(card, 0.).widest(card),
                        Some(Box::new(Radio(c.name().to_owned(), i == range as usize))),
                    )
                    .unwrap();
                let id = d
                    .tree
                    .add(slot, Style::default(), Some(Box::new(c)))
                    .unwrap();
                cards.push((slot, id));
                rows.push(
                    d.tree
                        .add(
                            row,
                            line(if i == 0 { 8. } else { 6. }).least(inputs, 0.),
                            None,
                        )
                        .unwrap(),
                );
            }
            let group = Group::new(
                &mut d.tree,
                &clock,
                cards.iter().map(|c| c.1).collect(),
                Some(range as usize),
            );
            let spin = Number::new(
                name,
                count,
                Bounds {
                    least: 1,
                    most: 999,
                    step: 1,
                },
            );
            let number = d
                .tree
                .add(rows[0], fields::fixed(76.), Some(Box::new(Spin(spin))))
                .unwrap();
            let mut fields = Fields::default();
            for (i, c) in combos.into_iter().enumerate() {
                if i == 2 {
                    d.tree
                        .add(rows[1], Style::default(), Some(Box::new(dash.clone())));
                }
                fields.add(&mut d.tree, rows[usize::from(i > 0)], c, widths[i]);
            }
            let height =
                Label::new(&reason, Role::Body, Token::Danger).height(&m, available as f32 / scale);
            let reserve = d
                .tree
                .add(
                    d.body,
                    table::column()
                        .pad(Edges {
                            top: 8.,
                            ..Default::default()
                        })
                        .least(0., height + 8.),
                    None,
                )
                .unwrap();
            let refusal = d
                .tree
                .add(
                    reserve,
                    Style::default(),
                    Some(Box::new(Refusal(Label::new("", Role::Body, Token::Danger)))),
                )
                .unwrap();
            fields.measure(m);
            d.room.height = d.tree.tall(d.room.width, m);
            fields.mount(&mut d.tree, d.card, d.room);
            d.arrange(setter, m, d.room, &title)?;
            d.focus = Some(if range { fields.id(1) } else { number });
            let mut editor = Editor {
                fields,
                number,
                cards,
                group,
                refusal,
                reason,
                count,
                focus: None,
                clock: Rc::new(clock),
            };
            editor.choose(&mut d, range as usize);
            editor.sync(&mut d);
            target.replace(Some(editor));
            Ok(d)
        },
    );
    (state, Effect::Ask("period", Ask::Dialog(factory)))
}
impl Editor {
    pub(super) fn valid(&self) -> Option<Period> {
        if self.group.chosen() == Some(0) {
            return Some(Period::Last {
                count: self.count,
                hours: self.fields.combo(0).selected() == Some(0),
            });
        }
        let first = self.fields.combo(1).value().to_owned();
        let last = self.fields.combo(2).value().to_owned();
        (!first.is_empty() && first <= last).then_some(Period::Range { first, last })
    }
    fn choose(&mut self, d: &mut Dialog, index: usize) {
        self.group.choose(&mut d.tree, &self.clock, Some(index));
        for (i, (id, _)) in self.cards.iter().enumerate() {
            d.tree.change::<Radio>(*id, |r| {
                r.1 = i == index;
                Some(Change::Look)
            })
        }
        let ok = self.valid().is_some();
        d.tree.change::<Refusal>(self.refusal, |Refusal(l)| {
            l.set_text(if ok { "" } else { &self.reason })
        });
        d.tree.change::<AnswerButton>(d.accept.unwrap(), |b| {
            b.set_ability(&self.clock, if ok { Ability::Ready } else { Ability::Off })
        });
    }
    fn sync(&mut self, d: &mut Dialog) {
        if self.focus == d.focus {
            return;
        }
        self.fields.focus(&mut d.tree, d.room, &self.clock, d.focus);
        for (node, input) in [
            (self.focus, Input::Blur),
            (d.focus, Input::Focus(By::Keyboard)),
        ] {
            let Some(id) = node else { continue };
            let at = Where {
                rect: d.tree.rect(id),
                clock: &self.clock,
                flow: d.room.flow,
                scale: d.room.scale,
            };
            if id == self.number {
                d.tree.change::<Spin>(id, |Spin(n)| {
                    if let Some(Set(value)) = n.handle(at, input).event {
                        n.set(value);
                        self.count = value
                    }
                    Some(Change::Look)
                })
            }
            for &(slot, card) in &self.cards {
                if slot == id {
                    d.tree
                        .change::<Choice>(card, |c| c.handle(at, input).change)
                }
            }
        }
        self.focus = d.focus
    }
    pub fn access(&mut self, s: &Session, r: &crate::page::DialogAction) -> bool {
        self.clock = s.clock();
        s.with_dialog(|d| self.access_on(d, r)).unwrap_or(false)
    }
    fn access_on(&mut self, d: &mut Dialog, r: &crate::page::DialogAction) -> bool {
        use car_ui::access::Act;
        if let Some(i) = (0..3).find(|&i| self.fields.id(i) == r.id) {
            let result = self.fields.combo(i).perform(
                &self.clock,
                r.act.clone(),
                r.part.clone().and_then(crate::page::choice),
            );
            if result == Some(Pick::Opened) {
                self.fields.arrange(&mut d.tree, d.room, i)
            }
            if matches!(
                result,
                Some(Pick::Opened | Pick::Changed(_) | Pick::Picked(_))
            ) {
                self.choose(d, usize::from(i > 0))
            }
            d.tree.mark(r.id);
            return r.act != Act::Focus;
        }
        if let Some(i) = self.cards.iter().position(|(id, _)| *id == r.id)
            && matches!(r.act, Act::Choose | Act::Press)
        {
            self.choose(d, i);
            d.focus(&self.clock, r.id, By::Keyboard);
            return true;
        }
        if self.number == r.id
            && let Some(n) = Number::asked(&r.act)
        {
            self.count = n.clamp(1, 999);
            d.tree.change::<Spin>(r.id, |spin| {
                spin.0.set(self.count);
                Some(Change::Look)
            });
            self.choose(d, 0);
            return true;
        }
        false
    }
    pub fn route(&mut self, s: &Session, e: Option<&Event>) {
        self.clock = s.clock();
        let window = s.with_window(|w| w.number());
        s.with_dialog(|d| self.route_on(d, e, window));
    }
    fn route_on(&mut self, d: &mut Dialog, e: Option<&Event>, window: Option<isize>) {
        self.sync(d);
        let Some(e) = e else { return };
        let (used, pick, focus) = self
            .fields
            .route(&mut d.tree, d.room, &self.clock, e, d.focus);
        if let Some(id) = focus {
            d.focus(&self.clock, id, By::Pointer)
        }
        if let Some((i, Pick::Opened | Pick::Changed(_) | Pick::Picked(_))) = pick {
            self.choose(d, usize::from(i > 0))
        }
        if used {
            self.sync(d);
            return;
        }
        let input = match *e {
            Event::Pointer(Pointer::Down {
                at,
                press: Press::Left,
                ..
            }) => Some(Input::Down(at)),
            Event::Pointer(Pointer::Up {
                at,
                press: Press::Left,
                ..
            }) => Some(Input::Up(at)),
            Event::Pointer(Pointer::Moved(p)) => Some(Input::Move(p)),
            Event::Pointer(Pointer::Left) => Some(Input::Leave),
            Event::Key(k) => table::key_code(k.code).map(|key| {
                if k.down {
                    Input::KeyDown(key)
                } else {
                    Input::KeyUp(key)
                }
            }),
            _ => None,
        };
        for i in 0..2 {
            let (slot, id) = self.cards[i];
            let at = Where {
                rect: d.tree.rect(id),
                clock: &self.clock,
                flow: d.room.flow,
                scale: d.room.scale,
            };
            let Some(action) = input else { continue };
            if matches!(action,Input::Down(p) if !at.rect.contains(p)) {
                continue;
            }
            if matches!(action, Input::KeyDown(_) | Input::KeyUp(_)) && d.focus != Some(slot) {
                continue;
            }
            if let Input::KeyDown(key) = action
                && let Some((j, _)) = self.group.arrow(id, key)
            {
                self.choose(d, j);
                d.focus(&self.clock, self.cards[j].0, By::Keyboard);
                self.sync(d);
                return;
            }
            let mut chosen = false;
            d.tree.change::<Choice>(id, |c| {
                let reply = c.handle(at, action);
                chosen = reply.event.is_some();
                reply.change
            });
            if chosen {
                self.choose(d, i);
                d.focus(&self.clock, slot, By::Pointer)
            }
        }
        let rect = d.tree.rect(self.number);
        let clicked = matches!(input,Some(Input::Down(p)) if rect.contains(p));
        if clicked {
            d.focus(&self.clock, self.number, By::Pointer)
        }
        self.sync(d);
        let at = Where {
            rect,
            clock: &self.clock,
            flow: d.room.flow,
            scale: d.room.scale,
        };
        let mut changed = clicked;
        d.tree.change::<Spin>(self.number, |Spin(n)| {
            let mut look = None;
            if let Some(i) = input.filter(|i| match i {
                Input::Down(_) => clicked,
                Input::KeyDown(_) | Input::KeyUp(_) => d.focus == Some(self.number),
                _ => true,
            }) {
                let reply = n.handle(at, i);
                look = reply.change;
                if let Some(Set(value)) = reply.event {
                    n.set(value);
                    changed = true
                }
            }
            if let Some(owner) = window
                && d.focus == Some(self.number)
                && match *e {
                    Event::Pointer(Pointer::Down { at: p, .. }) => {
                        Number::room(rect, at.flow, at.scale).contains(p)
                    }
                    Event::Pointer(Pointer::Wheel { .. }) => false,
                    Event::Key(k) => !matches!(k.code, 38 | 40),
                    _ => true,
                }
            {
                let clicks = Clicks::system(at.scale);
                let before = n.editor().value().to_owned();
                let _ = n
                    .editor()
                    .route(e, &self.clock, &clicks, &mut System(owner));
                changed |= before != n.editor().value();
                look = Some(Change::Look)
            }
            let prior = n.now();
            self.count = n.editor().number(prior, 1, 999);
            if changed { Some(Change::Look) } else { look }
        });
        if changed {
            self.choose(d, 0)
        }
    }
}
