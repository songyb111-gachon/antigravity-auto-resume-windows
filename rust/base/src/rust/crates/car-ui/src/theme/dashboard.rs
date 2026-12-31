//! Dashboard layout already includes the Windows text factor in its DPI.
use super::{Role, Style, TextSize, Weight};
use std::cell::Cell;

thread_local! {
    static DASHBOARD: Cell<f32> = const { Cell::new(1.) };
}

impl TextSize {
    /// Keep each role's extra points independent of the scale built into the
    /// Dashboard's DPI. Its dialogs measure and paint on this same thread.
    #[must_use]
    pub fn dashboard(self) -> impl Drop {
        struct Scope(f32, std::marker::PhantomData<*mut ()>);
        impl Drop for Scope {
            fn drop(&mut self) {
                DASHBOARD.set(self.0);
            }
        }
        Scope(DASHBOARD.replace(self.factor()), std::marker::PhantomData)
    }
}

impl Role {
    pub fn style(self, text: TextSize) -> Style {
        let larger = match self {
            Role::Display => 2.5,
            Role::Title => 1.5,
            Role::Figure | Role::Reading => 3.0,
            _ => 0.0,
        };
        let points = 9.0 + larger / DASHBOARD.get();
        let weight = match self {
            Role::Display
            | Role::Title
            | Role::Figure
            | Role::Heading
            | Role::Name
            | Role::NavCurrent => Weight::Strong,
            _ => Weight::Regular,
        };
        Style {
            size: points / 72.0 * 96.0 * text.factor(),
            weight,
        }
    }
}

#[test]
fn dashboard_roles_keep_the_windows_point_increments() {
    // SoftTheme.RoleFont and ReadingLarger, in points at 100 through 225 percent.
    for [factor, body, display, title, reading] in [
        [1., 9., 11.5, 10.5, 12.],
        [1.25, 11.25, 13.75, 12.75, 14.25],
        [1.5, 13.5, 16., 15., 16.5],
        [1.75, 15.75, 18.25, 17.25, 18.75],
        [2., 18., 20.5, 19.5, 21.],
        [2.25, 20.25, 22.75, 21.75, 23.25],
    ] {
        let _scope = TextSize::new(factor).dashboard();
        for role in Role::ALL {
            let expected = match role {
                Role::Display => display,
                Role::Title => title,
                Role::Figure | Role::Reading => reading,
                _ => body,
            };
            let actual = role.style(TextSize::default()).size * factor * 0.75;
            assert!(
                (actual - expected).abs() < 0.0001,
                "{factor} {role:?}: {actual} != {expected}"
            );
        }
    }
}

#[test]
fn the_screen_limits_text_once_and_dialog_sizes_are_scoped() {
    for (dpi, expected) in [(1., 1040. / 599.), (1.5, 1040. / (1.5 * 599.)), (2., 1.)] {
        let size = TextSize::new(2.25).fitting((1920. / dpi, 1040. / dpi), (816., 599.));
        assert!((size.factor() - expected).abs() < 0.000001);
    }
    assert_eq!(
        TextSize::new(2.25)
            .fitting((3840., 2080.), (816., 599.))
            .factor(),
        2.25
    );
    let factor = || DASHBOARD.get();
    assert_eq!(factor(), 1.);
    {
        let _outer = TextSize::new(1.5).dashboard();
        assert_eq!(factor(), 1.5);
        {
            let _inner = TextSize::new(1.5).dashboard();
            assert_eq!(factor(), 1.5);
        }
        assert_eq!(factor(), 1.5);
    }
    assert_eq!(factor(), 1.);
}
