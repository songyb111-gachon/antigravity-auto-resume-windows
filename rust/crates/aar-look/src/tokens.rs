//! Antigravity Auto Resume's colour tokens (`src/antigravity_auto_resume/brand/tokens.py`).
//!
//! Only the tokens listed in `*_DIFF`, plus `RAMP` and `BRAND`, differ from the shared core (`car-brand`).

/// The identity ramp: the app icon's seven ring stops, red -> orange -> yellow -> green -> sky -> blue.
pub const RAMP: [&str; 7] = [
    "#FC413D", "#FF8A00", "#FFD400", "#2CD45B", "#00C268", "#00A8E8", "#2B78FF",
];

/// The single brand colour: light accent.
pub const BRAND: &str = "#0151CE";

/// Advanced edition version-pill ink (unchanged from `car-brand`, kept for complete lookups).
pub const EDITION_INK: [(&str, &str); 2] = [("light", "#3F68B0"), ("dark", "#9AB8EE")];

/// The two themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Theme {
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Theme; 2] = [Theme::Light, Theme::Dark];

    pub const fn as_str(self) -> &'static str {
        match self {
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }
}

/// The three designs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Design {
    Soft,
    Classic,
    Plain,
}

impl Design {
    pub const ALL: [Design; 3] = [Design::Soft, Design::Classic, Design::Plain];

    pub const fn as_str(self) -> &'static str {
        match self {
            Design::Soft => "soft",
            Design::Classic => "classic",
            Design::Plain => "plain",
        }
    }
}

/// Tokens in `LIGHT` that differ from `car-brand`'s Codex palette.
pub const LIGHT_DIFF: [(&str, &str); 10] = [
    ("accent", "#0151CE"),
    ("accent_hover", "#0157DC"),
    ("accent_pressed", "#034BBB"),
    ("accent_soft", "#DAE8FF"),
    ("focus", "#2976FD"),
    ("active", "#00A8E8"),
    ("success", "#01713A"),
    ("waiting", "#02648C"),
    ("warning", "#944E00"),
    ("danger", "#BD0415"),
];

/// Tokens in `DARK` that differ from `car-brand`'s Codex palette.
pub const DARK_DIFF: [(&str, &str); 10] = [
    ("accent", "#669EFE"),
    ("accent_hover", "#6DA9FF"),
    ("accent_pressed", "#5A8CE1"),
    ("accent_soft", "#1E2C45"),
    ("focus", "#86B3FF"),
    ("active", "#3DAFE8"),
    ("success", "#4CCC7D"),
    ("waiting", "#34BEFF"),
    ("warning", "#FF9D4C"),
    ("danger", "#FF7F73"),
];

/// Tokens in `CLASSIC_LIGHT` that differ from `car-brand`'s Codex palette.
pub const CLASSIC_LIGHT_DIFF: [(&str, &str); 10] = [
    ("accent", "#0151CE"),
    ("accent_hover", "#0157DC"),
    ("accent_pressed", "#034BBB"),
    ("accent_soft", "#E6EEFA"),
    ("focus", "#0151CE"),
    ("active", "#00A8E8"),
    ("success", "#01713A"),
    ("waiting", "#02648C"),
    ("warning", "#944E00"),
    ("danger", "#BD0415"),
];

/// Tokens in `CLASSIC_DARK` that differ from `car-brand`'s Codex palette.
pub const CLASSIC_DARK_DIFF: [(&str, &str); 10] = [
    ("accent", "#669EFE"),
    ("accent_hover", "#6DA9FF"),
    ("accent_pressed", "#5A8CE1"),
    ("accent_soft", "#1E2C45"),
    ("focus", "#669EFE"),
    ("active", "#3DAFE8"),
    ("success", "#4CCC7D"),
    ("waiting", "#34BEFF"),
    ("warning", "#FF9D4C"),
    ("danger", "#FF7F73"),
];

/// Tokens in `PLAIN_LIGHT` that differ from `car-brand`'s Codex palette (`focus` stays `#1B1B1B`).
pub const PLAIN_LIGHT_DIFF: [(&str, &str); 9] = [
    ("accent", "#0151CE"),
    ("accent_hover", "#0157DC"),
    ("accent_pressed", "#034BBB"),
    ("accent_soft", "#DAE8FF"),
    ("active", "#00A8E8"),
    ("success", "#01713A"),
    ("waiting", "#02648C"),
    ("warning", "#944E00"),
    ("danger", "#BD0415"),
];

