//! AdvancedRender. Build from the job's Answers alone, in a fresh page
//! with no live editor state. No frame can invoke a writer or a clipboard.
use crate::{model::*, options::numeric, page::Features};
use car_machine::json::{self, Value};
use car_surface::wire::Reply;
use car_ui::{
    edit::Kind,
    layout::Flow,
    render_job::{Answers, Json, window::Frame},
};
use car_window::{
    data::Data,
    display::items,
    page::{Effect, Message, Page, View, Work},
};
use std::time::Duration;

fn recorded(
    f: &mut Features,
    mut effects: Vec<Effect>,
    d: &Data,
    answers: &Answers,
) -> Result<(), String> {
    // Each answer is a value, not a stream. A recorded running job cannot settle.
    for _ in 0..32 {
        let mut next = vec![];
        for e in effects {
            let Effect::Call(key, call, work) = e else {
                continue;
            };
            if work != Work::Read
                && !matches!(key, "advanced-report-build" | "advanced-report-check")
            {
                return Err(format!("unexpected render request {key}"));
            }
            let arg = call.argument.parse::<Json>().map_err(|_| key.to_string())?;
            let reply = answers.ask(key, Some(&arg));
            let Some(m) = json::from_str(&reply.to_string())
                .ok()
                .and_then(|v| v.into_object().ok())
            else {
                return Err(key.into());
            };
            if reply["ok"] != true {
                return Err(format!("no recorded {key}"));
            }
            f.receive(Message::Reply(key, Ok(Reply::Ok(m))), d, &mut next);
            if matches!(key, "advanced-report-build" | "advanced-report-check") {
                f.poll_report(d.now + 1., &mut next);
            }
        }
        if next.is_empty() {
            return Ok(());
        }
        effects = next;
    }
    Err("advanced reads did not settle".into())
}
impl Features {
    fn recorded_page(
        frame: Frame<'_>,
        locale: &str,
        d: &Data,
        answers: &Answers,
    ) -> Result<Self, String> {
        let mut f = Self::default();
        // Rehearse the same available commands without a clipboard writer.
        f.remote.private_copy = Some(|_| false);
        f.c.locale = locale.into();
        f.c.preference = preference(d, locale);
        f.c.requested = frame.text("capability").map(String::from);
        let mut next = vec![];
        f.refresh(&mut next);
        recorded(&mut f, next, d, answers)?;
        if f.c.statement().is_none() || frame.text("capability").is_some_and(|id| id != f.c.open) {
            return Err("advanced capability or statement unavailable".into());
        }
        let report = frame.map("report");
        if report.is_object() {
            if f.c.open != "compat_report" {
                return Err("not a report".into());
            }
            let login = report["login"].as_str().unwrap_or("");
            let e = f.fields.field(
                "report.login",
                &f.c.w("report.login"),
                Kind::Line,
                64,
                login,
            );
            f.fields.edits.insert("report.login", e);
            for key in ["report.write", "report.check"] {
                if key == "report.check" && report["check"] != true {
                    break;
                }
                let mut actions = vec![];
                f.report_action(key, &mut actions);
                recorded(&mut f, actions, d, answers)?;
                if f.report.built.is_none() || key == "report.check" && f.report.checked.is_none() {
                    return Err(format!("unfinished {key}"));
                }
            }
        }
        let custom = frame.map("custom");
        if custom.is_object() {
            let key = custom["key"].as_str().unwrap_or_default();
            let value = custom["value"]
                .as_str()
                .and_then(|s| s.parse::<u32>().ok())
                .and_then(|n| i32::try_from(n).ok());
            if !value.is_some_and(|n| f.apply_custom(key, n)) {
                return Err(format!("invalid custom choice {key}"));
            }
        }
        Ok(f)
    }
    fn apply_custom(&mut self, k: &str, n: i32) -> bool {
        let Some(Value::Array(rows)) = self.c.list.get_mut("capabilities") else {
            return false;
        };
        for row in rows {
            let Value::Object(m) = row else { continue };
            if get(m, "id") != self.c.open {
                continue;
            }
            let Some(Value::Array(opts)) = m.get_mut("options") else {
                return false;
            };
            for o in opts {
                if let Value::Object(o) = o
                    && get(o, "key") == k
                    && let [lo, hi] = items(o, "custom")
                    && numeric(lo).is_some_and(|l| n >= l)
                    && numeric(hi).is_some_and(|h| n <= h)
                {
                    o.insert("value".into(), n.into());
                    return true;
                }
            }
        }
        false
    }
    pub fn frame(
        &mut self,
        frame: Frame<'_>,
        v: &mut View<'_>,
        answers: &Answers,
    ) -> Result<(), String> {
        let mut slot = v.tree.pixels(v.host);
        if v.room.flow == Flow::RightToLeft {
            slot.x = v.room.width - slot.x - slot.w
        }
        let mut children = vec![];
        v.tree.walk(|s| {
            if v.tree.holder(s.id) == Some(v.host) {
                children.push(s.id)
            }
        });
        for id in children {
            v.tree.remove(id)
        }
        *v.nodes = Default::default();
        *self = Self::default();
        *self = Self::recorded_page(frame, v.locale, v.data, answers)?;
        self.fields.reset();
        self.build_frame(v);
        self.update(v);
        if v.host == v.tree.root() {
            v.tree.arrange(v.room, v.measure)
        } else {
            v.tree.arrange_slots(v.room, v.measure, &[(v.host, slot)])
        }
        self.reveal = true;
        self.update(v);
        // AdvancedRender chooses the row without scrolling the list.
        if let Some(id) = v.nodes.id(crate::frame::LIST) {
            let place = crate::frame::at(v, id);
            v.tree.change::<car_ui::list::List>(id, |list| {
                list.show(place, 0);
                Some(car_ui::tree::Change::Look)
            });
        }
        let scroll = v.nodes.scroll.ok_or("no scroll panel")?;
        if let Some(show) = frame.text("show") {
            let (k, lead) = match show {
                "choices" => ("choices", 0.),
                "report" => ("report.card", 0.),
                "report.file" | "report.check" => (show, 40.),
                _ => return Err(format!("unknown part {show}")),
            };
            let part = v.nodes.id(k).ok_or_else(|| format!("missing {k}"))?;
            let y = v.tree.pixels(part).y
                - v.tree.pixels(scroll).y
                - (lead * v.room.scale).round() as i32;
            v.tree.scroll(scroll, |s| s.jump(y.max(0)));
        }
        let movement = frame.map("scroll");
        if let Some(n) = movement["notches"].as_u64() {
            v.tree.scroll(scroll, |s| {
                s.notched(
                    n.min(10000) as u32,
                    movement["glide_ms"].as_u64().map(Duration::from_millis),
                )
            });
        }
        v.tree.settle(v.clock);
        Ok(())
    }
}
impl crate::Advanced {
    /// Create one edition per form. Resolve the tab in the job's language
    /// before the shell asks the edition to measure it.
    pub fn job(d: &Data, a: &Answers, locale: &str) -> Box<dyn car_window::plug::WindowPlug> {
        let c = Catalog {
            locale: locale.into(),
            preference: preference(d, locale),
            ..Default::default()
        };
        let Effect::Call(k, request, _) = call("advanced-words", c.locale_args(None), false) else {
            unreachable!()
        };
        let arg = request.argument.parse().expect("serialized locale");
        let response = a.ask(k, Some(&arg));
        let plug = Self::default();
        if let Ok(Value::Object(words)) = &json::from_str(&response["result"]["words"].to_string())
        {
            use car_window::plug::WindowPlug;
            plug.adopt_catalog(locale, words);
        }
        Box::new(plug)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_ui::render_job::Misses;
    #[test]
    fn custom_uses_the_range_and_only_the_recorded_reads() {
        let src = r#"[
 {"command":"advanced-words","argument":{"locale":"en"},"reply":{"ok":true,"result":{"done":true,"words":{"page.nav":"Advanced features"}}}},
 {"command":"advanced-list","argument":{},"reply":{"ok":true,"result":{"done":true,"capabilities":[{"id":"usage_meter","options":[{"key":"warn_five_hour","custom":[1,100]}]}]}}},
 {"command":"advanced-statement","argument":{"capability":"usage_meter","locale":"en"},"reply":{"ok":true,"result":{"done":true,"capability":"usage_meter"}}},
 {"command":"advanced-watch-log","argument":{"capability":"usage_meter"},"reply":{"ok":true,"result":{"done":true}}}
 ]"#;
        let misses = Misses::default();
        let answers = Answers::read(&src.parse().unwrap(), &misses);
        let raw = r#"{"capability":"usage_meter","custom":{"key":"warn_five_hour","value":"88"},"show":"choices"}"#;
        let state = |s: &str| {
            Features::recorded_page(Frame(&s.parse().unwrap()), "en", &Data::default(), &answers)
        };
        let f = state(raw).unwrap();
        assert_eq!(int(f.c.choices().next().unwrap().1, "value"), 88);
        assert!(state(&raw.replace("88", "101")).is_err());
        assert!(state(&raw.replace("usage_meter", "missing")).is_err());
        assert!(misses.all().is_empty())
    }
}

