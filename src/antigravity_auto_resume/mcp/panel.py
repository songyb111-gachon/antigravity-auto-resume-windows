"""The settings panel Antigravity renders inside the conversation.

One self-contained page: no network, no CDN, no framework, no fonts to fetch. A widget
that reaches for a script it cannot load is a blank rectangle, and this one has to work
on a machine whose whole point is that its network just failed.

It renders from the schema the tool returns rather than from a hardcoded list of
fields, so it shows exactly what the settings module defines - the same source the
standalone window and the command line render from.

The host API is feature-detected. Different hosts expose the widget bridge under
different names, and a version that assumed one of them would silently show a panel
whose Save button does nothing. When no bridge is found the page says so plainly and
falls back to being a readable summary, which is still worth showing.

v0.6.3 gave it the same visual language as the Dashboard and the notification-area popup
- soft cards on a warm canvas, a state that breathes while it is being watched - and the
continuation settings. Two things about those are structural rather than stylistic:

* **Custom message text is shown, never edited.** Whatever it says is later sent into the
  user's conversations when nobody is watching, so it is written in the Windows Dashboard
  and nowhere else. This page has no text field for it, and neither the Save request nor
  the Preview request can carry it - `editable()` and `previewArguments()` are the two
  gates, and the tests run both.
* **The Preview is the watcher's own text.** It asks `preview_recovery_message`, which
  builds the message with the function the watcher sends with. The page never assembles a
  continuation of its own.

v0.6.4 added the Theme setting and v0.6.6 the panel's own beside it, which the panel applies to
itself - Light or Dark stamp `data-theme` on the root, following Antigravity stamps nothing - and it
speaks a newly saved Interface language at once, from every language's words for this page,
which ship with it. An on/off setting is a switch when it turns something that runs on or
off and a check box when it picks items of a list, as in the Windows Dashboard. A switch or a
button at the right of a row is pinned to the row's bottom-right, beside the last line of the
text it belongs to, as it is in the window and the notification-area popup.

v0.6.5 made the last native piece its own: a select opened the browser's square, flat, system-blue
list, so a choice now opens the Dashboard's - a raised card of pill items, a WAI-ARIA combobox over
the select, which stays underneath as the value. Since v0.6.6 the scroll bar is ours too, either axis.
And controls move when they change, on brand's one time and one curve: a switch's knob glides and
its track cross-fades, a check box fades its fill and mark, a list rises into place - none of it
with less motion or in High Contrast, and a switch that asks first moves once it is answered.
It also shows the Antigravity Compatibility Registry as the Dashboard's Diagnostics page does, folded and
read-only (`renderCompatibility`): codes in, words out, and no way to refresh the data from here.
Its tiles - a waiting task, the master switch - stand on their cards as the popup's task tiles do
(`tile_elevation`), and a line of Korean breaks between words and one of Japanese between phrases.

v0.6.10 draws it in the stored Design - Soft, Classic or Plain - stamped on the root as the theme is,
with every design's properties in the stylesheet (`brand.css_design_blocks`) and its marks beside them
(`design_rules`); and it follows the product's own Reduce motion as well as the host's, the one thing
that holds its motion in any design. It draws in both and edits neither: both are the Dashboard's to
change, not Antigravity's (mcp.tools.PANEL_APPEARANCE).
"""
from __future__ import annotations

import json
from pathlib import Path
import re

from .. import brand, interface, l10n
from ..win import textsize, typeface

_ASSETS = Path(__file__).resolve().parent / "assets"


def _asset(name: str) -> str:
    """One of the panel's own files, read as the page has always carried it.

    Universal newlines, on purpose. `.gitattributes` checks every text file out with CRLF and
    the release archive packs it that way, so on an installed copy these two have CRLF on
    disk - while the page they are served in has always carried LF, and the replies Antigravity
    receives are held to the byte by `tests/golden/`. Opening these with `newline=""` would
    change what every installed copy serves and nothing that builds one.
    """
    return (_ASSETS / name).read_text(encoding="utf-8")


# The page is delivered as one resource, so the style lives in it. Every colour comes
# from the shared palette, which is what keeps this panel, the settings window and the
# icon the same product rather than three that happen to ship together. It is
# `mcp/assets/panel.css`, with @TOKEN@ wherever a value comes from `brand`; the
# substitutions are below.
_STYLE = _asset("panel.css")


def css_shadow(shadow) -> str:
    """One of brand's Shadows as CSS, word for word as brand.css_elevation writes it."""
    return "%s%s %s %s color-mix(in srgb, var(--%s) %d%%, transparent)" % (
        "inset " if shadow.inset else "", brand._css_length(shadow.dx), brand._css_length(shadow.dy),
        brand._css_length(shadow.blur), shadow.token.replace("_", "-"), int(round(shadow.alpha * 100)))


