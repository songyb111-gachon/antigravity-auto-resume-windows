//! What a window looks like: a design (Soft, Classic, Plain) in light, dark or Windows' high contrast, on an ordinary
//! or a special day (SoftTheme.cs `Palette` and `Tokens`; SurfaceTheme.cs).
//!
//! The brand's values are car-brand's, taken over once when a [`Theme`] is made. High contrast has none of them: every
//! colour is one of the system's, and no shadow, glow, accent bar or special day is drawn. The caller read which it is.

use car_brand::elevation::{self, Shadow};
use car_brand::{design, shape, tokens};
use car_platform::ui::Colour;
use car_platform::ui::text::{Style, Weight};

/// The colours Windows' contrast themes are made of, as the caller read them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SystemColours {
    pub window: Colour,
    pub window_text: Colour,
    pub window_frame: Colour,
    pub control: Colour,
    pub grey_text: Colour,
    pub highlight: Colour,
    pub highlight_text: Colour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Appearance {
    Light,
    Dark,
    Contrast(SystemColours),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Design {
    #[default]
    Soft,
    Classic,
    Plain,
}

impl Design {
    pub const ALL: [Design; 3] = [Design::Soft, Design::Classic, Design::Plain];

    /// Its name in the settings and in car-brand.
    pub const fn name(self) -> &'static str {
        match self {
            Design::Soft => "soft",
            Design::Classic => "classic",
            Design::Plain => "plain",
        }
    }

    pub fn named(name: &str) -> Option<Design> {
        Self::ALL.into_iter().find(|design| design.name() == name)
    }
}

/// A day the windows are dressed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Day {
    Birthday,
    NewYear,
    Christmas,
    Seollal,
    Chuseok,
}

impl Day {
    pub const ALL: [Day; 5] = [
        Day::Birthday,
        Day::NewYear,
        Day::Christmas,
        Day::Seollal,
        Day::Chuseok,
    ];

    /// The name of its look in car-brand.
    pub const fn name(self) -> &'static str {
        match self {
            Day::Birthday => "birthday",
            Day::NewYear => "new_year",
            Day::Christmas => "christmas",
            Day::Seollal => "seollal",
            Day::Chuseok => "chuseok",
        }
    }

    /// The day the caller's date is, if it is one.
    pub fn on(year: i64, month: i64, day: i64) -> Option<Day> {
        let look = car_brand::days::day_look(year, month, day)?;
        Self::ALL.into_iter().find(|day| day.name() == look)
    }
}

/// What a colour is for. The first group is car-brand's, by the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Token {
    Ink,
    Muted,
    Line,
    Surface,
    Canvas,
    Raised,
    Inset,
    ShadowDark,
    ShadowLight,
    Accent,
    AccentHover,
    AccentPressed,
    AccentSoft,
    OnAccent,
    Focus,
    Active,
    Idle,
    Attention,
    Success,
    Waiting,
    Warning,
    Danger,
    Paused,
    /// A sentence beside the first one: muted, but whole ink in high contrast, where grey means switched off.
    Secondary,
    /// What a card is filled with.
    Card,
}

impl Token {
    pub const ALL: [Token; 25] = [
        Token::Ink,
        Token::Muted,
        Token::Line,
        Token::Surface,
        Token::Canvas,
        Token::Raised,
        Token::Inset,
        Token::ShadowDark,
        Token::ShadowLight,
        Token::Accent,
        Token::AccentHover,
        Token::AccentPressed,
        Token::AccentSoft,
        Token::OnAccent,
        Token::Focus,
        Token::Active,
        Token::Idle,
        Token::Attention,
        Token::Success,
        Token::Waiting,
        Token::Warning,
        Token::Danger,
        Token::Paused,
        Token::Secondary,
        Token::Card,
    ];

