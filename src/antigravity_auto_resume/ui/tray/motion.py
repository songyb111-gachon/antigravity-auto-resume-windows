"""What the icon does while it is watched: the states it moves in, and every frame of them.

The arithmetic and the pixels both, because the documentation's picture builder treats them
as one thing - `build/make_screenshots.py` hashes this group by name to decide whether the
icon's GIF has to be drawn again, and parting the table from the composition would part that
key from what it is a key for.

Pure but for one question put to the popup: whether it is asking for attention.
"""
from __future__ import annotations

import math
import time

from ... import brand



# ------------------------------------------------------------------------ the icon's motion
# The icon does not copy the windows' six-state status light: sixteen pixels across and glanced at, it speaks
# a smaller language, and the distinctions it drops - waiting, checking, monitoring - are ones nobody acts on:
#
#   watching    the watcher runs with recovery on: a loop of five of brand's monitoring breaths (22 s) - three
#               breaths of the head, then a sweep out and back in the last two, at full brightness;
#   recovering  a continuation is being sent or is running in Codex: the head sweeps out and back
#               over and over, at twice the speed, at full brightness and never breathing;
#   idle        paused: the head is grey (brand's `idle` fill) and still;
#   attention   needs a person: amber, breathing in its place on brand's attention rhythm (5.6 s), the slowest
#               breath there is, for as long as it lasts;
#   failed      a failure: the danger colour, sweeping out and back like recovering but twice as quickly - a sweep
#               every 1.98 s - and blinking as it goes, on the red light's own 1.2 s breath, for as long as it lasts:
#               the one state whose head breathes while it travels (the user: "실패시에는 깜빡이면서 움직이면
#               좋겠는데"); watching and recovering keep v0.6.5's rule below. The two keep different time, neither
#               a whole number of the other ("달라야해 / 같으면 안 예뻐"): they meet again only every 39.6 s.
#
# Until v0.6.8 attention and a failure pulsed once and held. The user: "빨간 상태등일 때도 상태등이 움직이게
# 해줘", then "확인필요는 천천히 계속 부드럽게 깜빡이고, 실패는 빠르게 움직이는거도 필요해" - and, asked which,
# that a failure's head moves quickly too, not only its light.
#
# The user, on a first cut that breathed under a turn every thirty seconds: "회전할 땐 안 깜빡이게 해 / 회전하는
# 시간도 깜빡임 시간의 배수에 맞춰서 둘이 안 겹치게", and "시계가 나을거 같아서". So the head never breathes while it
# travels, its slot is a whole number of breaths and both its ends are at full brightness - every hand-over is
# there, with no jump - and it leaves its place clockwise, along the white stroke only, never crossing the gap.
#
# The sweeping mark is the mark's own head running along its own ring - "the ring is the wait, the gap is the
# interruption, the head is the moment it resumes" - so the motion adds no shape and no colour, and breathing is the
# head's brightness: no room for a halo here. The shape and the taskbar handling are as ever, and since v0.6.8 no
# badge sits on top: the head is the only thing that says the state, on the tray as on the taskbar button.
#
# Of brand.GLOW the icon reads three rhythms and nothing else: monitoring_ms (watching's breath, and so every slot
# of its loop and of recovering's and a failure's sweeps), attention_ms (attention's breath) and failed_ms (the blink
# a failure's head keeps as it sweeps). Its own numbers are
# ICON_MOTION's, not in brand.GLOW, every key of which is the windows' status light's; the taskbar button reads them from Brand.Mark.
ICON_STATES = ("watching", "recovering", "idle", "attention", "failed")
# The icon's state as a brand status-light state: its colour and its rhythm. Every value is a
# key of brand.STATUS_FILL; anything unknown is idle grey, as brand.status_fill is.
ICON_BRAND_STATE = {"watching": "monitoring", "recovering": "recovering", "idle": "idle",
                    "attention": "attention", "failed": "failed"}
