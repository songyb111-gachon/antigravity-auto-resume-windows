"""The one place a colour is decided.

Five surfaces used to carry their own copies of the palette - the plugin manifest, the
Codex panel's stylesheet, the settings window's C# literals, the icon renderer and the
documentation. Five copies is five chances to drift, and they had already drifted: the
manifest's brand colour and the panel's accent agreed, and neither agreed with the icon.

So the palette lives here, in the package, and everything else is generated from it or
tested against it. The C# window cannot import Python, so its colours are *generated*
into `gui/Brand.cs` and a test regenerates and compares. Everything else imports.

## The idea

The product waits, and then it acts. That is the whole behaviour, so it is the whole
palette: deep blue at rest, cyan at the moment it does something. The ramp is not
decoration, it is the state model - a reader who learns that bright means active has
learned what the tool does.

## Reading the tokens

`LIGHT` and `DARK` hold the same key set, so a surface themes by swapping one for the
other. `RAMP` is the identity: the app icon's ring colours in the ring's order, which every
token takes its hue from and any promotional surface draws from; it does not change with the theme, because a brand mark that changes
colour with the operating system is not a brand mark.

`active` is a **fill-only** token: 2.7:1 against white, fine for a dot and not for text.
`accent` is the token for anything a person reads - 6.8:1 on white, 6.2:1 on the dark
surface - and text drawn *on* it takes `on_accent`, which differs between the themes.

## Two themes, three surfaces (v0.6.4)

The window, the popup and the panel all have both themes, and the panel in dark is the
reference. Every theme-dependent value is reachable by theme name - `palette(theme)`,
`shadows(recipe, theme)`, `card_ground(theme)`, `status_colour(state, theme)`,
`check_box(checked, enabled, theme)` - and the window gets the dark half generated as
`Brand.Dark`. Which theme is in effect is the surfaces' business; High Contrast replaces both.

## Three designs (v0.6.10)

The Design setting - Soft, Classic, Plain - is independent of the theme, so each design comes in
light and dark: `palette(theme, design)`, and every function above that takes a theme takes `design`
too, defaulting to Soft, which draws exactly what it drew before. `design` says what else each one
changes; High Contrast replaces every design.

v0.6.10-alpha: nine files, in the order they are imported below, which is their dependency
order - each uses only what is above it. v0.6.10 added the tenth, `design`.

    colour      arithmetic on #RRGGBB, and nothing that decides a colour
    tokens      the identity ramp, the one brand colour, the two themes and each design's colours
    scale       sizes, type and the panel's layout: what is not colour and does not move
    design      the three designs: depth, glow, the accent bar and the radii of each
    motion      how long a change takes, and the one curve it takes it on
    elevation   the shadow recipes, and what a shadow does to a pixel
    checkbox    the check box and its tick
    light       the status light, frame by frame
    mark        the mark's own colours, its geometry, and its rasteriser
    css         everything that writes CSS, and nothing that decides a value

Three private names are re-exported on purpose, because something outside reads each of them
and each would be silent if it stopped: `_breath` (the icon's frames, behind an `except`),
`_css_length` (the panel's stylesheet, built at import behind another) and `_bezier` (the
suite's own check that `ease` is the curve it claims).
"""
from __future__ import annotations

from .colour import brighten, contrast, luminance, mix, rgb  # noqa: F401
from .tokens import (BRAND,
                     CLASSIC_DARK,
                     CLASSIC_LIGHT,
                     DARK,
                     DESIGNS,
                     DESIGN_TOKENS,
                     LIGHT,
                     PLAIN_DARK,
                     PLAIN_LIGHT,
                     RAMP,
                     THEMES,
                     design_name,
                     palette,
                     theme_name)  # noqa: F401
from .scale import (CAPTION_STROKE,
                    LAYOUT,
                    LINE_HEIGHT,
                    RADII,
                    SPACING,
                    TYPE,
                    TYPE_ROLES,
                    TYPE_SCALE,
                    WINDOW_SQUIRCLE,
                    padding)  # noqa: F401
from .design import (ACCENT_BAR,
                     DEFAULT_DESIGN,
                     DESIGN,
                     DESIGN_RADII,
                     design_accent_bar,
                     design_depth,
                     design_glow,
                     design_radii)  # noqa: F401
from .motion import MOTION, _bezier, ease  # noqa: F401
from .days import (DAY_LOOKS, FIXED_DAYS, LUNAR_DAYS, MOTIF_LEAST, SCENE_FOCUS, SCENE_FROM_TOP, SCENE_HEIGHT, SCENE_WIDTH, day_look,  # noqa: F401
                   day_look_at, mark_colour, element_at, scene_elements, scene_frame, scene_text, mark_text, PRESSES, SWEEP, PressRun, sweep_at,
                   SPECK_BAND, WIDE, day_band, speck_elements, speck_frame, speck_reach, speck_text)
from .elevation import (CARD_LIFT,
                        SHADOWS,
                        Shadow,
                        card_ground,
                        elevation_colour,
                        reach,
                        shadow_alpha,
                        shadow_offset,
                        shadows)  # noqa: F401
from .checkbox import (CHECKBOX,
                       CHECKBOX_SYSTEM,
                       CHECK_MARK,
                       SYSTEM_CSS,
                       check_box,
                       check_box_state,
                       check_box_system,
                       check_mark,
                       check_mark_outline,
                       css_system)  # noqa: F401
from .light import (GLOW,
                    GLOW_BREATHES,
                    STATUS_DOT,
                    STATUS_FILL,
                    STATUS_SYSTEM,
                    _breath,
                    glow,
                    glow_extent,
                    glow_floor,
                    glow_moves,
                    glow_phase,
                    glow_radius,
                    glow_reach,
                    glow_stops,
                    status_colour,
                    status_fill,
                    status_system)  # noqa: F401
from .mark import (ICON_ACCENT,
                   ICON_BOTTOM,
                   ICON_MARK,
                   ICON_RIM,
                   ICON_RING_STOPS,
                   ICON_SHAPE,
                   ICON_SUPERSAMPLE,
                   ICON_TOP,
                   icon_head_box,
                   icon_head_centre,
                   icon_pixel,
                   icon_render,
                   icon_ring_arc,
                   icon_ring_colour,
                   icon_rounded_square,
                   icon_samples,
                   icon_tile_rim)  # noqa: F401
from .css import (GLOW_STOPS,
                  _css_length,
                  css_check_box,
                  css_design_blocks,
                  css_ease,
                  css_elevation,
                  css_glow_geometry,
                  css_glow_keyframes,
                  css_scale,
                  css_variables)  # noqa: F401