    /// Its name in car-brand's palettes; None for the two made here.
    const fn brand(self) -> Option<&'static str> {
        Some(match self {
            Token::Ink => "ink",
            Token::Muted => "muted",
            Token::Line => "line",
            Token::Surface => "surface",
            Token::Canvas => "canvas",
            Token::Raised => "raised",
            Token::Inset => "inset",
            Token::ShadowDark => "shadow_dark",
            Token::ShadowLight => "shadow_light",
            Token::Accent => "accent",
            Token::AccentHover => "accent_hover",
            Token::AccentPressed => "accent_pressed",
            Token::AccentSoft => "accent_soft",
            Token::OnAccent => "on_accent",
            Token::Focus => "focus",
            Token::Active => "active",
            Token::Idle => "idle",
            Token::Attention => "attention",
            Token::Success => "success",
            Token::Waiting => "waiting",
            Token::Warning => "warning",
            Token::Danger => "danger",
            Token::Paused => "paused",
            Token::Secondary | Token::Card => return None,
        })
    }

    /// Which system colour it is in high contrast.
    const fn system(self, system: &SystemColours) -> Colour {
        match self {
            Token::Ink | Token::Secondary => system.window_text,
            Token::Muted | Token::Idle | Token::Paused => system.grey_text,
            Token::Line | Token::ShadowDark => system.window_frame,
            Token::Canvas => system.control,
            Token::Surface | Token::Raised | Token::Inset | Token::Card | Token::ShadowLight => {
                system.window
            }
            Token::Accent
            | Token::AccentHover
            | Token::AccentPressed
            | Token::AccentSoft
            | Token::Active => system.highlight,
            Token::OnAccent => system.highlight_text,
            Token::Focus
            | Token::Attention
            | Token::Success
            | Token::Waiting
            | Token::Warning
            | Token::Danger => system.window_text,
        }
    }
}

/// Which corner a thing has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Corner {
    Card,
    Control,
    Small,
    Check,
    /// Half of its height: a chip, a pill.
    Round,
    Square,
}

/// Which of the brand's shadows a thing has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Recipe {
    /// A card standing on the page.
    Card,
    /// A button, a knob.
    Control,
    /// A well: a field, a groove, a pressed button.
    Inset,
}

impl Recipe {
    pub const ALL: [Recipe; 3] = [Recipe::Card, Recipe::Control, Recipe::Inset];

    const fn name(self) -> &'static str {
        match self {
            Recipe::Card => "card",
            Recipe::Control => "control",
            Recipe::Inset => "inset",
        }
    }
}

/// `one` moved `amount` (0 to 1) of the way to `other`: brand's `mix`, each channel rounded half up. The opacity moves
/// too, and a colour nothing is drawn in lends the other's: what fades in fades in its own colour.
pub fn mix(one: Colour, other: Colour, amount: f64) -> Colour {
    let amount = amount.clamp(0.0, 1.0);
    if amount == 0.0 {
        return one;
    }
    if amount == 1.0 {
        return other;
    }
    let way = |from: u8, to: u8| {
        (f64::from(from) + (f64::from(to) - f64::from(from)) * amount + 0.5).floor() as u8
    };
    let hue = match (one.a, other.a) {
        (0, _) => other,
        (_, 0) => one,
        _ => Colour::rgb(
            way(one.r, other.r),
            way(one.g, other.g),
            way(one.b, other.b),
        ),
    };
    Colour {
        a: way(one.a, other.a),
        ..hue
    }
}

/// `#RRGGBB` as a colour. Only car-brand's own tables are read with it, which hold nothing else.
fn read(value: &str) -> Colour {
    let [r, g, b] = car_brand::colour::rgb(value).expect("car-brand's colours are #RRGGBB");
    Colour::rgb(r as u8, g as u8, b as u8)
}

/// A look, whole.
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    appearance: Appearance,
    design: Design,
    day: Option<Day>,
    colours: [Colour; Token::ALL.len()],
    /// By [`Recipe`]; empty where nothing casts one.
    shadows: [Vec<Shadow>; 3],
}

impl Theme {
    pub fn new(appearance: Appearance, design: Design, day: Option<Day>) -> Theme {
        let theme = match appearance {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
            Appearance::Contrast(system) => {
                return Theme {
                    appearance,
                    design,
                    day: None,
                    colours: Token::ALL.map(|token| token.system(&system)),
                    shadows: Default::default(),
                };
            }
        };
        // Both names are car-brand's own (`theme_name`, `design_name`), so none of its answers is an error.
        let known = "a theme and a design car-brand has";
        let (theme, name) = (Some(theme), Some(design.name()));
        let palette = tokens::palette(theme, name).expect(known);
        let mut made = Theme {
            appearance,
            design,
            day,
            colours: Token::ALL.map(|token| match token {
                Token::Card => read(&elevation::card_ground(theme, name).expect(known)),
                _ => read(tokens::token(palette, token.brand().unwrap_or("muted"))),
            }),
            shadows: Recipe::ALL
                .map(|recipe| elevation::shadows(recipe.name(), theme, name).expect(known)),
        };
        made.colours[Token::Canvas as usize] = crate::days::tinted(&made);
        made
    }
    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    pub fn design(&self) -> Design {
        self.design
    }

