r"""Where the window waits for data, a quiet skeleton - and only when the wait is long enough to be seen (taken from Codex
Auto Resume's v0.6.27 line).

The maintainer, 2026-12-07: loading should not show ("로딩 되는 게 티 나지 않아보이게"). Every place the Dashboard waits for its
data - the Overview's, Pending's, History's and Diagnostics' facts and lists until the first snapshot, Statistics until its
numbers, the compatibility card until its view - showed "-" or "Loading..." or "Nothing yet" in their places. Now each shows
a skeleton (gui/SoftSkeleton.cs): flat bars in a tone one step from the ground (the palette's well, Palette.Inset), with
the design's small corner, no lift and no shadow; a list's are rows as tall as its own, a bar in each column inset as
DrawCell insets its words, as many as fill what shows. One soft band sweeps across them, eased, a pass every 1.4 s, the
other way in a mirrored window. A wait answered within BusyHold.Milliseconds (150 ms) shows nothing; a skeleton shown fades
out in brand's transition when its data comes; with motion reduced the bars stand still and go at once. The sweep's timer
runs only while a skeleton is seen; it is paint only - a value is laid out at least as wide as its bar, nothing else moves.
What a screen reader says is what it said ("status.loading", "-"): no new words.

Source checks for the Dashboard's waits, and a live probe: standalone controls - a list on its own, a list in a mirrored
panel, a populated list, a value - in a window cloaked on a monitor (or 30000 px off the desktop), never activated; the
skeleton's state, its timer and the list's own paints read as they come - states and counts, no pixels. GUI test module (it
shows a window, cloaked): run on its own, through gui_lock.sh.
"""
from __future__ import annotations

import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
for _path in (str(ROOT / "src"), str(ROOT / "build"), str(ROOT / "tests")):
    if _path not in sys.path:
        sys.path.insert(0, _path)

import cloaked_monitor  # noqa: E402
import guiscan  # noqa: E402

CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


def declared(source: str, declaration: str) -> str:
    """The method declared by `declaration` in gui/`source`, by its braces (a call of the same name is never it)."""
    text = (ROOT / "gui" / source).read_text(encoding="utf-8")
    return guiscan._block(text, text.index(declaration))


class SourceTests(unittest.TestCase):
    def test_the_first_snapshot_ends_its_wait_with_the_pages_layout_held(self):
        apply = declared("DashboardData.cs", "private void ApplySnapshot(")
        self.assertLess(apply.index("HoldPages()"), apply.index("snapshotSkeleton.End();"))
        self.assertIn("snapshotSkeleton.End();", declared("DashboardData.cs", "private void MarkUnavailable("))

    def test_statistics_and_compatibility_end_their_waits_as_their_answers_are_written(self):
        load = declared("DashboardActions.cs", "private void LoadStatistics(bool afterChange)")
        self.assertLess(load.index("MarkStatisticsUnavailable();"), load.index("statsSkeleton.End();"))
        # In the finally, so that numbers whose writing threw still end the wait (and its timer).
        self.assertLess(load.index("finally"), load.index("statsSkeleton.End();"))
        self.assertLess(load.index("statsSkeleton.End();"), load.index("LayOutHeld(held);"))
        shown = declared("DashboardCompat.cs", "private void ShowCompatibility(")
        self.assertIn("EndCompatWait();", shown)
        ended = declared("DashboardCompat.cs", "private void EndCompatWait(")
        self.assertIn("if (compatView != null || compatUnreadable) compatSkeleton.End();", ended)

    def test_a_layout_audit_and_a_pinned_picture_never_show_a_skeleton(self):
        waits = declared("Dashboard.cs", "private void SetUpWaits(")
        self.assertIn("Func<bool> off = delegate { return auditing || RenderPinned; };", waits)
        self.assertIn("if (snapshot == null) snapshotSkeleton.Begin();", waits)

    def test_the_waiting_words_stay_what_a_screen_reader_says(self):
        # The bars are paint: the "Loading..." lines keep their words (status.loading), no new catalog key.
        pages = (ROOT / "gui" / "DashboardPages.cs").read_text(encoding="utf-8")
        self.assertGreaterEqual(pages.count('"status.loading"'), 3)
        skeleton = (ROOT / "gui" / "SoftSkeleton.cs").read_text(encoding="utf-8")
        self.assertNotIn("S(\"", skeleton)
        for forbidden in ("PrintWindow", "BitBlt", "CopyFromScreen", "DrawToBitmap"):
            self.assertNotIn(forbidden, skeleton)


