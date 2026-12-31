use super::*;
use crate::theme::Theme;
use car_platform::ui::Colour;
pub(super) struct Face {
    theme: Theme,
    glide: Glide<[Colour; 4]>,
}
impl Combo {
    fn wanted(&self, t: &Theme) -> [Colour; 4] {
        let c = |k| t.colour(k);
        let mut edge = c(Token::Line);
        if self.touch.is_ready() && !t.is_contrast() {
            edge = mix(
                edge,
                c(Token::Muted),
                if self.open {
                    0.6
                } else if self.touch.press().over() {
                    0.35
                } else {
                    0.
                },
            );
        }
        let mark = c(Token::Focus);
        [
            c(Token::Inset),
            edge,
            c(if self.touch.is_ready() {
                Token::Ink
            } else {
                Token::Muted
            }),
            if self.touch.ringed() {
                mark
            } else {
                mark.at(0.)
            },
        ]
    }
    pub(super) fn changed(&self, clock: &Clock) {
        if let Some(face) = self.face.borrow_mut().as_mut() {
            face.glide.go(clock, self.wanted(&face.theme), TRANSITION)
        }
    }
    fn colours(&self, t: &Theme, clock: &Clock) -> [Colour; 4] {
        let mut stored = self.face.borrow_mut();
        if stored.as_ref().is_none_or(|f| &f.theme != t) {
            *stored = Some(Face {
                theme: t.clone(),
                glide: Glide::at(self.wanted(t)),
            });
        }
        let mut colours = stored.as_ref().unwrap().glide.value(clock);
        if clock.hide_focus.get() {
            colours[3] = colours[3].at(0.)
        }
        colours
    }
    fn chevron(&self, t: &Theme) -> Colour {
        let muted = t.colour(Token::Muted);
        if self.touch.is_ready() {
            muted
        } else {
            mix(muted, t.colour(Token::Inset), 0.5)
        }
    }
}
#[test]
fn one_face_glides_from_the_colours_on_screen() {
    // SoftCombo.cs:107-116,811-849, SoftTheme.cs:1590-1620.
    use crate::theme::{Appearance, tests::SYSTEM};
    let clock = Clock::new(crate::clock::Motion::All);
    let mut c = Combo::new("Field", vec![], None);
    let t = Theme::new(Appearance::Light, Default::default(), None);
    let at = Where {
        clock: &clock,
        rect: Rect::new(0., 0., 100., 30.),
        flow: Flow::LeftToRight,
        scale: 1.,
    };
    let old = c.colours(&t, &clock);
    c.handle(at, Input::Focus(crate::controls::By::Keyboard));
    clock.tick(PRESS);
    let partial = c.colours(&t, &clock);
    assert!(partial[3].a > 0 && partial[3].a < 255);
    c.set_ability(&clock, Ability::Off);
    assert_eq!(partial, c.colours(&t, &clock));
    clock.tick(TRANSITION);
    assert_ne!(old[2], c.colours(&t, &clock)[2]);
    let hc = Theme::new(Appearance::Contrast(SYSTEM), Default::default(), None);
    assert_eq!(
        c.chevron(&hc),
        mix(hc.colour(Token::Muted), hc.colour(Token::Inset), 0.5)
    );
}

