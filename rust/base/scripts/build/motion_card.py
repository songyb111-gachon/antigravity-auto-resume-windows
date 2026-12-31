"""The notification card in a motion picture: its own paint at a pinned moment, laid on the canvas offscreen.

The card already draws itself offscreen: `Card(..., windows=False)` keeps its body and its floating shadow as two
premultiplied bitmaps (`_Layer(None)`) and `paint(now_ms)` fills them for any moment of its entrance - alpha, the
rise toward the taskbar, the scale and the shadow's depth all from notice_card's own motion. What a layered window
does with them on a real desktop - UpdateLayeredWindow, each layer at the frame's alpha over whatever is beneath - is
`lay` here, in integers, so that at full alpha it is exactly make_screenshots' `_over`: the settled card on the
canvas is the README card's own picture (`_SettledCard.at(0)`), byte for byte. On a clear canvas (RGBA, straight
alpha: the maintainer, 2026-11-16 - on a desktop the card floats with only its own shadow) the two layers are laid over
nothing in premultiplied BGRA, as the still does, and that is what is put on the canvas (`lay_clear`).

The card is placed as the stack places it (`notice_card.stack_positions`): above the taskbar strip, beside the tray
icon, the gap the stack keeps. Its light breathes on the picture's clock as it does on a desktop: held at the moment
the card came while it enters, the card's own `_draw_light` at the frame's moment once it stands still, and still
again from the moment it begins to leave. Its hover and pressed faces are the card's own (`hover`, `pressed`,
`redraw`), and the button a plan points at is named by what its link does (`card.open` is "Open Dashboard").
"""
from __future__ import annotations

from pathlib import Path
import re
import sys
from typing import NamedTuple