# The icon's state for each status-light word: the popup's for a snapshot (icon_state), and the same word for what
# the settings window read, for its taskbar button (SettingsForm.TrayActivity, Brand.Mark.IconState). Else idle.
ICON_FOR_LIGHT = {"monitoring": "watching", "waiting": "watching", "checking": "watching", "recovering": "recovering",
                  "paused": "idle", "idle": "idle", "attention": "attention", "failed": "failed"}
# The states whose head breathes in its place, and the brand.GLOW rhythm each breathes on.
ICON_BREATHS = {"watching": "monitoring_ms", "attention": "attention_ms"}
# The states whose head sweeps: watching between its breaths, recovering and a failure all the time.
ICON_SWEEPS = ("watching", "recovering", "failed")
# The one state whose head breathes as it sweeps, and the rhythm: a failure blinks on the red light's own breath.
ICON_TRAVEL_BREATHS = {"failed": "failed_ms"}
ICON_MOTION = {
    # watching: `breaths` breaths of the head, then a sweep in a slot of `sweep_breaths` of them - `sweep_out` of
    # that slot going out, as much coming back, `sweep_hold` of it held at the far end and the rest of it at home.
    # Recovering sweeps the same shape in one breath, then rests `recover_rest` of one at home: a sweep every 3.96 s.
    # A failure sweeps recovering's shape in `failed_slot` of a breath: twice as quickly, a sweep every 1.98 s.
    "breaths": 3, "sweep_breaths": 2, "sweep_out": 0.4, "sweep_hold": 0.025, "recover_rest": 0.075,
    "failed_slot": 0.5,
    # Every frame shown costs explorer.exe a redraw: the rates that looked smooth for the least of it (measured),
    # each just inside a whole number of Windows' 15.625 ms timer ticks, which a timer waits for at the least.
    "breathe_frame_ms": 156,  # ten ticks: about six frames a second while it breathes...
    "turn_frame_ms": 62,      # ...four, sixteen, while it travels: about one frame a position at that speed
    "positions": 24,          # head positions round the ring, fifteen degrees apart
    # The notification-area icon's own finer steps (v0.6.16): it is redrawn for every frame it is sent, and
    # watching's slow sweep in 15 degree steps on a 62 ms timer moved about eight times a second, a pixel at a
    # time, at uneven intervals - "너무 끊겨보여". So the icon in the notification area splits each position into
    # `tray_fine` steps of the same drawing - every `tray_fine`th of them is a position's frame, pixel for pixel -
    # and runs watching's sweep at `glide_frame_ms`, two ticks; recovering's and a failure's quick sweeps keep
    # turn_frame_ms and so what explorer.exe pays for them. The taskbar button (Brand.Mark), which Windows
    # redraws no more than about eight times a second whatever it is sent (measured, v0.6.5), keeps `positions`.
    "tray_fine": 4,
    "glide_frame_ms": 31,
    "levels": 24,             # the breath's brightness steps: a tint of the head, never a stored frame
    "dim": 0.6,               # the breath's low, toward the badge: deeper than the light since v0.6.6 softened it
    "build_budget_ms": 2000,  # a frame table that takes longer than this is not used
    "cache": 256,             # composed frames kept, per table
}
ICON_SWEEP = (brand.ICON_SHAPE["arc_end"] - brand.ICON_SHAPE["arc_start"]) % 360.0   # the stroke, in degrees
# The tile colour the breath dims the head toward.
ICON_DIM_TOWARD = brand.ICON_BOTTOM
# The head's colour in the states that recolour it. On the light white tile, idle uses dark's slate grey and
# attention/danger use light's high-contrast amber and red.
ICON_HEAD_PALETTE = {"idle": "dark", "attention": "light", "danger": "light"}