def tile_elevation(theme, design="soft") -> str:
    """`--elev-tile` for one theme: how a tile - a waiting task's row, the master switch's - stands on
    its card. It is the popup's raised task tile (popup.DEPTH), made of brand's recipes the same
    way: brand's control lift and, where brand's card has one (dark), the card's inset top light, the
    one-pixel edge a drop alone cannot give a tile on a dark card at this size. `none` in a design
    without depth, said outright: a list that began with an `--elev-control` of `none` is not CSS."""
    if not brand.design_depth(design):
        return "--elev-tile: none;"
    top_light = [shadow for shadow in brand.shadows("card", theme) if shadow.inset]
    return "--elev-tile: %s;" % ", ".join(["var(--elev-control)"] + [css_shadow(shadow) for shadow in top_light])


def design_rules() -> str:
    """The stylesheet's rules for the product's Reduce motion and for each design's marks, from brand.DESIGN
    (v0.6.10).

    Written from the table rather than per design, so a design whose row changes carries its rules with
    it. Every selector starts from the root's stamp - `data-motion="reduced"` for the product's own Reduce
    motion, or `data-design` - so none of them matches a page that is stamped with neither: Soft with its
    motion, and a watcher older than the setting. Reduce motion holds everything, in every design, and it
    is the only rule here that holds anything: since v0.6.11 no design holds motion of its own.
    """
    def roots(designs):
        return [':root[data-design="%s"]' % design for design in designs]

    held = ':root[data-motion="reduced"]'
    glowless = [held] + roots(design for design in brand.DESIGNS if not brand.design_glow(design))
    barred = roots(design for design in brand.DESIGNS if brand.design_accent_bar(design))
    return "\n".join([
        "%s { animation: none !important; transition: none !important; }"
        % ", ".join("%s %s" % (held, part) for part in ("*", "*::before", "*::after")),
        "%s { display: none; }" % ", ".join(root + " .halo::before" for root in glowless),
        "%s { box-shadow: inset %s 0 0 var(--accent); }" % (", ".join(root + " .card" for root in barred),
                                                            brand._css_length(brand.ACCENT_BAR)),
    ])


def right_to_left_rules() -> str:
    """The stylesheet's rules for a page written right to left (v0.6.11), under `:root[dir="rtl"]`.

    What the logical properties cannot turn by themselves: a padding brand writes with a wider side (a
    drop-down's field, room for its wedge; a tile's) has its sides swapped; a switch's knob travels the
    other way; a folded section's chevron points left, into the reading direction; Classic's accent bar is
    inside the right hairline; a person's own words - a name, a Custom message - are read in their own
    direction (first strong character), and an id is one left-to-right run. Nothing here matches a page in
    any other language, which is drawn exactly as it was.
    """
    root = ':root[dir="rtl"]'
    swapped = []
    for name, value in re.findall(r"--size-([a-z-]+-pad):\s*([^;]+);", brand.css_scale()):
        sides = value.split()
        if len(sides) == 4 and sides[1] != sides[3]:
            swapped.append("--size-%s: %s;" % (name, " ".join([sides[0], sides[3], sides[2], sides[1]])))
    barred = ['%s[data-design="%s"] .card' % (root, design) for design in brand.DESIGNS
              if brand.design_accent_bar(design)]
    rules = []
    if swapped:
        rules.append("%s { %s }" % (root, " ".join(swapped)))
    rules += [
        "%s input.switch:checked::before { transform: translateX(calc(-1 * var(--size-knob-travel))); }" % root,
        "%s details.fold:not([open]) > summary .chevron { transform: rotate(135deg); }" % root,
        "%s .prow-name, %s .stored-text { unicode-bidi: plaintext; }" % (root, root),
        "%s .mono { direction: ltr; unicode-bidi: isolate; }" % root,
    ]
    if barred:
        rules.append("%s { box-shadow: inset -%s 0 0 var(--accent); }" % (", ".join(barred),
                                                                        brand._css_length(brand.ACCENT_BAR)))
    return "\n".join(rules)


