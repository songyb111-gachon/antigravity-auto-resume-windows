//! Win32 multiline log metrics. Keep the real text and its UTF-16 offsets
//! intact for copy, selection and accessibility across visual line breaks.
use super::{Block, Drawn, Editor, Layout, Rect, Setting, Typesetter, units};
use crate::{
    controls::exact,
    paint::{Body, RING_WIDTH},
    scroll::{Extents, TRACK_WIDTH},
    theme::{Corner, Recipe, Token},
    tree::Paint,
};
use car_platform::ui::to_pixels;

fn split(t: &Typesetter, s: &str, setting: Setting) -> Drawn<usize> {
    let part = &s[..s.floor_char_boundary(4096)];
    let trial = t.paragraph(part, &setting)?;
    let lines = trial.lines();
    let Some(next) = lines.get(1) else {
        return Ok(part.len());
    };
    let at = super::super::model::byte(part, next.range.start);
    // DirectWrite can choose a point before the last hyphen that fits.
    if let Some(hyphen) = part[at..].find('-') {
        let end = at + hyphen + 1;
        if t.paragraph(&part[..end], &Setting::line(setting.style))?
            .extent()
            .width
            <= setting.room
        {
            return Ok(end);
        }
    }
    let head = &part[..at];
    let boundary = head.rfind([' ', '\t', '-']).map_or(0, |n| n + 1);
    // A short drive prefix can fit on the preceding line. Where a
    // path needs a line of its own, keep the drive with the path.
    if boundary != 0
        && (!head.ends_with(':') || t.paragraph(&part[boundary..], &setting)?.extent().lines > 1)
    {
        return Ok(boundary);
    }
    Ok(at.max(part.chars().next().map_or(0, char::len_utf8)))
}
#[test]
fn wrapping_prefers_blanks_and_hyphens_and_keeps_a_long_drive_path_together() {
    use crate::theme::{Role, TextSize};
    use car_platform::ui::{Drawing, text::Reading};
    let drawing = Drawing::new().unwrap();
    for locale in ["ko", "en"] {
        let t = Typesetter::new(&drawing, locale, Reading::LeftToRight);
        let style = Role::Body.style(TextSize::default());
        for (s, prefix, expected) in [
            (
                r"into C:\Users\ExampleUser\AppData\Local\Temp",
                "into C:",
                "into ",
            ),
            (
                "line example-file-with-a-long-name",
                "line example-",
                "line example-",
            ),
            ("a verylongwordwithoutabreak", "a verylong", "a "),
        ] {
            let room = t
                .paragraph(prefix, &Setting::line(style))
                .unwrap()
                .extent()
                .width
                + 0.5;
            let at = split(&t, s, Setting::words(style, room)).unwrap();
            assert_eq!(&s[..at], expected, "{locale}");
        }
    }
}

impl Layout {
    fn install_rows(&mut self, t: &Typesetter, s: &str, setting: Setting) -> Drawn<()> {
        let key = (t.face(), t.reading(), t.scale(), setting);
        if self.key == Some(key) && self.bytes == s.len() && !self.blocks.is_empty() {
            return Ok(());
        }
        let (mut top, mut start, mut from) = (0., 0, 0);
        if self.key == Some(key)
            && self.bytes < s.len()
            && self.bytes > 0
            && s.as_bytes().get(self.bytes - 1) == Some(&b'\n')
            && let Some(last) = self.blocks.pop()
        {
            top = last.top;
            start = last.start;
            from = self.bytes;
        } else {
            self.blocks.clear()
        }
        self.key = None;
        for mut line in s[from..].split('\n') {
            let mut continued = false;
            loop {
                let bytes = split(t, line, setting)?;
                let part = &line[..bytes];
                let text = t.paragraph(
                    part,
                    &Setting {
                        room: setting.room,
                        ..Setting::line(setting.style)
                    },
                )?;
                let len = units(part);
                let h = text.extent().height;
                self.blocks.push(Block {
                    start,
                    top,
                    len,
                    text,
                    continued,
                    probe: None,
                    content: Default::default(),
                });
                top += h;
                start += len;
                if bytes == line.len() {
                    break;
                }
                line = &line[bytes..];
                continued = true;
            }
            start += 1;
        }
        self.key = Some(key);
        self.bytes = s.len();
        self.height = top;
        Ok(())
    }
}

impl Editor {
    pub fn installer_lines(&self) -> [i32; 3] {
        let l = self.layout.borrow();
        let line = l
            .blocks
            .first()
            .map_or(1., |b| b.text.extent().height)
            .max(1.);
        [
            (l.dy / line).floor() as i32,
            // The empty paragraph after a log's final newline holds the caret.
            // It is not a line of output (installer_well follows the last full line).
            l.blocks.len() as i32 - i32::from(self.value.ends_with('\n')),
            (l.room.h / line).floor().max(1.) as i32,
        ]
    }
    pub fn installer_well(&self, w: &Paint<'_, '_>, r: Rect) -> Drawn<()> {
        let p = w.painter;
        let skin = w.skin;
        let fill = skin.colour(Token::Inset);
        skin.body(
            p,
            r,
            Body {
                corner: Corner::Control,
                fill,
                edge: skin.colour(Token::Line),
                depth: Some(Recipe::Inset),
            },
        );
        skin.edge(
            p,
            r,
            Corner::Control,
            skin.colour(Token::Focus)
                .at(self.ring.value(w.clock).into()),
            RING_WIDTH,
        );
        let s = p.scale();
        let px = |x| exact(x, s);
        let style = self.field.role.style(w.text);
        let line = w
            .setter
            .paragraph("Ag", &Setting::line(style))?
            .extent()
            .height;
        let margin = crate::measure::padding(line, s).0;
        let pad = px(12.);
        let track = px(TRACK_WIDTH);
        let place = |x, width| {
            w.flow
                .place(Rect::new(x, pad, width, r.h - 2. * pad), r.w)
                .moved(r.x, r.y)
        };
        let room = place(
            px(14.) + margin,
            (r.w - px(14.) - px(6.) - track - 2. * margin).max(1.),
        );
        self.layout.borrow_mut().install_rows(
            w.setter,
            &self.display(),
            Setting::words(style, room.w),
        )?;
        let follows = self.follow.get();
        self.arrange(w.setter, style, room)?;
        if follows && self.value.ends_with('\n') {
            let mut l = self.layout.borrow_mut();
            let dy = (l.dy / line).floor() * line;
            l.scroll(dy);
        }
        self.inside(w, room, skin.colour(Token::Ink))?;
        let l = self.layout.borrow();
        self.track.set(None);
        if l.height > room.h {
            let at = place(r.w - px(6.) - track, track);
            self.track.set(Some(at));
            let mut bar = self.bar.borrow_mut();
            bar.set_extents(
                Extents {
                    viewport: to_pixels(room.h, s),
                    extent: to_pixels(l.height, s),
                },
                s,
            );
            bar.jump(to_pixels(l.dy, s));
            bar.paint(p, skin, w.clock, p.pixels(at), fill);
        }
        Ok(())
    }
}