def icon_state(snapshot, *, attention=False, failed=False) -> str:
    """The icon's state from the tick's snapshot: one of ICON_STATES, ICON_FOR_LIGHT of the popup's word.

    `attention` is the open popup's word (it says nothing can recover until a person acts);
    `failed` is a failure the watcher reports. Neither is ever inferred here.
    """
    if failed:
        return "failed"
    from .. import popup as tray_popup
    word = tray_popup.snapshot_activity(snapshot, time.time(), attention=attention)
    return ICON_FOR_LIGHT.get(word, "idle")


def icon_brand_state(state) -> str:
    """The brand status-light state an icon state is drawn as; anything unknown is idle."""
    return ICON_BRAND_STATE.get(state, "idle")


def icon_position_angle(position: int, fine: int = 1) -> float:
    """Head angle in degrees clockwise round the ring for `position` at `fine` granularity."""
    positions = ICON_MOTION["positions"] * int(fine)
    return brand.ICON_SHAPE["arc_end"] - 360.0 * (int(position) % positions) / positions


def icon_head_colour(state, angle: float | None = None) -> tuple:
    """The head's full colour in a state, as (red, green, blue).

    Running states follow the ring's 4-colour gradient at `angle` (resting at arc_end when None),
    so the icon at rest matches the static icon and glides through the ring's colours as it moves;
    non-running states keep their fixed semantic status colour (ICON_HEAD_PALETTE says which palette).
    """
    token = brand.status_fill(icon_brand_state(state))
    if token == "active":
        return brand.icon_ring_colour(brand.ICON_SHAPE["arc_end"] if angle is None else angle)
    return brand.rgb(brand.palette(ICON_HEAD_PALETTE.get(token, "light"))[token])


def icon_level_colour(colour, level) -> tuple:
    """The head's colour at breathing `level`: the top level is `colour`, the lowest is dimmed
    ICON_MOTION dim of the way toward the badge's deep blue."""
    top = ICON_MOTION["levels"] - 1
    level = max(0, min(top, int(level)))
    amount = ICON_MOTION["dim"] * (top - level) / float(top)
    target = brand.rgb(ICON_DIM_TOWARD)
    return tuple(int(math.floor(one + (other - one) * amount + 0.5)) for one, other in zip(colour, target))


def _breath_level(elapsed_ms, cycle_ms) -> int:
    """Full brightness at the start of a cycle, dimmest halfway, full again: brand's raised cosine
    turned round, so every breath starts and ends on the icon as it always looked."""
    top = ICON_MOTION["levels"] - 1
    return int(round(top * (1.0 - brand._breath(elapsed_ms, cycle_ms))))


def icon_turn(state, elapsed_ms) -> float:
    """How far along the stroke the head has swept from its place, clockwise, in degrees, or None when the state is
    not sweeping at all: ICON_SWEEP at the stroke's other end, brand's raised cosine over a sweep out and back with
    that cosine's top held at the far end, and 0 - not None - for whatever is left of the cycle once it is home,
    where it rests lit and still. ICON_MOTION says how long each part of a sweep takes; a failure's is recovering's
    in `failed_slot` of the time."""
    if state not in ICON_SWEEPS:
        return None
    breath, motion = float(brand.GLOW["monitoring_ms"]), ICON_MOTION
    if state == "failed":
        breath *= motion["failed_slot"]
    sweeps = motion["sweep_breaths"] if state == "watching" else 1
    out, hold = breath * sweeps * motion["sweep_out"], breath * sweeps * motion["sweep_hold"]
    start = breath * motion["breaths"] if state == "watching" else 0.0
    cycle = start + breath * sweeps if state == "watching" else 2 * out + hold + breath * motion["recover_rest"]
    into = elapsed_ms % cycle - start
    if into < 0 or into >= 2 * out + hold:
        return None if into < 0 else 0.0
    return ICON_SWEEP * brand._breath(min(into, max(out, into - hold)), 2 * out)


