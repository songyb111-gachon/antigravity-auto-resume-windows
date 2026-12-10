"""The notification-area icon's motion (v0.6.5).

The icon speaks a smaller language than the windows' status light: watching breathes three times and
then sweeps out along the white stroke and back, recovering keeps sweeping, paused is grey and still,
and since v0.6.8 attention is amber and breathes slowly while a failure is red, sweeps twice as quickly
as recovering and blinks as it goes. Everything that decides a frame is a pure function of the
state and a clock, tested here as tables; the frames are pure pixels, pinned by a digest; and the
icon's own timer, its swaps and its HICONs are exercised on Windows against a fake shell, where a
leak would show.

The user's rules for the motion (v0.6.5): "회전할 땐 안 깜빡이게 해 / 회전하는 시간도 깜빡임 시간의 배수에 맞춰서
둘이 안 겹치게" - the head never breathes while it travels, its slot is a whole number of breaths, and
every hand-over between the two is at full brightness; and "시계가 나을거 같아서" - it leaves its place
clockwise. It leaves it along the mark's own white stroke and comes back the same way, never crossing
the gap, so the head is always somewhere the ring is drawn.
"""
from __future__ import annotations

import hashlib
import json
import math
import os
from pathlib import Path
import sys
import tempfile
import time
import types
import unittest
import unittest.mock

from antigravity_auto_resume import brand, control, settings, tray_place as place
from antigravity_auto_resume.ui import tray
from antigravity_auto_resume.ui import popup
from antigravity_auto_resume.ui.tray import animation  # the module the icon's frames are drawn in

ROOT = Path(__file__).resolve().parents[1]
MOTION = tray.ICON_MOTION
TOP = MOTION["levels"] - 1
# Watching's loop: ICON_MOTION breaths, each one brand monitoring breath long, then a sweep out and back in a slot
# of ICON_MOTION sweep_breaths of them.
SLOT = brand.GLOW["monitoring_ms"]
LOOP = SLOT * (MOTION["breaths"] + MOTION["sweep_breaths"])
SWEEP_AT = SLOT * MOTION["breaths"]                   # where in the loop the sweep's slot starts
# The two sweeps in ms, as the seconds v0.6.5 chose and v0.6.6's softer breath stretched: where the cycle's sweep
# starts, how long it takes to go out, how long it is held at the far end, how long it takes to come back, and how
# long it then rests at home, lit and still. Watching's fills the last two breaths of its 22 s loop; recovering's
# whole cycle is 3.96 s.
SWEEPS = {"watching": (13200.0, 3520.0, 220.0, 3520.0, 1540.0),
          "recovering": (0.0, 1760.0, 110.0, 1760.0, 330.0),
          "failed": (0.0, 880.0, 55.0, 880.0, 165.0)}


def cycle_ms(state):
    """How long one whole cycle of a state's sweep is: watching's loop, recovering's 3.96 s or a failure's 1.98."""
    return sum(SWEEPS[state][1:]) + SWEEPS[state][0]


def stepped_positions(state):
    """Every head position the icon's own timer stands the head at over one cycle, stepping from the clock's zero by
    the interval each frame asks for, as the icon itself steps (tray.icon_frame_ms)."""
    seen, at = set(), 0.0
    while at < cycle_ms(state):
        seen.add(tray.icon_frame(state, at, at)[0])
        at += tray.icon_frame_ms(state, at, at)
    return seen


def for_light(light):
    """The icon's state for a status-light word, as the window's taskbar button has it (Brand.Mark.IconState)."""
    return tray.ICON_FOR_LIGHT.get(light, "idle")


# ------------------------------------------------------------------------------ the states
class StateTests(unittest.TestCase):
    def test_the_icon_has_five_states_each_a_brand_status_light_state(self):
        self.assertEqual(tray.ICON_STATES, ("watching", "recovering", "idle", "attention", "failed"))
        self.assertEqual(set(tray.ICON_BRAND_STATE), set(tray.ICON_STATES))
        self.assertEqual(tray.ICON_BRAND_STATE, {"watching": "monitoring", "recovering": "recovering",
                                                 "idle": "idle", "attention": "attention", "failed": "failed"})
        for state, light in tray.ICON_BRAND_STATE.items():
            with self.subTest(state):
                self.assertIn(light, brand.STATUS_FILL)
        # 'watching' is not a brand state, which is why the map exists: brand alone would draw it grey.
        self.assertNotIn("watching", brand.STATUS_FILL)
        self.assertEqual(brand.status_fill("watching"), "idle")
        self.assertIn("monitoring", brand.GLOW_BREATHES)
        self.assertIn("recovering", brand.GLOW_BREATHES)
        self.assertIn("attention", brand.GLOW_BREATHES)
        self.assertFalse(hasattr(brand, "GLOW_PULSES"), "nothing pulses once since v0.6.8")

    def test_anything_unknown_is_idle_grey(self):
        for unknown in ("", None, "stopped", "monitoring", "paused"):
            with self.subTest(unknown):
                self.assertEqual(tray.icon_brand_state(unknown), "idle")
                self.assertEqual(tray.icon_head_colour(unknown), brand.rgb(brand.DARK["idle"]))

    def test_every_snapshot_the_tick_can_produce(self):
        cases = [
            ({}, {}, "watching"), (None, {}, "watching"),
            ({"enabled": True, "waiting": 0, "running": 0, "next_at": None}, {}, "watching"),
            ({"enabled": True, "waiting": 3, "running": 0, "next_at": 100.0}, {}, "watching"),   # waiting
            ({"enabled": True, "waiting": 3, "running": 0, "next_at": 0.0}, {}, "watching"),     # checking
            ({"enabled": True, "waiting": 0, "running": 1}, {}, "recovering"),
            ({"enabled": True, "waiting": 2, "running": 1}, {}, "recovering"),
            ({"enabled": False, "waiting": 2, "running": 0}, {}, "idle"),
            ({"enabled": False, "running": 1}, {}, "idle"),                  # paused outranks what runs
            ({"enabled": True, "running": 1}, {"attention": True}, "attention"),
            ({"enabled": False}, {"attention": True}, "attention"),
            ({}, {"attention": True}, "attention"),
            ({"enabled": True}, {"failed": True}, "failed"),
            ({"enabled": True}, {"failed": True, "attention": True}, "failed"),
        ]
        for snapshot, options, expected in cases:
            with self.subTest(snapshot=snapshot, options=options):
                self.assertEqual(tray.icon_state(snapshot, **options), expected)

    def test_the_rule_read_from_a_status_light_is_the_tick_s_rule(self):
        """The window's taskbar button is told a word for what the window read (SettingsForm.TrayActivity), not the
        tick's snapshot: ICON_FOR_LIGHT is icon_state read from that side, for every snapshot the tick can produce and
        every light there is."""
        self.assertEqual(tray.ICON_FOR_LIGHT, {
            "monitoring": "watching", "waiting": "watching", "checking": "watching", "recovering": "recovering",
            "paused": "idle", "idle": "idle", "attention": "attention", "failed": "failed"})
        self.assertEqual(set(tray.ICON_FOR_LIGHT), set(brand.STATUS_FILL))
        self.assertEqual(set(tray.ICON_FOR_LIGHT.values()), set(tray.ICON_STATES))
        for state, light in tray.ICON_BRAND_STATE.items():
            with self.subTest(state=state):
                self.assertEqual(for_light(light), state)
        for unknown in ("", None, "stopped", "watching", "Monitoring"):
            with self.subTest(unknown=unknown):
                self.assertEqual(for_light(unknown), "idle")
        now = 1000.0
        snapshots = [{}, None, {"enabled": True, "waiting": 0, "running": 0, "next_at": None},
                     {"enabled": True, "waiting": 3, "running": 0, "next_at": now + 100},
                     {"enabled": True, "waiting": 3, "running": 0, "next_at": now - 1},
                     {"enabled": True, "waiting": 0, "running": 1}, {"enabled": True, "waiting": 2, "running": 1},
                     {"enabled": False, "waiting": 2, "running": 0}, {"enabled": False, "running": 1}, {"enabled": False}]
        for snapshot in snapshots:
            for attention in (False, True):
                for failed in (False, True):
                    light = "failed" if failed else popup.snapshot_activity(snapshot, now, attention=attention)
                    with self.subTest(snapshot=snapshot, attention=attention, failed=failed, light=light):
                        self.assertEqual(for_light(light),
                                         tray.icon_state(snapshot, attention=attention, failed=failed))

    def test_the_head_is_the_mark_s_accent_while_running_and_the_state_s_colour_otherwise(self):
        accent = brand.rgb(brand.ICON_ACCENT)
        self.assertEqual(tray.icon_head_colour("watching"), accent)
        self.assertEqual(tray.icon_head_colour("recovering"), accent)
        # On the light white tile: dark's slate idle grey, and light's high-contrast amber and red.
        self.assertEqual(tray.icon_head_colour("idle"), brand.rgb(brand.DARK["idle"]))
        self.assertEqual(tray.icon_head_colour("attention"), brand.rgb(brand.LIGHT["attention"]))
        self.assertEqual(tray.icon_head_colour("failed"), brand.rgb(brand.LIGHT["danger"]))
        # Idle's colour is brand's `idle`, never `paused`.
        self.assertEqual(brand.status_fill(tray.icon_brand_state("idle")), "idle")
        ground = brand.mix(brand.ICON_TOP, brand.ICON_BOTTOM, 0.3)       # the white tile round the head
        for state in ("idle", "attention", "failed"):
            with self.subTest(state):
                colour = "#%02X%02X%02X" % tray.icon_head_colour(state)
                self.assertGreaterEqual(brand.contrast(colour, ground), 4.5)

    def test_running_head_follows_the_ring_colour_as_it_moves(self):
        for state in ("watching", "recovering"):
            seen = set()
            for position in range(MOTION["positions"]):
                angle = tray.icon_position_angle(position)
                colour = tray.icon_head_colour(state, angle)
                self.assertEqual(colour, brand.icon_ring_colour(angle))
                seen.add(colour)
            self.assertGreater(len(seen), 10)
        # Key quadrants round the 4-colour ring show distinct Red, Yellow, Green, Blue.
        self.assertEqual(tray.icon_head_colour("watching", 55.0), brand.rgb("#2B78FF"))
        self.assertEqual(tray.icon_head_colour("watching", 125.0), brand.rgb("#FC413D"))
        self.assertNotEqual(tray.icon_head_colour("watching", 225.0), tray.icon_head_colour("watching", 315.0))
        # Non-running states stay fixed in their semantic colour regardless of angle.
        for state in ("idle", "attention", "failed"):
            fixed = tray.icon_head_colour(state)
            for angle in (55.0, 315.0, 225.0, 125.0):
                self.assertEqual(tray.icon_head_colour(state, angle), fixed)

    def test_the_status_light_blinks_as_far_as_the_head_breathes(self):
        """The user asked for the light to blink "아이콘에서 깜빡이는 이런 느낌": the light and the head dim on the same
        rhythm and both rest at full brightness. They no longer fall equally far. v0.6.6 softened the light -
        "상태등은 은은한 느낌이 있어야해 부드럽고" - and the head kept 0.6, because sixteen pixels of it across a taskbar
        need a fall a 10 px dot does not. The light spreads a little once lit; the icon never does."""
        self.assertLess(1.0 - brand.glow_floor(), MOTION["dim"], "the light falls less far than the head")
        self.assertEqual(MOTION["dim"], 0.6)
        self.assertAlmostEqual(brand.glow_floor(), 0.35 ** (1 / 2.2))
        self.assertEqual(brand.glow("monitoring", 0)["dim"], 0.0)
        self.assertEqual(tray.icon_frame("watching", 0)[1], TOP)
        self.assertAlmostEqual(max(brand.glow("monitoring", ms)["dim"] for ms in range(0, SLOT, 10)),
                               1.0 - brand.glow_floor(), places=5)
        # The head's own low, on the same rhythm: its darkest level is `dim` of the way down its scale.
        self.assertEqual(tray.icon_frame("watching", SLOT / 2.0)[1], 0)
        self.assertNotIn("spread", MOTION)
        self.assertNotIn("peak", MOTION)

    def test_the_icon_s_numbers_are_its_own_and_not_in_brand_glow(self):
        """Every GLOW key is generated into the window's status light (Brand.cs), which draws none of these. Since
        v0.6.5 the window's taskbar button wears this icon's motion, and reads them from Brand.Mark alone."""
        self.assertFalse(set(MOTION) & set(brand.GLOW))
        source = (ROOT / "gui" / "Brand.cs").read_text(encoding="utf-8")
        light, _, mark = source.partition("        internal static class Mark\n")
        self.assertTrue(mark, "Brand.cs declares no Brand.Mark")
        for name in ("TurnEvery", "TurnMs", "Breaths", "BreatheFrame", "TurnFrame", "IconMotion"):
            self.assertNotIn(name, light)
        for declared in ("internal const int Breaths = 3;", "internal const int SweepBreaths = 2;",
                         "internal const double SweepOut = 0.4;", "internal const double SweepHold = 0.025;",
                         "internal const double RecoverRest = 0.075;", "internal const double FailedSlot = 0.5;",
                         "internal const double Sweep = 290;",
                         "internal const int BreatheFrameMs = %d;" % MOTION["breathe_frame_ms"],
                         "internal const int TurnFrameMs = %d;" % MOTION["turn_frame_ms"],
                         "internal const int Positions = 24;", "internal const int Levels = 24;",
                         "internal const double Dim = 0.6;"):
            self.assertIn(declared, mark)
        self.assertNotIn("TurnEveryMs", mark)
        self.assertEqual((SLOT, LOOP, SWEEP_AT), (4400, 22000, 13200))
        self.assertEqual((MOTION["positions"], MOTION["levels"]), (24, 24))

    def test_the_frame_rates_are_the_measured_ones_and_land_on_windows_timer_ticks(self):
        """Each frame shown costs explorer.exe a redraw of the icon, so the rates were chosen by measuring it (the
        CHANGELOG says what). A window timer fires on Windows' 15.625 ms clock tick at the earliest after its
        interval, so an interval just inside a whole number of ticks is the rate it says: 67 ms would be five ticks,
        12.8 frames a second, where 62 is four, sixteen. The breath, which costs the most because it is most of the
        time, has ten: 6.4 frames a second. Sixteen is enough for watching's sweep, whose quickest moment is slower
        than one position a frame, and stepping by it from the clock's zero the head stands at every position of the
        stroke in both states - so nothing the sweep passes through is skipped."""
        tick = 1000.0 / 64
        for name, ticks in (("turn_frame_ms", 4), ("breathe_frame_ms", 10)):
            with self.subTest(name):
                self.assertLessEqual(MOTION[name], ticks * tick)
                self.assertGreater(MOTION[name], (ticks - 1) * tick)
        # Watching's sweep at its quickest: brand's raised cosine over `out` peaks at halfway.
        step = 360.0 / MOTION["positions"]
        quickest = tray.ICON_SWEEP * 0.5 * math.pi / SWEEPS["watching"][1]           # degrees a ms
        self.assertLessEqual(MOTION["turn_frame_ms"], step / quickest)
        for state in ("watching", "recovering"):
            with self.subTest(state):
                self.assertEqual(stepped_positions(state), set(range(round(tray.ICON_SWEEP / step) + 1)))
        # A failure's sweep is twice as quick at the same sixteen frames a second - explorer.exe pays no more for it
        # than for recovering's - so at its quickest the head passes a position or two between frames; it still
        # leaves from its place and reaches the stroke's far end every time.
        furthest = round(tray.ICON_SWEEP / step)
        self.assertTrue({0, furthest} <= stepped_positions("failed"))
        self.assertEqual(tray.icon_frame_ms("failed", 440), MOTION["turn_frame_ms"])