    /// The special day to draw; none in high contrast, whatever the date.
    pub fn day(&self) -> Option<Day> {
        self.day
    }

    pub fn is_contrast(&self) -> bool {
        matches!(self.appearance, Appearance::Contrast(_))
    }

    pub fn colour(&self, token: Token) -> Colour {
        self.colours[token as usize]
    }

    /// The shadows a thing has, front to back; none in high contrast and in a design without depth.
    pub fn shadows(&self, recipe: Recipe) -> &[Shadow] {
        &self.shadows[recipe as usize]
    }

    /// Whether anything casts a shadow.
    pub fn depth(&self) -> bool {
        self.brand_says(design::design_depth)
    }

    /// Whether a status light has a glow round it.
    pub fn glow(&self) -> bool {
        self.brand_says(design::design_glow)
    }

    /// Whether a card that says something has a bar of the accent down its start.
    pub fn accent_bar(&self) -> bool {
        self.brand_says(design::design_accent_bar)
    }

    fn brand_says(&self, ask: fn(Option<&str>) -> car_brand::Py<bool>) -> bool {
        !self.is_contrast() && ask(Some(self.design.name())) == Ok(true)
    }

    /// The design whose corners are drawn: high contrast has Soft's, whatever is chosen.
    fn shaped(&self) -> Option<&'static str> {
        Some(if self.is_contrast() {
            Design::Soft.name()
        } else {
            self.design.name()
        })
    }

    /// How round a corner is, on a box whose shorter side is `side`.
    pub fn radius(&self, corner: Corner, side: f32) -> f32 {
        let role = match corner {
            Corner::Card => "card",
            Corner::Control => "control",
            Corner::Small => "small",
            Corner::Check => "check",
            Corner::Round => return side / 2.0,
            Corner::Square => return 0.0,
        };
        let radii = design::design_radii(self.shaped()).expect("a design car-brand has");
        (radii.at(role).f() as f32).min(side / 2.0)
    }

    /// How much a corner runs into its sides (Figma's corner smoothing, 0 to 1).
    pub fn smoothing(&self) -> f64 {
        shape::design_smoothing(self.shaped()).expect("a design car-brand has")
    }

    /// `over` with a breath of `tone` in it: the ground of a message. High contrast keeps the ground.
    pub fn tint(&self, over: Token, tone: Token) -> Colour {
        let ground = self.colour(over);
        if self.is_contrast() {
            ground
        } else {
            mix(ground, self.colour(tone), 0.12)
        }
    }

    /// `ground` one step deeper, the step from a card to a well: what a groove cut into it is filled with. High
    /// contrast has one ground.
    pub fn deeper(&self, ground: Colour) -> Colour {
        if self.is_contrast() {
            return self.colour(Token::Surface);
        }
        let (card, well) = (self.colour(Token::Card), self.colour(Token::Inset));
        let step = |from: u8, card: u8, well: u8| {
            (i16::from(from) + i16::from(well) - i16::from(card)).clamp(0, 255) as u8
        };
        Colour {
            r: step(ground.r, card.r, well.r),
            g: step(ground.g, card.g, well.g),
            b: step(ground.b, card.b, well.b),
            a: ground.a,
        }
    }
}

/// How large the reader has asked Windows to write (Settings, Accessibility, Text size): 1 to 2.25.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSize(f32);

impl Default for TextSize {
    fn default() -> Self {
        TextSize(1.0)
    }
}

impl TextSize {
    pub fn new(factor: f32) -> TextSize {
        if factor.is_finite() {
            TextSize(factor.clamp(1.0, 2.25))
        } else {
            TextSize(1.0)
        }
    }