PROBE = r"""
using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed class SkeletonProbeForm : Form
    {
        protected override bool ShowWithoutActivation { get { return true; } }
        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams p = base.CreateParams;
                p.ExStyle |= 0x80 | 0x08000000;   // a tool window that never activates
                return p;
            }
        }
    }

    internal static class SkeletonProbe
    {
        [STAThread]
        internal static int Main(string[] argv)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            Application.SetUnhandledExceptionMode(UnhandledExceptionMode.ThrowException);
            try { return Run(argv[0]); }
            catch (Exception e) { File.WriteAllText(argv[0], "{\"error\":" + Json.Write(e.ToString()) + "}"); return 3; }
        }

        private static void Pump(int ms, Func<bool> until)
        {
            var all = System.Diagnostics.Stopwatch.StartNew();
            while (all.ElapsedMilliseconds < ms)
            {
                Application.DoEvents();
                if (until != null && until()) return;
                Thread.Sleep(5);
            }
        }

        private static SoftList MakeList(Control parent, Rectangle bounds)
        {
            var list = new SoftList();
            list.View = View.Details;
            list.FullRowSelect = true;
            list.BorderStyle = BorderStyle.None;
            list.BackColor = Palette.Card;
            list.RightToLeft = RightToLeft.No;
            list.SmallImageList = new ImageList();
            list.SmallImageList.ImageSize = new Size(1, Math.Max(16, Soft.Px(34)));
            list.OwnerDraw = true;
            list.DrawColumnHeader += delegate(object s, DrawListViewColumnHeaderEventArgs e) { e.DrawDefault = true; };
            list.DrawItem += delegate { };
            list.DrawSubItem += delegate(object s, DrawListViewSubItemEventArgs e) { e.DrawText(); };
            list.Columns.Add("one", 260);
            list.Columns.Add("two", 180);
            list.Columns.Add("three", 200);
            list.Bounds = bounds;
            parent.Controls.Add(list);
            return list;
        }

        private static List<object> Boxes(IEnumerable<Rectangle> boxes)
        {
            var all = new List<object>();
            foreach (Rectangle box in boxes) all.Add(new List<object> { (double)box.Left, (double)box.Top, (double)box.Width, (double)box.Height });
            return all;
        }

        private static int Run(string outPath)
        {
            Theme.Opened = "light";
            Design.Opened = "soft";
            Palette.AdoptDesign("soft");
            Palette.Adopt(Theme.Current("light"));
            // This PC's settings decide nothing: motion allowed, nothing ambient, unless a case says otherwise.
            Soft.WindowsAnimates = delegate { return true; };
            Soft.ReduceMotionSetting = false;
            TaskbarMark.BatterySaverOn = delegate { return false; };
            TaskbarMark.SessionLockedOn = delegate { return false; };
            Motion.AskAmbientAgain();
            var said = new Dictionary<string, object>();
            said["busy_hold"] = (double)BusyHold.Milliseconds;
            said["duration"] = (double)Motion.Duration;
            said["pass"] = (double)Skeleton.PassMilliseconds;
            said["tone_on_card"] = Skeleton.Tone(Palette.Card).ToArgb() == Palette.Inset.ToArgb();
            said["tone_on_well_differs"] = Skeleton.Tone(Palette.Inset).ToArgb() != Palette.Inset.ToArgb();

            var form = new SkeletonProbeForm();
            form.FormBorderStyle = FormBorderStyle.None;
            form.StartPosition = FormStartPosition.Manual;
            form.ShowInTaskbar = false;
            form.BackColor = Palette.Card;
            form.ClientSize = new Size(1500, 420);
            form.Location = new Point(-30000, -30000);
            IntPtr h = form.Handle;
            SoftList list = MakeList(form, new Rectangle(0, 0, 700, 300));
            var mirrored = new Panel();
            mirrored.RightToLeft = RightToLeft.Yes;
            mirrored.Bounds = new Rectangle(720, 0, 700, 300);
            form.Controls.Add(mirrored);
            SoftList mirroredList = MakeList(mirrored, new Rectangle(0, 0, 700, 300));
            var label = new WrapLabel();
            label.AutoSize = true;
            label.Text = "7";
            label.Location = new Point(0, 320);
            form.Controls.Add(label);
            form.Show();
            said["cloaked"] = CloakedMonitor.Enter(form);
            Pump(300, null);
            int wordsWidth = label.GetPreferredSize(Size.Empty).Width;
            said["label_words_width"] = (double)wordsWidth;

            // ---- a wait answered within the hold shows nothing
            {
                var wait = new SkeletonWait(list, label);
                list.Skeleton = wait;
                label.Skeleton = wait;
                bool seen = false, ran = false;
                wait.Begin();
                Pump(40, delegate { seen |= wait.OnScreen; ran |= Skeleton.Running; return false; });
                wait.End();
                Pump(300, delegate { seen |= wait.OnScreen; ran |= Skeleton.Running; return false; });
                var quick = new Dictionary<string, object>();
                quick["seen"] = seen;
                quick["ran"] = ran;
                quick["delaying_after"] = wait.Delaying;
                said["quick"] = quick;
                list.Skeleton = null;
                label.Skeleton = null;
                wait.Dispose();
            }

            // ---- a wait still on after the hold: bars, swept, then faded
            {
                var wait = new SkeletonWait(list, label);
                list.Skeleton = wait;
                label.Skeleton = wait;
                var slow = new Dictionary<string, object>();
                var clock = System.Diagnostics.Stopwatch.StartNew();
                wait.Begin();
                slow["label_width_waiting"] = (double)label.GetPreferredSize(Size.Empty).Width;
                slow["label_bar_width"] = (double)label.SkeletonWidth;
                Pump(3000, delegate { return wait.OnScreen; });
                slow["first_on_screen_ms"] = (double)clock.ElapsedMilliseconds;
                slow["on_screen"] = wait.OnScreen;
                slow["strength"] = wait.Strength;
                Pump(60, null);
                slow["running"] = Skeleton.Running;
                int own = list.OwnPaints;
                Pump(400, null);
                slow["own_paints"] = (double)(list.OwnPaints - own);
                slow["running_later"] = Skeleton.Running;
                List<int> bottoms;
                slow["bars"] = (double)list.SkeletonBars(out bottoms).Count;
                wait.End();
                slow["fading"] = wait.Fading;
                var strengths = new List<object>();
                var fade = System.Diagnostics.Stopwatch.StartNew();
                Pump(Motion.Duration + 400, delegate { strengths.Add(wait.Strength); return !wait.OnScreen && !Skeleton.Running; });
                slow["fade_ms"] = (double)fade.ElapsedMilliseconds;
                slow["strengths"] = strengths;
                slow["on_screen_after"] = wait.OnScreen;
                slow["running_after"] = Skeleton.Running;
                slow["count_after"] = (double)Skeleton.Count;
                Pump(50, null);
                slow["label_width_after"] = (double)label.GetPreferredSize(Size.Empty).Width;
                said["slow"] = slow;
                list.Skeleton = null;
                label.Skeleton = null;
                wait.Dispose();
            }

            // ---- motion reduced: the bars stand still and go at once
            {
                Soft.ReduceMotionSetting = true;
                var wait = new SkeletonWait(list);
                list.Skeleton = wait;
                var reduced = new Dictionary<string, object>();
                wait.Begin();
                Pump(3000, delegate { return wait.OnScreen; });
                reduced["on_screen"] = wait.OnScreen;
                bool ran = false;
                Pump(300, delegate { ran |= Skeleton.Running; return false; });
                reduced["ran"] = ran;
                wait.End();
                reduced["fading"] = wait.Fading;
                reduced["on_screen_after"] = wait.OnScreen;
                said["reduced"] = reduced;
                list.Skeleton = null;
                wait.Dispose();
                Soft.ReduceMotionSetting = false;
            }

            // ---- owners not on screen: no clock, no timer
            {
                var wait = new SkeletonWait(list);
                list.Skeleton = wait;
                var hidden = new Dictionary<string, object>();
                list.Visible = false;
                wait.Begin();
                bool seen = false;
                Pump(400, delegate { seen |= wait.OnScreen; return false; });
                hidden["seen_while_hidden"] = seen;
                hidden["delaying_while_hidden"] = wait.Delaying;
                list.Visible = true;
                hidden["delaying_once_shown"] = wait.Delaying;
                var clock = System.Diagnostics.Stopwatch.StartNew();
                Pump(3000, delegate { return wait.OnScreen; });
                hidden["on_screen_ms_after_shown"] = (double)clock.ElapsedMilliseconds;
                Pump(100, null);
                hidden["running_shown"] = Skeleton.Running;
                list.Visible = false;
                Pump(300, null);
                hidden["running_hidden_again"] = Skeleton.Running;
                list.Visible = true;
                Pump(100, null);
                hidden["running_shown_again"] = Skeleton.Running;
                wait.End();
                said["hidden"] = hidden;
                list.Skeleton = null;
                wait.Dispose();
                Pump(Motion.Duration + 200, null);
            }

            // ---- the rows: the list's own row height, its columns, the height that shows; mirrored, the other way
            {
                var rows = new Dictionary<string, object>();
                SoftList full = MakeList(form, new Rectangle(0, 0, 700, 300));
                for (int i = 0; i < 30; i++) full.Items.Add(new ListViewItem(new[] { "a" + i, "b", "c" }));
                Pump(100, null);
                rows["item_height"] = (double)full.GetItemRect(0).Height;
                rows["empty_row_height"] = (double)full.EmptyRowHeight;
                full.Dispose();
                foreach (SoftList one in new[] { list, mirroredList })
                {
                    var each = new Dictionary<string, object>();
                    List<int> bottoms;
                    each["bars"] = Boxes(one.SkeletonBars(out bottoms));
                    each["places"] = Boxes(one.ColumnPlaces());
                    Rectangle header = one.HeaderBounds;
                    each["header_bottom"] = (double)header.Bottom;
                    each["height"] = (double)one.ClientSize.Height;
                    each["row"] = (double)one.RowHeight;
                    each["inset_before"] = (double)Soft.Px(10);
                    each["inset_after"] = (double)Soft.Px(4);
                    rows[one == list ? "left_to_right" : "mirrored"] = each;
                }
                said["rows"] = rows;
            }

            // ---- the band: across in a pass, eased, the other way in a mirrored window (a picture's clock)
            {
                var other = new SkeletonProbeForm();
                other.RightToLeft = RightToLeft.Yes;
                other.FormBorderStyle = FormBorderStyle.None;
                other.StartPosition = FormStartPosition.Manual;
                other.Location = new Point(-30000, -30000);
                other.ClientSize = form.ClientSize;
                var inside = new Panel();
                inside.Bounds = new Rectangle(0, 0, 100, 100);
                other.Controls.Add(inside);
                IntPtr made = other.Handle;
                var band = new Dictionary<string, object>();
                var along = new List<object>();
                var back = new List<object>();
                Rectangle room = form.RectangleToScreen(form.ClientRectangle);
                Rectangle otherRoom = other.RectangleToScreen(other.ClientRectangle);
                float half = 0;
                try
                {
                    foreach (double at in new[] { 200.0, 500.0, 900.0, 1200.0, 200.0 + Skeleton.PassMilliseconds })
                    {
                        Transition.RenderMs = at;
                        float middle;
                        Skeleton.BandAt(list, out middle, out half);
                        along.Add((double)(middle - room.Left));
                        Skeleton.BandAt(inside, out middle, out half);
                        back.Add((double)(otherRoom.Right - middle));
                    }
                }
                finally { Transition.RenderMs = Transition.Live; }
                band["along"] = along;
                band["back"] = back;
                band["half"] = (double)half;
                band["width"] = (double)room.Width;
                said["band"] = band;
                other.Dispose();
            }

            said["uncloaked_on_monitor"] = CloakedMonitor.Leave(form);
            form.Close();
            form.Dispose();
            File.WriteAllText(outPath, Json.Write(said), new UTF8Encoding(false));
            return 0;
        }
    }
}
"""


