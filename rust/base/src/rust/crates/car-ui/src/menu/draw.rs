use super::*;
fn words(label: &str, align: Align) -> Words {
    Words::new(label, Role::Body, align, Margin::Kept)
}
impl Menu {
    pub(super) fn dot(&self, r: Rect, s: f32) -> Rect {
        let w = (r.w * s).round() as i32;
        let h = (r.h * s).round() as i32;
        let d =
            ((6. * s).round_ties_even() as i32).max(if self.tray { w / 4 } else { w.min(h) / 2 });
        let margin = |n| {
            if self.tray {
                n / 2 - d / 2
            } else {
                (n - d) / 2
            }
        };
        Rect::new(
            r.x + margin(w) as f32 / s,
            r.y + margin(h) as f32 / s,
            d as f32 / s,
            d as f32 / s,
        )
    }
    pub fn tray_width(&self, widest: f32, max: f32, reach: f32, s: f32) -> f32 {
        let pad = 2. * exact(GAP, s);
        let check = exact(24., s);
        let after = exact(16., s);
        exact(160., s)
            .max(check + widest + after + pad)
            .min(max - 2. * reach)
            .max(check + 2. * after + pad)
    }
}
impl Widget for Menu {
    fn name(&self) -> &str {
        &self.name
    }
    fn said(&self) -> Said<'_> {
        Said::new(access::Role::Menu, &self.name)
    }
    fn widths(&self, m: &Measuring<'_>) -> Widths {
        let fixed = self.metrics.check
            + self.metrics.arrow
            + self.metrics.shortcut
            + 2. * exact(GAP, m.scale);
        let ideal = self
            .items
            .iter()
            .map(|i| words(&i.label, Align::Start).line(m, Role::Body).width + fixed)
            .fold(fixed, f32::max);
        Widths {
            least: if self.tray {
                exact(160., m.scale)
            } else {
                fixed
            },
            ideal: if self.tray {
                self.tray_width(ideal - fixed, f32::INFINITY, 0., m.scale)
            } else {
                ideal
            },
        }
    }
    fn height(&self, m: &Measuring<'_>, _: f32) -> f32 {
        let pad = exact(GAP, m.scale);
        2. * pad
            + self
                .items
                .iter()
                .map(|i| {
                    if i.is_rule() {
                        self.rule_height(m.scale)
                    } else {
                        exact(self.metrics.line, m.scale) + 2. * (pad + exact(1., m.scale))
                    }
                })
                .sum::<f32>()
    }
    fn overhang(&self) -> f32 {
        crate::controls::LIFT
    }
    fn paint(&self, w: &Paint<'_, '_>, r: Rect) {
        let p = w.painter;
        let s = p.scale();
        let c = |t| w.skin.colour(t);
        let hc = w.skin.theme().is_contrast();
        if self.uses_native(hc) {
            return;
        }
        if self.tray {
            w.skin.body(
                p,
                r,
                Body {
                    corner: Corner::Card,
                    fill: c(Token::Card),
                    edge: c(Token::Line),
                    depth: None,
                },
            );
        } else {
            w.skin.card(p, r);
        }
        for (i, (item, row)) in self.items.iter().zip(self.rows(r, s)).enumerate() {
            if item.is_rule() {
                let inset = exact(PAD, s);
                p.fill(
                    Rect::new(
                        row.x + inset,
                        row.y
                            + if self.tray {
                                (exact(PAD, s) * s / 2.).floor() / s
                            } else {
                                (row.h * s / 2.).floor() / s
                            },
                        (row.w - 2. * inset).max(0.),
                        if self.tray {
                            exact(1., s)
                        } else {
                            s.floor() / s
                        },
                    ),
                    c(Token::Line),
                );
                continue;
            }
            let hot = self.current == Some(i) && item.usable();
            if hot {
                w.skin.body(
                    p,
                    row,
                    Body {
                        corner: Corner::Small,
                        fill: c(if hc { Token::Accent } else { Token::Raised }),
                        edge: c(Token::Line),
                        depth: Some(Recipe::Control),
                    },
                );
            }
            let ink = if !item.enabled {
                c(if hc { Token::Muted } else { Token::Secondary })
            } else if hc && hot {
                c(Token::OnAccent)
            } else {
                c(Token::Ink)
            };
            let at = |x, width: f32| {
                w.flow
                    .place(Rect::new(x, 0., width.max(0.), row.h), row.w)
                    .moved(row.x, row.y)
            };
            let Metrics {
                check,
                arrow,
                shortcut,
                ..
            } = self.metrics;
            let check = exact(check, s);
            let arrow = exact(arrow, s);
            if item.marked {
                let image = item
                    .image
                    .map(|img| img.moved(row.x, row.y))
                    .unwrap_or_else(|| at(0., check));
                let dot = self.dot(image, s);
                p.fill_circle(
                    dot.centre(),
                    dot.w / 2.,
                    if item.enabled && !(hc && hot) {
                        c(Token::Accent)
                    } else {
                        ink
                    },
                );
            }
            let end = row.w - arrow - shortcut;
            let label = words(&item.label, Align::Start);
            let room = at(check, end - check);
            label.draw_line(w, room, Role::Body, ink);
            if self.cues
                && let Some(c) = item.mnemonic
            {
                use car_platform::ui::text::{Fit, Setting};
                let line = Setting::line(Role::Body.style(w.text));
                if let Ok(one) = w.setter.paragraph(&item.label, &line) {
                    let (a, b) = label.margins(one.extent().height, s);
                    let setting = Setting {
                        fit: Fit::Ellipsis,
                        ..label.setting(w.text, room.w - a - b)
                    };
                    if let Ok(text) = w.setter.paragraph(&item.label, &setting)
                        && !text.is_cut()
                        && let Ok(boxes) = text.boxes(item.start..item.start + c.len_utf16())
                    {
                        let top = room.y + (room.h - text.extent().height) / 2.;
                        let thin = crate::theme::hairline(s);
                        for part in boxes {
                            p.fill(
                                Rect::new(
                                    room.x + a + part.x,
                                    top + part.end_y() - thin,
                                    part.w,
                                    thin,
                                ),
                                ink,
                            );
                        }
                    }
                }
            }
            if !item.shortcut.is_empty() {
                words(&item.shortcut, Align::End).draw_line(w, at(end, shortcut), Role::Body, ink)
            }
            if !item.children.is_empty() {
                let mid = item
                    .arrow
                    .map(|r| r.moved(row.x, row.y))
                    .unwrap_or_else(|| {
                        at(
                            row.w - arrow,
                            if self.tray {
                                arrow - exact(GAP, s)
                            } else {
                                arrow
                            },
                        )
                    })
                    .centre();
                let dx = if w.flow == Flow::LeftToRight {
                    1.75
                } else {
                    -1.75
                };
                let path = car_platform::ui::Outline {
                    start: Point::new(mid.x - dx, mid.y - 3.5),
                    pieces: vec![
                        car_platform::ui::Piece::Line(Point::new(mid.x + dx, mid.y)),
                        car_platform::ui::Piece::Line(Point::new(mid.x - dx, mid.y + 3.5)),
                    ],
                    closed: false,
                };
                if let Some(shape) = crate::controls::curve(w, &path) {
                    p.stroke_shape(
                        &shape,
                        ink,
                        Stroke {
                            width: 1.5,
                            round: true,
                        },
                    );
                }
            }
        }
    }
}