    /// As large as the reader asked, but no larger than the smallest window still fits on its screen: `room` is the
    /// screen's work area and `least` the window's least size, both in DIPs. Never under 1.
    pub fn fitting(self, room: (f32, f32), least: (f32, f32)) -> TextSize {
        TextSize(self.0.min(room.0 / least.0).min(room.1 / least.1).max(1.0))
    }

    pub fn factor(self) -> f32 {
        self.0
    }
}

/// What a text is on the page. Sizes are the windows' own (9 points and up), not the panel's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    /// The one sentence a page is about.
    Display,
    Title,
    /// A number to be read from across the room.
    Figure,
    Heading,
    /// The name of a conversation or a setting.
    Name,
    /// The page that is open, in the list of pages.
    NavCurrent,
    Nav,
    Label,
    Button,
    Chip,
    Body,
    Reading, // A message a person writes: AdvancedEditor.cs, ReadingLarger.
    Help,
    Count,
}

mod dashboard;

impl Role {
    pub const ALL: [Role; 14] = [
        Role::Display,
        Role::Title,
        Role::Figure,
        Role::Heading,
        Role::Name,
        Role::NavCurrent,
        Role::Nav,
        Role::Label,
        Role::Button,
        Role::Chip,
        Role::Body,
        Role::Reading,
        Role::Help,
        Role::Count,
    ];
}

/// What stands beside a version number, `version` DIPs large, for one who looks for it: nine sixteenths of it, never
/// under nine DIPs at the reader's size nor over the number itself.
pub fn aside(version: f32, text: TextSize) -> Style {
    Style {
        size: version.min((version * 0.5625).max(9.0 * text.factor())),
        weight: Weight::Regular,
    }
}

