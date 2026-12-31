//! The job's dialog is built separately from the shell. Give the compositor
//! its tree, close button and client size. No HWND, clipboard, bridge or setup.
use super::*;
use car_platform::ui::{Drawing, clipboard::Clipboard, text::Reading};
use car_ui::{
    layout::Flow,
    render_job::{Answers, Json, window::Frame},
};

pub fn render_dialog(
    frame: Frame<'_>,
    v: &mut View<'_>,
    a: &Answers,
    notes: &mut Vec<String>,
) -> Option<Dialog> {
    let mut page = Tools::default();
    page.render(frame, v, a, notes);
    page.rendered
}
struct Offline;
impl Clipboard for Offline {
    fn available(&self) -> bool {
        false
    }
    fn get(&mut self) -> Option<String> {
        None
    }
    fn put(&mut self, _: &str) -> bool {
        false
    }
}
fn recorded(a: &Answers, c: &Call) -> Option<Answer> {
    let arg = if c.argument.is_empty() {
        None
    } else {
        Some(c.argument.parse().ok()?)
    };
    let raw = a.ask(&c.command, arg.as_ref());
    Some(Ok(Reply::read(json::from_str(&raw.to_string()).ok()?)?))
}
fn pane(j: &Json, w: &Words<'_>, answers: &Answers) -> Option<Box<dyn Pane>> {
    let locale = w.locale;
    let kind = j["kind"].as_str()?;
    Some(match kind {
        "logs" => Box::new(log::Log::new(
            locale,
            j["query"].as_str().unwrap_or_default(),
        )),
        "detection-check" => Box::new(report::Report::check(locale)),
        "own-report" => Box::new(crate::own_report::open(locale)),
        "versions" => Box::new(crate::versions::recorded(locale, j)?),
        "message" | "once_words" => {
            let row = json::from_str(&j["row"].to_string())
                .ok()?
                .into_object()
                .ok()?;
            let mut edit = Draft::new(w, kind, &row)?;
            if kind == "once_words" {
                let read = recorded(answers, &edit.read())?;
                edit.current = result(&read)
                    .and_then(|m| text(m, "text"))
                    .map(str::to_owned)
            }
            if let Some(s) = j["text"].as_str() {
                edit.current = Some(s.to_owned())
            }
            Box::new(edit)
        }
        _ => return None,
    })
}
pub(super) fn show(j: &Json, view: &View<'_>, answers: &Answers) -> Option<Dialog> {
    let data = view.data;
    let locale = view.locale;
    let mut tool = pane(j, &Words { locale, data }, answers)?;
    let drawing = Drawing::for_job().ok()?;
    let reading = if view.room.flow == Flow::RightToLeft {
        Reading::RightToLeft
    } else {
        Reading::LeftToRight
    };
    let setter = Typesetter::new(&drawing, locale, reading);
    setter.set_scale(view.room.scale);
    let m = crate::page::measure(&setter, view.room);
    let skin = Skin::new(&drawing, view.theme.clone());
    let mut dialog = tool.build(&setter, m, view.room, &skin).ok()?;
    let input = Input::default();
    input.clock.set_motion(car_ui::clock::Motion::Nothing);
    input.clock.tick(view.clock.now());
    let mut out = vec![];
    let mut reading = Default::default();
    let mut reply = None;
    let mut saving = false;
    for _ in 0..3 {
        let mut t = Turn {
            dialog: &mut dialog,
            data,
            out: &mut out,
            event: None,
            click: None,
            now: view.clock.now(),
            clip: &mut Offline,
            input: &input,
            reply: reply.take(),
            reading: &mut reading,
            saving: &mut saving,
            close: false,
            cursor: None,
        };
        tool.turn(&mut t);
        if j["waiting"] == true {
            break;
        }
        let Some(Effect::Call(key, call, Work::Read)) = out.pop() else {
            break;
        };
        reading.remove(key);
        reply = Some((key, recorded(answers, &call)?));
    }
    dialog.tree.settle(&input.clock);
    Some(dialog)
}

#[cfg(test)]
mod tests {
    use super::*;
    use car_ui::{
        clock::{Clock, Motion},
        layout::Style,
        render_job::Misses,
        theme::{Appearance, Design, Theme},
        tree::Tree,
    };
    #[test]
    fn recorded_dialogs_use_only_the_job_and_leave_the_owner_alone() {
        let data = Data::default();
        let drawing = Drawing::new().unwrap();
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let room = Room {
            width: 1000,
            height: 618,
            scale: 1.,
            flow: Flow::default(),
        };
        let theme = Theme::new(Appearance::Light, Design::Soft, None);
        let mut tree = Tree::new(Style::default(), None);
        let root = tree.root();
        let mut view = View {
            tree: &mut tree,
            host: root,
            nodes: &mut crate::page::Nodes::default(),
            data: &data,
            locale: "en",
            theme: &theme,
            clock: &Clock::new(Motion::Nothing),
            room,
            measure: crate::page::measure(&setter, room),
            plug: &crate::plug::NoPlug,
        };
        let misses = Misses::default();
        let recorded: Json =
            r#"[{"command":"logs","reply":{"ok":true,"result":{"lines":[],"matched":0}}},
          {"command":"detection-check","reply":{"ok":true,"result":{"lines":["ok"]}}},
          {"command":"own-report","reply":{"ok":true,"result":{}}},
          {"command":"once-words","reply":{"ok":true,"result":{"text":"example"}}},
          {"command":"preview-continuation","reply":{"ok":true,"result":{"text":"example"}}}]"#
                .parse()
                .unwrap();
        let answers = Answers::read(&recorded, &misses);
        let row =
            json::to_string(&crate::tools::tests::row().into(), &json::Options::wire()).unwrap();
        for kind in [
            "logs",
            "message",
            "once_words",
            "detection-check",
            "own-report",
            "versions",
        ] {
            let mut frame = Json::default();
            let dialog = &mut frame["dialog"];
            dialog["kind"] = kind.into();
            dialog["row"] = row.parse().unwrap();
            dialog["listing"]="version: 0.6.24 standard offered newer,release,kept\nversions: listed 0.6.23 standard - v0.6.2 v0.6.11-alpha".into();
            dialog["selected"] = 0.into();
            dialog["code"] = 0.into();
            let mut notes = vec![];
            for phase in [None, Some("confirm")] {
                if let Some(s) = phase {
                    if kind != "versions" {
                        break;
                    }
                    frame["dialog"]["phase"] = s.into();
                }
                let d = render_dialog(Frame(&frame), &mut view, &answers, &mut notes).unwrap();
                assert!(!d.name().is_empty() && d.tree.holds(d.close));
            }
            assert!(notes.is_empty(), "{notes:?}");
        }
        assert!(misses.all().is_empty(), "{:?}", misses.all());
        assert!(view.tree.holds(root) && view.nodes.named.is_empty());
    }
}