# Resolved once, at import: the palette is a build-time fact, not a per-request one. The lift
# of a surface is brand's SHADOWS written as CSS - the recipe the window and the popup paint
# from - so this page states no shadow of its own.
_STYLE = (_STYLE.replace("@LIGHT@", brand.css_variables(brand.LIGHT))
                .replace("@DARK@", brand.css_variables(brand.DARK))
                .replace("@ELEVATION_LIGHT@", brand.css_elevation("light"))
                .replace("@ELEVATION_DARK@", brand.css_elevation("dark"))
                .replace("@TILE_LIGHT@", tile_elevation("light"))
                .replace("@TILE_DARK@", tile_elevation("dark"))
                # v0.6.10: the designs, and what each moves.
                .replace("@DESIGNS@", brand.css_design_blocks(tile_elevation))
                .replace("@DESIGN_MOTION@", design_rules())
                .replace("@RIGHT_TO_LEFT@", right_to_left_rules())
                .replace("@SCALE@", brand.css_scale())
                .replace("@GLOW_KEYFRAMES@", brand.css_glow_keyframes())
                # The Automatic recovery tile's light: the same light, smaller (v0.6.10).
                .replace("@GLOW_MINI@", brand.css_glow_geometry(brand.STATUS_DOT["mini"]))
                # Where a drop-down's words start, in its field and in its list: the field's own padding.
                .replace("@SELECT_PAD_LEFT@", "%gpx" % brand.padding("select_pad")[3]))

# The script is `mcp/assets/panel.js`. `panel_keys()` below reads the keys out of it.
_SCRIPT = _asset("panel.js")


# Which catalog keys the script can ask for: every key it names, and every key under a prefix it
# completes at runtime (`t('reason.' + category)`, `S['field.' + name]`). Read from the script
# itself, so a word added to the page is a word every language ships with it; the tests hold the
# script to asking only in these two shapes.
_NAMED_KEY = re.compile(r"\b(?:t|fill|withLanguage)\(\s*'([a-z0-9_.]+)'\s*[,)]")
_KEY_PREFIX = re.compile(r"\b(?:t|fill)\(\s*'([a-z0-9_.]+\.)'\s*\+|\bS\['([a-z0-9_.]+\.)'\s*\+")


def panel_keys() -> tuple:
    """The keys the script names, and the prefixes it builds keys from: ``(names, prefixes)``."""
    names = frozenset(_NAMED_KEY.findall(_SCRIPT))
    prefixes = tuple(sorted({named or indexed for named, indexed in _KEY_PREFIX.findall(_SCRIPT)}))
    return names, prefixes


def panel_catalogs() -> dict:
    """Every offered language's words for this page, and only this page's (a HELD one is never spoken).

    So a language chosen in the panel is spoken as soon as the save is confirmed, rather than
    the next time Antigravity opens the panel. Each catalog is English with that language layered
    over it, exactly as `l10n.catalog` gives it to every other surface.
    """
    names, prefixes = panel_keys()
    return {locale: {key: text for key, text in l10n.catalog(locale).items()
                     if key in names or key.startswith(prefixes)}
            for locale in l10n.OFFERED}


# v0.6.11: what holds one line of words and so grows with them at a larger text size: a button, a field, a
# chip, a segment, a count and a callout's badge - and the line a control's words stand in (panel.css,
# --line-control).
TEXT_HOLDERS = ("button_height", "field_height", "chip_height", "segment_height", "count_height",
                "count_min_width", "callout_badge")
LINE_CONTROL = 20


def text_scale_style(text) -> str:
    """The panel at Windows' text size `text` (win/textsize.py, v0.6.11): a second stylesheet that makes the
    page's type (brand.TYPE_SCALE) and everything that holds one line of it that many times larger, so the
    words are Windows' size and nothing that holds them cuts them; every other line wraps, as it does in a
    narrow panel. "" at the usual size, so the page is served as it always was."""
    if isinstance(text, bool) or not isinstance(text, (int, float)) or text <= 1.0:
        return ""
    text = min(float(text), textsize.HIGHEST / 100.0)

    def length(value):
        return "%spx" % ("%.3f" % (value * text)).rstrip("0").rstrip(".")

    parts = ["--type-%s: %s;" % (name.replace("_", "-"), length(value)) for name, value in brand.TYPE_SCALE.items()]
    parts += ["--size-%s: %s;" % (name.replace("_", "-"), length(brand.LAYOUT[name])) for name in TEXT_HOLDERS]
    parts.append("--line-control: %s;" % length(LINE_CONTROL))
    return "<style>:root { %s }</style>" % " ".join(parts)


# The page's type stack (panel.css, --font): `system-ui` - Windows' UI font - first.
FONT_STACK = " ".join(re.search(r"--font:\s*([^;]+);", _STYLE).group(1).split())


def typeface_style(face) -> str:
    """v0.6.11: the offered languages Windows' UI font `face` cannot set whole, set in Segoe UI (win/typeface.py)
    as the Dashboard, the popup and the card set them - a rule on the page's language, so a language chosen in the
    panel is set in its face at once. "" when the UI font has every letter of every offered language - on every
    Windows whose UI font is Segoe UI - so the page is served as it always was."""
    whole = [locale for locale in l10n.OFFERED
             if typeface.face_for(face, typeface.letters(l10n.catalog(locale).values()), typeface.lacks) != face]
    if not whole:
        return ""
    return '<style>%s { --font: "%s", %s; }</style>' % (
        ", ".join(":root:lang(%s)" % locale for locale in whole), typeface.SEGOE, FONT_STACK)