/// Tokens in `PLAIN_DARK` that differ from `car-brand`'s Codex palette (`focus` stays `#F3F3F3`).
pub const PLAIN_DARK_DIFF: [(&str, &str); 9] = [
    ("accent", "#669EFE"),
    ("accent_hover", "#6DA9FF"),
    ("accent_pressed", "#5A8CE1"),
    ("accent_soft", "#1E2C45"),
    ("active", "#3DAFE8"),
    ("success", "#4CCC7D"),
    ("waiting", "#34BEFF"),
    ("warning", "#FF9D4C"),
    ("danger", "#FF7F73"),
];

/// Complete Soft light palette in `brand/tokens.py` key order.
pub const LIGHT: [(&str, &str); 23] = [
    ("ink", "#0F1B2D"),
    ("muted", "#536477"),
    ("line", "#D3DCE7"),
    ("surface", "#F6F8FB"),
    ("canvas", "#E9EEF4"),
    ("raised", "#FBFCFE"),
    ("inset", "#E2E8F0"),
    ("shadow_dark", "#B7C4D4"),
    ("shadow_light", "#FFFFFF"),
    ("accent", "#0151CE"),
    ("accent_hover", "#0157DC"),
    ("accent_pressed", "#034BBB"),
    ("accent_soft", "#DAE8FF"),
    ("on_accent", "#FFFFFF"),
    ("focus", "#2976FD"),
    ("active", "#00A8E8"),
    ("idle", "#94A3B8"),
    ("attention", "#B45309"),
    ("success", "#01713A"),
    ("waiting", "#02648C"),
    ("warning", "#944E00"),
    ("danger", "#BD0415"),
    ("paused", "#55657A"),
];

/// Complete Soft dark palette in `brand/tokens.py` key order.
pub const DARK: [(&str, &str); 23] = [
    ("ink", "#E8EEF6"),
    ("muted", "#9AACBF"),
    ("line", "#2E3A4B"),
    ("surface", "#191F29"),
    ("canvas", "#0C1118"),
    ("raised", "#212835"),
    ("inset", "#121820"),
    ("shadow_dark", "#05080C"),
    ("shadow_light", "#27303D"),
    ("accent", "#669EFE"),
    ("accent_hover", "#6DA9FF"),
    ("accent_pressed", "#5A8CE1"),
    ("accent_soft", "#1E2C45"),
    ("focus", "#86B3FF"),
    ("on_accent", "#08111C"),
    ("active", "#3DAFE8"),
    ("idle", "#5F6E80"),
    ("attention", "#E09B57"),
    ("success", "#4CCC7D"),
    ("waiting", "#34BEFF"),
    ("warning", "#FF9D4C"),
    ("danger", "#FF7F73"),
    ("paused", "#9AACBF"),
];

/// Complete Classic light palette in `brand/tokens.py` key order.
pub const CLASSIC_LIGHT: [(&str, &str); 23] = [
    ("ink", "#0F1B2D"),
    ("muted", "#5A6B7F"),
    ("line", "#DCE3EC"),
    ("surface", "#FFFFFF"),
    ("canvas", "#F2F5F9"),
    ("raised", "#FFFFFF"),
    ("inset", "#F2F5F9"),
    ("shadow_dark", "#B7C4D4"),
    ("shadow_light", "#FFFFFF"),
    ("accent", "#0151CE"),
    ("accent_hover", "#0157DC"),
    ("accent_pressed", "#034BBB"),
    ("accent_soft", "#E6EEFA"),
    ("on_accent", "#FFFFFF"),
    ("focus", "#0151CE"),
    ("active", "#00A8E8"),
    ("idle", "#94A3B8"),
    ("attention", "#B45309"),
    ("success", "#01713A"),
    ("waiting", "#02648C"),
    ("warning", "#944E00"),
    ("danger", "#BD0415"),
    ("paused", "#55657A"),
];

/// Complete Classic dark palette in `brand/tokens.py` key order.
pub const CLASSIC_DARK: [(&str, &str); 23] = [
    ("ink", "#E8EEF6"),
    ("muted", "#9AACBF"),
    ("line", "#2E3A4B"),
    ("surface", "#191F29"),
    ("canvas", "#0C1118"),
    ("raised", "#191F29"),
    ("inset", "#0C1118"),
    ("shadow_dark", "#05080C"),
    ("shadow_light", "#27303D"),
    ("accent", "#669EFE"),
    ("accent_hover", "#6DA9FF"),
    ("accent_pressed", "#5A8CE1"),
    ("accent_soft", "#1E2C45"),
    ("focus", "#669EFE"),
    ("on_accent", "#08111C"),
    ("active", "#3DAFE8"),
    ("idle", "#5F6E80"),
    ("attention", "#E09B57"),
    ("success", "#4CCC7D"),
    ("waiting", "#34BEFF"),
    ("warning", "#FF9D4C"),
    ("danger", "#FF7F73"),
    ("paused", "#9AACBF"),
];

