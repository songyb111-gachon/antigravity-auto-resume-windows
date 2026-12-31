//! GDI measures the plan in device pixels. DirectWrite draws the same faces.
//! Recorded plan comparisons supply their own Measure and never need a desktop.
#[cfg(test)]
use crate::stage::desktop;
use crate::{menu, plan::*, wire::text};
use car_machine::json::Value;
#[cfg(not(test))]
use car_platform::ui::{desktop, screen::Screens};
use car_platform::{
    registry::{KEY_READ, Open, Root, TYPE_DWORD, Value as Stored, WinRegistry},
    ui::{
        dpi::PerMonitor,
        edge::layer::Picture,
        painter::{Bitmap, Ground},
        screen::Monitor,
        text::{Reading, Style, Typesetter, Weight},
        *,
    },
};
use car_ui::{
    clock::Clock,
    paint::Skin,
    theme::{Appearance, Design, SystemColours, TextSize, Theme, Token},
    tree::Paint,
};

pub fn pointer() -> (i32, i32) {
    let _dpi = PerMonitor::enter();
    let p = desktop::pointer();
    (p.x, p.y)
}
#[cfg(test)]
pub fn screen(_: BoxPx) -> Drawn<Monitor> {
    Ok(Monitor {
        whole: Pixels::new(0, 0, 1440, 1000),
        work: Pixels::new(0, 0, 1440, 940),
        dpi: dpi::Dpi::new(96),
        first: true,
    })
}
#[cfg(not(test))]
pub fn screen(anchor: BoxPx) -> Drawn<Monitor> {
    let _dpi = PerMonitor::enter();
    Screens::now().of(pixels(anchor)).copied().ok_or(DrawError {
        step: "GetMonitorInfoW",
        code: 0,
    })
}
pub fn dips(r: BoxPx, s: f32) -> Rect {
    let p = pixels(r);
    Rect::new(
        p.x as f32 / s,
        p.y as f32 / s,
        p.w as f32 / s,
        p.h as f32 / s,
    )
}
fn style(role: &str, dense: bool) -> Style {
    let token = if matches!(role, "small" | "chip" | "label") {
        "small"
    } else {
        "body"
    };
    let token = if role == "value" { "heading" } else { token };
    let base = if role == "title" {
        15.
    } else {
        car_brand::tables_gen::TYPE.at(token).f() as f32
    };
    Style {
        size: base + if dense && base <= 12. { 1. } else { 0. },
        weight: if matches!(role, "name" | "chip" | "title" | "value" | "button") {
            Weight::Strong
        } else {
            Weight::Regular
        },
    }
}
pub fn appearance(settings: &Value) -> Appearance {
    let reg = WinRegistry::current_user();
    let contrast = desktop::contrast().map(
        |[
            window,
            window_text,
            window_frame,
            control,
            grey_text,
            highlight,
            highlight_text,
        ]| SystemColours {
            window,
            window_text,
            window_frame,
            control,
            grey_text,
            highlight,
            highlight_text,
        },
    );
    let preference = text(settings, "theme");
    if let Some(c) = contrast {
        Appearance::Contrast(c)
    } else if preference == "dark"
        || (preference != "light"
            && !cfg!(test)
            && matches!(
                Open::read(
                    &reg,
                    Root::CurrentUser,
                    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                    KEY_READ
                )
                .and_then(|k| k.query("AppsUseLightTheme")),
                Ok((Stored::Int(0), TYPE_DWORD))
            ))
    {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}
pub struct Canvas {
    pub drawing: Drawing,
    pub skin: Skin,
    setter: Typesetter,
    fonts: tray::fonts::Fonts,
    scale: std::cell::Cell<f64>,
    left: Option<Typesetter>,
    dense: bool,
    korean: bool,
    text_scale: f64,
}
impl Canvas {
    pub fn new(locale: &str, settings: &Value, letters: &str) -> Drawn<Self> {
        #[cfg(not(test))]
        let size = car_platform::registry_reads::text_size(&WinRegistry::current_user());
        #[cfg(test)]
        let size = crate::stage::TEXT.get();
        let appearance = appearance(settings);
        let design = Design::named(text(settings, "design")).unwrap_or_default();
        Self::fixed(locale, appearance, design, size, letters, None)
    }
    pub(crate) fn fixed(
        locale: &str,
        appearance: Appearance,
        design: Design,
        text_scale: f64,
        letters: &str,
        pinned: Option<&str>,
    ) -> Drawn<Self> {
        let drawing = Drawing::new()?;
        let fonts = tray::fonts::Fonts::new(&drawing, locale, letters, pinned)?;
        let reading = if car_words::l10n::right_to_left(locale) {
            Reading::RightToLeft
        } else {
            Reading::LeftToRight
        };
        Ok(Self {
            skin: Skin::new(&drawing, Theme::new(appearance, design, None)).with_surface_edges(),
            setter: Typesetter::for_surface(&drawing, locale, reading, &fonts),
            left: matches!(reading, Reading::RightToLeft)
                .then(|| Typesetter::for_surface(&drawing, locale, Reading::LeftToRight, &fonts)),
            fonts,
            scale: std::cell::Cell::new(1.),
            drawing,
            korean: locale == "ko",
            dense: matches!(locale, "ko" | "ja" | "zh-CN" | "zh-TW"),
            text_scale,
        })
    }
    pub fn is_korean(&self) -> bool {
        self.korean
    }
    pub fn left(&self) -> &Typesetter {
        self.left.as_ref().unwrap_or(&self.setter)
    }
    pub fn set_scale(&self, s: f64) {
        self.scale.set(s);
        if let Some(left) = &self.left {
            left.set_scale(s as f32)
        }
        self.setter.set_scale(s as f32)
    }
    pub fn text_scale(&self) -> f64 {
        self.text_scale
    }
    pub fn font(&self, role: &str) -> Style {
        style(role, self.dense)
    }
    pub fn layout(
        &self,
        m: &Monitor,
        fixed: Option<f64>,
        make: impl Fn(f64) -> Plan,
    ) -> Drawn<Plan> {
        let scale = fixed.unwrap_or(f64::from(m.dpi.dots()) / 96.);
        self.set_scale(scale);
        let mut plan = make(scale);
        if fixed.is_none() && self.text_scale > 1. {
            let card = pixels(plan.card);
            let fit = self
                .text_scale
                .min(f64::from(m.work.w) / f64::from(card.w))
                .min(f64::from(m.work.h) / f64::from(card.h));
            if fit > 1. {
                self.set_scale(scale * fit);
                plan = make(scale * fit)
            }
        }
        self.check(plan)
    }
    pub(crate) fn check<T>(&self, v: T) -> Drawn<T> {
        match self.setter.take_failed() {
            Some(e) => Err(e),
            None => Ok(v),
        }
    }
    pub fn paint(
        &self,
        plan: &Plan,
        clock: &Clock,
        draw: impl FnOnce(&Paint<'_, '_>),
    ) -> Drawn<Picture> {
        let [w, h] = plan.size;
        let mut out = Picture::new((w, h))?;
        let mut b = Bitmap::new(
            &self.drawing,
            w as u32,
            h as u32,
            plan.scale as f32,
            Ground::Clear,
        )?;
        b.opaque_labels();
        b.draw(|p| {
            p.clear(Colour::rgb(0, 0, 0).at(0.));
            draw(&Paint {
                painter: p,
                skin: &self.skin,
                setter: &self.setter,
                clock,
                flow: menu::flow(plan),
                text: TextSize::new(self.font("body").size / 12.),
                ground: self.skin.colour(Token::Card),
            })
        })?;
        out.bytes().copy_from_slice(&b.pixels()?);
        self.check(out)
    }
}
fn height(style: Style, s: f64) -> i32 {
    (f64::from(style.size) * s).round_ties_even().max(1.) as i32
}
impl Measure for Canvas {
    fn size(&self, role: &str, words: &str, width: i32, wrap: bool) -> (i32, i32) {
        let f = self.font(role);
        self.fonts
            .measure(f, height(f, self.scale.get()), words, width, wrap)
            .unwrap_or_else(|e| {
                self.setter.fail(e);
                (0, 0)
            })
    }
    fn metrics(&self, role: &str) -> (f64, f64) {
        let f = self.font(role);
        self.fonts
            .metrics(f, height(f, self.scale.get()))
            .unwrap_or_else(|e| {
                self.setter.fail(e);
                (0., 0.)
            })
    }
    fn ink(&self, role: &str, words: &str) -> (i32, i32) {
        let f = self.font(role);
        self.fonts
            .ink(f, height(f, self.scale.get()), words)
            .unwrap_or_else(|e| {
                self.setter.fail(e);
                (0, 0)
            })
    }
}
#[test]
fn surface_font_pixels_round_both_halves_to_even() {
    for (role, dense, sizes) in [
        ("title", true, [15, 19, 22, 30]),
        ("body", true, [13, 16, 20, 26]),
        ("small", false, [11, 14, 16, 22]),
    ] {
        assert_eq!(
            [1., 1.25, 1.5, 2.].map(|s| height(style(role, dense), s)),
            sizes
        );
    }
}
#[test]
fn dense_scripts_and_strong_roles() {
    assert_eq!(
        style("chip", true),
        Style {
            size: 12.,
            weight: Weight::Strong
        }
    );
    assert_eq!(style("body", true).size, 13.);
    assert_eq!(style("small", false).size, 11.);
    assert_eq!(style("name", false).weight, Weight::Strong);
}