#[test]
fn report_frames_place_both_columns_above_commands_inside_the_shell() {
    use car_platform::ui::{
        Drawing,
        text::{Reading, Typesetter},
    };
    use car_ui::{
        clock::{Clock, Motion},
        paint::Skin,
        render_job::Misses,
        theme::{Appearance, Design, Theme},
    };
    use car_window::{
        header::Layout,
        hero::Hero,
        page::{Book, measure},
        plug::WindowPlug,
    };
    let kept = crate::tests::map(include_str!("audit.json"));
    let report = maps(&kept, "reports").nth(1).unwrap();
    let misses = Misses::default();
    let locale = "en";
    let mut recorded=r#"[
 {"command":"advanced-words","reply":{"ok":true,"result":{"done":true,"words":WORDS}}},
 {"command":"advanced-list","reply":{"ok":true,"result":{"done":true,"capabilities":[{"id":"compat_report","state":"armed","kind":"action"}]}}},
 {"command":"advanced-statement","reply":{"ok":true,"result":{"done":true,"capability":"compat_report"}}},
 {"command":"advanced-report-build","argument":{"login":"ExampleUser"},"reply":{"ok":true,"result":{"done":true,"job":"j1"}}},
 {"command":"advanced-report-job","argument":{"job":"j1"},"reply":{"ok":true,"result":BUILT}},
 {"command":"advanced-report-check","argument":{"sha256":"DIGEST"},"reply":{"ok":true,"result":{"done":true,"job":"j2"}}},
 {"command":"advanced-report-job","argument":{"job":"j2"},"reply":{"ok":true,"result":WEB}}
 ]"#.replace("DIGEST",&"a".repeat(64));
    for (k, key) in [("BUILT", "built"), ("WEB", "checked")] {
        recorded = recorded.replace(
            k,
            &json::to_string(report.get(key).unwrap(), &json::Options::wire()).unwrap(),
        );
    }
    let recorded = recorded.replace(
        "WORDS",
        include_str!("../../../../src/codex_auto_resume_advanced/locales/en.json"),
    );
    let answers = Answers::read(&recorded.parse().unwrap(), &misses);
    let drawing = Drawing::new().unwrap();
    let plug = crate::Advanced::default();
    let clock = Clock::new(Motion::Nothing);
    let skin = Skin::new(
        &drawing,
        Theme::new(Appearance::Light, Design::ALL[0], None),
    );
    let mut d = Data::default();
    d.extra_pages = plug.pages().iter().map(|p| p.name).collect();
    d.load("advanced", "general", 0, 0);
    let hero = Hero::read(locale, &d, d.now);
    let mut mirrored = vec![];
    for flow in [Flow::LeftToRight, Flow::RightToLeft] {
        let room = car_ui::tree::Room {
            width: 1176,
            height: 927,
            scale: 1.5,
            flow,
        };
        let setter = Typesetter::new(
            &drawing,
            locale,
            if flow == Flow::RightToLeft {
                Reading::RightToLeft
            } else {
                Reading::LeftToRight
            },
        );
        setter.set_scale(room.scale);
        let m = measure(&setter, room);
        let mut book = Book::default();
        let mut shell = Layout {
            room,
            locale,
            clock: &clock,
            theme: skin.theme(),
            measure: m,
            commands: ["min", "max", "close"].map(String::from),
            dirty: false,
            note: false,
        }
        .mount(&d, &hero, &plug, &mut book);
        assert!(shell.footer.is_none());
        assert_eq!(book.current(), Some("advanced"));
        let v = &mut View {
            tree: &mut shell.tree,
            nodes: &mut shell.nodes,
            host: shell.page,
            data: &d,
            locale,
            theme: skin.theme(),
            clock: &clock,
            room,
            measure: m,
            plug: &plug,
        };
        book.update(v);
        for show in ["report", "report.file", "report.check"] {
            let raw=r#"{"page":"advanced","capability":"compat_report","report":{"login":"ExampleUser","check":true},"show":"SHOW"}"#.replace("SHOW",show);
            let mut notes = vec![];
            book.render(Frame(&raw.parse().unwrap()), v, &answers, &mut notes);
            assert!(notes.is_empty(), "{notes:?}");
            let rect = |key: &str| v.tree.pixels(v.nodes.id(key).unwrap());
            let list = rect(crate::frame::LIST);
            // At 150%, allow 2 below the editor, 6 below its row and 2 above the button.
            let login = rect("report.login");
            assert_eq!(rect("report.write").y - login.y - login.h, 15);
            let bar = rect("turn_on");
            let scroll = rect("advanced.scroll");
            assert!(
                list.h > 0
                    && scroll.h > 0
                    && bar.y >= list.y + list.h
                    && bar.y >= scroll.y + scroll.h
                    && bar.y + bar.h <= room.height
            );
            assert!(v.tree.page(v.nodes.scroll.unwrap()).unwrap().target() > 0);
            assert!(v.nodes.id("report.web.1").is_some());
            assert!(v.nodes.id("report.send").is_none());
            if show == "report" {
                mirrored.push(list);
            }
        }
    }
    assert_eq!(mirrored[0].x + mirrored[0].w + mirrored[1].x, 1176);
    assert!(misses.all().is_empty())
}
