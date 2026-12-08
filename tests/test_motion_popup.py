"""The notification-area popup in the README's motion picture (build/motion_popup.py): opened from the icon, used by a pointer.

What the picture shows is only what the product does (ui/popup): the popup opens from a click on the icon (the story
before it, the hover card, is tests/test_motion_tray_story.py's) and is there until a click elsewhere closes it; its light
breathes on the clock of the state it shows, at the popup's own frame timer; its countdowns are drawn again each second it
is open; a press on a row's switch fades the switch while the answer is awaited, and the answer makes it glide in brand's
transition time on brand's curve. Drawn with Windows' GDI+, offscreen, in memory: nothing is written and nothing is put on
the screen.

The pictures themselves are the main session's (build/make_motion.py popup-en popup-ko); nothing here reads them
except for their sizes, which are the stills' - a picture drawn on one machine is not compared with another's fonts.
"""
from __future__ import annotations

import os
from pathlib import Path
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parents[1]
for _path in (str(ROOT / "src"), str(ROOT / "build"), str(ROOT / "tests")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import make_motion  # noqa: E402
import motion_plan  # noqa: E402

# The tray's tick (Windows' 15.625 ms timer): the pointer is drawn no coarser, as in every motion picture.
POINTER_STEP = 16
SPRITE_SHA256 = "0302f637912ac449e6d3ec03c6bcbc1e0f883a7c92d206ade80bccd213a097bb"
PLANS = (("popup-en", "en", "docs/images/tray-popup-motion.png", "docs/images/tray-popup.png"),
         ("popup-ko", "ko", "docs/images/tray-popup-motion-ko.png", "docs/images/tray-popup-ko.png"))


def plan_of(name):
    return motion_plan.load(make_motion.plan_path(name))


def _by_row(pairs):
    """[(moment, row)] grouped into the runs of one row, in order."""
    groups = []
    for pair in pairs:
        if groups and groups[-1][-1][1] == pair[1] and pair[0] - groups[-1][-1][0] < 200:
            groups[-1].append(pair)
        else:
            groups.append([pair])
    return groups


class PopupPlanTests(unittest.TestCase):
    def test_the_popup_is_planned_in_both_languages_and_drawn_only_when_named_or_with_all(self):
        self.assertEqual(make_motion.POPUP_PLANS, ("popup-en", "popup-ko"))
        self.assertEqual(make_motion.ALL_PLANS, make_motion.PLAN_NAMES + make_motion.CARD_PLANS
                         + make_motion.POPUP_PLANS + make_motion.LOGO_PLANS)
        self.assertNotIn("popup-en", make_motion.PLAN_NAMES, "the README's two are drawn without them")

    def test_each_plan_writes_beside_the_card_s_and_leaves_the_still_to_the_screenshot_generator(self):
        import make_screenshots as shots
        for name, locale, output, still in PLANS:
            with self.subTest(name):
                plan = plan_of(name)
                self.assertEqual(plan["output"], output)
                self.assertNotEqual(plan["output"], still, "the still is make_screenshots', checked against its manifest")
                self.assertEqual(plan["popup"], {"scale": shots.POPUP_SCALE, "locale": locale, "still": still})
                for absent in ("window", "card"):
                    self.assertNotIn(absent, plan)
                self.assertEqual(plan["pointer"], {"rest": [856, 760], "scale": shots.POPUP_SCALE},
                                 "a pointer of the picture's own size, resting right of the picture, off the canvas")
                self.assertLessEqual(plan["ripple_step"], POINTER_STEP)
                self.assertIs(plan["canvas"].get("transparent"), True,
                              "the popup floats on a clear ground, with only its own shadow (the owner, 2026-11-16)")
                self.assertNotIn("ground", plan["canvas"], "and no canvas colour is laid under it")
                self.assertEqual(plan["canvas"].get("theme"), shots.THEME)
                self.assertTrue(make_motion.icon_moments(plan, motion_plan.plan_end(plan)),
                                "the strip's icon moves on its own timer")

    def test_the_canvas_holds_the_committed_still_whole_above_the_strip_and_the_budget_is_the_cards_ceiling(self):
        """The popup's still, card and shadow, is the picture's whole width; under it the gap the product keeps from the
        taskbar and the strip: nothing of the card or of its shadow is cut off (the shadow reaches past the card's edge
        the product keeps from the screen's, so the strip runs on past the screen's edge to the canvas's)."""
        import make_screenshots as shots
        from antigravity_auto_resume import brand
        for name, _locale, _output, still in PLANS:
            with self.subTest(name):
                plan = plan_of(name)
                width, height = (int(part) for part in shots.dimensions(ROOT / still).split("x"))
                strip = plan["taskbar"]
                pad = 68          # still_pad at 200 %: the deepest theme's shadow reach, which the still keeps round the card
                gap = int(round(brand.SPACING["m"] * shots.POPUP_SCALE))
                self.assertEqual(plan["canvas"]["size"], [width, strip["top"] + strip["height"]])
                self.assertEqual(strip["top"], height - pad + gap, "the card's bottom, the gap, then the strip")
                self.assertEqual(strip["edge"], width - pad + gap, "the card's right edge, the gap, then the screen's edge")
                self.assertLessEqual(strip["edge"], width)
                self.assertEqual(plan["budget"], {"cap": 4000000}, "quality over size: a ceiling, no target")

    def test_the_picture_is_whole_breaths_long_so_it_loops_without_a_jump_in_the_light(self):
        from antigravity_auto_resume import brand
        for name, *_rest in PLANS:
            with self.subTest(name):
                plan = plan_of(name)
                end = motion_plan.plan_end(plan)
                self.assertEqual(end % brand.GLOW["waiting_ms"], 0)
                self.assertEqual(plan["length"], [end, end])

    def test_the_sequence_is_each_row_off_then_on_while_the_popup_is_open_and_it_is_closed_at_both_ends(self):
        for name, *_rest in PLANS:
            with self.subTest(name):
                frames = motion_plan.expand(plan_of(name))
                self.assertEqual((frames[0].t, frames[0].popup), (0, ()), "frame 1 is the strip alone, no popup")
                self.assertEqual(frames[-1].popup, (), "and so is the last: the popup is closed where it loops back")
                opened = [frame for frame in frames if frame.popup]
                first = dict(opened[0].popup)
                self.assertEqual((first["off"], first["busy"]), ((), ()), "it opens untouched")
                self.assertEqual(opened[0].t, first["opened"])
                self.assertEqual([frame.t for frame in opened], sorted(frame.t for frame in opened))
                self.assertEqual(frames.index(opened[-1]) - frames.index(opened[0]), len(opened) - 1,
                                 "it is open from the click to the click elsewhere, with no gap")
                states = [(dict(frame.popup)["busy"], dict(frame.popup)["off"]) for frame in opened]
                order = []
                for state in states:
                    if not order or order[-1] != state:
                        order.append(state)
                self.assertEqual(order, [((), ()), ((1,), ()), ((), (1,)), ((1,), (1,)), ((), ()),
                                         ((2,), ()), ((), (2,)), ((2,), (2,)), ((), ())])
                self.assertEqual(states[-1], states[0], "both rows are on again when it is closed")
                self.assertEqual(dict(opened[-1].popup)["glides"], (), "and no glide is running")

    def test_a_press_waits_then_the_answer_glides_the_switch_for_brand_s_transition_time(self):
        from antigravity_auto_resume import brand
        from antigravity_auto_resume.ui.popup import window
        for name, *_rest in PLANS:
            with self.subTest(name):
                plan = plan_of(name)
                steps = [step for scene in plan["scenes"] for step in scene["steps"]]
                for step in steps:
                    if "switch" in step:
                        self.assertEqual(step["step"], window.FRAME_MS, "the popup's frame timer")
                        self.assertGreaterEqual(step["frames"] * step["step"], brand.MOTION["transition_ms"],
                                                "the glide is cut short")
                        self.assertLess((step["frames"] - 1) * step["step"], brand.MOTION["transition_ms"],
                                        "and not held past its end")
                    if "ask" in step:
                        self.assertEqual(step["step"], window.FRAME_MS)
                self.assertEqual(plan["light_step_ms"], window.FRAME_MS)
                glides = [dict(frame.popup)["glides"] for frame in motion_plan.expand(plan) if frame.popup]
                self.assertTrue(any(glides))
                starts = {(row, glide) for case in glides for row, glide in case}
                self.assertEqual(sorted((row, glide[1], glide[2]) for row, glide in starts),
                                 [(1, 0.0, 1.0), (1, 1.0, 0.0), (2, 0.0, 1.0), (2, 1.0, 0.0)])

    def test_a_frame_is_held_for_the_popup_s_own_timer_and_the_pointer_s_own_while_it_moves_or_clicks(self):
        from antigravity_auto_resume import brand
        from antigravity_auto_resume.ui.popup import motion, window
        for name, *_rest in PLANS:
            with self.subTest(name):
                frames, delays, end = make_motion.schedule(plan_of(name))
                self.assertEqual(sum(delays), end)
                for frame, delay in zip(frames, delays):
                    if not frame.popup:
                        continue
                    pointing = frame.pointer[0] == "move" or motion_plan.ripple_at(frame) is not None
                    opening = frame.t - dict(frame.popup)["opened"] < brand.MOTION["transition_ms"]
                    if opening:
                        self.assertLessEqual(delay, motion.GLIDE_FRAME_MS, "its opening runs on the card's quick frames")
                    elif pointing:
                        self.assertLessEqual(delay, window.FRAME_MS, frame.t)
                    else:
                        self.assertGreaterEqual(delay, window.FRAME_MS - 3, frame.t)

    def test_the_pointer_comes_to_the_icon_visits_the_top_switch_then_the_last_row_s_clicks_elsewhere_and_leaves(self):
        away = (("at", (420, 933)),)
        rest = (("at", (856, 760)),)
        for name, *_rest in PLANS:
            with self.subTest(name):
                frames = motion_plan.expand(plan_of(name))
                rests = []
                for frame in frames:
                    if frame.pointer[0] == "at" and (not rests or rests[-1] != frame.pointer[1]):
                        rests.append(frame.pointer[1])
                self.assertEqual(rests, [rest, "tray.icon", "popup.switch.1", "popup.switch.2", away, rest])
                moves = [frame.pointer for frame in frames if frame.pointer[0] == "move"]
                self.assertTrue(moves)
                self.assertEqual({move[1:3] for move in moves}, {(rest, "tray.icon"), ("tray.icon", "popup.switch.1"),
                                                                 ("popup.switch.1", "popup.switch.2"),
                                                                 ("popup.switch.2", away), (away, rest)})

    def test_the_pointer_moves_on_brand_s_curve_at_the_pointer_s_cadence(self):
        for name, *_rest in PLANS:
            with self.subTest(name):
                plan = plan_of(name)
                for scene in plan["scenes"]:
                    for step in scene["steps"]:
                        if "move" in step or "press" in step:
                            self.assertLessEqual(step["step"], POINTER_STEP)
                frames = motion_plan.expand(plan)
                first = [frame.pointer for frame in frames if frame.pointer[0] == "move"
                         and frame.pointer[1:3] == ((("at", (856, 760)),), "tray.icon")]
                count = len(first)
                self.assertEqual([move[3] for move in first],
                                 [round(1.0 if count == 1 else motion_plan.ease(index / float(count - 1)), 6)
                                  for index in range(count)])

    def test_each_click_is_a_press_then_the_answer_of_the_row_it_is_on(self):
        from antigravity_auto_resume import brand
        for name, *_rest in PLANS:
            with self.subTest(name):
                frames = motion_plan.expand(plan_of(name))
                presses = sorted({frame.ripple for frame in frames if frame.ripple}, key=lambda ripple: ripple[1])
                self.assertEqual([target for target, _start in presses],
                                 ["tray.icon"] + ["popup.switch.1"] * 2 + ["popup.switch.2"] * 2 + [(("at", (420, 933)),)])
                presses = presses[1:-1]          # the click that opens the popup and the one elsewhere that closes it
                busy = [(frame.t, dict(frame.popup)["busy"][0]) for frame in frames
                        if frame.popup and dict(frame.popup)["busy"]]
                glides = sorted({(glide[0], row) for frame in frames if frame.popup
                                 for row, glide in dict(frame.popup)["glides"]})
                for (target, start), (asked, row), (answered, glided) in zip(
                        presses, [min(group) for group in _by_row(busy)], glides):
                    self.assertEqual(row, int(target.rsplit(".", 1)[1]), "the row the pointer is on")
                    self.assertEqual(glided, row)
                    self.assertEqual(asked, start + 6 * POINTER_STEP, "the press is let go, then it asks")
                    self.assertEqual(answered, asked + 3 * 33, "and the answer comes after its wait")
                    pressed = [frame for frame in frames if dict(frame.window).get("pressed") == target
                               and start <= frame.t < asked]
                    self.assertEqual(len(pressed), 6, "the arrow is pressed for the click")
                    self.assertTrue(all(frame.pointer == ("at", target) for frame in pressed))
                    self.assertLess(answered + brand.MOTION["transition_ms"], start + 2400)

    def test_both_rows_are_switched_off_and_on_again_and_end_on(self):
        for name, *_rest in PLANS:
            with self.subTest(name):
                frames = motion_plan.expand(plan_of(name))
                seen = {dict(frame.popup)["off"] for frame in frames if frame.popup}
                self.assertEqual(seen, {(), (1,), (2,)})
                self.assertEqual(dict([frame for frame in frames if frame.popup][-1].popup)["off"], ())

    def test_the_dry_run_counts_the_frames_and_writes_nothing(self):
        import io
        from contextlib import redirect_stdout
        out = io.StringIO()
        with redirect_stdout(out), mock.patch.object(make_motion, "write_manifest") as written:
            self.assertEqual(make_motion.main(["popup-en", "--dry-run"]), 0)
        written.assert_not_called()
        self.assertIn("popup-en -> docs/images/tray-popup-motion.png", out.getvalue())
        self.assertIn("502 frames, 13.20 s", out.getvalue())
        self.assertIn("targets: popup.switch.1, popup.switch.2, tray.icon", out.getvalue())


class PopupStepTests(unittest.TestCase):
    def plan(self, *steps):
        return {"format": "car-motion/1", "name": "t", "scenes": [{"id": "S", "steps": list(steps)}]}

    def test_a_press_or_an_answer_needs_an_open_popup_and_a_row_counted_from_one(self):
        for step in ({"ask": 1}, {"switch": 1, "to": "off"}):
            with self.subTest(step), self.assertRaises(motion_plan.PlanError):
                motion_plan.check(self.plan(step, {"hold": 100}))
        for row in (0, "1", True):
            with self.subTest(row), self.assertRaises(motion_plan.PlanError):
                motion_plan.check(self.plan({"popup": "open"}, {"ask": row}))

    def test_a_switch_goes_to_a_new_place_and_never_to_the_one_it_is_in(self):
        for steps in ([{"switch": 1, "to": "on"}], [{"switch": 1, "to": "off"}, {"switch": 1, "to": "off"}],
                      [{"switch": 1, "to": "maybe"}]):
            with self.subTest(steps), self.assertRaises(motion_plan.PlanError):
                motion_plan.check(self.plan({"popup": "open"}, *steps))

    def test_it_opens_and_closes_once_each_and_a_step_does_one_thing(self):
        for steps in ([{"popup": "open"}, {"popup": "open"}], [{"popup": "close"}], [{"popup": "slide"}],
                      [{"popup": "open", "ask": 1}]):
            with self.subTest(steps), self.assertRaises(motion_plan.PlanError):
                motion_plan.check(self.plan(*steps))

    def test_a_glide_that_is_over_is_let_go_and_the_row_stays_where_it_went(self):
        frames = motion_plan.expand(self.plan({"popup": "open", "hold": 100}, {"switch": 2, "to": "off", "frames": 5,
                                                                              "step": 33}, {"hold": 400}))
        late = dict(frames[-1].popup)
        self.assertEqual((late["off"], late["glides"]), ((2,), ()))
        self.assertTrue(dict(frames[1].popup)["glides"])


class PopupInputTests(unittest.TestCase):
    def test_what_the_picture_is_made_from_is_the_popup_and_the_sequence_and_not_the_window_or_the_card(self):
        import make_screenshots as shots
        plan = plan_of("popup-en")
        before = make_motion.render_input(plan)
        self.assertNotEqual(before, make_motion.render_input(plan_of("popup-ko")))
        with mock.patch.object(shots, "window_digest", return_value="moved"):
            self.assertEqual(make_motion.render_input(plan), before)
        with mock.patch.object(shots, "popup_drawing", return_value="moved"):
            self.assertNotEqual(make_motion.render_input(plan), before)
        real = shots.input_digest
        moved = ROOT / "build" / "motion_popup.py"
        with mock.patch.object(shots, "input_digest", side_effect=lambda p: "moved" if Path(p) == moved else real(p)):
            self.assertNotEqual(make_motion.render_input(plan), before)

    def test_the_other_pictures_are_not_made_from_the_popup(self):
        import make_screenshots as shots
        plan = plan_of("card-en")
        before = make_motion.render_input(plan)
        with mock.patch.object(shots, "popup_drawing", return_value="moved"):
            self.assertEqual(make_motion.render_input(plan), before)


@unittest.skipUnless(os.name == "nt", "the popup is drawn with Windows' GDI+")
class PopupDrawnTests(unittest.TestCase):
    """The popup's own picture (its layer: the card and its shadow, the still's size) at the frames of the plan."""

    @classmethod
    def setUpClass(cls):
        import motion_popup
        cls.motion_popup = motion_popup
        cls.plan = plan_of("popup-en")
        cls.frames, _delays, _end = make_motion.schedule(cls.plan)
        cls.popup = motion_popup.PopupFrames("en", scale=2.0)
        cls.width, cls.height = cls.popup.size              # the layer's own: the committed still's size
        cls.closed = bytes(cls.width * cls.height * 4)      # a clear layer: RGBA, every byte 0
        cls.opened = next(frame.t for frame in cls.frames if frame.popup)

    @classmethod
    def tearDownClass(cls):
        cls.popup.close()

    def at(self, rel):
        """The first frame `rel` ms after the popup was opened, or later."""
        return next(frame for frame in self.frames if frame.popup and frame.t >= self.opened + rel)

    def draw(self, rel):
        return self.popup.drawn(self.at(rel), self.closed)

    def changed(self, one, other):
        """(left, top, right, bottom) of the pixels two pictures differ in, or None."""
        width = self.width
        rows = [y for y in range(self.height) if one[y * width * 4:(y + 1) * width * 4]
                != other[y * width * 4:(y + 1) * width * 4]]
        if not rows:
            return None
        columns = [x for y in rows for x in range(width) if one[(y * width + x) * 4:(y * width + x) * 4 + 4]
                   != other[(y * width + x) * 4:(y * width + x) * 4 + 4]]
        return min(columns), rows[0], max(columns) + 1, rows[-1] + 1

    def test_the_popup_once_opened_is_the_popup_the_still_generator_draws(self):
        """Drawn here by both, on this machine: whatever its fonts, the popup is the still's own pixels, its light at the
        first moment of its breath as the still draws it."""
        import make_screenshots as shots
        arrived = self.at(160)
        self.assertTrue(self.popup.opening(arrived)[2], "it has arrived: its fade and its rise are over")
        with tempfile.TemporaryDirectory() as name:
            still = Path(name) / "still.png"
            shots.render_popup(still, "en")
            self.assertTrue(self.popup.is_the_still(arrived, self.closed, still))
            other = Path(name) / "other.png"
            shots.render_popup(other, "ko")
            self.assertFalse(self.popup.is_the_still(arrived, self.closed, other),
                             "a popup of another language is not the still")

    def test_the_popup_is_on_a_clear_ground_its_card_opaque_and_its_shadow_with_its_own_alpha(self):
        """The owner, 2026-11-16: the picture is RGBA - nothing at the corners, the card itself opaque, the float
        shadow soft in between - not the card laid on the window's grey canvas."""
        picture = self.draw(160)
        self.assertEqual(len(picture), self.width * self.height * 4)
        alpha = picture[3::4]
        for x, y in ((0, 0), (self.width - 1, 0), (0, self.height - 1), (self.width - 1, self.height - 1)):
            self.assertEqual(alpha[y * self.width + x], 0, "the corner (%d, %d) is clear" % (x, y))
        self.assertEqual(alpha[(self.height // 2) * self.width + self.width // 2], 255, "the card is opaque")
        self.assertTrue(any(0 < value < 255 for value in alpha), "and the shadow keeps its own alpha")
        self.assertEqual(max(alpha), 255)

    def first(self, test):
        return next(index for index, frame in enumerate(self.frames) if test(frame))

    def picture(self, index):
        return self.popup.drawn(self.frames[index], self.closed)

    def ticks(self, index):
        frame = self.frames[index]
        return (frame.t - dict(frame.popup)["opened"]) // 1000

    def test_the_popup_is_drawn_in_every_frame_it_is_open_and_no_frame_of_it_is_empty(self):
        for index, frame in enumerate(self.frames):
            if frame.popup:
                self.assertNotEqual(self.picture(index), self.closed, "frame at %d ms is the empty canvas" % frame.t)
            else:
                self.assertEqual(self.picture(index), self.closed, "and none is drawn at %d ms, closed" % frame.t)

    def test_while_nothing_is_asked_only_the_light_moves_until_a_countdown_is_drawn_again(self):
        light = self.changed(self.draw(160), self.draw(990))
        self.assertIsNotNone(light)
        left, top, right, bottom = light
        self.assertLess(right - left, 120)
        self.assertLess(bottom - top, 120)
        later = self.changed(self.draw(990), self.draw(1023))
        self.assertIsNotNone(later)
        self.assertGreater(later[3] - later[1], bottom - top, "the second that passed redraws the counts and rows' words")

    def test_a_press_fades_the_first_switch_and_after_that_only_the_light_moves(self):
        busy = self.first(lambda frame: frame.popup and dict(frame.popup)["busy"] == (1,))
        switch = self.popup.bounds()["popup.switch.1"]
        fade = self.changed(self.picture(busy - 1), self.picture(busy))
        self.assertIsNotNone(fade)
        self.assertTrue(fade[0] <= switch[0] and switch[0] + switch[2] <= fade[2] and fade[1] <= switch[1]
                        and switch[1] + switch[3] <= fade[3], "the whole first switch is drawn faded")
        later = next(index for index in range(busy + 1, len(self.frames) - 1)
                     if all(dict(self.frames[at].popup)["busy"] == (1,) and self.ticks(at) == self.ticks(index)
                            for at in (index - 1, index)))
        waiting = self.changed(self.picture(later - 1), self.picture(later))
        self.assertTrue(waiting is None or waiting[2] - waiting[0] < 120, "while the answer is awaited, the light")

    def test_the_glide_is_the_product_s_amount_at_each_frame_and_ends_where_the_answer_put_the_switch(self):
        from antigravity_auto_resume import brand
        from antigravity_auto_resume.ui.popup.motion import glide_amount
        gliding = [index for index, frame in enumerate(self.frames) if frame.popup and dict(frame.popup)["glides"]]
        started = dict(self.frames[gliding[0]].popup)["glides"][0][1][0]
        amounts = [glide_amount((started, 1.0, 0.0), started + index * 33)[0] for index in range(6)]
        self.assertEqual(amounts[0], 1.0)
        self.assertEqual(amounts[-1], 0.0)
        self.assertEqual(amounts, sorted(amounts, reverse=True))
        self.assertAlmostEqual(amounts[1], 1.0 - brand.ease(33 / float(brand.MOTION["transition_ms"])))
        pairs = [(a, b) for a, b in zip(gliding, gliding[1:]) if b == a + 1]
        self.assertTrue(pairs and all(self.changed(self.picture(a), self.picture(b)) for a, b in pairs[:3]),
                        "the knob is moving")

    def test_the_pointer_is_off_the_canvas_in_frame_one_and_after_it_leaves_and_draws_nothing_there(self):
        import motion_compose
        width = self.plan["canvas"]["size"][0]
        bounds = self.popup.bounds()
        leaves = self.first(lambda frame: frame.pointer[0] == "at" and isinstance(frame.pointer[1], tuple)
                            and dict(frame.pointer[1]).get("at") == (856, 760) and frame.t > self.opened)
        gone = len(self.frames)
        for index in [0] + list(range(leaves, gone)):
            frame = self.frames[index]
            x, y = motion_compose.pointer_at(frame, bounds, (0, 0))
            self.assertGreaterEqual(x - 1, width, "the arrow is right of the picture: %d ms" % frame.t)
            self.assertIsNone(motion_plan.ripple_at(frame))
            picture = bytearray(self.closed)
            motion_compose.draw_pointer(picture, self.width, self.height, x, y, scale=2.0)
            self.assertEqual(bytes(picture), self.closed, "nothing of it is drawn")

    def test_the_loop_is_seamless_the_pointer_gone_and_the_state_the_same_at_both_ends(self):
        import motion_compose
        width = self.plan["canvas"]["size"][0]
        bounds = self.popup.bounds()
        first, last = self.frames[0], self.frames[-1]
        for frame in (first, last):
            x, _y = motion_compose.pointer_at(frame, bounds, (0, 0))
            self.assertGreaterEqual(x - 1, width, "no pointer at either end")
            self.assertIsNone(motion_plan.ripple_at(frame))
        self.assertEqual(first.popup, last.popup)
        self.assertEqual(self.plan["length"][1] % 4400, 0, "whole breaths: the light is where it began")

    def test_the_pointer_arrives_on_each_switch_and_is_drawn_there_over_it(self):
        import motion_compose
        bounds = self.popup.bounds()
        for row in (1, 2):
            target = "popup.switch.%d" % row
            index = self.first(lambda frame: frame.pointer == ("at", target) and frame.popup
                               and dict(frame.popup)["busy"] == (row,))
            frame = self.frames[index]
            x, y = motion_compose.pointer_at(frame, bounds, (0, 0))
            left, top, wide, tall = bounds[target]
            self.assertEqual((x, y), (left + wide / 2.0, top + tall / 2.0), "its tip on the switch's centre")
            picture = bytearray(self.picture(index))
            motion_compose.draw_pointer(picture, self.width, self.height, x, y, scale=2.0)
            self.assertNotEqual(bytes(picture), self.picture(index))

    def test_the_pointer_shape_is_the_same_bytes_from_the_same_inputs_and_none_of_this_machine(self):
        import hashlib
        import motion_compose
        shape = motion_compose.arrow_sprite(2.0)
        motion_compose._SPRITES.clear()
        again = motion_compose.arrow_sprite(2.0)
        self.assertEqual(shape, again)
        self.assertEqual(hashlib.sha256(repr(again).encode("ascii")).hexdigest(), SPRITE_SHA256)
        drawn = []
        for _ in range(2):
            canvas = bytearray(self.closed)
            motion_compose.draw_pointer(canvas, self.width, self.height, 616.0, 457.0, scale=2.0, pressed=True,
                                        ripple=(0.5, 0.5), accent=(0, 120, 212))
            drawn.append(bytes(canvas))
        self.assertEqual(drawn[0], drawn[1])
        self.assertNotEqual(drawn[0], self.closed)

    def test_the_row_that_is_off_is_drawn_as_the_model_draws_it_and_the_light_stays_waiting(self):
        vm_on, _plan = self.popup.view((), (), 2)
        vm_off, _plan = self.popup.view((1,), (), 2)
        self.assertEqual(vm_on["light"], vm_off["light"], "turning one task off does not change the watcher's light")
        self.assertEqual((vm_on["tasks"][0]["checked"], vm_off["tasks"][0]["checked"]), (True, False))
        self.assertEqual(vm_on["tasks"][0]["tone"], "waiting")
        self.assertEqual(vm_off["tasks"][0]["tone"], "paused")
        self.assertEqual(vm_on["counts"], vm_off["counts"])
        self.assertEqual(vm_on["tasks"][1:], vm_off["tasks"][1:])


if __name__ == "__main__":
    unittest.main()
