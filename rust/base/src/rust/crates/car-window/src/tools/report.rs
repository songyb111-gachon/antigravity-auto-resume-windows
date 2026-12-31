//! Read-only tools. The well and clipboard can have different contents.
use super::{form::*, *};
use car_machine::json::Str;
use car_ui::{
    controls::button::Weight,
    edit::{Editor, Field, Kind, TextField},
    layout::Style,
    theme::Token,
    tree::Change,
};

pub(crate) struct Content {
    pub shown: String,
    pub copy: Option<String>,
}
pub(crate) struct Spec {
    pub command: Key,
    pub prefix: Key,
    pub height: f32,
    pub again: bool,
    pub content: fn(&Words<'_>, &Answer) -> Content,
}
struct Parts {
    frame: Frame,
    well: Id,
    copy: Id,
    again: Option<Id>,
}
pub(crate) struct Report {
    spec: Spec,
    locale: String,
    parts: Option<Parts>,
    copy: Option<String>,
    ready: bool,
}
fn detection(w: &Words<'_>, a: &Answer) -> Content {
    let shown = if let Some(Value::Array(lines)) = result(a).and_then(|m| m.get("lines")) {
        let mut s = String::new();
        for line in lines {
            if !s.is_empty() {
                s.push_str("\r\n")
            }
            if let Value::Str(v) = line {
                s.push_str(Str::as_str(v).unwrap_or_default())
            }
        }
        s
    } else {
        w.s("check.unavailable")
    };
    Content {
        copy: matches!(a, Ok(Reply::Ok(_))).then(|| shown.clone()),
        shown,
    }
}
impl Report {
    pub(crate) fn new(locale: &str, spec: Spec) -> Self {
        Self {
            locale: locale.into(),
            spec,
            parts: None,
            copy: None,
            ready: false,
        }
    }
    pub(super) fn check(locale: &str) -> Self {
        Self::new(
            locale,
            Spec {
                command: "detection-check",
                prefix: "check",
                height: 549.,
                again: false,
                content: detection,
            },
        )
    }
}
impl Pane for Report {
    fn build(
        &mut self,
        setter: &Typesetter,
        m: Measuring<'_>,
        room: Room,
        skin: &Skin,
    ) -> Drawn<Dialog> {
        let s =
            |name: &str| crate::hero::word(&self.locale, &format!("{}.{name}", self.spec.prefix));
        let title = s("title");
        let (mut d, frame) = Frame::new(
            setter,
            m,
            room,
            skin,
            (&title, Some("Maximize")),
            &self.locale,
            (784., self.spec.height),
        )?;
        let mut edit = Editor::new(Field::new(Kind::Log, title));
        edit.load(&s("running"));
        let well = add(&mut d.tree, d.body, Style::default().grow(1), edit);
        d.tree.add(d.body, Style::default().least(0., 8.), None);
        label(&mut d.tree, d.body, &s("note"), Token::Secondary);
        let again = self
            .spec
            .again
            .then(|| button(&mut d.tree, frame.footer, &s("again"), Weight::Plain));
        let copy = button(&mut d.tree, frame.footer, &s("copy"), Weight::Primary);
        let clock = car_ui::clock::Clock::new(car_ui::clock::Motion::Nothing);
        for id in [Some(copy), again].into_iter().flatten() {
            enable(&mut d.tree, id, &clock, false)
        }
        frame.ready(&mut d, well);
        self.parts = Some(Parts {
            frame,
            well,
            copy,
            again,
        });
        Ok(d)
    }
    fn turn(&mut self, t: &mut Turn<'_>) {
        let p = self.parts.as_ref().unwrap();
        let c = &t.input.clock;
        let w = Words {
            locale: &self.locale,
            data: t.data,
        };
        let word = |name: &str| w.s(&format!("{}.{name}", self.spec.prefix));
        let mut show = None;
        let tree = &mut t.dialog.tree;
        if let Some((_, answer)) = t.reply.take() {
            let content = (self.spec.content)(&w, &answer);
            self.ready = true;
            show = Some(content.shown);
            self.copy = content.copy;
            tree.change::<Face>(p.copy, |b| b.0.set_text(&word("copy")));
        } else if let Some(id) = t.click
            && self.ready
        {
            if Some(id) == p.again {
                show = Some(word("running"));
                self.copy = None;
                self.ready = false;
            } else if id == p.copy && self.copy.as_deref().is_some_and(|s| t.clip.put(s)) {
                tree.change::<Face>(p.copy, |b| b.0.set_text(&w.s("check.copied")));
            }
        }
        if let Some(s) = show {
            tree.change::<Editor>(p.well, |e| {
                e.load(&s);
                Some(Change::Look)
            });
            enable(tree, p.copy, c, self.copy.is_some());
            if let Some(id) = p.again {
                enable(tree, id, c, self.ready)
            }
        }
        if !self.ready && !t.reading.contains_key(self.spec.command) {
            t.submit(self.spec.command, Call::read(self.spec.command), Work::Read);
        }
        p.frame.layout(t.dialog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::tests::{Harness, build, checks, golden, matrix};
    #[test]
    fn detection_reads_once_and_copies_only_lines() {
        let mut p = Report::check("en");
        let mut h = Harness::default();
        let mut d = build(&mut p);
        let ids = p.parts.as_ref().unwrap();
        let (copy, well) = (ids.copy, ids.well);
        assert_eq!(d.stops(), [well]);
        h.step(&mut p, &mut d, 0, None, None);
        assert_eq!(h.one("detection-check"), Call::read("detection-check"));
        h.step(&mut p, &mut d, 1, Some(copy), None);
        assert!(h.clip.is_empty() && h.out.is_empty());
        h.step(
            &mut p,
            &mut d,
            3,
            None,
            Some(("detection-check", golden("detection-check", 0).1)),
        );
        assert_eq!(d.stops(), [well, copy]);
        let e = d.tree.get::<Editor>(well).unwrap();
        assert!(!e.field().writable());
        let shown = e.value().replace('\n', "\r\n");
        assert!(shown.contains("\r\n\r\nRecent conversations"));
        assert!(!shown.contains("watcher_running"));
        h.step(&mut p, &mut d, 5001, Some(copy), None);
        assert_eq!(h.clip, shown);
        assert!(h.out.is_empty());
        let w = Words {
            locale: "en",
            data: &h.data,
        };
        let failure = detection(&w, &Err(crate::bridge::Error::Lost));
        assert_eq!(failure.shown, w.s("check.unavailable"));
        assert!(failure.copy.is_none());
    }
    #[test]
    fn own_report_write_again_and_copy() {
        let mut p = crate::own_report::open("en");
        let mut d = build(&mut p);
        let parts = p.parts.as_ref().unwrap();
        let (copy, again) = (parts.copy, parts.again.unwrap());
        let mut h = Harness::default();
        h.step(&mut p, &mut d, 0, None, None);
        assert_eq!(h.one("own-report"), Call::read("own-report"));
        h.step(
            &mut p,
            &mut d,
            1,
            None,
            Some(("own-report", golden("own-report", 0).1)),
        );
        assert!(d.stops().contains(&again) && !d.stops().contains(&copy));
        h.step(&mut p, &mut d, 2, Some(again), None);
        assert!(!d.stops().contains(&again));
        assert_eq!(h.one("own-report"), Call::read("own-report"));
        h.step(&mut p, &mut d, 3, Some(again), None);
        let mut m = result(&golden("own-report", 1).1).unwrap().clone();
        let raw = "example\nreport\r\n";
        m.insert("text".into(), raw.into());
        let a = Ok(Reply::Ok(Map::from([("result".into(), m.into())])));
        h.step(&mut p, &mut d, 4, None, Some(("own-report", a)));
        h.step(&mut p, &mut d, 5, Some(copy), None);
        assert_eq!(h.clip, raw);
        assert!(h.out.is_empty());
    }
    #[test]
    fn detection_audit() {
        matrix(|locale, setter, r, skin| {
            let mut p = Report::check(locale);
            let d = p
                .build(setter, crate::page::measure(setter, r), r, skin)
                .unwrap();
            assert!(d.caption().maximise.is_some_and(|b| b.on));
            checks(&d, setter, skin)
        })
    }
}