/// The thinnest line there is at `scale`, in DIPs: a whole number of device pixels, one up to 200 %.
pub fn hairline(scale: f32) -> f32 {
    (scale + 1e-6).floor().max(1.0) / scale
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashSet;

    /// Seven colours no palette of the brand holds.
    pub(crate) const SYSTEM: SystemColours = SystemColours {
        window: Colour::rgb(1, 2, 3),
        window_text: Colour::rgb(251, 252, 253),
        window_frame: Colour::rgb(11, 201, 13),
        control: Colour::rgb(21, 22, 23),
        grey_text: Colour::rgb(63, 242, 63),
        highlight: Colour::rgb(26, 235, 255),
        highlight_text: Colour::rgb(5, 1, 9),
    };

    fn hex(colour: Colour) -> String {
        format!("#{:02X}{:02X}{:02X}", colour.r, colour.g, colour.b)
    }

    #[test]
    fn a_token_is_where_the_list_says_it_is() {
        for (at, token) in Token::ALL.into_iter().enumerate() {
            assert_eq!(token as usize, at, "{token:?}");
        }
    }

    #[test]
    fn every_design_has_the_brands_colours() {
        for design in Design::ALL {
            for (appearance, name) in [(Appearance::Light, "light"), (Appearance::Dark, "dark")] {
                let theme = Theme::new(appearance, design, None);
                let palette = tokens::palette(Some(name), Some(design.name())).unwrap();
                for (token, value) in palette.items() {
                    let ours = Token::ALL
                        .into_iter()
                        .find(|each| each.brand() == Some(token))
                        .unwrap_or_else(|| panic!("no Token for {token}"));
                    assert_eq!(
                        hex(theme.colour(ours)),
                        value.s(),
                        "{design:?} {name} {token}"
                    );
                }
                assert_eq!(
                    hex(theme.colour(Token::Card)),
                    elevation::card_ground(Some(name), Some(design.name())).unwrap()
                );
                assert_eq!(theme.colour(Token::Secondary), theme.colour(Token::Muted));
                assert_eq!(theme.depth(), design == Design::Soft);
                assert_eq!(theme.glow(), design != Design::Plain);
                assert_eq!(theme.accent_bar(), design == Design::Classic);
                assert_eq!(theme.shadows(Recipe::Card).is_empty(), !theme.depth());
            }
        }
    }

    #[test]
    fn high_contrast_is_the_systems_colours_and_nothing_of_ours() {
        let system: HashSet<Colour> = [
            SYSTEM.window,
            SYSTEM.window_text,
            SYSTEM.window_frame,
            SYSTEM.control,
            SYSTEM.grey_text,
            SYSTEM.highlight,
            SYSTEM.highlight_text,
        ]
        .into();
        for design in Design::ALL {
            let theme = Theme::new(Appearance::Contrast(SYSTEM), design, Some(Day::Christmas));
            for token in Token::ALL {
                assert!(system.contains(&theme.colour(token)), "{token:?}");
                for tone in Token::ALL {
                    assert!(system.contains(&theme.tint(token, tone)));
                }
                assert!(system.contains(&theme.deeper(theme.colour(token))));
            }
            assert!(
                Recipe::ALL
                    .iter()
                    .all(|&each| theme.shadows(each).is_empty())
            );
            assert!(!theme.depth() && !theme.glow() && !theme.accent_bar());
            assert_eq!(theme.day(), None);
            assert_eq!(theme.radius(Corner::Card, 100.0), 16.0, "Soft's corners");
        }
    }

    #[test]
    fn a_day_is_the_brands_day() {
        assert_eq!(Day::ALL.map(Day::name).to_vec(), {
            let mut looks = car_brand::days::looks();
            looks.sort_by_key(|look| Day::ALL.iter().position(|day| day.name() == *look));
            looks
        });
        assert_eq!(Day::on(2026, 12, 25), Some(Day::Christmas));
        assert_eq!(Day::on(2026, 12, 22), None);
        let theme = Theme::new(Appearance::Dark, Design::Soft, Day::on(2027, 1, 1));
        assert_eq!(theme.day(), Some(Day::NewYear));
    }

    #[test]
    fn mixing_is_the_brands_mixing() {
        let light = Theme::new(Appearance::Light, Design::Soft, None);
        for one in Token::ALL {
            for step in 0..=10 {
                let (a, b) = (light.colour(one), light.colour(Token::Accent));
                let amount = f64::from(step) / 10.0;
                assert_eq!(
                    hex(mix(a, b, amount)),
                    car_brand::colour::mix(&hex(a), &hex(b), amount).unwrap()
                );
            }
        }
        let accent = light.colour(Token::Accent);
        assert_eq!(mix(Colour::default(), accent, 0.5), accent.at(0.5));
        assert_eq!(mix(accent, Colour::default(), 0.5), accent.at(0.5));
    }

    #[test]
    fn a_radius_is_never_more_than_half_its_box() {
        let theme = Theme::new(Appearance::Light, Design::Classic, None);
        assert_eq!(theme.radius(Corner::Control, 34.0), 7.0);
        assert_eq!(theme.radius(Corner::Control, 10.0), 5.0);
        assert_eq!(theme.radius(Corner::Round, 22.0), 11.0);
        assert_eq!(theme.radius(Corner::Square, 22.0), 0.0);
        assert_eq!(theme.smoothing(), 0.0);
    }

    #[test]
    fn letters_grow_with_the_readers_text_size_as_far_as_the_screen_allows() {
        let least = (816.0, 599.0);
        assert_eq!(TextSize::new(9.0).factor(), 2.25);
        assert_eq!(TextSize::new(f32::NAN).factor(), 1.0);
        assert_eq!(
            TextSize::new(2.0).fitting((1920.0, 1040.0), least).factor(),
            1040.0 / 599.0
        );
        assert_eq!(
            TextSize::new(2.0).fitting((640.0, 400.0), least).factor(),
            1.0
        );
        let twice = TextSize::new(2.0);
        for role in Role::ALL {
            let (one, two) = (role.style(TextSize::default()), role.style(twice));
            assert_eq!((one.size * 2.0, one.weight), (two.size, two.weight));
            assert!(one.size >= 12.0);
        }
        assert_eq!(aside(16.0, TextSize::default()).size, 9.0);
        assert_eq!(aside(20.0, TextSize::default()).size, 11.25);
        assert_eq!(aside(8.0, TextSize::default()).size, 8.0);
    }

    #[test]
    fn a_hairline_is_a_whole_number_of_pixels() {
        for (scale, pixels) in [
            (1.0, 1.0),
            (1.25, 1.0),
            (1.5, 1.0),
            (1.75, 1.0),
            (2.0, 2.0),
            (3.0, 3.0),
        ] {
            assert!((hairline(scale) * scale - pixels).abs() < 1e-5, "{scale}");
        }
    }
}