# ------------------------------------------------------------------------------ the phases
class PhaseTests(unittest.TestCase):
    def test_watching_breathes_on_the_monitoring_rhythm_from_full_colour(self):
        cycle = brand.GLOW["monitoring_ms"]
        self.assertEqual(tray.icon_frame("watching", 0), (0, TOP))
        self.assertEqual(tray.icon_frame("watching", cycle / 2.0), (0, 0))
        self.assertEqual(tray.icon_frame("watching", cycle), (0, TOP))
        levels = [tray.icon_frame("watching", elapsed)[1] for elapsed in range(0, cycle // 2, 50)]
        self.assertEqual(levels, sorted(levels, reverse=True))
        self.assertEqual(set(range(TOP + 1)), {tray.icon_frame("watching", elapsed)[1]
                                               for elapsed in range(0, cycle, 10)})

    def test_the_seconds_of_both_sweeps_are_the_ones_v065_chose(self):
        """ICON_MOTION is written as fractions of brand's monitoring breath; these are the seconds they come to, and
        what the rest of this file reads. Watching: three breaths, then a slot of two - 3.52 s out, 0.22 s at the far
        end, 3.52 s back, 1.54 s at home - a 22 s loop. Recovering: the same shape in one breath, then 0.33 s at
        home, so it sweeps every 3.96 s, twice as quickly. The fractions are v0.6.5's; the seconds grew with
        v0.6.6's softer, slower breath, which is the one number both the light and the icon read."""
        for state, (start, out, hold, back, home) in SWEEPS.items():
            breath = float(brand.GLOW["monitoring_ms"]) * (MOTION["failed_slot"] if state == "failed" else 1)
            sweeps = MOTION["sweep_breaths"] if state == "watching" else 1
            with self.subTest(state):
                self.assertEqual(start, breath * MOTION["breaths"] if state == "watching" else 0.0)
                self.assertEqual(out, breath * sweeps * MOTION["sweep_out"])
                self.assertEqual(hold, breath * sweeps * MOTION["sweep_hold"])
                self.assertEqual(back, out, "out and back take the same time")
                self.assertEqual(home, breath * sweeps - 2 * out - hold if state == "watching"
                                 else breath * MOTION["recover_rest"])
        self.assertEqual((MOTION["breaths"], MOTION["sweep_breaths"]), (3, 2))
        self.assertEqual(cycle_ms("watching"), LOOP)
        self.assertEqual(cycle_ms("watching"), 22000)
        self.assertEqual(cycle_ms("recovering"), 3960)
        self.assertEqual(SWEEPS["watching"][1], 2 * SWEEPS["recovering"][1], "recovering sweeps twice as quickly")
        self.assertEqual(cycle_ms("failed"), 1980)
        self.assertEqual(SWEEPS["recovering"][1], 2 * SWEEPS["failed"][1], "and a failure twice as quickly again")

    def test_watching_is_three_breaths_then_a_sweep_in_a_slot_of_two(self):
        start, out, hold, back, home = SWEEPS["watching"]
        for elapsed in (0, 1000, 3200, 6400, SWEEP_AT - 1):
            self.assertIsNone(tray.icon_turn("watching", elapsed))
            self.assertEqual(tray.icon_frame("watching", elapsed)[0], 0)
        self.assertAlmostEqual(tray.icon_turn("watching", start), 0.0)
        self.assertAlmostEqual(tray.icon_turn("watching", start + out), tray.ICON_SWEEP)
        self.assertAlmostEqual(tray.icon_turn("watching", start + out + hold + back), 0.0)
        self.assertIsNone(tray.icon_turn("watching", LOOP))                  # home again, and breathing
        going = [tray.icon_turn("watching", start + ms) for ms in range(0, int(out), 20)]
        self.assertEqual(going, sorted(going))
        # Eased in and out: slow at both ends of the leg, fastest halfway along it.
        self.assertLess(going[1] - going[0], going[len(going) // 2 + 1] - going[len(going) // 2])
        self.assertLess(going[-1] - going[-2], going[len(going) // 2 + 1] - going[len(going) // 2])
        coming = [tray.icon_turn("watching", start + out + hold + ms) for ms in range(0, int(back), 20)]
        self.assertEqual(coming, sorted(coming, reverse=True))
        # Three whole breaths before it, each from full brightness to its low and back.
        for breath in range(MOTION["breaths"]):
            with self.subTest(breath=breath):
                self.assertEqual(tray.icon_frame("watching", breath * SLOT), (0, TOP))
                self.assertEqual(tray.icon_frame("watching", breath * SLOT + SLOT / 2.0), (0, 0))
        self.assertEqual(home, LOOP - start - out - hold - back)
        # And the next loop is the same.
        for elapsed in (0, 777, 5000, SWEEP_AT + 900, 15999):
            self.assertEqual(tray.icon_frame("watching", elapsed), tray.icon_frame("watching", elapsed + 3 * LOOP))

    def test_recovering_sweeps_out_and_back_over_and_over_at_full_brightness(self):
        start, out, hold, back, home = SWEEPS["recovering"]
        self.assertEqual(start, 0.0, "recovering never breathes, so its sweep starts at once")
        self.assertAlmostEqual(tray.icon_turn("recovering", 0), 0.0)
        self.assertAlmostEqual(tray.icon_turn("recovering", out), tray.ICON_SWEEP)
        self.assertAlmostEqual(tray.icon_turn("recovering", out + hold + back), 0.0)
        for elapsed in (0, 5000, 31234):
            self.assertIsNotNone(tray.icon_turn("recovering", elapsed))
            self.assertEqual(tray.icon_frame("recovering", elapsed)[1], TOP)
        # Every 2.88 s it is where it was, so nothing jumps when the cycle starts again.
        for elapsed in range(0, 2880, 37):
            with self.subTest(elapsed=elapsed):
                self.assertAlmostEqual(tray.icon_turn("recovering", elapsed),
                                       tray.icon_turn("recovering", elapsed + 5 * cycle_ms("recovering")))
        furthest = round(tray.ICON_SWEEP / (360.0 / MOTION["positions"]))
        self.assertEqual(tray.icon_frame("recovering", out), (furthest, TOP))
        self.assertEqual(tray.icon_frame("recovering", brand.GLOW["recovering_ms"] / 2.0)[1], TOP, "no breath")
        self.assertGreater(home, hold, "it rests at home longer than it pauses at the far end")

    def test_the_head_never_leaves_the_white_stroke(self):
        """The mark is a ring with a gap at the top; the head sweeps along the stroke and never into the gap. Every
        moment of both states puts it between the stroke's two ends, going clockwise from its own place - the end the
        head sits at - and it reaches the position nearest the other end and no further."""
        self.assertEqual(tray.ICON_SWEEP, (brand.ICON_SHAPE["arc_end"] - brand.ICON_SHAPE["arc_start"]) % 360.0)
        self.assertEqual(tray.ICON_SWEEP, 290.0)
        self.assertEqual(360.0 - tray.ICON_SWEEP, 70.0, "the gap at the top, which the head never enters")
        step = 360.0 / MOTION["positions"]
        furthest = round(tray.ICON_SWEEP / step)
        self.assertLessEqual(furthest * step, tray.ICON_SWEEP, "no position of the sweep is past the stroke's end")
        for state, span in (("watching", 2 * LOOP), ("recovering", 4 * 2880), ("failed", 4 * 1980)):
            for elapsed in range(0, span, 11):
                turn, position = tray.icon_turn(state, elapsed), tray.icon_frame(state, elapsed)[0]
                with self.subTest(state=state, elapsed=elapsed):
                    if turn is not None:
                        self.assertGreaterEqual(turn, 0.0)
                        self.assertLessEqual(turn, tray.ICON_SWEEP)
                    self.assertLessEqual(position, furthest)
                    # The angle the frames draw that position at, as a distance clockwise from the stroke's end.
                    angle = brand.ICON_SHAPE["arc_end"] - step * position
                    self.assertLessEqual((brand.ICON_SHAPE["arc_end"] - angle) % 360.0, tray.ICON_SWEEP)

    def test_out_and_back_take_the_same_time_and_the_same_speed(self):
        """A sweep is brand's raised cosine with its top held: the head is at the same angle as long before the far
        end as after it, so coming back is going out run backwards - the same seconds and the same degrees a second."""
        for state, (start, out, hold, back, _home) in SWEEPS.items():
            self.assertEqual(out, back)
            for ms in range(0, int(out) + 1, 8):
                with self.subTest(state=state, ms=ms):
                    self.assertAlmostEqual(tray.icon_turn(state, start + ms),
                                           tray.icon_turn(state, start + 2 * out + hold - ms))

    def test_the_far_end_pause_is_the_short_one_and_the_rest_of_the_slot_is_spent_at_home(self):
        """The head touches the stroke's other end and comes straight back - it is held there for a fortieth of the
        slot - and then waits at home, lit and still, for the rest of the cycle: seven times that pause while it
        watches, three while it recovers."""
        for state, (start, out, hold, back, home) in SWEEPS.items():
            with self.subTest(state):
                self.assertGreater(home, hold)
                for ms in (0.0, hold / 2.0, hold):
                    self.assertAlmostEqual(tray.icon_turn(state, start + out + ms), tray.ICON_SWEEP)
                self.assertLess(tray.icon_turn(state, start + out - 1), tray.ICON_SWEEP)
                self.assertLess(tray.icon_turn(state, start + out + hold + 1), tray.ICON_SWEEP)
                # Home is 0, not "not sweeping at all": the head is in its place - at full brightness, but a
                # failure's, which blinks there as everywhere - and stays there.
                for ms in range(0, int(home), 17):
                    at = start + 2 * out + hold + ms
                    self.assertEqual(tray.icon_turn(state, at), 0.0)
                    self.assertEqual(tray.icon_frame(state, at)[0], 0)
                    if state not in tray.ICON_TRAVEL_BREATHS:
                        self.assertEqual(tray.icon_frame(state, at), (0, TOP))

    def test_the_head_never_breathes_while_it_travels(self):
        """Watching's sweep and recovering's are at full brightness in every frame of them (a failure's alone blinks,
        at the user's word: see test_a_failure_sweeps_like_recovering_twice_as_quickly_for_as_long_as_it_lasts)."""
        for elapsed in range(0, 3 * LOOP, 7):
            turning = tray.icon_turn("watching", elapsed) is not None
            with self.subTest(elapsed=elapsed):
                if turning:
                    self.assertEqual(tray.icon_frame("watching", elapsed)[1], TOP)
                else:
                    self.assertEqual(tray.icon_frame("watching", elapsed)[0], 0, "no turn while it breathes")
        self.assertEqual(tray.ICON_TRAVEL_BREATHS, {"failed": "failed_ms"})
        for elapsed in range(0, 40000, 13):
            with self.subTest(recovering=elapsed):
                self.assertEqual(tray.icon_frame("recovering", elapsed)[1], TOP)

    def test_every_hand_over_is_at_full_brightness(self):
        """Every hand-over has the head at full brightness in its place, so nothing jumps where a breath gives way to
        a breath or to the sweep's slot, or that slot back to a breath."""
        near = 1000.0 / 64                          # within one of Windows' timer ticks either side
        for loop in range(3):
            edges = [loop * LOOP + breath * SLOT for breath in range(MOTION["breaths"] + 1)] + [(loop + 1) * LOOP]
            for edge in edges:
                for elapsed in (edge - near, edge - 0.001, edge, edge + 0.001, edge + near):
                    if elapsed < 0:
                        continue
                    position, level = tray.icon_frame("watching", elapsed)
                    with self.subTest(edge=edge, elapsed=elapsed):
                        self.assertEqual(position, 0)
                        self.assertGreaterEqual(level, TOP - 1)
                self.assertEqual(tray.icon_frame("watching", edge), (0, TOP))

    def test_the_sweep_comes_after_three_breaths_and_fills_the_last_two(self):
        """The sweep's slot is exactly [3, 5) breaths into each loop of five, for loop after loop - the head travels
        for part of it and waits at home, lit, for the rest, and never breathes in it."""
        sweeping = [elapsed for elapsed in range(0, 4 * LOOP, 10) if tray.icon_turn("watching", elapsed) is not None]
        expected = [elapsed for elapsed in range(0, 4 * LOOP, 10) if elapsed % LOOP >= SWEEP_AT]
        self.assertEqual(sweeping, expected)
        self.assertEqual(LOOP - SWEEP_AT, SLOT * MOTION["sweep_breaths"], "the slot is two breaths long")
        self.assertEqual(LOOP % SLOT, 0, "and the loop a whole number of them")
        self.assertEqual(SWEEP_AT % SLOT, 0, "and the slot starts on a breath's edge")

    def test_the_head_leaves_its_place_clockwise(self):
        """Position 1 is fifteen degrees clockwise of the head's place: on the screen, from the top right toward the
        right-hand side, the way a clock's hand goes. Going out the positions only rise, coming back they only fall."""
        positions = MOTION["positions"]
        for state, (start, out, hold, back, _home) in SWEEPS.items():
            going = [tray.icon_frame(state, start + ms)[0] for ms in range(0, int(out) + 1, 10)]
            coming = [tray.icon_frame(state, start + out + hold + ms)[0] for ms in range(0, int(back) + 1, 10)]
            with self.subTest(state):
                self.assertEqual(going, sorted(going))
                self.assertEqual(coming, sorted(coming, reverse=True))
                self.assertEqual((going[0], coming[-1]), (0, 0))
                self.assertEqual(going[-1], max(going))
        home_x, home_y = brand.icon_head_centre(brand.ICON_SHAPE["arc_end"])
        next_x, next_y = brand.icon_head_centre(brand.ICON_SHAPE["arc_end"] - 360.0 / positions)
        # y up: clockwise from the top right is right and down.
        self.assertGreater(next_x, home_x)
        self.assertLess(next_y, home_y)

    def test_a_failure_sweeps_like_recovering_twice_as_quickly_for_as_long_as_it_lasts(self):
        """v0.6.8, the user: "실패는 빠르게 움직이는거도 필요해", and asked which, that the head moves too; then
        "실패시에는 깜빡이면서 움직이면 좋겠는데". Red sweeps recovering's shape in half its time - out, a moment at
        the far end, back, a moment at home - and blinks as it goes, on the red light's own breath (brand's failed_ms),
        however long ago the failure arrived; Reduce motion holds it lit at home."""
        start, out, hold, back, home = SWEEPS["failed"]
        blink = brand.GLOW["failed_ms"]
        self.assertEqual(tray.ICON_SWEEPS, ("watching", "recovering", "failed"))
        self.assertNotIn("failed", tray.ICON_BREATHS, "it never breathes standing still: it always travels")
        self.assertEqual(tray.ICON_TRAVEL_BREATHS, {"failed": "failed_ms"})
        furthest = round(tray.ICON_SWEEP / (360.0 / MOTION["positions"]))
        for since in (0, 5000, None):
            for loop in (0, 7):
                at = loop * cycle_ms("failed")
                with self.subTest(since=since, loop=loop):
                    self.assertEqual(tray.icon_frame("failed", at, since)[0], 0)
                    self.assertEqual(tray.icon_frame("failed", at + out, since)[0], furthest)
                    self.assertEqual(tray.icon_frame("failed", at + 2 * out + hold + home / 2.0, since)[0], 0)
                    self.assertEqual(tray.icon_frame_ms("failed", at + out / 2.0, since), MOTION["turn_frame_ms"])
        # The sweep and the blink keep different time, and neither is a whole number of the other, so the blink
        # lands somewhere new on every sweep - the user: "움직이는 주기랑 깜빡이는 주기가 ... 달라야해 / 같으면 안
        # 예뻐". 1.98 s against 1.2 s: the two meet again only every 39.6 s.
        sweep = int(cycle_ms("failed"))
        self.assertNotEqual(sweep, blink)
        self.assertNotEqual(sweep % blink, 0)
        self.assertNotEqual(blink % sweep, 0)
        self.assertEqual(math.lcm(sweep, blink), 39600)
        # The blink is the breath: full at each of its starts, lowest halfway, whatever the head is doing.
        for index in range(12):
            with self.subTest(blink=index):
                self.assertEqual(tray.icon_frame("failed", index * blink)[1], TOP)
                self.assertEqual(tray.icon_frame("failed", index * blink + blink / 2.0)[1], 0)
        seen = {tray.icon_frame("failed", elapsed) for elapsed in range(0, 3 * int(cycle_ms("failed")), 11)}
        self.assertEqual({level for _, level in seen}, set(range(TOP + 1)))
        self.assertTrue(any(position == furthest and level < TOP for position, level in seen), "it blinks far out too")
        self.assertEqual(tray.icon_frame("failed", out, 0, reduced=True), (0, TOP))
        self.assertIsNone(tray.icon_frame_ms("failed", out, 0, reduced=True))

    def test_paused_is_still_and_attention_breathes_slowly_in_its_place(self):
        """v0.6.8, the user: "확인필요는 천천히 계속 부드럽게 깜빡이고". Amber breathes at home on brand's attention
        rhythm, the slowest there is, for as long as it lasts; it never sweeps."""
        for elapsed in (0, 777, 15000, 29000):
            self.assertEqual(tray.icon_frame("idle", elapsed, 0), (0, TOP))
        cycle = brand.GLOW["attention_ms"]
        self.assertEqual(tray.ICON_BREATHS["attention"], "attention_ms")
        self.assertGreater(cycle, brand.GLOW["monitoring_ms"])
        for since in (0, 5000, 99999, None, -5):
            for loop in (0, 9):
                at = loop * cycle
                with self.subTest(since=since, loop=loop):
                    self.assertEqual(tray.icon_frame("attention", at, since), (0, TOP))
                    self.assertEqual(tray.icon_frame("attention", at + cycle / 2.0, since), (0, 0))
                    self.assertIsNone(tray.icon_turn("attention", at + cycle / 2.0))
                    self.assertEqual(tray.icon_frame_ms("attention", at + cycle / 2.0, since),
                                     MOTION["breathe_frame_ms"])

    def test_reduced_motion_holds_every_state_at_its_rest(self):
        for state in tray.ICON_STATES + ("unknown",):
            for elapsed in (0, 1600, SWEEP_AT + 400, 99999):
                with self.subTest(state=state, elapsed=elapsed):
                    self.assertEqual(tray.icon_frame(state, elapsed, 100, reduced=True), (0, TOP))
                    self.assertIsNone(tray.icon_frame_ms(state, elapsed, 100, reduced=True))

    def test_frames_come_at_the_breathing_rate_and_quicker_while_the_head_travels(self):
        """The quicker rate is the sweep's slot's, the breathing rate the breaths'. The slot keeps the quicker one
        while the head waits at home too - a tick that finds the same frame swaps nothing (Tray._frame_for), so the
        shell is asked for nothing there."""
        breathe, turn = MOTION["breathe_frame_ms"], MOTION["turn_frame_ms"]
        self.assertLess(turn, breathe)
        self.assertEqual(tray.icon_frame_ms("watching", 0), breathe)
        self.assertEqual(tray.icon_frame_ms("watching", SWEEP_AT - 1), breathe)
        self.assertEqual(tray.icon_frame_ms("watching", SWEEP_AT + 10), turn)
        self.assertEqual(tray.icon_frame_ms("watching", LOOP - 10), turn)
        self.assertEqual(tray.icon_frame_ms("watching", LOOP + 10), breathe)
        self.assertEqual(tray.icon_frame_ms("recovering", 0), turn)
        self.assertEqual(tray.icon_frame_ms("recovering", 2879), turn)
        self.assertEqual(tray.icon_frame_ms("attention", 0, 10), breathe)
        self.assertEqual(tray.icon_frame_ms("attention", 99999, None), breathe)
        self.assertEqual(tray.icon_frame_ms("failed", 0), turn)
        self.assertEqual(tray.icon_frame_ms("failed", 1979), turn)
        self.assertIsNone(tray.icon_frame_ms("idle", 0, 0))

    def test_the_breath_s_levels_run_from_the_colour_toward_the_badge(self):
        colour = brand.rgb(brand.ICON_ACCENT)
        self.assertEqual(tray.icon_level_colour(colour, TOP), colour)
        self.assertEqual(tray.icon_level_colour(colour, TOP + 5), colour)
        dim = tray.icon_level_colour(colour, 0)
        self.assertEqual(dim, tuple(int(round(a + (b - a) * MOTION["dim"]))
                                    for a, b in zip(colour, brand.rgb(brand.ICON_BOTTOM))))
        lums = [brand.luminance("#%02X%02X%02X" % tray.icon_level_colour(colour, level)) for level in range(TOP + 1)]
        self.assertEqual(lums, sorted(lums, reverse=True))


class MotionRuleTests(unittest.TestCase):
    def test_any_one_reason_holds_it_still(self):
        self.assertTrue(tray.icon_motion_allowed())
        reasons = ("reduced", "contrast", "battery_saver", "locked", "hidden")
        for reason in reasons:
            with self.subTest(reason):
                self.assertFalse(tray.icon_motion_allowed(**{reason: True}))
        self.assertFalse(tray.icon_motion_allowed(frames=False))
        self.assertFalse(tray.icon_motion_allowed(frames=None))
        for first in reasons:
            for second in reasons:
                self.assertFalse(tray.icon_motion_allowed(**{first: True, second: True}))


# ------------------------------------------------------------------------------ the frames
def bgra(rgba):
    out = bytearray(rgba)
    out[0::4], out[2::4] = rgba[2::4], rgba[0::4]
    return bytes(out)


class FrameTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.frames = {size: tray.IconFrames(size) for size in (16, 20, 24, 32)}

    def test_the_head_in_its_place_in_the_accent_is_the_ico_s_own_image(self):
        accent = brand.rgb(brand.ICON_ACCENT)
        for size, frames in self.frames.items():
            with self.subTest(size=size):
                self.assertEqual(frames.compose(0, accent), bgra(brand.icon_render(size)))

    def test_every_position_moves_only_the_head_and_goes_once_round(self):
        accent = brand.rgb(brand.ICON_ACCENT)
        probe = (255, 0, 255)
        frames = self.frames[32]
        home = frames.compose(0, accent)
        seen = set()
        angles = []
        for position in range(MOTION["positions"]):
            frame = frames.compose(position, probe)
            self.assertEqual(len(frame), 32 * 32 * 4)
            seen.add(frame)
            # Where the head is: the pixels closest to the probe colour, weighted.
            total = sx = sy = 0.0
            for index in range(0, len(frame), 4):
                b, g, r, a = frame[index:index + 4]
                weight = max(0, 90 - (abs(r - probe[0]) + abs(g - probe[1]) + abs(b - probe[2])))
                x, y = (index // 4) % 32 + 0.5, (index // 4) // 32 + 0.5
                total += weight
                sx += weight * x
                sy += weight * y
            angle = math.degrees(math.atan2(-(sy / total - 16), sx / total - 16)) % 360
            angles.append(angle)
        self.assertEqual(len(seen), MOTION["positions"])
        for position, angle in enumerate(angles):
            expected = (brand.ICON_SHAPE["arc_end"] - 360.0 * position / MOTION["positions"]) % 360   # clockwise
            difference = (angle - expected + 180) % 360 - 180
            self.assertLess(abs(difference), 8.0, (position, angle, expected))
        self.assertEqual(frames.compose(0, accent), home)

    def test_nothing_is_drawn_on_top_of_the_mark(self):
        """v0.6.8: no badge. The frame is the mark and its head, and the corner a badge sat in is the .ico's own."""
        self.assertFalse(hasattr(popup, "BADGE"))
        self.assertFalse(hasattr(popup, "composite_badge"))
        self.assertFalse(hasattr(popup, "badge_icon"))
        self.assertFalse(hasattr(tray, "badge_token"))
        for size, frames in self.frames.items():
            with self.subTest(size=size):
                frame = frames.compose(0, brand.rgb(brand.ICON_ACCENT))
                ground = frames.ground
                corner = [(y * size + x) * 4 for y in range(size * 3 // 4, size) for x in range(size * 3 // 4, size)]
                self.assertEqual([frame[at:at + 4] for at in corner], [ground[at:at + 4] for at in corner])

    def test_a_colour_touches_the_head_and_nothing_else(self):
        frames = self.frames[24]
        one, other = frames.compose(7, (255, 0, 0)), frames.compose(7, (0, 0, 255))
        box = brand.icon_head_box(24, brand.ICON_SHAPE["arc_end"] - 360.0 * 7 / MOTION["positions"])
        for index in range(0, len(one), 4):
            x, y = (index // 4) % 24, (index // 4) // 24
            if not (box[0] <= x < box[2] and box[1] <= y < box[3]):
                self.assertEqual(one[index:index + 4], other[index:index + 4])
        self.assertNotEqual(one, other)

    def test_the_frame_table_is_pinned(self):
        """A change to the mark, its colours or the breath's steps shows up in review."""
        frames = self.frames[16]
        digest = hashlib.sha256()
        for state in tray.ICON_STATES:
            colour = tray.icon_head_colour(state)
            for position in range(MOTION["positions"]):
                at = tray.icon_head_colour(state, tray.icon_position_angle(position))
                digest.update(frames.compose(position, at))
            for level in range(TOP + 1):
                digest.update(frames.compose(0, tray.icon_level_colour(colour, level)))
        # 2026-12-11 (the maintainer): every colour takes its hue from the app icon's ring, so the states' heads moved.
        self.assertEqual(digest.hexdigest(), "e88873e50ee0bc64fcaafe6aa334d78c2594d31ff90e2a16b8e0fd36a49923e2")

    def test_composed_frames_are_kept_and_the_store_is_bounded(self):
        frames = tray.IconFrames(16)
        first = frames.compose(3, (1, 2, 3))
        self.assertIs(frames.compose(3, (1, 2, 3)), first)
        for value in range(MOTION["cache"] + 40):
            frames.compose(value % MOTION["positions"], (value % 256, 0, 0))
        self.assertLessEqual(len(frames._cache), MOTION["cache"])


class BudgetTests(unittest.TestCase):
    def test_every_icon_size_is_built_well_inside_its_budget(self):
        # The limit is the icon's cost, so it is the build's CPU time that is held to it: a wall-clock budget on a
        # shared runner measures the runner (size 32 took 587 ms and size 40 1076 ms of wall time on one busy CI run,
        # against 500 ms), whatever the icon costs. The build runs on this thread, so thread_time counts exactly its
        # own work and not the time it waited for the processor; the best of three builds leaves out a stall that
        # still cost CPU (a cache miss, a page fault). The build's own budget check is given the same clock.
        for size in (16, 20, 24, 28, 32, 40):
            with self.subTest(size=size):
                spent = []
                for _ in range(3):
                    started = time.thread_time()
                    built = tray.build_icon_frames(size, clock=time.thread_time)
                    spent.append((time.thread_time() - started) * 1000.0)
                    self.assertIsNotNone(built)
                self.assertLess(min(spent), MOTION["build_budget_ms"] / 4.0)

    def test_over_budget_is_no_motion_rather_than_an_exception(self):
        ticks = iter((0.0, MOTION["build_budget_ms"] / 1000.0 + 1.0))
        self.assertIsNone(tray.build_icon_frames(16, clock=lambda: next(ticks)))

    def test_a_nonsense_size_raises_where_the_building_thread_catches_it(self):
        with self.assertRaises(ValueError):
            tray.IconFrames(0)


# ------------------------------------------------------------------------ the notification area's glide
TICK = 1000.0 / 64                                   # Windows' timer tick, which a SetTimer interval waits out


def shown_while_sweeping(state, fine):
    """The frames the notification-area icon shows over one of `state`'s sweeps, as (ms, degrees from its place):
    stepped as its own timer fires - each interval rounded up to Windows' tick - from where the sweep starts, a frame
    shown only when it changes (Tray._frame_for)."""
    start = SWEEPS[state][0]
    end = start + 2 * SWEEPS[state][1] + SWEEPS[state][2]
    at, shown = start, []
    while at <= end:
        position, _ = tray.icon_frame(state, at, at, fine=fine)
        degrees = position * 360.0 / (MOTION["positions"] * fine)
        if not shown or shown[-1][1] != degrees:
            shown.append((at, degrees))
        at += math.ceil(tray.icon_frame_ms(state, at, at, fine=fine) / TICK - 1e-9) * TICK
    return shown


class GlideTests(unittest.TestCase):
    """v0.6.16: the owner, of watching's occasional sweep - "평상 시에서 아이콘 한 번씩 움직일 때 너무 끊겨보여". It
    moved in 15 degree steps on a 62 ms timer: about eight moves a second, a pixel at a time at 16 px, 62, 125 and
    187 ms apart by turns as the eased speed fell between two ticks. Measured on a hidden window with the icon's own
    timer (frames recorded, never shown): 39 frames a sweep, a median 126 ms between moves. In ICON_MOTION
    tray_fine steps at glide_frame_ms: 140 frames, a median 33 ms. The drawing is the same; only when it is drawn
    changed."""

    FINE = MOTION["tray_fine"]

    def test_the_fine_table_is_the_plain_one_with_steps_between(self):
        """Every tray_fine-th frame of the notification area's table is the plain table's frame, pixel for pixel,
        in every colour - the same mark, the same head, the same ring: nothing new is drawn."""
        plain, fine = tray.IconFrames(16), tray.IconFrames(16, self.FINE)
        self.assertEqual((plain.fine, fine.fine), (1, self.FINE))
        self.assertEqual(len(fine.heads), MOTION["positions"] * self.FINE)
        self.assertEqual(fine.ground, plain.ground)
        for state in tray.ICON_STATES:
            colour = tray.icon_head_colour(state)
            for position in range(MOTION["positions"]):
                with self.subTest(state=state, position=position):
                    self.assertEqual(fine.compose(position * self.FINE, colour), plain.compose(position, colour))

    def test_the_glide_lands_on_two_of_windows_ticks(self):
        self.assertGreater(self.FINE, 1)
        self.assertLessEqual(MOTION["glide_frame_ms"], 2 * TICK)
        self.assertGreater(MOTION["glide_frame_ms"], TICK)
        self.assertLess(MOTION["glide_frame_ms"], MOTION["turn_frame_ms"])

    def test_watching_s_sweep_moves_in_small_even_steps(self):
        """Over the middle of the way out, where it is quickest, no move waits more than two glide frames (the
        plain steps waited up to six ticks); everywhere the head is within one fine step of where the sweep has it
        at that moment, and no move is more than two fine steps - under half a pixel at 16 px; and the whole sweep
        is at least three times as many frames as it was."""
        shown = shown_while_sweeping("watching", self.FINE)
        start, out = SWEEPS["watching"][0], SWEEPS["watching"][1]
        step = 360.0 / (MOTION["positions"] * self.FINE)
        glide = math.ceil(MOTION["glide_frame_ms"] / TICK) * TICK
        middle = [(a, b) for a, b in zip(shown, shown[1:])
                  if start + 0.2 * out <= a[0] and b[0] <= start + 0.8 * out]
        self.assertTrue(middle)
        for (was, _), (now, _) in middle:
            with self.subTest(at=was):
                self.assertLessEqual(now - was, 2 * glide + 1e-6)
        at = start
        while at <= start + 2 * out + SWEEPS["watching"][2]:
            position, _ = tray.icon_frame("watching", at, fine=self.FINE)
            with self.subTest(at=at):
                self.assertLessEqual(abs(position * step - tray.icon_turn("watching", at)), step)
            at += math.ceil(tray.icon_frame_ms("watching", at, fine=self.FINE) / TICK - 1e-9) * TICK
        for (_, there), (_, here) in zip(shown, shown[1:]):
            self.assertLessEqual(abs(here - there), 2 * step)
        # A degree of the head's travel round the ring's centre line, in pixels of a 16 px icon.
        radius = (brand.ICON_SHAPE["ring_inner"] + brand.ICON_SHAPE["ring_outer"]) / 2 * 8
        biggest = max(abs(b[1] - a[1]) for a, b in zip(shown, shown[1:]))
        self.assertLess(math.radians(biggest) * radius, 0.5)
        self.assertGreaterEqual(len(shown), 3 * len(shown_while_sweeping("watching", 1)))
        self.assertEqual((shown[0][1], shown[-1][1]), (0.0, 0.0))

    def test_the_quick_sweeps_keep_their_rate_and_what_explorer_pays_for_them(self):
        for state in ("recovering", "failed"):
            with self.subTest(state):
                self.assertEqual(tray.icon_frame_ms(state, 100, fine=self.FINE), MOTION["turn_frame_ms"])
        self.assertEqual(tray.icon_frame_ms("watching", SWEEP_AT + 10, fine=self.FINE), MOTION["glide_frame_ms"])
        self.assertEqual(tray.icon_frame_ms("watching", 10, fine=self.FINE), MOTION["breathe_frame_ms"])
        self.assertEqual(tray.icon_frame_ms("attention", 10, fine=self.FINE), MOTION["breathe_frame_ms"])

    def test_the_fine_steps_are_the_plain_ones_where_they_meet_and_reduce_motion_holds_them(self):
        for state in tray.ICON_STATES:
            for elapsed in (0, 1600, SWEEP_AT + 400, SWEEP_AT + 3520, 99999):
                with self.subTest(state=state, elapsed=elapsed):
                    self.assertEqual(tray.icon_frame(state, elapsed, 100, reduced=True, fine=self.FINE), (0, TOP))
                    self.assertIsNone(tray.icon_frame_ms(state, elapsed, 100, reduced=True, fine=self.FINE))
                    fine, level = tray.icon_frame(state, elapsed, fine=self.FINE)
                    plain, plain_level = tray.icon_frame(state, elapsed)
                    self.assertEqual(level, plain_level)
                    self.assertLessEqual(abs(fine - plain * self.FINE), self.FINE // 2)

    def test_at_home_after_the_sweep_the_timer_waits_for_the_next_breath_in_one_go(self):
        """Home after watching's sweep, nothing changes until the next breath: a frame each glide there woke the
        icon about 49 times a cycle for nothing. It now waits for the breath in one go - as many glide frames as
        reach it, so it wakes on the tick the glide would have - and over two whole loops it shows the very frames
        it showed, at the very moments, as many of them; only the wakes that changed nothing are gone."""
        def old_rule(at):
            if tray.icon_turn("watching", at) is not None:
                return MOTION["glide_frame_ms"]
            return MOTION["breathe_frame_ms"]

        def run(rule):
            at, shown, wakes, resting = 0.0, [], 0, 0
            while at < 2 * LOOP:
                frame = tray.icon_frame("watching", at, at, fine=self.FINE)
                if not shown or shown[-1][1] != frame:
                    shown.append((at, frame))
                wakes += 1
                if tray.icon_turn("watching", at) == 0.0 and (at % LOOP) - SWEEP_AT > 2 * SWEEPS["watching"][1]:
                    resting += 1
                at += math.ceil(rule(at) / TICK - 1e-9) * TICK
            return shown, wakes, resting

        new_shown, new_wakes, new_resting = run(lambda at: tray.icon_frame_ms("watching", at, at, fine=self.FINE))
        old_shown, old_wakes, old_resting = run(old_rule)
        self.assertEqual(new_shown, old_shown, "the same frames at the same moments")
        self.assertGreaterEqual(old_resting, 2 * 40)
        self.assertLessEqual(new_resting, 2 * 2, "a wake or so a rest, not one a glide")
        self.assertLessEqual(new_wakes, old_wakes - 2 * 40)
        # The breath and the sweep themselves keep their rates; the plain table and the quick sweeps never rest so.
        self.assertEqual(tray.icon_frame_ms("watching", SWEEP_AT + 10, fine=self.FINE), MOTION["glide_frame_ms"])
        self.assertEqual(tray.icon_frame_ms("watching", LOOP - 1000), MOTION["turn_frame_ms"])
        self.assertEqual(tray.icon_frame_ms("watching", 10, fine=self.FINE), MOTION["breathe_frame_ms"])

    def test_the_icon_builds_the_fine_table_and_steps_and_times_by_the_table_it_has(self):
        built = []
        with unittest.mock.patch.object(animation, "build_icon_frames",
                                        lambda size, fine=1: built.append((size, fine))), \
                unittest.mock.patch.object(animation.threading, "Thread",
                                           lambda target, **_: types.SimpleNamespace(start=target)):
            icon = tray.Tray(strings={})
            icon._build_frames_later(16)
        self.assertEqual(built, [(16, self.FINE)])
        icon = tray.Tray(strings={})
        icon._hwnd = 12345
        icon._frames = tray.IconFrames(16, self.FINE)
        icon._icon_state, icon._motion_allowed = "watching", True
        fake = FakeUser32()
        at = icon._epoch + (SWEEP_AT + 1700) / 1000.0
        with unittest.mock.patch.object(animation, "_dll", lambda name: fake), \
                unittest.mock.patch.object(time, "monotonic", lambda: at):
            icon._sync_motion()
        self.assertEqual(fake.timers, {2: MOTION["glide_frame_ms"]})
        position, _ = tray.icon_frame("watching", SWEEP_AT + 1700, fine=self.FINE)
        self.assertNotEqual(position % self.FINE, 0, "pick a moment between two plain positions")
        with unittest.mock.patch.object(popup, "_icon_from_pixels", lambda pixels, width, height: 7):
            changed, replaced = icon._frame_for(at)
        self.assertTrue(changed)
        self.assertEqual(replaced, [None])
        self.assertEqual(icon._frame_key[0], position)


# ------------------------------------------------------------------------ the icon, on Windows
class FakeUser32:
    """Timers on a window that does not exist, recorded instead of set."""

    def __init__(self):
        self.timers = {}
        self.calls = []

    def SetTimer(self, hwnd, ident, interval, proc):
        self.calls.append(("set", ident, interval))
        self.timers[ident] = interval
        return ident

    def KillTimer(self, hwnd, ident):
        self.calls.append(("kill", ident))
        self.timers.pop(ident, None)
        return True


class TimerTests(unittest.TestCase):
    """The frame timer runs only while something moves, at the interval the moment wants."""

    def make(self, state="watching", allowed=True):
        icon = tray.Tray(strings={})
        icon._hwnd = 12345
        icon._frames = object.__new__(tray.IconFrames)
        icon._icon_state = state
        icon._motion_allowed = allowed
        return icon

    def sync(self, icon, now):
        fake = FakeUser32()
        with unittest.mock.patch.object(animation, "_dll", lambda name: fake), \
                unittest.mock.patch.object(time, "monotonic", lambda: now):
            icon._sync_motion()
        return fake

    def test_the_timers_are_the_tick_and_the_frame_and_the_tick_is_unchanged(self):
        self.assertEqual((tray.TIMER_TICK, tray.TIMER_FRAME), (1, 2))

    def test_breathing_then_sweeping_then_breathing(self):
        icon = self.make()
        base = icon._epoch
        breathe, turn = MOTION["breathe_frame_ms"], MOTION["turn_frame_ms"]
        fake = self.sync(icon, base + 1.0)
        self.assertEqual(fake.timers, {2: breathe})
        fake = self.sync(icon, base + (SWEEP_AT + 100) / 1000.0)
        self.assertEqual(fake.timers, {2: turn})
        fake = self.sync(icon, base + (LOOP + 100) / 1000.0)
        self.assertEqual(fake.timers, {2: breathe})
        # Unchanged intervals ask Windows for nothing.
        fake = self.sync(icon, base + (LOOP + 400) / 1000.0)
        self.assertEqual(fake.calls, [])

    def test_nothing_moving_means_no_timer_at_all(self):
        for state, allowed in (("idle", True), ("watching", False), ("recovering", False)):
            with self.subTest(state=state, allowed=allowed):
                icon = self.make(state, allowed)
                icon._motion_ms = 300                      # as if it had been running
                fake = self.sync(icon, icon._epoch + 5.0)
                self.assertEqual(fake.calls, [("kill", 2)])
                self.assertIsNone(icon._motion_ms)
        icon = self.make()
        icon._frames = False                                # the table could not be built
        icon._motion_ms = 200
        self.assertEqual(self.sync(icon, icon._epoch + 1.0).calls, [("kill", 2)])

    def test_attention_and_a_failure_keep_the_timer_for_as_long_as_they_last(self):
        """Until v0.6.8 attention's one pulse ran the timer for 1.4 s and then stopped it."""
        for state, interval in (("attention", MOTION["breathe_frame_ms"]), ("failed", MOTION["turn_frame_ms"])):
            with self.subTest(state):
                icon = self.make(state)
                icon._state_since = icon._epoch
                self.assertEqual(self.sync(icon, icon._epoch + 0.5).timers, {2: interval})
                icon._motion_ms = interval
                self.assertEqual(self.sync(icon, icon._epoch + 600.0).calls, [])


class ObserveTests(unittest.TestCase):
    """What the one-second tick asks Windows, and when it asks at all."""

    def observe(self, snapshot, *, reduced=False, contrast=False, saver=False, rect=(0, 0, 16, 16),
                locked=False, overflowed=False):
        icon = tray.Tray(strings={})
        icon._hwnd = 12345
        icon._frames = object.__new__(tray.IconFrames)
        icon._session_locked = locked
        asked = []

        def overflow():
            asked.append("overflow")
            return overflowed
        icon._placement = types.SimpleNamespace(overflowed=overflow)      # never this machine's registry

        def rect_of(hwnd, uid=1):
            asked.append("rect")
            return rect
        with unittest.mock.patch.object(popup, "reduced_motion", lambda: asked.append("reduced") or reduced), \
                unittest.mock.patch.object(popup, "high_contrast", lambda: asked.append("contrast") or contrast), \
                unittest.mock.patch.object(animation, "battery_saver", \
                                           lambda: asked.append("saver") or saver), \
                unittest.mock.patch.object(popup, "icon_rect", rect_of), \
                unittest.mock.patch.object(animation, "overflow_open", lambda: False):   # a closed flyout, never this desktop's
            icon._observe(snapshot)
        return icon, asked

    def test_a_watching_icon_may_move_when_nothing_holds_it(self):
        icon, asked = self.observe({"enabled": True})
        self.assertEqual(icon._icon_state, "watching")
        self.assertTrue(icon._motion_allowed)
        self.assertIn("rect", asked)

    def test_each_reason_holds_it_still(self):
        for options in ({"reduced": True}, {"contrast": True}, {"saver": True}, {"locked": True},
                        {"overflowed": True}, {"rect": None}):
            with self.subTest(options):
                icon, asked = self.observe({"enabled": True}, **options)
                self.assertFalse(icon._motion_allowed)
                if "rect" not in options and "overflowed" not in options:
                    self.assertNotIn("rect", asked)        # the shell is not asked once something holds it
                    self.assertNotIn("overflow", asked)    # nor is Windows' setting for this icon read

    def test_windows_own_setting_for_the_icon_is_what_says_it_is_in_the_overflow_area(self):
        """Windows 11 (build 26200) gives an icon in the overflow flyout the overflow button's rectangle rather than
        nothing, so `icon_rect` cannot see it there: the icon moved where nobody could see it, at explorer.exe's cost.
        Windows' own setting for the icon is asked first, and the shell only if that does not hold it still."""
        icon, asked = self.observe({"enabled": True}, overflowed=True)
        self.assertFalse(icon._motion_allowed)
        self.assertEqual([step for step in asked if step in ("overflow", "rect")], ["overflow"])
        icon, asked = self.observe({"enabled": True}, overflowed=None)     # Windows does not say: the rule as it was
        self.assertTrue(icon._motion_allowed)
        self.assertEqual([step for step in asked if step in ("overflow", "rect")], ["overflow", "rect"])

    def test_a_still_state_asks_windows_nothing(self):
        icon, asked = self.observe({"enabled": False})
        self.assertEqual(icon._icon_state, "idle")
        self.assertFalse(icon._motion_allowed)
        self.assertEqual(asked, [])

    def test_the_icon_keeps_no_badge_state(self):
        icon, _ = self.observe({"enabled": True, "waiting": 2, "next_at": time.time() + 60})
        self.assertEqual(icon._icon_state, "watching")
        icon, _ = self.observe({"enabled": True, "running": 1})
        self.assertEqual(icon._icon_state, "recovering")
        self.assertFalse(hasattr(icon, "_badge_token"))
        self.assertFalse(hasattr(icon, "_badge"))

    def test_a_locked_or_disconnected_session_stops_it_and_unlocking_lets_it_go(self):
        icon = tray.Tray(strings={})
        with unittest.mock.patch.object(icon, "_refresh", lambda: None):
            icon._session_changed(tray.WTS_SESSION_LOCK)
            self.assertTrue(icon._session_locked)
            icon._session_changed(tray.WTS_SESSION_UNLOCK)
            self.assertFalse(icon._session_locked)
            icon._session_changed(tray.WTS_CONSOLE_DISCONNECT)
            self.assertTrue(icon._session_away)
            icon._session_changed(tray.WTS_REMOTE_CONNECT)
            self.assertFalse(icon._session_away)


class StoredReduceMotionTests(unittest.TestCase):
    """Reduce motion saved from the window holds the icon at its next one-second tick.

    The watcher takes up a changed settings file only at its own tick, poll_seconds away - 30 s
    by default and up to an hour - and a Save from the window wakes nothing. The icon learned of
    the setting only there, or when its popup or menu opened, so somebody who had just turned
    Reduce motion on watched it breathe and turn for up to that long. It looks for itself now,
    on the tick that decides whether it may move: one look at the file's stamp while there is
    something to move, a read only when the file changed.
    """

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.control = control.Control(Path(folder.name))       # a scratch home, never the real one
        self.control.update_settings({"reduce_motion": False})
        self.reads = 0
        read = self.control.get_settings

        def counted():
            self.reads += 1
            return read()
        self.control.get_settings = counted
        self.addCleanup(popup.set_reduce_motion, popup.theme._reduce_motion_setting)
        popup.set_reduce_motion(False)
        self.logged = []
        self.icon = tray.Tray(strings={}, control=self.control, log=self.logged.append)
        self.icon._hwnd = 12345
        self.icon._frames = object.__new__(tray.IconFrames)

    def tick(self, snapshot=None):
        """The motion half of one tick. Windows' animations on, no High Contrast, no battery saver
        and the icon on the taskbar: the product's own Reduce motion is all that can hold it."""
        self.icon._placement = types.SimpleNamespace(overflowed=lambda: False)   # never this machine's registry
        with unittest.mock.patch.object(popup, "reduced_motion", lambda: popup.theme._reduce_motion_setting), \
                unittest.mock.patch.object(popup, "high_contrast", lambda: False), \
                unittest.mock.patch.object(animation, "battery_saver", lambda: False), \
                unittest.mock.patch.object(popup, "icon_rect", lambda hwnd, uid=1: (0, 0, 16, 16)):
            self.icon._observe(snapshot or {"enabled": True})
        return self.icon._motion_allowed

    def store(self, **changes):
        """What the window's Save does: the control layer writes the file, and nothing is woken."""
        path = self.control.settings_path()
        before = path.stat().st_mtime_ns
        self.control.update_settings(changes)
        while path.stat().st_mtime_ns == before:                # never two writes inside one stamp
            time.sleep(0.01)
            self.control.update_settings(changes)

    def test_a_reduce_motion_saved_from_the_window_holds_the_icon_at_the_next_tick(self):
        self.assertTrue(self.tick())
        self.store(reduce_motion=True)
        self.assertFalse(self.tick(), "the icon kept moving until the watcher's own tick")
        self.store(reduce_motion=False)
        self.assertTrue(self.tick())
        self.assertEqual(self.logged, [])

    def test_a_watcher_tick_that_read_the_file_just_before_the_save_is_overruled_a_second_later(self):
        self.store(reduce_motion=True)
        self.assertFalse(self.tick())
        popup.set_reduce_motion(False)                          # the watcher, with what it read a moment before
        self.assertFalse(self.tick())

    def test_the_file_is_read_again_only_when_it_changed(self):
        self.tick()
        reads = self.reads
        for _ in range(5):
            self.tick()
        self.assertEqual(self.reads, reads)
        self.store(reduce_motion=True)
        self.tick()
        self.assertEqual(self.reads, reads + 1)

    def test_an_icon_with_nothing_to_move_reads_nothing(self):
        self.store(reduce_motion=True)
        self.assertFalse(self.tick({"enabled": False}))          # paused: grey and still already
        self.assertEqual(self.reads, 0)

    def test_an_unreadable_file_keeps_the_setting_there_is_and_says_so_once(self):
        popup.set_reduce_motion(True)
        read = self.control.get_settings
        with unittest.mock.patch.object(self.control, "get_settings", side_effect=OSError("locked")):
            for _ in range(3):
                self.assertFalse(self.tick())
        self.assertEqual(self.logged, ["tray settings read failed (OSError)"])
        self.control.get_settings = read
        self.assertTrue(self.tick(), "the file, readable again, says motion is allowed")
        self.assertEqual(len(self.logged), 1)


class StoredDesignTests(StoredReduceMotionTests):
    """The Design saved from the window never moves or holds the icon: every design moves it alike, and Reduce
    motion holds it in each. v0.6.10's Still held it, and was taken up on this tick for that; since v0.6.11 a
    Still stored by v0.6.10 reads as Reduce motion (settings._migrate), so it holds the icon at the next tick
    as it always did. The icon's own pixels are the same in every design. (Every test of Reduce motion above
    runs here again, with the design's own below it.)
    """

    def setUp(self):
        super().setUp()
        self.addCleanup(popup.set_design, popup.design_setting())
        popup.set_design("soft")
        self.control.update_settings({"design": "soft"})

    def store_still(self):
        """What v0.6.10 wrote when somebody chose Still: the design, and Reduce motion off beside it."""
        path = self.control.settings_path()
        before = path.stat().st_mtime_ns
        stored = dict(json.loads(path.read_text(encoding="utf-8")), design="still", reduce_motion=False)
        while path.stat().st_mtime_ns == before:                # never two writes inside one stamp
            path.write_text(json.dumps(stored), encoding="utf-8")
            time.sleep(0.01)

    def test_a_still_stored_by_v0610_holds_the_icon_at_the_next_tick(self):
        self.assertTrue(self.tick())
        self.store_still()
        self.assertFalse(self.tick(), "a stored Still is Reduce motion")
        self.assertTrue(popup.theme._reduce_motion_setting)
        self.store(reduce_motion=False)
        self.assertTrue(self.tick())
        self.assertEqual(self.logged, [])

    def test_every_design_keeps_it_moving_and_reduce_motion_holds_each(self):
        for design in settings.DESIGNS:
            with self.subTest(design):
                self.store(design=design, reduce_motion=False)
                self.assertTrue(self.tick())
                self.store(reduce_motion=True)
                self.assertFalse(self.tick())

    def test_the_motion_tick_takes_up_reduce_motion_and_not_the_design(self):
        """The design is taken up where it is drawn - the popup and its menu opening, the watcher's read - and never
        on the tick that decides whether the icon moves, which it no longer has any say in."""
        self.store(design="plain")
        self.tick()
        self.assertEqual(popup.design_setting(), "soft")

    def test_nothing_that_draws_or_moves_the_icon_reads_the_design(self):
        """The mark is not a theme token: the icon's frames are the brand's in every design, and whether they
        move is the stoppers' alone."""
        root = Path(__file__).resolve().parents[1] / "src" / "antigravity_auto_resume"
        for path in (root / "ui" / "tray" / "motion.py", root / "brand" / "mark.py",
                     root / "ui" / "tray" / "animation.py"):
            with self.subTest(path.name):
                self.assertNotIn("design", path.read_text(encoding="utf-8"))


class FakeRegistry:
    """HKEY_CURRENT_USER as `IconPlacement` reads it: {key path: {value name: value}}, and what was read."""

    def __init__(self, keys, fail=None):
        # The dict itself, not a copy: a test that changes a setting under the placement changes what it reads.
        self.keys, self.fail, self.reads = keys, fail, []

    def subkeys(self, path):
        self.reads.append(("subkeys", path))
        if self.fail == "subkeys":
            raise OSError("no such key")
        if path not in self.keys and not any(name.startswith(path + "\\") for name in self.keys):
            raise FileNotFoundError(path)
        return sorted(name[len(path) + 1:] for name in self.keys
                      if name.startswith(path + "\\") and "\\" not in name[len(path) + 1:])

    def value(self, path, name):
        self.reads.append(("value", path, name))
        if self.fail == "value":
            raise OSError("cannot read")
        return self.keys.get(path, {}).get(name)


class PlacementTests(unittest.TestCase):
    """Whether Windows keeps this icon in the overflow flyout, read from Windows' own setting for it.

    `Shell_NotifyIconGetRect` cannot answer it: on Windows 11 (build 26200) an icon in the overflow flyout is given
    the overflow button's rectangle, so the icon animated where nobody saw it and explorer.exe paid for every frame.
    Windows writes what it did with each icon under its own per-user key (`tray_place.NOTIFY_ICON_SETTINGS`), one
    key per icon, and `IsPromoted` is 1 for an icon it shows on the taskbar. Only a fake registry is read here, never this
    machine's.
    """

    EXE = r"C:\Users\ExampleUser\.antigravity-auto-resume\runtime\pythonw.exe"
    SETTINGS = place.NOTIFY_ICON_SETTINGS
    CHEVRON = place.TRAY_NOTIFY

    def entry(self, promoted=None, path=None, uid=1, **extra):
        value = {"ExecutablePath": self.EXE if path is None else path, "UID": uid}
        if promoted is not None:
            value["IsPromoted"] = promoted
        value.update(extra)
        return value

    def placement(self, keys, executable=None, fail=None, folders=None):
        reader = FakeRegistry(keys, fail=fail)
        return place.IconPlacement(executable or self.EXE, reader=reader,
                                   folders=folders or (lambda guid: None)), reader

    def test_an_icon_windows_shows_on_the_taskbar_is_not_in_the_overflow_area(self):
        placement, _ = self.placement({self.SETTINGS + r"\17": self.entry(1)})
        self.assertIs(placement.overflowed(), False)

    def test_an_icon_windows_has_not_promoted_is(self):
        for promoted in (0, None):
            with self.subTest(promoted=promoted):
                placement, _ = self.placement({self.SETTINGS + r"\17": self.entry(promoted)})
                self.assertIs(placement.overflowed(), True)

    def test_an_icon_windows_says_nothing_about_leaves_the_rule_as_it_was(self):
        for keys in ({}, {self.SETTINGS + r"\17": self.entry(0, path=r"C:\Python313\pythonw.exe")},
                     {self.SETTINGS + r"\17": self.entry(0, uid=2)},
                     {self.SETTINGS + r"\17": self.entry(0, IconGuid="{1a2b}")}):
            with self.subTest(keys=sorted(keys.values(), key=repr)):
                placement, _ = self.placement(keys)
                self.assertIsNone(placement.overflowed())

    def test_a_registry_that_cannot_be_read_leaves_the_rule_as_it_was(self):
        for fail in ("subkeys", "value"):
            with self.subTest(fail=fail):
                placement, _ = self.placement({self.SETTINGS + r"\17": self.entry(0)}, fail=fail)
                self.assertIsNone(placement.overflowed())

    def test_the_path_is_read_as_windows_writes_it(self):
        """Windows writes a path under a known folder as that folder's GUID; case and separators are its own."""
        # Any known folder's GUID: the reader looks up whatever Windows wrote and the fake folders
        # map answers, so this one is made up rather than FOLDERID_ProgramFiles itself.
        guid = "{deadbeef-0000-4000-8000-000000000017}"
        keys = {self.SETTINGS + r"\17": self.entry(0, path=guid + r"\Python313\pythonw.exe")}
        folders = {guid: r"C:\Program Files"}.get
        placement, _ = self.placement(keys, executable=r"C:\PROGRAM FILES\Python313\pythonw.exe", folders=folders)
        self.assertIs(placement.overflowed(), True)
        placement, _ = self.placement(keys, executable=r"C:\Program Files (x86)\Python313\pythonw.exe",
                                      folders=folders)
        self.assertIsNone(placement.overflowed(), "another folder's Python is another icon")
        placement, _ = self.placement(keys, executable=r"C:\Program Files\Python313\pythonw.exe",
                                      folders=lambda name: None)
        self.assertIsNone(placement.overflowed(), "a folder Windows will not name is nothing to go on")

    def test_with_the_overflow_flyout_turned_off_every_icon_is_on_the_taskbar(self):
        keys = {self.SETTINGS + r"\17": self.entry(0), self.CHEVRON: {"SystemTrayChevronVisibility": 0}}
        placement, reader = self.placement(keys)
        self.assertIs(placement.overflowed(), False)
        self.assertEqual([step for step in reader.reads if step[0] == "subkeys"], [])
        keys[self.CHEVRON] = {"SystemTrayChevronVisibility": 1}
        placement, _ = self.placement(keys)
        self.assertIs(placement.overflowed(), True)

    def test_the_entry_is_found_once_and_read_again_every_tick(self):
        keys = {self.SETTINGS + r"\17": self.entry(0)}
        placement, reader = self.placement(keys)
        self.assertIs(placement.overflowed(), True)
        searches = len([step for step in reader.reads if step[0] == "subkeys"])
        self.assertEqual(searches, 1)
        for _ in range(5):
            self.assertIs(placement.overflowed(), True)
        self.assertEqual(len([step for step in reader.reads if step[0] == "subkeys"]), searches)
        # The setting changed under it - somebody dragged the icon onto the taskbar - and the next tick sees it.
        keys[self.SETTINGS + r"\17"]["IsPromoted"] = 1
        self.assertIs(placement.overflowed(), False)

    def test_an_icon_windows_has_not_written_yet_is_looked_for_again_but_not_every_tick(self):
        keys = {}
        clock = [1000.0]
        placement, reader = self.placement(keys)
        placement.clock = lambda: clock[0]
        self.assertIsNone(placement.overflowed())
        self.assertIsNone(placement.overflowed())
        self.assertEqual(len([step for step in reader.reads if step[0] == "subkeys"]), 1)
        clock[0] += place.IconPlacement.LOOK_AGAIN_S
        keys[self.SETTINGS + r"\17"] = self.entry(0)            # the shell wrote the icon's settings
        self.assertIs(placement.overflowed(), True)
        self.assertEqual(len([step for step in reader.reads if step[0] == "subkeys"]), 2)

    def test_an_entry_that_goes_is_looked_for_again(self):
        keys = {self.SETTINGS + r"\17": self.entry(0)}
        clock = [1000.0]
        placement, reader = self.placement(keys)
        placement.clock = lambda: clock[0]
        self.assertIs(placement.overflowed(), True)
        keys.pop(self.SETTINGS + r"\17")
        clock[0] += place.IconPlacement.LOOK_AGAIN_S
        self.assertIsNone(placement.overflowed())
        keys[self.SETTINGS + r"\21"] = self.entry(1)            # written again, and promoted this time
        clock[0] += place.IconPlacement.LOOK_AGAIN_S
        self.assertIs(placement.overflowed(), False)

    def test_one_promoted_entry_among_this_icon_s_is_enough(self):
        placement, _ = self.placement({self.SETTINGS + r"\17": self.entry(0),
                                       self.SETTINGS + r"\21": self.entry(1)})
        self.assertIs(placement.overflowed(), False)

    @unittest.skipUnless(os.name == "nt", "the registry is Windows'")
    def test_this_machine_answers_without_writing_anything(self):
        """The real reader, on this machine: whatever it says, it is a bool or None and nothing was written."""
        placement = place.IconPlacement()
        answer = placement.overflowed()
        self.assertIn(answer, (True, False, None))
        self.assertTrue(place.process_image().lower().endswith(".exe"))


@unittest.skipUnless(os.name == "nt", "icon handles are Windows'")
class SwapTests(unittest.TestCase):
    """Frames swapped on a fake shell: the real HICONs, made and destroyed."""

    def make(self):
        icon = tray.Tray(strings={}, log=lambda message: self.logged.append(message))
        icon._hwnd = 12345
        icon._icon = 1                                     # a base icon exists; never drawn here
        icon._frames = tray.IconFrames(16, MOTION["tray_fine"])     # the notification area's own table
        icon._icon_state = "recovering"
        icon._motion_allowed = True
        icon._notify_icon = lambda: True                   # the shell is not told
        icon._sync_motion = lambda: None
        return icon

    def setUp(self):
        self.logged = []

    def test_five_hundred_frames_hold_two_icons_at_most_and_leak_nothing(self):
        original = tray._dll
        real = original("user32")
        popup._declare()
        alive = set()
        most = [0]
        made = popup._icon_from_pixels

        def making(pixels, width, height):
            handle = made(pixels, width, height)
            alive.add(handle)
            most[0] = max(most[0], len(alive))
            return handle

        class Spy:
            def __getattr__(self, name):
                return getattr(real, name)

            def DestroyIcon(self, handle):
                alive.discard(handle)
                return real.DestroyIcon(handle)

        spy = Spy()
        icon = self.make()
        clock = [icon._epoch]
        with unittest.mock.patch.object(popup, "_icon_from_pixels", making), \
                unittest.mock.patch.object(animation, "_dll", \
                                           lambda name: spy if name == "user32" else original(name)), \
                unittest.mock.patch.object(time, "monotonic", lambda: clock[0]):
            for _ in range(20):                                    # warm the cache and the GDI heaps
                clock[0] += 0.2
                icon._animate()
            before = popup.gui_resources()
            for _ in range(500):
                clock[0] += 0.2
                icon._animate()
            after = popup.gui_resources()
            self.assertLessEqual(most[0], 2)
            self.assertEqual(len(alive), 1)                       # the one on show
            self.assertLessEqual(after[0] - before[0], 2, "GDI objects grew from %d to %d" % (before[0], after[0]))
            self.assertLessEqual(after[1] - before[1], 2, "USER objects grew from %d to %d" % (before[1], after[1]))
            spy.DestroyIcon(icon._frame_icon)
        self.assertEqual(self.logged, [])

    def test_an_unchanged_frame_is_not_swapped(self):
        icon = self.make()
        icon._icon_state = "idle"
        icon._motion_allowed = False
        swaps = []
        icon._notify_icon = lambda: swaps.append(1) or True
        try:
            icon._animate()
            icon._animate()
            icon._animate()
            self.assertEqual(len(swaps), 1)
        finally:
            tray._dll("user32").DestroyIcon(icon._frame_icon)

    def test_the_first_frame_replaces_the_ico_and_keeps_it(self):
        icon = self.make()
        icon._icon_state = "watching"
        icon._shown_icon = icon._icon
        changed, replaced = icon._frame_for(time.monotonic())
        try:
            self.assertTrue(changed)
            self.assertEqual(replaced, [None])                  # the .ico is the icon's own, never destroyed here
            self.assertEqual(icon._icon, 1)
            self.assertIs(icon._shown_icon, icon._frame_icon)
        finally:
            user32 = tray._dll("user32")
            for handle in replaced + [icon._frame_icon]:
                if handle:
                    user32.DestroyIcon(handle)


@unittest.skipUnless(sys.platform == "win32", "Windows notification area")
class LiveMotionTests(unittest.TestCase):
    def test_a_paused_icon_is_its_grey_frame_and_everything_goes_when_it_stops(self):
        icon = tray.Tray(icon_path=ROOT / "assets" / "antigravity-auto-resume.ico", strings={})
        self.assertTrue(icon.start())
        try:
            icon.update({"enabled": False})
            deadline = time.monotonic() + 5
            while (not icon._frame_key or icon._icon_state != "idle") and time.monotonic() < deadline:
                time.sleep(0.05)
            self.assertTrue(icon._frames)
            self.assertEqual(icon._icon_state, "idle")
            self.assertEqual(icon._frame_key, (0, tray.icon_head_colour("idle")))   # and no badge on it
            self.assertIsNone(icon._motion_ms)                   # grey and still: no frame timer
        finally:
            icon.stop()
        self.assertFalse(icon._thread.is_alive())
        self.assertIsNone(icon._frame_icon)

    def test_without_its_own_ico_the_icon_builds_no_frames(self):
        icon = tray.Tray(icon_path=ROOT / "no-such.ico", strings={})
        self.assertTrue(icon.start())
        try:
            time.sleep(0.3)
            self.assertIsNone(icon._frames)
            self.assertIsNone(icon._frame_icon)
        finally:
            icon.stop()


if __name__ == "__main__":
    unittest.main()
