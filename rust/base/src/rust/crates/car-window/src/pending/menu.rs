use super::*;
use crate::actions::{PRESETS, TIERS, default_tier, tier};
use car_platform::ui::{
    Pixels, Point, Rect,
    window::{Pointer, Press},
};
use car_ui::{
    controls::{Input, Where},
    menu::{self, Item, Menu, Metrics, Reply},
    tree::Paint,
};

#[derive(Default)]
pub(crate) struct Popup {
    pub(crate) requested: Option<(usize, usize, car_ui::access::Act)>,
    pub(crate) native: Option<(Menu, (i32, i32))>,
    pub(crate) answer: Option<Option<menu::Action>>,
    external: bool,
    pub(crate) levels: Vec<(Menu, Rect)>,
    commands: Vec<Action>,
    pub target: Option<Map>,
    reach: f32,
    still: Option<(u8, i32)>,
    closed: Option<u8>,
}
impl Widget for Popup {
    fn apart(&self) -> bool {
        !self.external
    }
    fn overhang(&self) -> f32 {
        self.reach
    }
    fn paint(&self, p: &Paint<'_, '_>, _: Rect) {
        if self.external {
            return;
        }
        for (menu, rect) in &self.levels {
            let (alpha, rise) = self
                .still
                .unwrap_or_else(|| menu.frame(p.clock, p.painter.scale()));
            let alpha = self.closed.unwrap_or(alpha);
            if alpha > 0 {
                p.painter.faded(alpha as f32 / 255., |painter| {
                    menu.paint(
                        &Paint { painter, ..*p },
                        rect.moved(0., rise as f32 / p.painter.scale()),
                    )
                });
            }
        }
    }
}
fn entries(w: &Words<'_>, r: &Map, commands: &mut Vec<Action>) -> Vec<Item> {
    let idle = !w.data.busy.waiting();
    let mut item = |label: String, action: Action| {
        let mut i = Item::new(&label, Some(menu::Action::Command(commands.len() as u32)));
        commands.push(action);
        i.enabled = idle && action.offered(Some(r), true, w.data.now);
        i
    };
    let mut postpone = Item::new(&w.s("menu.postpone"), None);
    postpone.enabled = idle && actions::waiting(r);
    for p in PRESETS {
        postpone
            .children
            .push(item(w.s(&format!("postpone.{p}")), Action::Postpone(p)))
    }
    postpone.children.push(Item::rule());
    postpone
        .children
        .push(item(w.s("menu.unpostpone"), Action::Unpostpone));
    let mut tiers = Item::new(&w.s("menu.tier"), None);
    tiers.enabled = idle && !yes(r, "terminal");
    for name in std::iter::once(None).chain(TIERS.map(Some)) {
        let label = name.map_or_else(
            || w.field("choice.tier_default", "tier", tier(w, default_tier(w.data))),
            |t| tier(w, t),
        );
        let mut entry = item(label, Action::Tier(name));
        entry.marked = text(r, "tier") == name;
        tiers.children.push(entry)
    }
    let worded = yes(r, "once_words");
    let mut result = vec![
        postpone,
        item(w.s("action.continue"), Action::Release),
        Item::rule(),
        tiers,
        item(w.s("menu.project_always"), Action::Project(true)),
        item(w.s("menu.project_never"), Action::Project(false)),
        Item::rule(),
        item(w.s("menu.conversation_message"), Action::Message),
        item(
            w.s(if worded {
                "menu.once_words_change"
            } else {
                "menu.once_words_add"
            }),
            Action::Once,
        ),
    ];
    if worded {
        result.push(item(w.s("menu.once_words_remove"), Action::Remove))
    }
    result
}
impl Popup {
    fn level(
        v: &View<'_>,
        items: Vec<Item>,
        anchor: Rect,
        parent: bool,
        keyboard: bool,
    ) -> (Menu, Rect) {
        let s = v.room.scale;
        let px = |x: f32| (x * s).round_ties_even() as i32;
        let name = v.word("nav.pending");
        let line = v
            .measure
            .measure
            .font_height(Role::Body.style(v.measure.text));
        let mut menu = Menu::new(
            name,
            items,
            Metrics {
                line,
                separator: 7.,
                check: 24.,
                arrow: 16.,
                shortcut: 0.,
            },
        );
        let width = menu.widths(&v.measure).ideal;
        let size = (px(width), px(menu.height(&v.measure, width)));
        let area = Pixels::new(0, 0, v.room.width, v.room.height);
        let anchor = Pixels::new(px(anchor.x), px(anchor.y), px(anchor.w), px(anchor.h));
        let area = if let Some((x, y)) = v.nodes.origin {
            menu.delay = car_platform::ui::tray::layer::delay();
            let screens = car_platform::ui::screen::Screens::now();
            screens
                .of(Pixels::new(
                    anchor.x + x,
                    anchor.y + y,
                    anchor.w.max(1),
                    anchor.h.max(1),
                ))
                .map_or(area, |m| {
                    Pixels::new(m.work.x - x, m.work.y - y, m.work.w, m.work.h)
                })
        } else {
            area
        };
        let p = if parent {
            menu.beside(area, anchor, size, v.room.flow, s)
        } else {
            // WindowRender.RenderMenuPlace tries the right of the pointer
            // first in either language. Live menus keep their reading order.
            let side = if v.data.still_shift.is_some() {
                car_ui::layout::Flow::LeftToRight
            } else {
                v.room.flow
            };
            menu::place(area, anchor, size, None, side, s)
        };
        menu.show(v.clock, keyboard);
        (
            menu,
            Rect::new(
                p.x as f32 / s,
                p.y as f32 / s,
                p.w as f32 / s,
                p.h as f32 / s,
            ),
        )
    }
    pub fn open(v: &View<'_>, r: &Map, p: Point, keys: bool) -> Self {
        let mut commands = Vec::new();
        let entries = entries(
            &Words {
                locale: v.locale,
                data: v.data,
            },
            r,
            &mut commands,
        );
        let level = Self::level(v, entries, Rect::new(p.x, p.y, 0., 0.), false, keys);
        let mut levels = vec![level];
        let native = v
            .nodes
            .origin
            .filter(|_| v.theme.is_contrast())
            .map(|(x, y)| {
                let s = v.room.scale;
                (
                    levels.pop().unwrap().0,
                    (x + (p.x * s).round() as i32, y + (p.y * s).round() as i32),
                )
            });
        Self {
            external: v.nodes.origin.is_some(),
            native,
            levels,
            commands,
            target: Some(r.clone()),
            reach: v.room.height.max(v.room.width) as f32 / v.room.scale,
            ..Default::default()
        }
    }
    pub fn opening(&mut self, s: f32, ms: Option<f64>) {
        use car_ui::clock::{Clock, Motion, TRANSITION};
        let clock = Clock::new(Motion::All);
        if let Some((menu, _)) = self.levels.first_mut() {
            menu.show(&clock, false);
            clock.tick(ms.filter(|v| *v >= 0.).map_or(TRANSITION, |t| {
                std::time::Duration::from_secs_f64(t.min(1000.) / 1000.)
            }));
            self.still = Some(menu.frame(&clock, s));
        }
    }
    pub fn closing(&mut self, ms: f64) -> bool {
        let Some((alpha, _)) = self.still else {
            return false;
        };
        let part = (ms / car_ui::clock::PRESS.as_millis() as f64).clamp(0., 1.);
        self.closed =
            Some((f64::from(alpha) * (1. - car_brand::motion::ease(part))).round_ties_even() as u8);
        true
    }
    pub fn item(&self, i: usize, s: f32) -> Option<Pixels> {
        let (menu, r) = self.levels.first()?;
        if menu.items().get(i)?.is_rule() {
            return None;
        }
        let row = menu.rows(*r, s).nth(i)?;
        let px = |x: f32| (x * s).round_ties_even() as i32;
        Some(Pixels::new(px(row.x), px(row.y), px(row.w), px(row.h)))
    }
    pub fn due(&self, v: &View<'_>) -> bool {
        self.target.is_some()
            && self
                .levels
                .first()
                .and_then(|(menu, _)| menu.deadline())
                .is_some_and(|t| t <= v.clock.now())
    }
    pub fn close(&mut self, v: &View<'_>) {
        for (m, _) in &mut self.levels {
            m.close(v.clock);
        }
        self.native = None;
        self.target = None;
    }
    pub fn highlight(&mut self, v: &View<'_>, index: usize) {
        let Some((m, r)) = self.levels.first() else {
            return;
        };
        let Some(p) = m.rows(*r, v.room.scale).nth(index).map(|r| r.centre()) else {
            return;
        };
        self.route(v, &Event::Pointer(Pointer::Moved(p)));
    }
    pub fn route(&mut self, v: &View<'_>, e: &Event) -> (bool, Option<Action>) {
        if self.target.is_none() {
            return (false, None);
        }
        if let Some(reply) = self.answer.take() {
            if let Some(menu::Action::Command(id)) = reply {
                return (true, self.commands.get(id as usize).copied());
            }
            self.close(v);
            return (true, None);
        }
        if self.levels.is_empty() {
            return (true, None);
        }
        let input = match *e {
            Event::Pointer(Pointer::Moved(p)) => Input::Move(p),
            Event::Pointer(Pointer::Down {
                at: p,
                press: Press::Left,
                ..
            }) => Input::Down(p),
            Event::Pointer(Pointer::Up {
                at: p,
                press: Press::Left,
            }) => Input::Up(p),
            Event::Pointer(Pointer::Down { .. }) | Event::Focus(false) | Event::Uncaptured => {
                self.close(v);
                return (true, None);
            }
            Event::Pointer(Pointer::Left) => Input::Leave,
            Event::Key(k) if k.down => {
                if matches!(k.code, 18 | 121) {
                    self.close(v);
                    return (true, None);
                }
                let Some(key) = table::key_code(k.code) else {
                    return (true, None);
                };
                Input::KeyDown(key)
            }
            Event::Text(_) | Event::SystemChar(_) | Event::Beat => Input::Held,
            Event::Key(_) | Event::Menu(_) | Event::Pointer(_) => return (true, None),
            _ => return (false, None),
        };
        let request = self.requested.take();
        let level = match input {
            _ if request.is_some() => request.as_ref().unwrap().0,
            Input::Move(p) | Input::Down(p) | Input::Up(p) => {
                let hit = self.levels.iter().rposition(|(_, r)| r.contains(p));
                if hit.is_none() && matches!(input, Input::Down(_)) {
                    self.close(v);
                    return (true, None);
                }
                hit.unwrap_or(0)
            }
            Input::Held if matches!(e, Event::Beat) => 0,
            _ => self.levels.len() - 1,
        };
        let Some((menu, rect)) = self.levels.get_mut(level) else {
            return (true, None);
        };
        let at = Where {
            rect: *rect,
            clock: v.clock,
            flow: v.room.flow,
            scale: v.room.scale,
        };
        let reply = match *e {
            _ if request.is_some() => {
                let (_, i, a) = request.unwrap();
                menu.perform(v.clock, i, a)
            }
            Event::Beat => menu.rested(v.clock),
            Event::Text(c) | Event::SystemChar(c) => menu.mnemonic(v.clock, c),
            _ => menu.handle(at, input),
        };
        match reply {
            Reply::Child(i) => {
                let mut anchor = menu.rows(*rect, at.scale).nth(i).unwrap();
                anchor.x = rect.x;
                anchor.w = rect.w;
                let child = Self::level(
                    v,
                    menu.items()[i].children.clone(),
                    anchor,
                    true,
                    matches!(e, Event::Key(_) | Event::Text(_)),
                );
                self.levels.truncate(level + 1);
                self.levels.push(child)
            }
            Reply::Close if level > 0 => {
                self.levels.pop();
                self.levels[0].0.child_closed()
            }
            Reply::Close => self.close(v),
            Reply::Run(menu::Action::Command(i)) => {
                return (true, self.commands.get(i as usize).copied());
            }
            Reply::Changed if level == 0 && menu.child().is_none() => self.levels.truncate(1),
            _ => {}
        }
        (true, None)
    }
}
#[cfg(test)]
#[test]
fn branches_follow_the_record() {
    let d = Data::new();
    let w = Words {
        locale: "en",
        data: &d,
    };
    let r=car_machine::json::from_str(r#"{"interruption_id":"a","thread_id":"b","code":"scheduled","once_words":true,"tier":"ask_first"}"#).unwrap().into_object().unwrap();
    let mut actions = vec![];
    let items = entries(&w, &r, &mut actions);
    assert_eq!(items.len(), 10);
    assert!(items[0].children[4].is_rule() && !items[0].children[5].enabled);
    assert!(items[3].children[3].marked);
    // tests/test_gui_once_words.py: none added yet, the menu offers to, last, after the conversation's message.
    let mut plain = r.clone();
    plain.insert("once_words".into(), false.into());
    let items = entries(&w, &plain, &mut vec![]);
    let last: Vec<_> = items
        .iter()
        .rev()
        .take(2)
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(items.len(), 9);
    assert_eq!(
        last,
        [w.s("menu.once_words_add"), w.s("menu.conversation_message")]
    );
    assert_eq!(items[7].label, w.s("menu.conversation_message"));
    assert_eq!(actions.last(), Some(&Action::Remove));
}

#[cfg(test)]
#[test]
fn adding_is_for_waiting_rows_but_removing_is_still_offered_after_submission() {
    for (code, cancel, busy, can_add) in [
        ("scheduled", false, false, true),
        ("scheduled", true, false, false),
        ("submitted", false, false, false),
        ("scheduled", false, true, false),
    ] {
        let mut data = Data::new();
        data.busy.change(false, busy);
        let w = Words {
            data: &data,
            locale: "en",
        };
        for worded in [false, true] {
            let mut row = crate::tools::tests::row();
            row.insert("code".into(), code.into());
            row.insert("once_words".into(), worded.into());
            row.insert("cancel_requested".into(), cancel.into());
            let items = entries(&w, &row, &mut vec![]);
            let end = items[7..]
                .iter()
                .map(|i| i.label.as_str())
                .collect::<Vec<_>>();
            if worded {
                assert_eq!(
                    end,
                    [
                        "Message for this conversation...",
                        "Change words for this time...",
                        "Remove words for this time"
                    ]
                );
                assert_eq!(items[9].enabled, !busy);
            } else {
                assert_eq!(
                    end,
                    [
                        "Message for this conversation...",
                        "Add words for this time..."
                    ]
                );
            }
            assert_eq!(
                items[8].enabled, can_add,
                "{code} cancel={cancel} busy={busy}"
            );
        }
    }
}

#[cfg(test)]
#[test]
fn undo_only_a_live_personal_postponement_and_never_act_on_a_sample() {
    use crate::actions::tests::map;
    for (until, code, cancel, demo, busy, allowed) in [
        (101, "scheduled", false, false, false, true),
        (100, "scheduled", false, false, false, false),
        (0, "waiting_reset", false, false, false, false),
        (101, "scheduled", true, false, false, false),
        (101, "recovered", false, false, false, false),
        (101, "scheduled", false, true, false, false),
        (101, "scheduled", false, false, true, false),
    ] {
        let mut d = Data::new();
        d.now = 100.;
        if busy {
            d.busy.change(false, true);
        }
        let w = Words {
            locale: "en",
            data: &d,
        };
        let row = map(&format!(
            r#"{{"interruption_id":"a","thread_id":"b","code":"{code}",
            "reset_at":120,"postponed_until":{until},"cancel_requested":{cancel},"demo":{demo}}}"#
        ));
        let items = entries(&w, &row, &mut vec![]);
        let undo = items[0].children.last().unwrap();
        assert_eq!(undo.label, w.s("menu.unpostpone"));
        assert_eq!(
            undo.enabled, allowed,
            "{until} {code} {cancel} {demo} {busy}"
        );
        for (index, key) in [
            (0, "menu.postpone"),
            (1, "action.continue"),
            (3, "menu.tier"),
            (5, "menu.project_never"),
            (7, "menu.conversation_message"),
        ] {
            assert_eq!(items[index].label, w.s(key));
        }
        if demo {
            for action in [
                Action::Timeline,
                Action::Switch,
                Action::Thread,
                Action::Message,
                Action::Cancel,
                Action::Retry,
            ] {
                assert!(!action.offered(Some(&row), true, d.now));
            }
        }
    }
}

#[cfg(test)]
#[path = "menu_paint.rs"]
mod menu_paint;