class NetworkWaitTests(unittest.TestCase):
    """The skeleton where the window waits for GitHub - Check for updates' answer, Install another version...'s list, the
    compatibility refresh's new values. The same SkeletonWait (150 ms, from first on screen, the fade, reduced motion, Off);
    the words that say what is asked stay, and a screen reader hears them as before."""

    def test_check_for_updates_shows_a_bar_where_its_answer_goes_while_github_is_asked(self):
        steps = declared("DashboardPages.cs", "private IEnumerator<bool> DiagnosticsSteps(")
        self.assertIn("ShowWaiting(updateSkeleton, 112, diagUpdate);", steps)
        check = declared("DashboardMaintenance.cs", "private void CheckForUpdates(")
        asking = check.index('diagUpdate.Text = S("diag.update_asking", "asking...");')
        begun = check.index("updateSkeleton.Begin();")
        self.assertLess(asking, begun, "the words a screen reader hears are written as the wait begins")
        self.assertLess(begun, check.index("QueueUserWorkItem"))
        # Ended as the answer is written - before the question to install an update or a pre-release stands over the window.
        written = check.index("diagUpdate.Text = UpdateFact(answer, current, latest);")
        ended = check.index("updateSkeleton.End();")
        self.assertLess(written, ended)
        self.assertLess(ended, check.index("OfferUpdate("))
        self.assertLess(ended, check.index("ReportCompatibilityLine("))
        # A check refused at once (no bootstrap) begins nothing.
        self.assertLess(check.index('ReportUpdate("incomplete"'), begun)

    def test_install_another_version_shows_skeleton_rows_while_github_is_asked_for_the_list(self):
        build = declared("DashboardVersions.cs", "private Form BuildVersions(")
        self.assertIn("((SoftList)view).Skeleton = versionsSkeleton;", build)
        # Built for an audit, the dialog asks nothing and begins no wait; the asking line stays under the list.
        self.assertNotIn("versionsSkeleton.Begin();", build)
        self.assertIn('S("pick.asking", "Asking GitHub for the list of releases...")', build)
        start = declared("DashboardVersions.cs", "private void StartVersionsListing(")
        self.assertLess(start.index("versionsSkeleton.Begin();"), start.index("QueueUserWorkItem"))
        rows = declared("DashboardVersions.cs", "private void ShowVersionRows(")
        self.assertLess(rows.index("versionsList.EndUpdate();"), rows.index("versionsSkeleton.End();"),
                        "the bars fade over the rows, not over an empty list before them")
        # Closed before its answer: the wait ends with the dialog, so the next listing's begins afresh (Begin does nothing
        # while a wait is on).
        opened = declared("DashboardVersions.cs", "private void OpenVersions(")
        self.assertLess(opened.index("ShowDialog(this)"), opened.index("versionsSkeleton.End();"))
        self.assertLess(opened.index("versionsSkeleton.End();"), opened.index("ConfirmPick("))

    def test_the_compatibility_refresh_holds_the_cards_values_in_their_bars_until_its_answer(self):
        refresh = declared("DashboardCompat.cs", "private void RefreshCompatibility(")
        note = refresh.index('SetCompatNote(S("diag.compat_refreshing", "Asking GitHub for the compatibility data..."));')
        begun = refresh.index("compatSkeleton.Begin();")
        self.assertLess(note, begun)
        self.assertLess(begun, refresh.index("QueueUserWorkItem"))
        # The answer: refreshing over first, then the new view written (ShowCompatibility ends the wait), or, with none,
        # the wait ended on what the card held.
        self.assertLess(refresh.index("compatRefreshing = false;"), refresh.index("ApplyCompatibility(view"))
        self.assertIn("else EndCompatWait();", refresh)
        # A view read while the refresh asks does not end the refresh's wait.
        ended = declared("DashboardCompat.cs", "private void EndCompatWait(")
        self.assertLess(ended.index("if (compatRefreshing) return;"), ended.index("compatSkeleton.End();"))

    def test_every_value_of_the_compatibility_card_waits_with_the_rest(self):
        build = declared("DashboardCompat.cs", "private TableLayoutPanel BuildCompatibility(")
        waiting = build[build.index("ShowWaiting(compatSkeleton"):]
        waiting = waiting[:waiting.index(";")]
        for value in ("compatOverall", "compatEngine", "compatReported", "compatWord", "compatSource", "compatServer",
                      "compatData"):
            self.assertIn(value, waiting)

    def test_the_new_waits_are_held_off_for_audits_and_pictures_and_go_with_the_window(self):
        waits = declared("Dashboard.cs", "private void SetUpWaits(")
        listed = waits[waits.index("new[] {"):waits.index("})")]
        for wait in ("snapshotSkeleton", "statsSkeleton", "compatSkeleton", "updateSkeleton", "versionsSkeleton"):
            self.assertIn(wait, listed)


