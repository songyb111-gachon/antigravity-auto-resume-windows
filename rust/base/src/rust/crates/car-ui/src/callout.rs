//! SoftCallout. A note that comes into view fades in with the tree (`tree::arrive`).
use crate::{
    controls::{
        exact,
        words::{Margin, Words},
    },
    layout::{Measuring, Widths},
    paint::{Body, Skin},
    theme::{Corner, Role, Token},
    tree::{Paint, Widget},
};
use car_brand::checkbox::LAYOUT;
use car_platform::ui::{Colour, Rect, text::Align};

pub struct Callout {
    words: Words,
    pub current_width: f32,
    pub mirrored: bool,
}
fn dimensions(scale: f32) -> [f32; 5] {
    let pad = LAYOUT.at("callout_pad").list();
    let x = pad[1].f() as f32;
    let badge = LAYOUT.at("callout_badge").f() as f32;
    let gap = LAYOUT.at("callout_gap").f() as f32;
    [x, pad[0].f() as f32, badge, x + badge + gap, x].map(|n| exact(n, scale))
}

// SoftTheme.cs:1242-1268,1378-1430. Test the candidate without its
// trailing space. Carry any directional embeddings across the break.
fn wrapped(text: &str, mut fits: impl FnMut(&str) -> bool) -> String {
    let space = |c| matches!(c, ' ' | '\t' | '\u{3000}');
    let any =
        |c| matches!(c,'\u{2e80}'..='\u{9fff}'|'\u{f900}'..='\u{faff}'|'\u{ff00}'..='\u{ffef}');
    let mut result = Vec::new();
    for paragraph in text.replace("\r\n", "\n").split('\n') {
        let mut rest = paragraph;
        let mut open = String::new();
        loop {
            let mut end = rest.len();
            let mut last = 0;
            let mut prev = None;
            for (i, c) in rest.char_indices().chain([(rest.len(), ' ')]) {
                let cut = prev.is_some_and(|p| !space(p) && (space(c) || any(c) || any(p)));
                prev = Some(c);
                if !cut {
                    continue;
                }
                if fits(&rest[..i]) {
                    last = i
                } else {
                    end = if last > 0 { last } else { i };
                    break;
                }
            }
            let line = &rest[..end];
            let carried = open.clone();
            for c in line.chars() {
                match c {
                    '\u{202a}' | '\u{202b}' | '\u{202d}' | '\u{202e}' => open.push(c),
                    '\u{202c}' => {
                        open.pop();
                    }
                    _ => {}
                }
            }
            result.push(carried + line + &"\u{202c}".repeat(open.chars().count()));
            rest = rest[end..].trim_start_matches(space);
            if rest.is_empty() {
                break;
            }
        }
    }
    result.join("\n")
}
impl Callout {
    pub fn preferred(&self, proposed: f32, s: f32) -> f32 {
        let [_, _, _, before, after] = dimensions(s);
        if proposed * s > 1. && proposed * s < 20000. {
            proposed
        } else if self.current_width > before + after {
            self.current_width
        } else {
            exact(460., s)
        }
    }
    fn lines(&self, m: &Measuring<'_>, room: f32) -> Option<Words> {
        let text = self.words.text();
        if !self.mirrored&&!text.chars().any(|c|matches!(c,'\u{ac00}'..='\u{d7af}'|'\u{1100}'..='\u{11ff}'|'\u{3130}'..='\u{318f}'|'\u{a960}'..='\u{a97f}'|'\u{d7b0}'..='\u{d7ff}'|'\u{0590}'..='\u{08ff}'|'\u{fb1d}'..='\u{fdff}'|'\u{fe70}'..='\u{fefe}')){return None}
        let words = |t: String| Words::new(t, Role::Body, Align::Start, Margin::Kept);
        Some(words(wrapped(text, |line| {
            words(line.into()).line(m, Role::Body).width <= room
        })))
    }