impl Combo {
    /// Paint the card in card-local DIPs, leaving space round it for Skin's shadow.
    pub fn paint_list(&self, w: &Paint<'_, '_>) {
        let Some(d) = self.drop else { return };
        let s = d.scale;
        let r = Rect::new(0., 0., d.card.w as f32 / s, d.card.h as f32 / s);
        w.skin.card(w.painter, r);
        let hc = w.skin.theme().is_contrast();
        let offset = self.offset(w.clock);
        let first = (offset / d.pitch) as usize;
        w.painter
            .clipped(Rect::new(0., d.column.y, r.w, d.column.h), |p| {
                for i in first..(first + d.rows + 1).min(self.items.len()) {
                    let item = d.item(i, offset);
                    let mut ink = Token::Ink;
                    let body = |fill, edge, depth| {
                        w.skin.body(
                            p,
                            item,
                            Body {
                                corner: Corner::Small,
                                fill: w.skin.colour(fill),
                                edge: w.skin.colour(edge),
                                depth,
                            },
                        )
                    };
                    if self.selected == Some(i) {
                        if hc {
                            body(Token::Accent, Token::Accent, None);
                            ink = Token::OnAccent
                        } else {
                            body(Token::Inset, Token::Line, Some(Recipe::Inset));
                            ink = Token::Accent
                        }
                    } else if self.hover == Some(i) && !self.keyboard {
                        if hc {
                            w.skin.edge(
                                p,
                                item,
                                Corner::Small,
                                w.skin.colour(Token::Accent),
                                s.floor() / s,
                            )
                        } else {
                            body(Token::Raised, Token::Line, Some(Recipe::Control))
                        }
                    }
                    let x = exact(pad(3), s);
                    line(
                        w,
                        &self.items[i],
                        Rect::new(item.x + x, item.y, (item.w - 2. * x).max(0.), item.h),
                        ink,
                    );
                }
            });
        if self.keyboard && !w.clock.hide_focus.get() {
            w.skin
                .ring(w.painter, d.item(self.highlight, offset), Corner::Small)
        }
        self.bar.borrow_mut().draw(
            w,
            w.painter.pixels(d.track),
            w.skin.colour(Token::Card),
            false,
        )
    }
}
fn line(w: &Paint<'_, '_>, text: &str, r: Rect, ink: Token) {
    Words::new(text, Role::Body, Align::Start, Margin::Kept).draw_line(
        w,
        r,
        Role::Body,
        w.skin.colour(ink),
    )
}
impl Combo {
    fn widest_line(&self, m: &Measuring<'_>) -> f32 {
        self.items
            .iter()
            .map(|t| {
                Words::new(t, Role::Body, Align::Start, Margin::Kept)
                    .line(m, Role::Body)
                    .width
            })
            .fold(0., f32::max)
    }

    /// DashboardData.WithChoiceRoom rounds the two insets and clearance together.
    pub fn choice_width(&self, m: &Measuring<'_>) -> f32 {
        self.widest_line(m) + exact(pad(3) + pad(1) + 4., m.scale)
    }
}

impl Widget for Combo {
    fn name(&self) -> &str {
        &self.name
    }
    fn said(&self) -> Said<'_> {
        let mut a = Said::new(access::Role::Combo, &self.name);
        a.focus = access::Focus::Can;
        if !self.touch.is_ready() {
            a.ready = access::Ready::No
        }
        a.opened = Some(if self.open {
            access::Opened::Open
        } else {
            access::Opened::Closed
        });
        a.value = access::Value::Text(self.value().into(), access::Edit::ReadOnly);
        a
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        exact(size("field_height"), m.scale)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        let least = exact(pad(3), m.scale) + exact(pad(1), m.scale);
        let ideal = self.widest_line(m) + least;
        Widths { least, ideal }
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        let s = w.painter.scale();
        let t = w.skin.theme();

        let turn = self.turn.value(w.clock);
        let [fill, edge, ink, mark] = self.colours(t, w.clock);
        w.skin.body(
            w.painter,
            r,
            Body {
                corner: Corner::Control,
                fill,
                edge,
                depth: Some(Recipe::Inset),
            },
        );
        if mark.a > 0 {
            w.skin
                .edge(w.painter, r, Corner::Control, mark, size("focus_width"))
        }
        let a = exact(pad(3), s);
        let text = w
            .flow
            .place(
                Rect::new(a, 0., (r.w - a - exact(pad(1), s)).max(0.), r.h),
                r.w,
            )
            .moved(r.x, r.y);
        Words::new(self.value(), Role::Body, Align::Start, Margin::Kept).draw_field_line(
            w,
            text,
            Role::Body,
            ink,
        );
        let half = size("chevron_width") / 2.;
        let h = size("chevron_height") / 2.;
        let end = s.floor() / s + size("chevron_right") + half;
        let cx = r.x
            + if w.flow == Flow::LeftToRight {
                r.w - end
            } else {
                end
            };
        let (sin, cos) = (std::f32::consts::PI * turn).sin_cos();
        let point = |x, y| Point::new(cx + x * cos - y * sin, r.y + r.h * 0.55 + x * sin + y * cos);
        let tri = Outline {
            start: point(-half, -h),
            pieces: vec![Piece::Line(point(half, -h)), Piece::Line(point(0., h))],
            closed: true,
        };
        if let Some(shape) = curve(w, &tri) {
            w.painter.fill_shape(&shape, self.chevron(t))
        }
    }
}