/// Complete Plain light palette in `brand/tokens.py` key order.
pub const PLAIN_LIGHT: [(&str, &str); 23] = [
    ("ink", "#1B1B1B"),
    ("muted", "#5E5E5E"),
    ("line", "#E0E0E0"),
    ("surface", "#FFFFFF"),
    ("canvas", "#F3F3F3"),
    ("raised", "#FFFFFF"),
    ("inset", "#F3F3F3"),
    ("shadow_dark", "#B7C4D4"),
    ("shadow_light", "#FFFFFF"),
    ("accent", "#0151CE"),
    ("accent_hover", "#0157DC"),
    ("accent_pressed", "#034BBB"),
    ("accent_soft", "#DAE8FF"),
    ("on_accent", "#FFFFFF"),
    ("focus", "#1B1B1B"),
    ("active", "#00A8E8"),
    ("idle", "#94A3B8"),
    ("attention", "#B45309"),
    ("success", "#01713A"),
    ("waiting", "#02648C"),
    ("warning", "#944E00"),
    ("danger", "#BD0415"),
    ("paused", "#55657A"),
];

/// Complete Plain dark palette in `brand/tokens.py` key order.
pub const PLAIN_DARK: [(&str, &str); 23] = [
    ("ink", "#F3F3F3"),
    ("muted", "#ABABAB"),
    ("line", "#3D3D3D"),
    ("surface", "#2B2B2B"),
    ("canvas", "#202020"),
    ("raised", "#2B2B2B"),
    ("inset", "#1C1C1C"),
    ("shadow_dark", "#05080C"),
    ("shadow_light", "#27303D"),
    ("accent", "#669EFE"),
    ("accent_hover", "#6DA9FF"),
    ("accent_pressed", "#5A8CE1"),
    ("accent_soft", "#1E2C45"),
    ("focus", "#F3F3F3"),
    ("on_accent", "#08111C"),
    ("active", "#3DAFE8"),
    ("idle", "#5F6E80"),
    ("attention", "#E09B57"),
    ("success", "#4CCC7D"),
    ("waiting", "#34BEFF"),
    ("warning", "#FF9D4C"),
    ("danger", "#FF7F73"),
    ("paused", "#9AACBF"),
];

/// Tokens for `(theme, design)` that differ from `car-brand`'s Codex palette.
pub const fn diff(theme: Theme, design: Design) -> &'static [(&'static str, &'static str)] {
    match (theme, design) {
        (Theme::Light, Design::Soft) => &LIGHT_DIFF,
        (Theme::Dark, Design::Soft) => &DARK_DIFF,
        (Theme::Light, Design::Classic) => &CLASSIC_LIGHT_DIFF,
        (Theme::Dark, Design::Classic) => &CLASSIC_DARK_DIFF,
        (Theme::Light, Design::Plain) => &PLAIN_LIGHT_DIFF,
        (Theme::Dark, Design::Plain) => &PLAIN_DARK_DIFF,
    }
}

/// Complete 23-token palette for `(theme, design)` (`brand.palette(theme, design)`).
pub const fn palette(theme: Theme, design: Design) -> &'static [(&'static str, &'static str); 23] {
    match (theme, design) {
        (Theme::Light, Design::Soft) => &LIGHT,
        (Theme::Dark, Design::Soft) => &DARK,
        (Theme::Light, Design::Classic) => &CLASSIC_LIGHT,
        (Theme::Dark, Design::Classic) => &CLASSIC_DARK,
        (Theme::Light, Design::Plain) => &PLAIN_LIGHT,
        (Theme::Dark, Design::Plain) => &PLAIN_DARK,
    }
}

/// Look up one token's `#RRGGBB` value in `(theme, design)`.
pub fn token(theme: Theme, design: Design, name: &str) -> Option<&'static str> {
    palette(theme, design)
        .iter()
        .find(|(key, _)| *key == name)
        .map(|(_, value)| *value)
}

/// Parse `#RRGGBB` (or `RRGGBB`) into `[r, g, b]` (`brand.rgb`).
pub fn rgb(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(hex.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(hex.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(hex.get(4..6)?, 16).ok()?;
    Some([r, g, b])
}