def icon_frame(state, elapsed_ms, since_entered_ms=None, *, reduced=False, fine=1) -> tuple:
    """(head position, breathing level) for one frame: a pure function of the state and the clock.

    Position 0 is the head in its place, positions counting on clockwise round the ring, and a sweep reaches the
    one nearest ICON_SWEEP; the top level is the head's full colour, which it has for a sweep's whole cycle - but a
    failure's, which blinks as it goes (ICON_TRAVEL_BREATHS). With
    motion reduced every state is its rest: the head in its place at full colour, so the states differ by colour
    only. `since_entered_ms`, how long the state has been shown, is what a problem's one pulse ran on until v0.6.8;
    nothing reads it now, and it is still taken so its callers are unchanged. With `fine` the positions are that
    many times as many, a table built with as many (IconFrames' `fine`): the notification area's own.
    """
    positions, top = ICON_MOTION["positions"] * int(fine), ICON_MOTION["levels"] - 1
    if reduced:
        return (0, top)
    turn = icon_turn(state, elapsed_ms)
    if turn is not None:
        level = (_breath_level(elapsed_ms, brand.GLOW[ICON_TRAVEL_BREATHS[state]]) if state in ICON_TRAVEL_BREATHS
                 else top)
        return (int(round(turn / (360.0 / positions))) % positions, level)
    if state in ICON_BREATHS:
        return (0, _breath_level(elapsed_ms, brand.GLOW[ICON_BREATHS[state]]))
    return (0, top)


def icon_frame_ms(state, elapsed_ms, since_entered_ms=None, *, reduced=False, fine=1):
    """How soon the next frame is due, in ms, or None when nothing moves (no timer at all). With `fine` steps
    (the notification area's) watching's sweep glides at ICON_MOTION glide_frame_ms - and once it is home, where
    nothing changes until the next breath, the timer waits for that in one go: as many glide frames as reach it,
    so it wakes on the very tick a frame each glide would have, with no wake between that finds nothing to do."""
    if reduced:
        return None
    if icon_turn(state, elapsed_ms) is not None:
        if int(fine) > 1 and state == "watching":
            glide, motion = ICON_MOTION["glide_frame_ms"], ICON_MOTION
            # Home after the sweep: how long until the next breath, the loop's end.
            breath, sweeps = float(brand.GLOW["monitoring_ms"]), motion["sweep_breaths"]
            out, hold = breath * sweeps * motion["sweep_out"], breath * sweeps * motion["sweep_hold"]
            cycle = breath * (motion["breaths"] + sweeps)
            into = elapsed_ms % cycle
            if into - breath * motion["breaths"] >= 2 * out + hold:
                each = math.ceil(glide / (1000.0 / 64)) * (1000.0 / 64)   # a glide frame, on Windows' timer ticks
                return glide * max(1, int(math.ceil((cycle - into) / each - 1e-9)))
            return glide
        return ICON_MOTION["turn_frame_ms"]
    if state in ICON_BREATHS:
        return ICON_MOTION["breathe_frame_ms"]
    return None


def icon_motion_allowed(*, reduced=False, contrast=False, battery_saver=False, locked=False, hidden=False,
                        frames=True) -> bool:
    """Whether the icon may move at all. Any one reason holds it still: Reduce motion (the setting
    or Windows' animation effects), High Contrast (which holds every status light still), battery
    saver, a locked or disconnected session, an icon in the overflow flyout where nobody sees it,
    or a frame table that could not be built."""
    return bool(frames) and not (reduced or contrast or battery_saver or locked or hidden)


def _mark_cover(size, look, steps=4):
    """{(x, y): (hits, red, green, blue)} for the pixels `look`'s mark falls on, at an icon this size."""
    cover = {}
    unit = 32.0 / size
    for py in range(size):
        for px in range(size):
            hits = [brand.mark_colour(look, (px + (sx + 0.5) / steps) * unit, (py + (sy + 0.5) / steps) * unit)
                    for sy in range(steps) for sx in range(steps)]
            hits = [hit for hit in hits if hit is not None]
            if hits:
                cover[(px, py)] = (len(hits), sum(hit[0] for hit in hits), sum(hit[1] for hit in hits), sum(hit[2] for hit in hits))
    return cover