    pub fn new(text: impl Into<String>) -> Self {
        Self {
            words: Words::new(text, Role::Body, Align::Start, Margin::Kept),
            current_width: 0.,
            mirrored: false,
        }
    }
}
impl Widget for Callout {
    fn arrives(&self) -> bool {
        true
    }
    fn name(&self) -> &str {
        self.words.text()
    }
    fn ink(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(Token::Ink))
    }
    fn ground(&self, skin: &Skin) -> Option<Colour> {
        Some(skin.colour(if skin.theme().is_contrast() {
            Token::Card
        } else {
            Token::AccentSoft
        }))
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        let [_, _, _, before, after] = dimensions(m.scale);
        let w = self.words.widths(m);
        Widths {
            least: w.least + before + after,
            ideal: self.preferred(0., m.scale),
        }
    }
    fn height(&self, m: &Measuring<'_>, width: f32) -> f32 {
        let [_, top, badge, before, after] = dimensions(m.scale);
        let room = (self.preferred(width, m.scale) - before - after).max(1. / m.scale);
        self.lines(m, room)
            .as_ref()
            .unwrap_or(&self.words)
            .extent(m, room)
            .height
            .max(badge)
            + 2. * top
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        let s = w.painter.scale();
        let [x, y, badge, before, after] = dimensions(s);
        let height = match w.setter.font_height(Role::Body.style(w.text)) {
            Ok(h) => h,
            Err(e) => return w.painter.fail(e),
        };
        let at = |rect| w.flow.place(rect, r.w).moved(r.x, r.y);
        let circle = at(Rect::new(x, y + (height - badge) / 2., badge, badge));
        let text = at(Rect::new(
            before,
            y,
            (r.w - before - after).max(1. / s),
            (r.h - 2. * y).max(0.),
        ));
        let c = |t| w.skin.colour(t);
        let p = w.painter;
        w.skin.body(
            p,
            r,
            Body {
                corner: Corner::Control,
                fill: self.ground(w.skin).unwrap(),
                edge: if w.skin.theme().is_contrast() {
                    c(Token::Line)
                } else {
                    Colour::default()
                },
                depth: None,
            },
        );
        p.fill_circle(circle.centre(), badge / 2., c(Token::Accent));
        Words::new("i", Role::Heading, Align::Centre, Margin::None).draw_line(
            w,
            circle,
            Role::Heading,
            c(Token::OnAccent),
        );
        let m = Measuring {
            measure: w.setter,
            scale: s,
            text: w.text,
        };
        self.lines(&m, text.w)
            .as_ref()
            .unwrap_or(&self.words)
            .draw_down(w, text, c(Token::Ink));
    }
}
/// SoftThumb. An already decoded image, at its own pixel size in a well.
pub struct Thumb {
    pub name: String,
    pub image: Option<std::rc::Rc<car_platform::ui::painter::Stamp>>,
}
impl Widget for Thumb {
    fn name(&self) -> &str {
        &self.name
    }
    fn said(&self) -> crate::access::Said<'_> {
        crate::access::Said::new(crate::access::Role::Image, &self.name)
    }
    fn paint(&self, w: &Paint<'_, '_>, rect: Rect) {
        let p = w.painter;
        w.skin.well(p, rect, Corner::Control, false);
        let Some(image) = &self.image else { return };
        let edge = crate::theme::hairline(p.scale());
        let theme = w.skin.theme();
        let radius = theme.radius(Corner::Control, rect.w.min(rect.h));
        let path = crate::paint::shape::outline(
            rect.grown(-edge),
            (radius - edge).max(0.),
            theme.smoothing(),
        );
        if let Some(clip) = crate::controls::curve(w, &path) {
            let outer = p.pixels(rect);
            let (width, height) = image.size();
            let (width, height) = (width as i32, height as i32);
            let bounds = car_platform::ui::Pixels::new(
                outer.x + (outer.w - width) / 2,
                outer.y + (outer.h - height) / 2,
                width,
                height,
            );
            p.within(&clip, |p| p.stamp(image, bounds))
        }
    }
}

#[test]
fn keep_words_and_reopen_direction() {
    // SoftCallout.cs:64-76,124-139, SoftTheme.cs:1384-1430.
    assert_eq!(
        wrapped("한국어 끝", |s| s.chars().count() <= 2),
        "한국어\n끝"
    );
    assert_eq!(
        wrapped("\u{202a}12 34\u{202c}", |s| s.chars().count() <= 3),
        "\u{202a}12\u{202c}\n\u{202a}34\u{202c}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_thumbnail_is_not_rescaled_or_stretched() {
        use crate::{
            clock::{Clock, Motion},
            layout::Flow,
            theme::{Appearance, Design, Theme},
        };
        use car_platform::ui::{
            Drawing,
            painter::{Bitmap, Ground, Stamp},
            text::{Reading, Typesetter},
        };
        // AdvancedEditor.cs:918-924. 7 by 5 in 32 by 24 begins at (12,9).
        let drawing = Drawing::new().unwrap();
        let skin = Skin::new(&drawing, Theme::new(Appearance::Light, Design::Plain, None));
        let setter = Typesetter::new(&drawing, "en", Reading::LeftToRight);
        let clock = Clock::new(Motion::Nothing);
        let image = Stamp::new(7, 5, [1, 2, 3, 255].repeat(35), (0, 0), (0, 0)).unwrap();
        let thumb = Thumb {
            name: "Preview".into(),
            image: Some(std::rc::Rc::new(image)),
        };
        let mut bitmap = Bitmap::new(&drawing, 32, 24, 1., Ground::Opaque).unwrap();
        bitmap
            .draw(|painter| {
                thumb.paint(
                    &Paint {
                        painter,
                        skin: &skin,
                        setter: &setter,
                        clock: &clock,
                        flow: Flow::LeftToRight,
                        text: Default::default(),
                        ground: skin.colour(Token::Card),
                    },
                    Rect::new(0., 0., 32., 24.),
                )
            })
            .unwrap();
        let pixels = bitmap.pixels().unwrap();
        for (i, &p) in pixels.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(
                p == [1, 2, 3, 255],
                (12..19).contains(&(i % 32)) && (9..14).contains(&(i / 32))
            );
        }
    }
    #[test]
    fn badge_gap_and_width() {
        // SoftCallout.cs:40-41,126-129.
        for s in [1., 1.25, 1.5, 2., 2.5] {
            assert_eq!(
                dimensions(s),
                [12., 10., 18., 12. + 18. + 10., 12.].map(|d| exact(d, s))
            );
        }
        let c = Callout::new("Message");
        // SoftCallout.cs:72-76, SettingsPage.cs:1201-1212.
        assert_eq!(c.preferred(0., 1.), 460.);
        assert_eq!(c.preferred(240., 1.), 240.);
    }
}