@unittest.skipUnless(os.name == "nt" and CSC.is_file(), "needs Windows and the in-box C# compiler")
class SkeletonProbeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(prefix="car-skeleton-")
        work = Path(cls.folder.name)
        probe = work / "SkeletonProbe.cs"
        probe.write_text(PROBE + cloaked_monitor.SOURCE, encoding="utf-8")
        exe = work / "SkeletonProbe.exe"
        built = subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64", "/out:" + str(exe),
                                "/main:AntigravityAutoResume.SkeletonProbe", "/win32manifest:" + str(ROOT / "gui" / "app.manifest"),
                                "/reference:System.dll", "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                                *[str(path) for path in guiscan.sources()], str(probe)],
                               capture_output=True, timeout=600, creationflags=NO_WINDOW)
        cls.failure = None if built.returncode == 0 else built.stdout.decode("mbcs", "replace")[-3000:]
        cls.answer = {}
        if cls.failure is None:
            out = work / "out.json"
            environment = dict(os.environ, CODEX_HOME=str(work / "no-codex"), LOCALAPPDATA=str(work / "no-local"))
            done = subprocess.run([str(exe), str(out)], capture_output=True, timeout=300,
                                  creationflags=NO_WINDOW, env=environment)
            cls.answer = json.loads(out.read_text(encoding="utf-8")) if out.is_file() else {}
            if done.returncode != 0 or "error" in cls.answer or not cls.answer:
                cls.failure = "the probe failed (exit %d): %s" % (done.returncode, cls.answer.get("error"))
            else:
                cls.failure = cloaked_monitor.problem(cls.answer)

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        if self.failure:
            self.fail(self.failure)

    def test_the_numbers(self):
        self.assertEqual(self.answer["busy_hold"], 150)
        self.assertTrue(1200 <= self.answer["pass"] <= 1600, "one pass in about 1.2-1.6 s")
        # A tone one step from the card: the palette's well, or a step from a ground that is the well itself.
        self.assertTrue(self.answer["tone_on_card"])
        self.assertTrue(self.answer["tone_on_well_differs"])

    def test_a_wait_answered_within_the_hold_shows_nothing(self):
        quick = self.answer["quick"]
        self.assertFalse(quick["seen"], "a skeleton for a wait answered in time")
        self.assertFalse(quick["ran"], "the sweep's timer for a wait answered in time")
        self.assertFalse(quick["delaying_after"])

    def test_a_longer_wait_shows_the_bars_after_the_hold_and_sweeps_them(self):
        slow = self.answer["slow"]
        self.assertTrue(slow["on_screen"])
        self.assertGreaterEqual(slow["first_on_screen_ms"], 140, "shown before the hold ran out")
        self.assertLess(slow["first_on_screen_ms"], 2000)
        self.assertEqual(slow["strength"], 1.0)
        self.assertTrue(slow["running"] and slow["running_later"], "the band sweeps while the bars are seen")
        self.assertGreater(slow["bars"], 0)

    def test_the_list_answers_its_paints_itself_while_its_skeleton_is_on_screen(self):
        # The ListView's own paint draws its rows and nothing else: the bars are drawn in the list's own paint.
        self.assertGreater(self.answer["slow"]["own_paints"], 0)

    def test_the_bars_fade_out_when_the_data_comes_then_the_timer_stops(self):
        slow = self.answer["slow"]
        self.assertTrue(slow["fading"], "cut, not faded")
        between = [s for s in slow["strengths"] if 0.0 < s < 1.0]
        self.assertTrue(between, "a strength between shown and gone: %r" % slow["strengths"][:12])
        self.assertEqual(slow["strengths"], sorted(slow["strengths"], reverse=True), "the fade only ever goes down")
        self.assertGreaterEqual(slow["fade_ms"], self.answer["duration"] * 0.8)
        self.assertFalse(slow["on_screen_after"])
        self.assertFalse(slow["running_after"], "the timer runs on after the skeleton has gone")
        self.assertEqual(slow["count_after"], 0)

    def test_a_value_is_laid_out_as_wide_as_its_bar_while_it_waits_and_as_its_words_after(self):
        slow = self.answer["slow"]
        self.assertGreaterEqual(slow["label_width_waiting"], slow["label_bar_width"])
        self.assertGreater(slow["label_width_waiting"], self.answer["label_words_width"])
        self.assertEqual(slow["label_width_after"], self.answer["label_words_width"])

    def test_with_motion_reduced_the_bars_stand_still_and_go_at_once(self):
        reduced = self.answer["reduced"]
        self.assertTrue(reduced["on_screen"], "the bars still show, standing still")
        self.assertFalse(reduced["ran"], "a timer for bars that do not move")
        self.assertFalse(reduced["fading"])
        self.assertFalse(reduced["on_screen_after"])

    def test_nothing_counts_or_runs_while_the_skeleton_is_not_on_screen(self):
        hidden = self.answer["hidden"]
        self.assertFalse(hidden["seen_while_hidden"])
        self.assertFalse(hidden["delaying_while_hidden"], "the hold counted for a list nobody sees")
        self.assertTrue(hidden["delaying_once_shown"], "the hold counts from the moment the list shows")
        self.assertGreaterEqual(hidden["on_screen_ms_after_shown"], 100, "the hold counted while the list was hidden")
        self.assertTrue(hidden["running_shown"])
        self.assertFalse(hidden["running_hidden_again"], "the sweep's timer runs for a hidden list")
        self.assertTrue(hidden["running_shown_again"])

    def test_the_rows_are_the_lists_own_rows(self):
        rows = self.answer["rows"]
        self.assertEqual(rows["empty_row_height"], rows["item_height"], "a skeleton row as tall as the list's rows")
        for name in ("left_to_right", "mirrored"):
            with self.subTest(name):
                each = rows[name]
                self.assertEqual(each["row"], rows["item_height"])
                places = each["places"]
                self.assertEqual(len(places), 3)
                count = math.ceil((each["height"] - each["header_bottom"]) / each["row"])
                self.assertEqual(len(each["bars"]), count * len(places), "a bar a column, rows filling what shows")
                for index, bar in enumerate(each["bars"]):
                    left, top, width, height = bar
                    place = places[index % len(places)]
                    self.assertGreaterEqual(top, each["header_bottom"])
                    self.assertGreater(width, 0)
                    self.assertGreaterEqual(left, place[0])
                    self.assertLessEqual(left + width, place[0] + place[2])

    def test_mirrored_the_bars_stand_at_each_columns_right(self):
        rows = self.answer["rows"]
        for name, mirrored in (("left_to_right", False), ("mirrored", True)):
            with self.subTest(name):
                each = rows[name]
                places = each["places"]
                for index, bar in enumerate(each["bars"]):
                    left, _top, width, _height = bar
                    place = places[index % len(places)]
                    if mirrored:
                        self.assertEqual(left + width, place[0] + place[2] - each["inset_before"])
                    else:
                        self.assertEqual(left, place[0] + each["inset_before"])

    def test_the_band_crosses_in_a_pass_eased_and_the_other_way_mirrored(self):
        band = self.answer["band"]
        along, back = band["along"], band["back"]
        self.assertEqual(along[:4], sorted(along[:4]), "left to right, the band goes right")
        self.assertAlmostEqual(along[0], along[4], places=2, msg="a pass later the band is where it was")
        for one, other in zip(along, back):
            self.assertAlmostEqual(one, other, places=2, msg="mirrored, the same sweep from the right")
        # From before the window's edge to past its other edge: a band never stands still on a bar.
        self.assertLess(along[0], band["width"] * 0.25)


if __name__ == "__main__":
    unittest.main()
