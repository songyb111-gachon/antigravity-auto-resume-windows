use super::{form::*, table::Table, *};
use crate::display::{items, number};
use car_ui::{
    controls::button::Weight,
    edit::{Editor, Field, Kind, TextField},
    layout::{Edges, Style},
    list::Row,
    theme::Token,
};
use std::{collections::HashMap, time::Duration};

const PERIOD: Duration = Duration::from_secs(5);
struct Parts {
    frame: Frame,
    query: Id,
    search: Id,
    table: Table,
    count: Id,
    labels: [String; 2],
}
impl Parts {
    fn newest_first(&self, d: &Dialog) -> bool {
        self.table.get(d).columns[0].descending == Some(true)
    }
    fn label(&self, d: &mut Dialog) {
        let label = &self.labels[usize::from(self.newest_first(d))];
        set(&mut d.tree, self.count, label);
        self.frame.layout(d);
    }
    fn reverse(&self, d: &mut Dialog, input: &Input) {
        let clock = &input.clock;
        let list = self.table.get(d);
        let follow = self.table.following(d, clock, list.rows());
        let first = !self.newest_first(d);
        let at = super::table::place(d, self.table.id, clock);
        d.tree.change::<car_ui::list::List>(self.table.id, |l| {
            l.columns[0].descending = Some(first);
            l.replace(at, l.rows().iter().rev().cloned().collect());
            Some(car_ui::tree::Change::Look)
        });
        self.label(d);
        if follow {
            let list = self.table.get(d);
            list.show(
                super::table::place(d, self.table.id, clock),
                if first {
                    0
                } else {
                    list.rows().len().saturating_sub(1)
                },
            );
        }
    }
}
pub(super) struct Log {
    locale: String,
    prefill: String,
    parts: Option<Parts>,
    next: Duration,
    manual: bool,
    latest: Option<Key>,
}
impl Log {
    pub fn new(locale: &str, prefill: &str) -> Self {
        Self {
            locale: locale.into(),
            prefill: prefill.into(),
            parts: None,
            next: Duration::ZERO,
            manual: true,
            latest: None,
        }
    }
}
fn lines(w: &Words<'_>, m: Option<&Map>) -> (String, Vec<Row>) {
    let Some(m) = m else {
        return (w.s("preview.unavailable"), vec![]);
    };
    let lines = items(m, "lines");
    let matched = number(m, "matched") as i32;
    let label = if matched == 0 {
        w.s("logs.none")
    } else {
        w.field("logs.shown", "shown", lines.len())
            .replace("{matched}", &w.embed(matched))
    };
    let mut seen = HashMap::new();
    let rows = lines
        .iter()
        .filter_map(|line| {
            let Value::Object(l) = line else { return None };
            let at = text(l, "at").unwrap_or_default();
            let s = text(l, "text").unwrap_or_default();
            // Identical events can be written in the same second. W1 needs unique keys.
            let n = seen.entry((at, s)).or_insert(0usize);
            *n += 1;
            Some(Row::new(
                format!("{at}\u{1f}{s}\u{1f}{n}"),
                vec![at.into(), s.into()],
            ))
        })
        .collect();
    (label, rows)
}
impl Pane for Log {
    fn build(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog> {
        let s = |k| crate::hero::word(&self.locale, k);
        let (mut d, frame) = Frame::new(
            setter,
            m,
            room,
            skin,
            (&s("logs.title"), Some("Maximize")),
            &self.locale,
            (760., 504.),
        )?;
        let top = d
            .tree
            .add(
                d.body,
                row().pad(Edges {
                    bottom: 8.,
                    ..Edges::default()
                }),
                None,
            )
            .unwrap();
        let mut field = Field::new(Kind::Line, s("logs.search"));
        field.limit = 100;
        let mut edit = Editor::new(field);
        edit.load(&std::mem::take(&mut self.prefill));
        let query = add(&mut d.tree, top, Style::default().grow(1), edit);
        let search = button(&mut d.tree, top, &s("logs.search"), Weight::Primary);
        let table = Table::add(
            &mut d,
            m,
            &self.locale,
            "logs.title",
            &[("logs.col_time", 150), ("logs.col_entry", 560)],
            true,
        );
        d.tree.change::<car_ui::list::List>(table.id, |l| {
            l.sortable = true;
            l.sort_limit = 1;
            None
        });
        d.tree.set_style(
            frame.footer,
            column().pad(Edges {
                top: 8.,
                ..Edges::default()
            }),
        );
        let count = label(&mut d.tree, frame.footer, "", Token::Ink);
        label(&mut d.tree, frame.footer, &s("logs.note"), Token::Secondary);
        frame.ready(&mut d, query);
        self.parts = Some(Parts {
            frame,
            query,
            search,
            table,
            count,
            labels: Default::default(),
        });
        Ok(d)
    }
    fn access(&mut self, d: &mut Dialog, input: &Input, r: &crate::page::DialogAction) -> bool {
        let Some(p) = &self.parts else { return false };
        if r.id == p.table.id
            && r.act == car_ui::access::Act::Press
            && matches!(r.part, Some(car_ui::list::providers::Part::Heading(0)))
        {
            p.reverse(d, input);
            return true;
        }
        false
    }
    fn turn(&mut self, t: &mut Turn<'_>) {
        let p = self.parts.as_mut().unwrap();
        if p.table.input(t) {
            p.reverse(t.dialog, t.input);
        }
        if let Some(Event::Key(k)) = t.event
            && k.down
            && k.held.control
            && !k.held.alt
            && k.code == 67
            && t.dialog.focus == Some(p.table.id)
            && let Some(selected) = p.table.get(t.dialog).selected()
        {
            t.clip.put(&selected.cells.join("\t"));
        }
        if t.click == Some(p.search)
            || matches!(t.event, Some(Event::Text('\r'))) && t.dialog.focus == Some(p.query)
        {
            self.manual = true;
            self.latest = None;
        }
        if let Some((key, answer)) = t.reply.take()
            && Some(key) == self.latest
        {
            self.latest = None;
            let w = Words {
                data: t.data,
                locale: &self.locale,
            };
            let result = result(&answer);
            let (said, mut rows) = lines(&w, result);
            let matched = result.map_or(0, |m| number(m, "matched") as i32);
            let neutral = if matched == 0 {
                said.clone()
            } else {
                format!("{} / {}", w.embed(rows.len()), w.embed(matched))
            };
            p.labels = [said, neutral];
            p.label(t.dialog);
            if p.newest_first(t.dialog) {
                rows.reverse()
            }
            let m = crate::page::measure(&p.frame.setter, t.dialog.room);
            p.table.replace(
                t.dialog,
                &t.input.clock,
                m,
                rows,
                key == "logs-refresh",
                true,
            );
        }
        let due = t.now >= self.next;
        if due {
            self.next = t.now + PERIOD;
        }
        if self.manual || (due && self.latest.is_none()) {
            let tag = if self.manual { "logs" } else { "logs-refresh" };
            let q = t.dialog.tree.get::<Editor>(p.query).unwrap().value();
            if t.submit(tag, call("logs", [("query", q.into())]), Work::Read) {
                self.latest = Some(tag);
                self.manual = false;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        table::{audit_list, place},
        tests::*,
    };
    use car_ui::{
        access::Act,
        list::{
            List,
            providers::{Part, Providers},
        },
        tree::Change,
    };
    mod sortlists;
    fn answer(first: u32, last: u32) -> Answer {
        let lines: Vec<_> = (first..last)
            .map(|i| {
                Value::from(Map::from([
                    ("at".into(), "2026-09-27 14:02:00".into()),
                    (
                        "text".into(),
                        format!("thread {i} {}", "Example".repeat(20)).into(),
                    ),
                ]))
            })
            .collect();
        Ok(Reply::Ok(Map::from([(
            "result".into(),
            Map::from([
                ("lines".into(), lines.into()),
                ("matched".into(), last.into()),
            ])
            .into(),
        )])))
    }
    #[test]
    fn log_audit() {
        let data = Data::default();
        let a = answer(0, 3);
        matrix(|locale, setter, r, skin| {
            let mut log = Log::new(locale, "thread");
            let m = crate::page::measure(setter, r);
            let mut d = log.build(setter, m, r, skin).unwrap();
            assert!(d.caption().maximise.is_some_and(|b| b.on));
            let p = log.parts.unwrap();
            // One line, and the whole of it shows: checks() finds a box that is lower than its line.
            let query = d.tree.get::<Editor>(p.query).unwrap();
            assert_eq!(query.value(), "thread");
            assert!(!query.field().multiline(), "one line, as in BuildLogs");
            let (said, rows) = lines(
                &Words {
                    locale,
                    data: &data,
                },
                result(&a),
            );
            set(&mut d.tree, p.count, &said);
            p.frame.layout(&mut d);
            let c = car_ui::clock::Clock::new(car_ui::clock::Motion::Nothing);
            p.table.replace(&mut d, &c, m, rows, false, true);
            let mut issues = checks(&d, setter, skin);
            issues.extend(audit_list(&d, &p.table, &c));
            issues
        })
    }
    #[test]
    fn one_list_owns_time_and_selection_and_follows_only_at_end() {
        let mut log = Log::new("en", "thread");
        let mut d = build(&mut log);
        let mut h = Harness::default();
        h.step(&mut log, &mut d, 0, None, None);
        assert_eq!(args(&h.one("logs")), golden("logs", 1).0);
        h.step(&mut log, &mut d, 5000, None, None);
        assert!(h.out.is_empty());
        h.step(&mut log, &mut d, 5001, None, Some(("logs", answer(0, 60))));
        let table = &log.parts.as_ref().unwrap().table;
        let id = table.id;
        let list = table.get(&d);
        assert!(list.columns[0].whole);
        assert_eq!(list.rows().len(), 60);
        assert!(list.selected().is_none());
        assert!(table.following(&d, &h.input.clock, list.rows()));
        let key = list.rows()[8].key.clone();
        let at = place(&d, id, &h.input.clock);
        d.tree.change::<List>(id, |l| {
            l.perform(at, Some(&Part::Row(key.clone())), Act::Choose);
            Some(Change::Look)
        });
        let offset = |d: &Dialog, h: &Harness| {
            let (nodes, _) =
                Providers::default().read(&d.tree, &h.input.clock, d.name(), d.focus, d.room.flow);
            nodes
                .iter()
                .find(|n| n.key == id.key())
                .unwrap()
                .scroll
                .as_ref()
                .unwrap()
                .at
        };
        let start = offset(&d, &h);
        assert!(start < 1.);
        for (i, a) in [answer(0, 60), answer(1, 63)].into_iter().enumerate() {
            let now = 10_000 + i as u64 * 5000;
            h.step(&mut log, &mut d, now, None, None);
            assert_eq!(h.one("logs-refresh").command, "logs");
            h.step(&mut log, &mut d, now + 1, None, Some(("logs-refresh", a)));
            assert_eq!(d.tree.get::<List>(id).unwrap().selected().unwrap().key, key);
            if i == 0 {
                assert_eq!(start, offset(&d, &h));
            }
            assert!(offset(&d, &h) < 1.);
        }
        let search = log.parts.as_ref().unwrap().search;
        h.step(&mut log, &mut d, 20_000, None, None);
        h.one("logs-refresh");
        h.step(&mut log, &mut d, 20_001, Some(search), None);
        h.one("logs");
        h.step(
            &mut log,
            &mut d,
            20_002,
            None,
            Some(("logs-refresh", answer(0, 0))),
        );
        assert_eq!(d.tree.get::<List>(id).unwrap().rows().len(), 62);
        h.step(
            &mut log,
            &mut d,
            20_003,
            None,
            Some(("logs", golden("logs", 1).1)),
        );
        assert_eq!(d.tree.get::<List>(id).unwrap().rows().len(), 1);
        assert!(d.tree.get::<List>(id).unwrap().selected().is_none());
    }
    #[test]
    fn closing_drops_the_owner_and_the_old_reply() {
        let mut tools = Tools::default();
        let mut out = vec![];
        let data = Data::default();
        tools.request("logs", "thread".into(), &data, &mut out);
        let weak = Rc::downgrade(&tools.active.as_ref().unwrap().pane);
        drop(out.pop());
        tools.reading.insert("logs", true);
        tools.receive(
            Message::Answered("logs", ResultOf::Unavailable),
            &data,
            &mut out,
        );
        assert!(weak.upgrade().is_none());
        tools.request("logs", Value::Null, &data, &mut out);
        tools.reply("logs", golden("logs", 1).1, &mut out);
        assert!(tools.active.as_ref().unwrap().reply.is_empty());
    }

    // tests/test_gui_v0611_tools.py: ToolsTests.
    #[test]
    fn the_count_says_what_is_shown_of_what_matched() {
        let data = Data::default();
        for (locale, shown) in [("en", "3 of 12 matching lines, newest last"), ("ko", "")] {
            let w = Words {
                locale,
                data: &data,
            };
            let said = |a: &Answer| lines(&w, result(a)).0;
            assert_eq!(lines(&w, None).0, w.s("preview.unavailable"));
            assert_eq!(said(&answer(0, 0)), w.s("logs.none"));
            let some = said(&answer(9, 12));
            let plain: String = some
                .chars()
                .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
                .collect();
            if locale == "en" {
                assert_eq!(plain, shown);
            }
            assert!(plain.contains('3') && plain.contains("12") && !plain.contains('{'));
        }
    }
    // tests/test_gui_view_logs.py: the words of the feature once, and the next opening with none.
    #[test]
    fn the_log_opens_with_the_features_words_once() {
        let mut tools = Tools::default();
        let data = Data::default();
        for (asked, words) in [
            (Value::from("power action"), "power action"),
            (Value::Null, ""),
        ] {
            let mut out = vec![];
            tools.request("logs", asked, &data, &mut out);
            assert!(matches!(out.as_slice(), [Effect::Ask("logs", _)]));
            let mut d = build(&mut *tools.active.as_ref().unwrap().pane.borrow_mut());
            let query = d.focus.unwrap();
            assert_eq!(d.tree.get::<Editor>(query).unwrap().value(), words);
            d.tree.mark(query);
            tools.receive(
                Message::Answered("logs", ResultOf::Unavailable),
                &data,
                &mut out,
            );
        }
    }

    #[test]
    fn five_second_refresh_keeps_the_top_and_selection_until_the_reader_follows() {
        let mut log = Log::new("en", "thread");
        let mut d = build(&mut log);
        let mut h = Harness::default();
        h.step(&mut log, &mut d, 0, None, None);
        h.one("logs");
        h.step(&mut log, &mut d, 1, None, Some(("logs", answer(0, 200))));
        let table = &log.parts.as_ref().unwrap().table;
        let id = table.id;
        let list = table.get(&d);
        assert_eq!(list.rows().len(), 200);
        assert!(table.following(&d, &h.input.clock, list.rows()));
        let key = list.rows()[60].key.clone();
        let at = place(&d, id, &h.input.clock);
        d.tree.change::<List>(id, |l| {
            l.perform(at, Some(&Part::Row(key.clone())), Act::Choose);
            l.show(at, 50);
            Some(Change::Look)
        });
        let top = |d: &Dialog, h: &Harness| {
            let mut provider = Providers::default();
            let (nodes, _) = provider.read(&d.tree, &h.input.clock, d.name(), d.focus, d.room.flow);
            nodes
                .iter()
                .find_map(|node| {
                    if let Some((owner, Part::Row(k))) = provider.target(node.key)
                        && owner == id.key()
                        && node.shown.h > 0
                    {
                        Some(k.clone())
                    } else {
                        None
                    }
                })
                .unwrap()
        };
        let reading = top(&d, &h);
        assert!(reading.contains("thread 50 "), "{reading}");
        for (time, first) in [(5000, 0), (10000, 1), (15000, 2)] {
            h.step(&mut log, &mut d, time, None, None);
            h.one("logs-refresh");
            h.step(
                &mut log,
                &mut d,
                time + 1,
                None,
                Some(("logs-refresh", answer(first, first + 200))),
            );
            let list = d.tree.get::<List>(id).unwrap();
            if first < 2 {
                assert_eq!(top(&d, &h), reading);
                assert_eq!(list.selected().unwrap().key, key);
            } else {
                assert_ne!(top(&d, &h), reading);
                assert!(log.parts.as_ref().unwrap().table.following(
                    &d,
                    &h.input.clock,
                    list.rows()
                ));
            }
            if first == 1 {
                list.show(place(&d, id, &h.input.clock), 199);
            }
        }
        let search = log.parts.as_ref().unwrap().search;
        d.tree
            .get::<List>(id)
            .unwrap()
            .show(place(&d, id, &h.input.clock), 0);
        h.step(&mut log, &mut d, 16000, Some(search), None);
        h.one("logs");
        h.step(
            &mut log,
            &mut d,
            16001,
            None,
            Some(("logs", answer(2, 202))),
        );
        let table = &log.parts.as_ref().unwrap().table;
        assert!(table.following(&d, &h.input.clock, table.get(&d).rows()));
    }
}