ROOT = Path(__file__).resolve().parents[2]
for _path in (str(ROOT / "src"), str(ROOT / "scripts" / "build")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

# A card that is never told to leave holds for as long as a picture can be.
FOREVER_MS = 10.0 ** 12


class Layer(NamedTuple):
    """A premultiplied BGRA bitmap and where its top-left goes on the canvas."""
    pixels: bytes
    width: int
    height: int
    left: int
    top: int


class Drawn(NamedTuple):
    """The card at one moment: its shadow and its body, and the alpha the whole card is shown at."""
    alpha: float
    shadow: Layer
    body: Layer
    frame: tuple


def lay(canvas: bytearray, canvas_width: int, canvas_height: int, layer: Layer, alpha: float = 1.0) -> None:
    """`layer` over the opaque RGB `canvas` at the layer's place, as a layered window at `alpha` is shown over what
    is beneath it: each premultiplied channel and its coverage scaled by alpha, then source-over. At alpha 1 this is
    make_screenshots._over to the byte. What falls outside the canvas is cut off."""
    level = max(0, min(255, int(round(alpha * 255))))
    if level == 0:
        return
    pixels, width = layer.pixels, layer.width
    for y in range(layer.height):
        row_y = layer.top + y
        if row_y < 0 or row_y >= canvas_height:
            continue
        start = max(0, -layer.left)
        stop = min(width, canvas_width - layer.left)
        if start >= stop:
            continue
        source = (y * width) * 4
        base = (row_y * canvas_width + layer.left) * 3
        for x in range(start, stop):
            at = source + x * 4
            cover = pixels[at + 3]
            if cover == 0:
                continue
            blue, green, red = pixels[at], pixels[at + 1], pixels[at + 2]
            if level != 255:
                cover = (cover * level + 127) // 255
                blue, green, red = ((blue * level + 127) // 255, (green * level + 127) // 255,
                                    (red * level + 127) // 255)
            target = base + x * 3
            if cover == 255:
                canvas[target] = red
                canvas[target + 1] = green
                canvas[target + 2] = blue
                continue
            keep = 255 - cover
            canvas[target] = min(255, red + (canvas[target] * keep + 127) // 255)
            canvas[target + 1] = min(255, green + (canvas[target + 1] * keep + 127) // 255)
            canvas[target + 2] = min(255, blue + (canvas[target + 2] * keep + 127) // 255)


def lay_clear(canvas: bytearray, canvas_width: int, canvas_height: int, layers, alpha: float = 1.0) -> None:
    """`layers` (shadow first, then body) laid over the RGBA `canvas` with straight alpha, each at `alpha`.

    They are laid on each other first, in premultiplied BGRA over nothing, exactly as make_screenshots' `_over` lays
    the still's - so the settled card on a clear canvas is the clear still's pixels to the byte - and the result is
    then laid over the canvas: wholly clear where the canvas is, the straight colour of the card and of the shadow's
    soft edge where it is.

    Row by row, each row's pixels made once for what it is made from (`laid_row`, `_ROWS`): a card that stands still
    makes the same rows frame after frame - only its light's band moves - and a row in Python costs a millisecond or
    more (a card picture spent 299 of its 324 s here, v0.6.27). The same bytes as laying the whole layers on a whole
    stack and unpremultiplying it row by row (make_screenshots `_over`, `unpremultiply`): tests/test_motion_card_fast.py
    holds the two to each other."""
    level = max(0, min(255, int(round(alpha * 255))))
    if level == 0:
        return
    placed = []
    left, top, right, bottom = canvas_width, canvas_height, 0, 0
    for layer in layers:
        pixels, width = layer.pixels, layer.width
        x0, y0 = max(0, layer.left), max(0, layer.top)
        x1, y1 = min(canvas_width, layer.left + width), min(canvas_height, layer.top + layer.height)
        if x0 >= x1 or y0 >= y1:
            continue
        if level != 255:
            pixels = pixels.translate(_scaled(level))
        placed.append((pixels, width, layer.left, layer.top, x0, y0, x1, y1))
        left, top, right, bottom = min(left, x0), min(top, y0), max(right, x1), max(bottom, y1)
    wide = right - left
    for y in range(top, bottom):
        pieces = tuple(((x0 - left) * 4, bytes(pixels[((y - layer_top) * width + x0 - layer_left) * 4:
                                                     ((y - layer_top) * width + x1 - layer_left) * 4]))
                       for pixels, width, layer_left, layer_top, x0, y0, x1, y1 in placed if y0 <= y < y1)
        start = (y * canvas_width + left) * 4
        under = bytes(canvas[start:start + wide * 4])
        row = laid_row(wide, pieces, under)
        if row is not None:
            canvas[start:start + wide * 4] = row


# The rows `lay_clear` has made, by what each is made from - {(width, pieces, under or None): row or None} - up to
# ROWS_HELD of them (about 12 KB each) before they are let go.
ROWS_HELD = 4096
_ROWS: dict = {}
# Runs of covered pixels, and of partly covered ones, in a row's coverage bytes.
_RUNS = re.compile(b"\xff+|[\x01-\xfe]+")
_PARTLY = re.compile(b"[\x01-\xfe]+")
# min(255, n) for every sum of two bytes.
_CLAMP = bytes(min(255, value) for value in range(511))
_TABLES: dict = {}


def _scaled(level: int) -> bytes:
    """Each byte scaled by `level`/255, rounded: a layer's pixels at the frame's alpha."""
    key = ("scaled", level)
    if key not in _TABLES:
        _TABLES[key] = bytes((value * level + 127) // 255 for value in range(256))
    return _TABLES[key]


def _kept(keep: int) -> bytes:
    """What is left of each byte under a pixel that lets `keep`/255 through: (value * keep + 127) // 255."""
    key = ("kept", keep)
    if key not in _TABLES:
        _TABLES[key] = bytes((value * keep + 127) // 255 for value in range(256))
    return _TABLES[key]


def _divided(cover: int) -> bytes:
    """Each premultiplied byte of a pixel `cover`/255 covered, made straight: min(255, (v * 255 + cover // 2) // cover)."""
    key = ("divided", cover)
    if key not in _TABLES:
        _TABLES[key] = bytes(min(255, (value * 255 + cover // 2) // cover) for value in range(256))
    return _TABLES[key]


def over_row(ground: bytearray, at: int, row: bytes) -> None:
    """Premultiplied BGRA `row` over the premultiplied BGRA `ground` from byte `at`: make_screenshots `_over` on one
    row - a covered pixel replaces, a clear one is skipped, every channel of a partly covered one is source-over'd."""
    alphas = row[3::4]
    for run in _RUNS.finditer(alphas):
        first, last = run.start(), run.end()
        if alphas[first] == 255:
            ground[at + first * 4:at + last * 4] = row[first * 4:last * 4]
            continue
        for x in range(first, last):
            source, target = x * 4, at + x * 4
            kept = _kept(255 - alphas[x])
            ground[target] = _CLAMP[row[source] + kept[ground[target]]]
            ground[target + 1] = _CLAMP[row[source + 1] + kept[ground[target + 1]]]
            ground[target + 2] = _CLAMP[row[source + 2] + kept[ground[target + 2]]]
            ground[target + 3] = _CLAMP[row[source + 3] + kept[ground[target + 3]]]


def straight_row(source: bytes) -> bytes:
    """Premultiplied BGRA as RGBA with straight alpha: make_screenshots `unpremultiply`, interleaved again."""
    row = bytearray(len(source))
    row[0::4], row[1::4], row[2::4], row[3::4] = source[2::4], source[1::4], source[0::4], source[3::4]
    alphas = source[3::4]
    for run in _PARTLY.finditer(alphas):
        for x in range(run.start(), run.end()):
            divided, at = _divided(alphas[x]), x * 4
            row[at] = divided[row[at]]
            row[at + 1] = divided[row[at + 1]]
            row[at + 2] = divided[row[at + 2]]
    return bytes(row)


# The straight rows `clear_rgba` has made, by the premultiplied row each was made from, up to ROWS_HELD of them.
_STRAIGHT: dict = {}


def clear_rgba(bgra: bytes, width: int) -> bytes:
    """make_screenshots `clear_rgba` - premultiplied BGRA as RGBA with straight alpha - row by row, each row made once
    for its bytes: the popup's and the hover card's pictures (scripts/build/motion_popup.py, motion_tip.py) change only where
    their light or a face moved, and their shadows' soft rows cost the most to divide."""
    size = width * 4
    rows = []
    for start in range(0, len(bgra), size):
        source = bytes(bgra[start:start + size])
        row = _STRAIGHT.get(source)
        if row is None:
            row = straight_row(source)
            if len(_STRAIGHT) >= ROWS_HELD:
                _STRAIGHT.clear()
            _STRAIGHT[source] = row
        rows.append(row)
    return b"".join(rows)


def laid_row(width: int, pieces: tuple, under: bytes) -> bytes | None:
    """One row of `lay_clear`, `width` pixels: `pieces` ((byte offset, premultiplied BGRA), shadow first) laid on
    each other over nothing, then over `under`, the canvas's row - the row to put in its place, or None where the
    layers cover nothing of it. Made once for what it is made from (`_ROWS`)."""
    clear = under[3::4].count(0) == width
    key = (width, pieces, None if clear else under)
    if key in _ROWS:
        return _ROWS[key]
    source = bytearray(width * 4)
    for at, piece in pieces:
        over_row(source, at, piece)
    if source[3::4].count(0) == width:
        made = None
    elif clear:
        made = straight_row(bytes(source))
    else:
        made = bytearray(under)
        for x in range(width):
            at = x * 4
            blue, green, red, cover = source[at:at + 4]
            if cover == 0:
                continue
            keep = 255 - cover
            held = under[at + 3]
            total = cover + (held * keep + 127) // 255
            for channel, colour in enumerate((red, green, blue)):
                laid = colour + ((under[at + channel] * held + 127) // 255 * keep + 127) // 255
                made[at + channel] = min(255, (laid * 255 + total // 2) // total)
            made[at + 3] = total
        made = bytes(made)
    if len(_ROWS) >= ROWS_HELD:
        _ROWS.clear()
    _ROWS[key] = made
    return made


class CardFrames:
    """One card, for one picture: `drawn(t, born, ...)` is the card at moment `t` of a life that began at `born`.

    `work` and `monitor` are the canvas's work area and whole area, (left, top, right, bottom) in its pixels, and
    `anchor` the tray icon's rectangle the card stands beside; `scale` its size (1.5 beside a window pictured at
    150 %). The worker shares one pinned Rust session with the other surfaces. Close the card when done."""

    def __init__(self, locale: str, *, scale: float, work, monitor, anchor=None, theme: str = "light",
                 design: str | None = None, render=None):
        import make_screenshots
        from codex_auto_resume import brand
        if render is None:
            render = make_screenshots.surface_session()
        self.card = None
        self.scale = scale
        where = {"dpi": int(round(96 * scale)), "work": (0, 0, 0, 0), "monitor": (0, 0, 0, 0), "anchor": None}
        drawn = {"theme": theme, "design": design or brand.DEFAULT_DESIGN, "contrast": False, "reduced": False}
        self._pinned = make_screenshots.pinned_face      # the stills' face (F1)

        try:
            with self._pinned():
                self.card = render.card(make_screenshots.card_notice(locale), now_ms=0, where=where, drawn=drawn,
                                        hold=make_screenshots._NoStack().hold())
        except BaseException:
            self.close()
            raise
        self.place = self.position(work, monitor, anchor)
        self._face = (None, None)
        self._light = None

    def position(self, work, monitor, anchor) -> tuple:
        """Where the settled card's top-left stands: the newest card's place in the stack."""
        from codex_auto_resume import brand, notice_card
        gap = int(round(brand.SPACING["m"] * self.scale))
        positions, edge = notice_card.stack_positions([self.card.size], tuple(work), tuple(monitor),
                                                      tuple(anchor) if anchor else None, gap=gap, spacing=gap)
        if not positions:
            raise ValueError("the canvas's work area has no room for the card")
        self.card.edge = edge
        return positions[0]

    def target(self, verb: str):
        """The card's button whose link does `verb` (`open` for Open Dashboard): its target as the card names it."""
        for action in self.card.vm["actions"]:
            name = action["uri"].split(":", 1)[-1].split("?", 1)[0]
            if name == verb:
                return action["target"]
        raise KeyError("the card has no button that does %r" % verb)

    def button(self, verb: str) -> tuple:
        """(left, top, right, bottom) of that button on the canvas, the card at rest."""
        wanted = self.target(verb)
        for target, rect in self.card.plan["targets"]:
            if target == wanted:
                x, y = self.place
                return rect[0] + x, rect[1] + y, rect[2] + x, rect[3] + y
        raise KeyError("the card's layout has no button %r" % (wanted,))

    def drawn(self, t: float, born: float, *, hover=None, pressed=None, leave=None, light=None) -> Drawn | None:
        """The card at `t`, born at `born`, leaving from `leave` (or not), with `hover` / `pressed` naming a button by
        its verb; None once it has gone. `light` pins the moment its light is drawn at, for a test."""
        with self._pinned():
            return self._drawn(t, born, hover=hover, pressed=pressed, leave=leave, light=light)

    def _drawn(self, t, born, *, hover, pressed, leave, light):
        from codex_auto_resume import notice_card
        card = self.card
        motion = notice_card.CardMotion(born, hold_ms=FOREVER_MS)
        motion.move_to(born, self.place)
        if leave is not None:
            motion.retire(leave)
        card.follow(motion, born, FOREVER_MS, self.place, leave)
        entering = t - born < notice_card.ENTRANCE_MS
        if light is None:
            light = born if entering else (t if leave is None else max(born + notice_card.ENTRANCE_MS,
                                                                        min(t, leave)))
        face = (self.target(hover) if hover else None, self.target(pressed) if pressed else None)
        if face != self._face:
            # The pointer came onto a button or pressed it: the card draws its face again, with its light where
            # the breath is (Card.redraw).
            card.hover, card.pressed = face
            card._breathed = light
            card.redraw()
            self._face, self._light = face, light - born
        elif light - born != self._light:
            card._draw_light(light)
            self._light = light - born
        painted = card.paint(t)
        frame = painted["frame"]
        if motion.gone:
            return None
        width, height = card.size
        margin = card.margin
        body = Layer(card.body.pixels(), width, height, painted["x"], painted["y"])
        shadow = Layer(card.shadow.pixels(), width + 2 * margin, height + 2 * margin,
                       painted["x"] - margin, painted["y"] - margin)
        return Drawn(frame.alpha, shadow, body, tuple(frame))

    def lay_on(self, canvas: bytearray, width: int, height: int, drawn: Drawn) -> None:
        """The card's two layers over `canvas`, as the stack shows them: the shadow, then the body, each at the
        frame's alpha. A canvas of four bytes a pixel is a clear one (`lay_clear`)."""
        if drawn is None:
            return
        if len(canvas) == width * height * 4:
            lay_clear(canvas, width, height, (drawn.shadow, drawn.body) if self.card.margin else (drawn.body,),
                      drawn.alpha)
            return
        if self.card.margin:
            lay(canvas, width, height, drawn.shadow, drawn.alpha)
        lay(canvas, width, height, drawn.body, drawn.alpha)

    def close(self) -> None:
        if self.card is not None:
            self.card.close()
            self.card = None