def _marked(pixel, cover, steps=4):
    """(red, green, blue) under `cover`'s share of the mark."""
    hits, red, green, blue = cover
    total = steps * steps
    return ((pixel[0] * (total - hits) + red) // total, (pixel[1] * (total - hits) + green) // total,
            (pixel[2] * (total - hits) + blue) // total)


class IconFrames:
    """The icon's frames for one size, as pixels: pure, built on any thread, drawn on the icon's.

    The mark without its head is rendered once; for each of ICON_MOTION's head positions only the
    few pixels the head can touch are rendered again, with the head kept apart so it can take any
    colour with the arithmetic a whole render uses. Position 0 in the accent is therefore the .ico's
    own image at that size, byte for byte. A frame is that and the head's colour at a breathing
    level, and nothing on top of it since v0.6.8. Top-down BGRA with straight alpha, as icon
    bitmaps are. `ground` and `heads` go into the window's Brand.Mark as they are. With `fine` (the notification
    area's ICON_MOTION tray_fine) there are that many times as many positions, every `fine`th of them one of the
    plain table's.
    """

    def __init__(self, size, fine=1, look=None):
        self.size = size = int(size)
        if size <= 0 or int(fine) < 1:
            raise ValueError("an icon has a size, and a position at least one step")
        self.fine = int(fine)
        positions = ICON_MOTION["positions"] * self.fine
        self.look = look
        body = brand.DAY_LOOKS[look][:2] if look else None
        self._mark = _mark_cover(size, look) if look and size >= brand.MOTIF_LEAST else {}
        base = bytearray(size * size * 4)
        for y, row in enumerate(brand.icon_samples(size, head=False, body=body)):
            for x, sample in enumerate(row):
                red, green, blue, alpha = brand.icon_pixel(sample, (0, 0, 0))
                if (x, y) in self._mark and alpha:
                    red, green, blue = _marked((red, green, blue), self._mark[(x, y)])
                index = (y * size + x) * 4
                base[index:index + 4] = bytes((blue, green, red, alpha))
        self.ground = bytes(base)
        self.heads = []
        for position in range(positions):
            angle = brand.ICON_SHAPE["arc_end"] - 360.0 * position / positions   # clockwise
            box = brand.icon_head_box(size, angle)
            self.heads.append((box, brand.icon_samples(size, head_angle=angle, box=box, body=body)))
        self._cache = {}

    def compose(self, position, head) -> bytes:
        """One frame: the head at `position` in `head` (red, green, blue)."""
        key = (int(position) % len(self.heads), tuple(head))
        cached = self._cache.get(key)
        if cached is not None:
            return cached
        size = self.size
        pixels = bytearray(self.ground)
        (left, top, _, _), rows = self.heads[key[0]]
        for y, row in enumerate(rows):
            for x, sample in enumerate(row):
                red, green, blue, alpha = brand.icon_pixel(sample, key[1])
                if (left + x, top + y) in self._mark and alpha and not sample[1]:      # the head stands on the mark
                    red, green, blue = _marked((red, green, blue), self._mark[(left + x, top + y)])
                index = ((top + y) * size + left + x) * 4
                pixels[index:index + 4] = bytes((blue, green, red, alpha))
        frame = bytes(pixels)
        if len(self._cache) >= ICON_MOTION["cache"]:
            self._cache.pop(next(iter(self._cache)))
        self._cache[key] = frame
        return frame


def build_icon_frames(size, clock=time.perf_counter, fine=1, look=None):
    """IconFrames for `size` (and `fine`), or None when it cannot be built inside ICON_MOTION's budget."""
    started = clock()
    frames = IconFrames(size, fine, look)
    if (clock() - started) * 1000.0 > ICON_MOTION["build_budget_ms"]:
        return None
    return frames