def _script_json(value) -> str:
    return json.dumps(value, ensure_ascii=False, allow_nan=False).replace("<", "\\u003c")


def day_data(look) -> dict:
    """What the page draws a special day from: brand's one list of shapes."""
    return {"look": look, "ground": brand.DAY_LOOKS[look][2], "focus": brand.SCENE_FOCUS[look], "width": brand.SCENE_WIDTH,
            "height": brand.SCENE_HEIGHT, "fromTop": look in brand.SCENE_FROM_TOP, "elements": brand.scene_elements(look),
            # W2 (2026-11-17): the day across the header - its specks, band after band, and where the card's colour fades in.
            "specks": brand.speck_elements(look), "speckReach": [list(reach) for reach in brand.speck_reach(look)],
            "speckBand": brand.SPECK_BAND,
            "wide": {"gap": brand.WIDE["gap"], "fade": brand.WIDE["fade"]}}


def settings_page(data=None, theme=None, design=None, text=None, face=None, day=None) -> str:
    """The panel as one HTML document.

    ``data`` is only ever used for a preview: in Antigravity the values arrive from the tool
    result, so the served page carries no settings of its own and cannot go stale
    between being read and being shown.

    ``text`` is the text size to draw at (text_scale_style, v0.6.11): Windows' own, asked
    each time the page is served, unless one is given - as the documentation's capture
    gives 1, so its pictures do not depend on the machine that made them.

    ``face`` stands in Windows' UI font (typeface_style, v0.6.11), which is asked each time
    the page is served unless one is given.
    """
    # The vocabulary always ships, seed data or not. In Antigravity the values arrive from the
    # tool result, but the page still has to know what to call them - and the panel must
    # not choose the language for itself. A product that speaks Korean in its
    # notifications and English in its settings panel has picked the worst of both, so
    # the language is resolved once, in Python, and handed here - with every other
    # language's words for this page beside it, for the moment the stored choice changes.
    locale = interface.language()
    catalog = "<script>window.__ANTIGRAVITY_AUTO_RESUME_STRINGS__=%s;</script>" % _script_json(
        l10n.catalog(locale))
    # And which of them are written right to left (v0.6.11), so the page mirrors in one of them.
    catalogs = ("<script>window.__ANTIGRAVITY_AUTO_RESUME_LOCALE__=%s;"
                "window.__ANTIGRAVITY_AUTO_RESUME_CATALOGS__=%s;"
                "window.__ANTIGRAVITY_AUTO_RESUME_RTL__=%s;"
                "window.__ANTIGRAVITY_AUTO_RESUME_SWEEP__=%s;</script>"
                % (_script_json(locale), _script_json(panel_catalogs()), _script_json(sorted(l10n.RIGHT_TO_LEFT)),
                   _script_json({"presses": brand.PRESSES, "sweep": brand.SWEEP, "head": brand.ICON_ACCENT})))
    if day is not None:
        catalogs += "<script>window.__ANTIGRAVITY_AUTO_RESUME_DAY__=%s;</script>" % _script_json(day_data(day))
    seed = ""
    if data is not None:
        seed = "<script>window.__ANTIGRAVITY_AUTO_RESUME__=%s;</script>" % _script_json(data)
    # `theme` pins the colour scheme instead of following the host or the stored Theme.
    # Antigravity never passes it - inside Antigravity the panel follows its own theme, or the Theme's
    # while that is Same as Theme, or the host - and the documentation capture does, because a
    # screenshot whose theme depends on whichever machine ran the build is not a
    # deterministic artefact. `data-theme-pinned` tells the script to leave it alone.
    root = ("<html>" if theme not in ("light", "dark")
            else '<html data-theme="%s" data-theme-pinned="">' % theme)
    # `design` pins the design the same way (v0.6.10): Soft is no stamp, as it is when the script
    # stamps from the stored design, and `data-design-pinned` tells the script to leave it alone.
    if design in brand.DESIGNS:
        stamp = "" if design == brand.DEFAULT_DESIGN else ' data-design="%s"' % design
        root = root[:-1] + stamp + ' data-design-pinned="">'
    return (
        "<!doctype html>" + root + "<head><meta charset=\"utf-8\">"
        "<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">"
        "<title>Antigravity Auto Resume</title><style>%s</style>%s%s</head>"
        "<body><div id=\"root\"></div>%s%s%s<script>%s</script></body></html>"
        % (_STYLE, text_scale_style(textsize.read() if text is None else text),
           typeface_style(typeface.ui_face() if face is None else face), catalog, catalogs, seed, _SCRIPT))
