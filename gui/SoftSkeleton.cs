// Antigravity Auto Resume - the skeleton: quiet placeholder bars where content will be, while a page really waits for it.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    /// One wait for data that a part of the window shows a skeleton for (taken from Codex Auto Resume's v0.6.27 line; the
    /// maintainer, 2026-12-07: "로딩 되는 게 티 나지 않아보이게" - so that loading does not show). Its owners - a list, a
    /// value, a line - draw flat placeholder bars where their content will be while it waits, and nothing else changes: the
    /// bars are paint only.
    ///
    /// A wait answered within BusyHold.Milliseconds (150 ms, the window's rule that a call answered in time shows nothing)
    /// shows no skeleton at all: the owners show their ground, then their content. One still waiting then shows its bars,
    /// with one soft band of light sweeping slowly across them (Skeleton), and when its data comes the bars fade out over it
    /// in brand's transition (Motion.Duration) - never cut. With motion reduced the bars stand still and go at once.
    ///
    /// Its delay counts from the moment an owner is first on screen - a person waits only for what they can see; a wait
    /// begun while its window is still being made, and answered before it shows, never shows anything - on a one-shot
    /// timer started only then. Its sweep and fade run on Skeleton's one timer, which runs
    /// only while a skeleton is on screen and visible.
    internal sealed class SkeletonWait : IDisposable
    {
        private readonly List<Control> owners = new List<Control>();
        private readonly System.Diagnostics.Stopwatch waited = new System.Diagnostics.Stopwatch();
        private readonly System.Diagnostics.Stopwatch fading = new System.Diagnostics.Stopwatch();
        private Timer delay;
        private bool waiting, shown, fadingOut;

        internal SkeletonWait(params Control[] owners)
        {
            foreach (Control owner in owners) Add(owner);
        }

        /// `owner` shows this wait's skeleton too. A control made while the wait is on is added as it is made.
        internal void Add(Control owner)
        {
            if (owner == null || owners.Contains(owner)) return;
            owners.Add(owner);
            owner.VisibleChanged += delegate { if (waiting && !shown) StartDelay(); Skeleton.Kick(); };
            owner.Disposed += delegate { owners.Remove(owner); };
            if (waiting) Repaint(owner);
        }

        internal IList<Control> Owners { get { return owners.AsReadOnly(); } }

        /// Whether the window holds every skeleton off now - a layout audit, a picture drawn at a pinned scale: what they
        /// show is laid out and drawn from the answers they are handed, never from a wait. Null: never.
        internal Func<bool> Off;

        private bool Held { get { return Off != null && Off(); } }

        /// Between Begin and End: the data is not there yet.
        internal bool Waiting { get { return waiting && !Held; } }

        /// Whether the bars are on screen now: shown after the delay while still waiting, or fading out.
        internal bool OnScreen
        {
            get
            {
                // Asked as an owner is painted: a delay that ran out while every owner was hidden is over now, and a fade
                // whose time is up has nothing left to draw. Painted as it stands, so neither asks for another paint.
                if (waiting && !shown)
                {
                    if (!waited.IsRunning) StartDelay();
                    else if (waited.ElapsedMilliseconds >= BusyHold.Milliseconds) Show(false);
                }
                if (fadingOut && fading.Elapsed.TotalMilliseconds >= Motion.Duration)
                {
                    fadingOut = false;
                    shown = false;
                    fading.Reset();
                }
                return shown && (waiting || fadingOut) && !Held;
            }
        }

        /// Whether the bars are fading out now (End, motion allowed).
        internal bool Fading { get { return fadingOut; } }

        /// How strongly the bars are drawn: 1 while shown and waiting, down to 0 as they fade, 0 when not on screen.
        internal double Strength
        {
            get
            {
                if (!OnScreen) return 0.0;
                if (!fadingOut) return 1.0;
                double t = fading.Elapsed.TotalMilliseconds / Math.Max(1, Motion.Duration);
                return t >= 1.0 ? 0.0 : 1.0 - Motion.Ease(t);
            }
        }

        /// The data has been asked for: nothing for BusyHold.Milliseconds, then the bars.
        internal void Begin()
        {
            if (waiting) return;
            waiting = true;
            shown = false;
            fadingOut = false;
            fading.Reset();
            waited.Reset();
            StartDelay();
            Changed();
            RepaintAll();
        }

        private void Changed()
        {
            foreach (Control owner in owners.ToArray())
            {
                var face = owner as ISkeletonFace;
                if (face != null && !owner.IsDisposed) face.SkeletonChanged();
            }
        }

        /// The delay is over now, as if its timer had run out: a wait still on shows its bars.
        internal void Lapse()
        {
            Show(true);
        }

        private void Show(bool repaint)
        {
            if (delay != null) delay.Stop();
            if (!waiting || shown) return;
            shown = true;
            Skeleton.Join(this);
            if (repaint) RepaintAll();
        }

        /// The data is here, or its read failed: the bars go - faded where they were on screen and motion is allowed, at
        /// once otherwise. A wait that never showed them has shown nothing.
        internal void End()
        {
            if (delay != null) delay.Stop();
            if (!waiting) return;
            waiting = false;
            waited.Reset();
            if (shown && AnyAllowed())
            {
                fadingOut = true;
                fading.Restart();
                Skeleton.Join(this);
            }
            else
            {
                shown = false;
                fadingOut = false;
                Skeleton.Leave(this);
            }
            Changed();
            RepaintAll();
        }

        /// The fade is over (Skeleton's timer): nothing of the skeleton is left.
        internal bool Settle()
        {
            if (!fadingOut || fading.Elapsed.TotalMilliseconds < Motion.Duration) return false;
            fadingOut = false;
            shown = false;
            fading.Reset();
            RepaintAll();
            return true;
        }

        /// Whether any owner is on screen now with motion allowed (Motion.Allowed): the sweep and the fade are seen.
        internal bool AnyAllowed()
        {
            foreach (Control owner in owners)
                if (!owner.IsDisposed && Motion.Allowed(owner)) return true;
            return false;
        }

        /// Whether any owner is on screen now at all.
        internal bool AnyShown()
        {
            foreach (Control owner in owners)
                if (!owner.IsDisposed && owner.IsHandleCreated && owner.Visible && Soft.Shown(owner)) return true;
            return false;
        }

        private void StartDelay()
        {
            if (!waiting || shown || !AnyShown()) return;
            if (!waited.IsRunning) waited.Start();
            if (delay == null)
            {
                delay = new Timer();
                delay.Tick += delegate { Lapse(); };
            }
            int left = BusyHold.Milliseconds - (int)waited.ElapsedMilliseconds;
            if (left <= 0)
            {
                Lapse();
                return;
            }
            delay.Interval = left;
            delay.Start();
        }

        /// Whether the delay's one-shot timer is running now.
        internal bool Delaying { get { return delay != null && delay.Enabled; } }

        internal void RepaintAll()
        {
            foreach (Control owner in owners.ToArray()) Repaint(owner);
        }

        private static void Repaint(Control owner)
        {
            if (owner.IsDisposed || !owner.IsHandleCreated) return;
            var face = owner as ISkeletonFace;
            Rectangle part = face == null ? Rectangle.Empty : face.SkeletonArea;
            if (face != null && part.IsEmpty) return;
            if (part.IsEmpty) owner.Invalidate();
            else owner.Invalidate(part);
        }

        public void Dispose()
        {
            if (delay != null) delay.Dispose();
            delay = null;
            waiting = shown = fadingOut = false;
            Skeleton.Leave(this);
        }
    }

    /// A control that draws a skeleton: where in it the bars go, so the sweep repaints that and nothing else.
    internal interface ISkeletonFace
    {
        Rectangle SkeletonArea { get; }

        /// The wait has begun or ended: what it lays out by it (a value's width) is laid out again.
        void SkeletonChanged();
    }

    /// The skeleton's look and its one clock: bars in a tone one step from the ground they stand on - the
    /// palette's well colour (Palette.Inset), or half way to the hairline where a design's well is its ground - with the
    /// design's small corner (Palette.RadiusSmall, never rounder than half the bar), no lift, no shadow, no edge. Over them
    /// one soft band sweeps across the window, eased, a pass every PassMilliseconds, the other way in a mirrored window: a
    /// colour half way back to the ground at its middle, nothing at its edges - quiet, not a strobe. In High Contrast the
    /// bars are the system's grey text colour and stand still (Soft.ReduceMotion).
    internal static class Skeleton
    {
        /// One pass of the band across the window.
        internal const int PassMilliseconds = 1400;
        /// The sweep's frame: a slow, soft band needs no more than about thirty frames a second.
        internal const int Interval = 33;
        /// How far the band's middle goes back toward the ground, from the bar's tone.
        internal const double Glint = 0.55;

        private static readonly List<SkeletonWait> onScreen = new List<SkeletonWait>();
        private static readonly System.Diagnostics.Stopwatch clock = System.Diagnostics.Stopwatch.StartNew();
        private static Timer timer;

        /// Whether the sweep's timer is running now.
        internal static bool Running { get { return timer != null && timer.Enabled; } }

        /// How many waits have their bars on screen or fading.
        internal static int Count { get { return onScreen.Count; } }

        /// The sweep's moment, in ms: the wall clock, or a picture's (Transition.RenderMs) where one is being drawn.
        internal static double Now
        {
            get { return Transition.RenderMs >= 0 ? Transition.RenderMs : clock.Elapsed.TotalMilliseconds; }
        }

        internal static void Join(SkeletonWait wait)
        {
            if (!onScreen.Contains(wait)) onScreen.Add(wait);
            Kick();
        }

        internal static void Leave(SkeletonWait wait)
        {
            onScreen.Remove(wait);
            if (onScreen.Count == 0) Stop();
        }

        /// Whether the band sweeps now for `owner`: motion allowed where it stands, and nothing ambient held still.
        internal static bool Sweeps(Control owner)
        {
            return Motion.Allowed(owner) && !Motion.Ambient;
        }

        /// Starts the timer when a skeleton on screen is seen and moves (sweeps, or fades); asked as one is painted, and as
        /// one is shown or begins to fade.
        internal static void Kick()
        {
            if (Running || Transition.RenderMs != Transition.Live || !Needed()) return;
            if (timer == null)
            {
                timer = new Timer();
                timer.Interval = Interval;
                timer.Tick += delegate { Tick(); };
            }
            timer.Start();
        }

        private static void Stop()
        {
            if (timer != null) timer.Stop();
        }

        // Whether any wait on screen has an owner that is seen and moves.
        private static bool Needed()
        {
            foreach (SkeletonWait wait in onScreen)
            {
                if (!wait.OnScreen) continue;
                foreach (Control owner in wait.Owners)
                    if (!owner.IsDisposed && (wait.Fading ? Motion.Allowed(owner) : Sweeps(owner))) return true;
            }
            return false;
        }

        /// One frame: each fade that is over settles, every skeleton seen repaints its bars, and the timer stops once none
        /// is seen moving - hidden, minimized, motion reduced, or the data there.
        internal static void Tick()
        {
            foreach (SkeletonWait wait in onScreen.ToArray())
            {
                if (wait.Settle())
                {
                    onScreen.Remove(wait);
                    continue;
                }
                if (!wait.OnScreen)
                {
                    // Over between two frames (asked as an owner painted): its owners painted once more without it.
                    onScreen.Remove(wait);
                    wait.RepaintAll();
                    continue;
                }
                if (wait.AnyAllowed()) wait.RepaintAll();
            }
            if (!Needed()) Stop();
        }

        /// The bars' tone on `ground`: one step from it.
        internal static Color Tone(Color ground)
        {
            if (Palette.Contrast) return SystemColors.GrayText;
            Color well = Palette.Inset;
            if (well.ToArgb() != ground.ToArgb()) return well;
            return Soft.Mix(ground, Palette.Line, 0.5);
        }

        /// The band's colour at its middle over bars of `tone` on `ground`.
        internal static Color Band(Color tone, Color ground)
        {
            return Soft.Mix(tone, ground, Glint);
        }

        /// Where the band's middle stands now, in screen x, for skeletons in `owner`'s window, and its half width: from
        /// before the window's left edge to past its right in a pass, eased, from the right in a mirrored window.
        internal static void BandAt(Control owner, out float middle, out float half)
        {
            Form form = owner.FindForm();
            Rectangle room = form != null && form.IsHandleCreated ? form.RectangleToScreen(form.ClientRectangle)
                           : owner.RectangleToScreen(owner.ClientRectangle);
            half = Math.Max(Soft.PxF(80), room.Width * 0.15f);
            double t = (Now % PassMilliseconds) / PassMilliseconds;
            double eased = t * t * (3 - 2 * t);
            float travel = room.Width + 4 * half;
            float along = (float)(eased * travel) - 2 * half;
            middle = Mirrored(owner) ? room.Right - along : room.Left + along;
        }

        /// Whether `owner`'s window is mirrored: the form's reading order, which a list - never mirrored by Windows itself
        /// (SoftListHost) - does not carry.
        internal static bool Mirrored(Control owner)
        {
            Form form = owner.FindForm();
            return Mirror.Of(form ?? owner);
        }

        /// One bar, `bar` in `owner`'s coordinates, on `ground`, at `strength` (1 shown, less as it fades). The band is
        /// drawn over it while it sweeps; with motion reduced it is the bar alone.
        internal static void PaintBar(Graphics g, Control owner, RectangleF bar, Color ground, double strength)
        {
            if (strength <= 0.0 || bar.Width <= 0 || bar.Height <= 0) return;
            // Seen and moving: the clock runs (a band off this bar now still crosses it later).
            Kick();
            Color tone = Tone(ground);
            Color band = Band(tone, ground);
            if (strength < 1.0)
            {
                tone = Soft.Mix(ground, tone, strength);
                band = Soft.Mix(ground, band, strength);
            }
            float radius = Math.Min(bar.Height / 2f, Soft.PxF(Palette.RadiusSmall));
            SmoothingMode smoothing = g.SmoothingMode;
            g.SmoothingMode = SmoothingMode.AntiAlias;
            try
            {
                using (GraphicsPath path = Soft.Rounded(bar, radius))
                {
                    g.FillPath(Soft.Fill(tone), path);
                    if (!Sweeps(owner) || Palette.Contrast) return;
                    float middle, half;
                    BandAt(owner, out middle, out half);
                    float at = middle - owner.PointToScreen(Point.Empty).X;
                    var lit = new RectangleF(at - half, bar.Top, 2 * half, bar.Height);
                    RectangleF over = RectangleF.Intersect(lit, bar);
                    if (over.Width <= 0) return;
                    using (var brush = new LinearGradientBrush(new RectangleF(lit.X - 1, lit.Y, lit.Width + 2, lit.Height),
                                                               tone, tone, LinearGradientMode.Horizontal))
                    {
                        var blend = new ColorBlend(3);
                        blend.Colors = new[] { tone, band, tone };
                        // Filled one by one: a constant array initializer makes a class the compiler names at random (normalize_pe).
                        var positions = new float[3];
                        positions[1] = 0.5f;
                        positions[2] = 1f;
                        blend.Positions = positions;
                        brush.InterpolationColors = blend;
                        Region clip = g.Clip;
                        try
                        {
                            g.SetClip(path, CombineMode.Intersect);
                            g.FillRectangle(brush, over);
                        }
                        finally
                        {
                            g.Clip = clip;
                            clip.Dispose();
                        }
                    }
                }
            }
            finally { g.SmoothingMode = smoothing; }
        }

        /// A bar's height for text in `font`: a little over half its line, as a line of words reads at a glance.
        internal static int BarHeight(Font font)
        {
            return Math.Max(Soft.Px(6), (int)Math.Round(font.GetHeight() * 0.6));
        }

        /// The share of a cell's room a placeholder bar takes in row `row`, column `column`: varied, so the rows read as
        /// rows of words of different lengths rather than as a grid, and the same every time.
        internal static double Share(int row, int column)
        {
            // A switch, not a constant array: an array initializer makes a class the compiler names at random (normalize_pe).
            switch ((row * 3 + column * 2) % 7)
            {
                case 0: return 0.78;
                case 1: return 0.52;
                case 2: return 0.66;
                case 3: return 0.44;
                case 4: return 0.6;
                case 5: return 0.7;
                default: return 0.48;
            }
        }
    }
}
