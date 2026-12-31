use crate::reopen::Request;
use car_machine::json::{self, Map, Value};
use car_platform::{
    registry::{KEY_READ, Open, Registry, Root, TYPE_DWORD, Value as Stored},
    ui::{desktop, screen::Monitor},
};
use car_ui::theme::{Appearance, Design, SystemColours, TextSize, Theme};
use std::path::Path;

pub struct Preferences {
    pub theme: Theme,
    pub egg_day: Option<car_ui::theme::Day>,
    pub reduced: bool,
    pub text: TextSize,
}

pub(super) fn string<'a>(map: &'a Map, key: &str) -> Option<&'a str> {
    if let Value::Str(s) = map.get(key)? {
        s.as_str()
    } else {
        None
    }
}

fn stored(file: std::path::PathBuf) -> Map {
    if !file.metadata().is_ok_and(|m| m.len() <= 4 * 1024 * 1024) {
        return Map::new();
    }
    std::fs::read(file)
        .ok()
        .filter(|b| !b.starts_with(&[0xef, 0xbb, 0xbf]))
        .and_then(|bytes| json::from_slice(&bytes).ok())
        .and_then(|v| v.into_object().ok())
        .unwrap_or_default()
}

/// SettingsPage.ShowLocalVersion: the version and the edition as this installation's own files say them, on the pill from the
/// first frame. The status has the last word.
pub fn local_version(
    root: &Path,
    data: &crate::data::Data,
    locale: &str,
    hero: &mut crate::hero::Hero,
) {
    let app = root.join(car_brand::names::APP_DIR);
    let manifest = stored(app.join(car_brand::names::MANIFEST_PATH));
    let Some(version) = string(&manifest, "version").filter(|v| !v.is_empty()) else {
        return;
    };
    hero.version = crate::hero::release(version).to_owned();
    hero.edition = (car_installer::look::edition(&app) == car_installer::Edition::Advanced)
        .then(|| data.word(locale, "edition.advanced"));
}

impl Preferences {
    pub(super) fn fit(m: &Monitor, reg: &dyn Registry) -> TextSize {
        TextSize::new(car_platform::registry_reads::text_size(reg) as f32)
            .fitting((m.dpi.dips(m.work.w), m.dpi.dips(m.work.h)), (816., 599.))
    }
    pub fn read(
        root: &Path,
        request: &Request,
        monitor: &Monitor,
        registry: &dyn Registry,
    ) -> Self {
        Self::from_map(
            &stored(root.join(car_brand::names::CONFIG_PATH)),
            request,
            monitor,
            registry,
        )
    }
    pub fn from_map(
        map: &Map,
        request: &Request,
        monitor: &Monitor,
        registry: &dyn Registry,
    ) -> Self {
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
        Self::resolve(map, request, monitor, registry, contrast)
    }
    pub(super) fn reduced(map: &Map) -> bool {
        map.get("reduce_motion") == Some(&Value::Bool(true))
            || string(map, "design") == Some("still")
    }
    fn resolve(
        map: &Map,
        r: &Request,
        m: &Monitor,
        reg: &dyn Registry,
        contrast: Option<SystemColours>,
    ) -> Self {
        let saved = string(map, "design");
        let reduced = Self::reduced(map);
        let theme = r.theme.as_deref().or_else(|| string(map, "theme"));
        let design = r
            .design
            .as_deref()
            .or(saved)
            .and_then(Design::named)
            .unwrap_or_default();
        let appearance = if let Some(colours) = contrast {
            Appearance::Contrast(colours)
        } else if theme == Some("dark")
            || (theme != Some("light")
                && matches!(
                    Open::read(
                        reg,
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
        };
        let (year, month, day) = desktop::today();
        let egg_day = car_ui::theme::Day::on(year, month, day);
        let text = Self::fit(m, reg);
        Self {
            theme: Theme::new(
                appearance,
                if contrast.is_some() {
                    Design::Soft
                } else {
                    design
                },
                egg_day,
            ),
            egg_day,
            reduced,
            text,
        }
    }
}

#[cfg(test)]
fn plain_monitor() -> Monitor {
    use car_platform::ui::{Pixels, dpi::Dpi};
    let screen = Pixels::new(0, 0, 1920, 1080);
    Monitor {
        whole: screen,
        work: screen,
        dpi: Dpi::PLAIN,
        first: true,
    }
}

/// Theme.Current: Windows' own app mode, where the theme follows it.
#[test]
fn the_app_mode_is_read_where_windows_keeps_it() {
    use car_platform::registry::FakeRegistry;
    let m = plain_monitor();
    let map = Map::from_iter([("theme".into(), Value::from("system"))]);
    for (stored, drawn) in [
        (Some(Stored::Int(0)), Appearance::Dark),
        (Some(Stored::Int(1)), Appearance::Light),
        (None, Appearance::Light),
    ] {
        let reg = FakeRegistry::new();
        if let Some(value) = stored {
            reg.seed(
                Root::CurrentUser,
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                &[("AppsUseLightTheme", value, TYPE_DWORD)],
            );
        }
        for map in [&map, &Map::new()] {
            let p = Preferences::resolve(map, &Request::default(), &m, &reg, None);
            assert_eq!(p.theme.appearance(), drawn);
        }
        // One that is chosen does not ask Windows.
        for (theme, drawn) in [("dark", Appearance::Dark), ("light", Appearance::Light)] {
            let map = Map::from_iter([("theme".into(), Value::from(theme))]);
            let p = Preferences::resolve(&map, &Request::default(), &m, &reg, None);
            assert_eq!(p.theme.appearance(), drawn);
        }
    }
}

/// Design.Drawn: high contrast draws none, so a change of it opens no window again.
#[test]
fn under_high_contrast_every_design_is_the_same_look() {
    use car_platform::{registry::FakeRegistry, ui::Colour};
    let m = plain_monitor();
    let contrast = Some(SystemColours {
        window: Colour::rgb(0, 0, 0),
        window_text: Colour::rgb(255, 255, 255),
        window_frame: Colour::rgb(255, 255, 255),
        control: Colour::rgb(0, 0, 0),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(0, 0, 0),
    });
    for design in Design::ALL {
        let map = Map::from_iter([("design".into(), Value::from(design.name()))]);
        let resolve = |contrast| {
            Preferences::resolve(
                &map,
                &Request::default(),
                &m,
                &FakeRegistry::new(),
                contrast,
            )
            .theme
        };
        let drawn = resolve(contrast);
        assert_eq!(drawn.design(), Design::Soft);
        assert!(drawn.is_contrast());
        assert_eq!(
            resolve(None).design(),
            design,
            "the setting stays what it was"
        );
    }
}

#[test]
fn command_line_wins_and_still_keeps_reduced_motion() {
    use car_platform::registry::FakeRegistry;
    let m = plain_monitor();
    let reg = FakeRegistry::new();
    let r = Request {
        theme: Some("dark".into()),
        design: Some("plain".into()),
        ..Request::default()
    };
    let map = json::from_str(r#"{"theme":"light","design":"still"}"#)
        .unwrap()
        .into_object()
        .unwrap();
    let p = Preferences::resolve(&map, &r, &m, &reg, None);
    assert_eq!(p.theme.appearance(), Appearance::Dark);
    assert_eq!(p.theme.design(), Design::Plain);
    assert!(p.reduced);
}

#[cfg(test)]
#[path = "preferences_tests.rs"]
mod tests;
