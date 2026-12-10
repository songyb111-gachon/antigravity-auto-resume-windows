// Antigravity Auto Resume - the setup program's window drawing frames of itself, offscreen, for the install motion picture
// (build/make_install_motion.py). Picture-build only.
//
// This file is never part of anything shipped: it is not in gui/window.sources and not in what build/make_setup.py
// compiles (tests/test_install_motion.py holds both). The picture's generator compiles it TOGETHER with the setup
// program's own sources - build/setup/Setup.cs, build/setup/SetupWindow.cs and the window's [installer], [controls] and
// [generated] groups, exactly as make_setup.py lists them - into a scratch program whose entry point is Main below, so
// the window drawn is the setup program's window, byte for byte the same code.
//
// It drives that window as a person and a run would, through the window's own doors: the window is made as
// SetupWindow.Run makes it for a first installation (FlowFor, the catalog's words, the display's scale and text
// size), its primary button is
// clicked (Form.AcceptButton), the run is the window's own Start on its own worker, told each line the installer would
// print and how far the archive is unpacked - the lines install.ps1 really prints, from the plan - and the run ends
// with the code a run that succeeded ends with. Nothing is installed, unpacked, started or written anywhere but the
// job's folder: the runner only hands the window the plan's lines.
//
// For each frame of the job the window is put in the frame's page and progress (forward only), its log shown or folded
// away where the frame says (`log`, by the page's own toggle), its primary button in its hover or pressed face (the button's own `hover` flag and Press, as gui/WindowRender.cs gives a face), its light
// held at the frame's moment of the state it is in (Soft.StillLightMs), and drawn into a bitmap, never shown: built as
// a child of Windows' parking window, as the render mode builds the Dashboard. Only what changed since the frame
// before is written, as raw RGB, with frames.json beside it, in the render mode's own format.
//
// C# 5 only: the in-box csc compiles it, as it compiles the setup program.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal static class InstallerRender
    {
        [DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        private const int WM_UPDATEUISTATE = 0x0128;
        // WM_PRINT of one control alone - its frame, its background and its face, never its children: the frame is
        // put together child by child, each clipped to its parent, as Windows shows a window (Compose).
        private const int WM_PRINT = 0x0317;
        private static readonly IntPtr PrintOwn = (IntPtr)(0x02 | 0x04 | 0x08);   // PRF_NONCLIENT | PRF_CLIENT | PRF_ERASEBKGND

        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr window, out Rect rect);

        [DllImport("user32.dll")]
        private static extern bool ClientToScreen(IntPtr window, ref Point point);

        private struct Rect { internal int Left, Top, Right, Bottom; }
        // UIS_SET with UISF_HIDEFOCUS | UISF_HIDEACCEL: the window as a person using the mouse sees it.
        private static readonly IntPtr HideCues = (IntPtr)0x00030001;
        // The pages of a first installation, in the order the window goes through them (InstallerFlow.Pages).
        private static readonly string[] Order = { InstallerFlow.Welcome, InstallerFlow.Options, InstallerFlow.Progress,
                                                   InstallerFlow.Finish };
        // The longest one step of the window may take to be shown, in milliseconds.
        private const int StepLimit = 10000;
        // v0.6.26 (fourth-round audit F2): the window's font size in a render whose scale the job pinned - Windows' own
        // default for its message font, 9 points - whatever this machine's is (gui/WindowRender.cs RenderPoints).
        private const float RenderPoints = 9f;

        [STAThread]
        private static int Main(string[] arguments)
        {
            if (arguments.Length != 1 || !File.Exists(arguments[0])) return 2;
            var job = Json.Parse(File.ReadAllText(arguments[0], new UTF8Encoding(false))) as Dictionary<string, object>;
            if (job == null) return 2;
            string folder = Str(job, "out");
            if (string.IsNullOrEmpty(folder)) return 2;
            Directory.CreateDirectory(folder);
            var writer = new Writer(folder);
            Driver driver = null;
            try
            {
                driver = new Driver(job, writer);
                // v0.6.24-beta.2: each frame with the window's own outer edge - its squircle corner and hairline, cut as a
                // still is (StillFrame.CornerStill) - when the job asks (`edge_dpi`, motion_window.frame_edge), as the
                // Dashboard's render mode does: the frames held to the stills and laid in their chrome are then what the
                // stills are, edge and all.
                int edgeDpi = job.ContainsKey("edge_dpi") && job["edge_dpi"] != null ? Int(job, "edge_dpi") : 0;
                foreach (object item in Items(job, "frames"))
                {
                    var frame = item as Dictionary<string, object>;
                    if (frame == null) continue;
                    // v0.6.26 (audit-apng M6): the frame's moment on the picture's clock, which every glide of the window -
                    // the button's hover and press, the light's colour, the bar - is drawn at (Transition.RenderMs); a frame
                    // without one on the wall clock, as before.
                    Transition.RenderMs = frame.ContainsKey("moment") && frame["moment"] != null
                        ? Convert.ToDouble(frame["moment"], CultureInfo.InvariantCulture) : Transition.Live;
                    driver.Put(frame);
                    using (Bitmap picture = driver.Picture())
                    {
                        if (edgeDpi > 0)
                            using (Bitmap edged = StillFrame.CornerStill(picture, edgeDpi))
                                writer.Write(Int(frame, "index"), edged, driver.Bounds(Items(job, "targets")), driver.Page);
                        else
                            writer.Write(Int(frame, "index"), picture, driver.Bounds(Items(job, "targets")), driver.Page);
                        // v0.6.20: the still a capture takes of the window, when the job asks (StillFrame). v0.6.24-beta.2:
                        // cut by the same decision as the window - its own corner while the switch is on (the job says so,
                        // make_screenshots.still_job), else Windows' 8 px circle as a capture is cut.
                        var still = Map(job, "still");
                        if (still != null)
                            using (Bitmap framed = StillFrame.Squircle(still) ? StillFrame.SquircleStill(picture, Int(still, "dpi"))
                                                                              : StillFrame.FramedStill(picture, Int(still, "radius"), Int(still, "dpi")))
                                framed.Save(Path.Combine(folder, "still-" + Int(frame, "index").ToString("D5",
                                            CultureInfo.InvariantCulture) + ".png"), ImageFormat.Png);
                    }
                }
            }
            catch (Exception error)
            {
                writer.Failed(error.ToString());
            }
            finally
            {
                Transition.RenderMs = Transition.Live;
                if (driver != null) driver.Dispose();
                writer.Finish();
            }
            return writer.Error == null ? 0 : 2;
        }

        /// The window and the run behind it, put in one frame's state after another.
        private sealed class Driver : IDisposable
        {
            private readonly InstallerWindow window;
            private readonly List<object> events;
            private readonly Writer writer;
            // What the run is told next: an event of the plan, or the end. The worker takes one at a time and says when
            // it has handed it to the window (told).
            private readonly Queue<object> next = new Queue<object>();
            private readonly object gate = new object();
            private readonly AutoResetEvent given = new AutoResetEvent(false);
            private readonly AutoResetEvent told = new AutoResetEvent(false);
            private int delivered;
            private Control faced;
            private bool facedPressed;
            private HaloDot light;
            private InstallerBar bar;
            // Whether the run has been told to end (Tell(0)).
            private bool ending;
            // The window's words, in its language: what the log's toggle says (ShowLog).
            private readonly InstallerWords words;
            private string lightState;
            private double lightSince;

            internal Driver(Dictionary<string, object> job, Writer writer)
            {
                this.writer = writer;
                events = Items(job, "events");
                string theme = Str(job, "theme") ?? "light", design = Str(job, "design") ?? "soft";
                string locales = Str(job, "locales"), language = Str(job, "locale") ?? "en";
                // As SetupWindow.Run opens the window: its look, the display's scale and Windows' text size.
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                Soft.ReduceMotionSetting = false;
                // v0.6.26 (fourth-round audit F2): never in High Contrast, whatever this machine says, as gui/WindowRender.cs
                // renders: the same picture on any machine, every glide drawn (Soft.ReduceMotion).
                Theme.HighContrastOn = delegate { return false; };
                Palette.AdoptDesign(design);
                Palette.Adopt(Theme.Current(theme));
                Font font;
                object pinned;
                double scale = job.TryGetValue("scale", out pinned) && pinned != null
                    ? Convert.ToDouble(pinned, CultureInfo.InvariantCulture) : 0;
                if (scale >= 0.5)
                {
                    // v0.6.20: at the job's scale and Windows' plain text size, whatever display this machine has - as the
                    // layout audit stands a scaling in (InstallerAudit), the fonts in points at that scale's size, and the
                    // controls' own steps with them (FontFactor).
                    SettingsForm.StandIn(scale, 1.0);
                    SettingsForm.FontFactor = (float)(scale / SettingsForm.SystemScale);
                    SettingsForm.RenderPinned = true;
                    // v0.6.26 (audit-apng M2): in the face an English Windows has, Segoe UI (Typeface.Segoe), whatever
                    // Windows this machine is - the window sets each language in its own Windows' face from it
                    // (Typeface.ForLanguage), as the product does. Before, the English picture made on a Korean Windows
                    // kept Malgun Gothic, which draws every backslash of its log as a won sign.
                    // v0.6.26 (fourth-round audit F2): at Windows' default size and style too (RenderPoints, regular), not this
                    // machine's message font's.
                    font = new Font(Typeface.Segoe, RenderPoints * SettingsForm.FontFactor, FontStyle.Regular, GraphicsUnit.Point);
                    if (!string.Equals(font.FontFamily.Name, Typeface.Segoe, StringComparison.OrdinalIgnoreCase))
                        font = new Font(SystemFonts.MessageBoxFont.FontFamily, RenderPoints * SettingsForm.FontFactor, FontStyle.Regular,
                                        GraphicsUnit.Point);
                }
                else
                {
                    double read = TextScale.Read();
                    SettingsForm.AdoptTextSize(TextScale.Fitting(read, Screen.PrimaryScreen.WorkingArea.Size, SettingsForm.SystemScale));
                    font = TextScale.Apply(SystemFonts.MessageBoxFont, read, SettingsForm.TextSize);
                }
                Soft.StillLightMs = 0;
                var spoken = new Dictionary<string, InstallerWords>();
                InstallerWindow.Speaker speaker = delegate(string other)
                {
                    InstallerWords found;
                    if (spoken.TryGetValue(other, out found)) return found;
                    string path = Path.Combine(locales ?? "", other + ".json");
                    var catalog = File.Exists(path)
                        ? InstallerFlow.ParseObject(File.ReadAllText(path, new UTF8Encoding(false)).TrimStart('\uFEFF'))
                        : null;
                    found = new InstallerWords(catalog, other);
                    spoken[other] = found;
                    return found;
                };
                // A first installation of the archive's edition and version: the flow the setup program makes for it - or,
                // where the job says `flow: update`, an update over an older installation of the same edition (`from`, its
                // version): the setup program's FlowFor is told what it reads of an installation (its edition and version),
                // and no installation is read or written anywhere.
                bool update = Str(job, "flow") == "update";
                var flow = AntigravityAutoResumeSetup.SetupWindow.FlowFor(new string[0], Str(job, "home"), Str(job, "edition"),
                                                                    update ? Str(job, "edition") : null, Str(job, "version"),
                                                                    update ? (Str(job, "from") ?? "") : "");
                words = speaker(language);
                window = new InstallerWindow(flow, words, speaker, Run, new string[0], font);
                Size client = window.ClientSize;
                window.TopLevel = false;
                window.FormBorderStyle = FormBorderStyle.None;
                window.ClientSize = client;
                window.CreateControl();
                IntPtr made = window.Handle;
                // A child of Windows' parking window, which is never on the screen.
                window.Visible = true;
                SendMessage(made, WM_UPDATEUISTATE, HideCues, IntPtr.Zero);
                Settle();
                light = Find<HaloDot>(window);
                if (light == null) throw new InvalidOperationException("the window has no status light");
                // The window's own progress bar (its field), on the page or not.
                var field = typeof(InstallerWindow).GetField("bar", Own);
                bar = field == null ? null : field.GetValue(window) as InstallerBar;
                if (bar == null) throw new InvalidOperationException("the window has no progress bar");
                // v0.6.26 (audit-apng M6): a job whose frames carry their moment draws every glide as a person with Windows'
                // animation effects on sees it (the default), whatever this machine's switch says (Soft.WindowsAnimates), as
                // gui/WindowRender.cs does: the same picture on any machine.
                if (Clocked(Items(job, "frames"))) Soft.WindowsAnimates = delegate { return true; };
            }

            private static bool Clocked(List<object> frames)
            {
                foreach (object item in frames ?? new List<object>())
                {
                    var frame = item as Dictionary<string, object>;
                    if (frame != null && frame.ContainsKey("moment")) return true;
                }
                return false;
            }

            /// The page the window shows now.
            internal string Page { get { return window.Page; } }

            /// The run the window starts (InstallerWindow.Runner): it tells the window each event the frames ask for,
            /// one at a time, and ends with the code it is given - as Setup.cs's InstallFrom tells it what the installer
            /// prints and how far the archive is unpacked.
            private int Run(InstallerFlow flow, Action<string> line, Action<double> unpacked)
            {
                while (true)
                {
                    object item;
                    lock (gate)
                    {
                        while (next.Count == 0) Monitor.Wait(gate);
                        item = next.Dequeue();
                    }
                    if (item is int) return (int)item;
                    var said = (Dictionary<string, object>)item;
                    if (said.ContainsKey("unpacked")) unpacked(Convert.ToDouble(said["unpacked"], CultureInfo.InvariantCulture));
                    else line(Str(said, "line") ?? "");
                    told.Set();
                }
            }

            private void Tell(object item)
            {
                lock (gate)
                {
                    next.Enqueue(item);
                    Monitor.PulseAll(gate);
                }
            }

            /// Puts the window in `frame`'s state: its page and its progress, forward only, as the window's own
            /// buttons and run take it there; the primary button's face; the light's moment.
            internal void Put(Dictionary<string, object> frame)
            {
                string page = Str(frame, "page") ?? InstallerFlow.Welcome;
                int want = Array.IndexOf(Order, page);
                if (want < 0) throw new InvalidDataException("the window has no page " + page);
                int progress = frame.ContainsKey("progress") ? Int(frame, "progress") : delivered;
                if (progress < delivered || progress > events.Count)
                    throw new InvalidDataException("progress " + progress + " after " + delivered + " of " + events.Count);
                int at = Array.IndexOf(Order, window.Page);
                if (want < at) throw new InvalidDataException("the window is on " + window.Page + " and cannot go back to " + page);
                while (Array.IndexOf(Order, window.Page) < Math.Min(want, Array.IndexOf(Order, InstallerFlow.Progress)))
                {
                    // Next on the Welcome page, Install on Options: the window's own primary button.
                    string before = window.Page;
                    Face(null, null);
                    ((Button)window.AcceptButton).PerformClick();
                    Settle();
                    if (window.Page == before) throw new InvalidOperationException("the window's " + ((Button)window.AcceptButton).Text + " did not leave " + before);
                }
                // v0.6.24 final: the Progress page lists the run's steps under the bar with the log under them, shown from
                // the start (the owner, 2026-11-19); a frame that asks for the log (`log`) has it shown, or folded away, by
                // the page's toggle, before the lines it is told - so the log, shown, follows them. A frame that says nothing
                // leaves it as the frames before it did: shown, in the README's plans, which name no `log`.
                if (frame.ContainsKey("log")) ShowLog(Convert.ToBoolean(frame["log"], CultureInfo.InvariantCulture));
                while (delivered < progress)
                {
                    if (window.Page != InstallerFlow.Progress) throw new InvalidDataException("progress is told only while the window is installing");
                    Tell(events[delivered]);
                    if (!told.WaitOne(StepLimit)) throw new TimeoutException("the run did not take event " + delivered);
                    delivered++;
                    Settle();
                    FollowLog();
                }
                // v0.6.26 (audit-apng M6): the bar at the frame's moment, on its way to where the work is.
                double moment = Transition.RenderMs;
                if (moment >= 0) { bar.RenderAt(moment); Settle(); }
                if (want == Array.IndexOf(Order, InstallerFlow.Finish) && window.Page != InstallerFlow.Finish && !ending)
                {
                    if (delivered != events.Count) throw new InvalidDataException("the run ends only after every event");
                    Tell(0);
                    ending = true;
                    // The run's end reaches the window, which fills the bar - on the picture's clock from this moment, for at
                    // most its FinishSeconds - and only then shows the Finish page (InstallerBar.Finish).
                    var waited = Stopwatch.StartNew();
                    while (window.Page != InstallerFlow.Finish && !Ended() && waited.ElapsedMilliseconds < StepLimit) Settle();
                    if (moment >= 0) { bar.RenderAt(moment); Settle(); }
                    else while (window.Page != InstallerFlow.Finish && waited.ElapsedMilliseconds < StepLimit) Settle();
                }
                // The frames of the fill, once the run has ended, show the Progress page with the bar filling; the Finish page
                // comes at the frame the window shows it.
                bool filling = page == InstallerFlow.Finish && window.Page == InstallerFlow.Progress && ending && bar.Moving;
                if (window.Page != page && !filling) throw new InvalidOperationException("the window shows " + window.Page + ", the frame " + page);
                Face(Str(frame, "hover"), Str(frame, "pressed"));
                // The light at the frame's moment of the state it is in: its own clock starts when the state does.
                double t = frame.ContainsKey("light") ? Convert.ToDouble(frame["light"], CultureInfo.InvariantCulture) : 0;
                if (light.State != lightState)
                {
                    lightState = light.State;
                    lightSince = t;
                }
                Soft.StillLightMs = Math.Max(0, t - lightSince);
                Settle();
            }

            /// The log follows its newest line, as it does in the setup window on a screen. AppendText puts the caret at the
            /// end of the text and an edit control scrolls its caret into view - but only while its window is visible
            /// (IsWindowVisible), and this one stands in Windows' parking window, which never is: the lines arrived and the
            /// text stayed at its top (measured 2026-11-01: 30 lines appended, first visible line 0 here, 23 in a window on
            /// a screen). So the log is put where that scroll leaves it - its last line at the bottom - through the area's
            /// own door, the one its soft bar scrolls by (SoftTextArea.ScrollTo), which also moves the bar's thumb. Only
            /// the page's own log, and only down: nothing is scrolled that a person has not left at the foot.
            private void FollowLog()
            {
                if (window.Page != InstallerFlow.Progress) return;
                foreach (SoftTextArea area in All<SoftTextArea>(window))
                {
                    if (!area.Visible) continue;
                    int last = area.Extent - area.Viewport;
                    if (last > area.Offset) area.ScrollTo(last);
                }
                Settle();
            }

            /// The page's log shown (`wanted`) or folded away, through its own toggle - the link that says Show the log or Hide
            /// the log - pressed as a person presses it (its Click).
            private void ShowLog(bool wanted)
            {
                if (LogShown() == wanted) return;
                string show = words.Say("installer.log.show", "Show the log"), hide = words.Say("installer.log.hide", "Hide the log");
                SoftLink toggle = null;
                foreach (SoftLink link in All<SoftLink>(window))
                    if (link.Visible && (link.Text == show || link.Text == hide)) toggle = link;
                if (toggle == null) throw new InvalidDataException("the " + window.Page + " page has no toggle for its log");
                const System.Reflection.BindingFlags own = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance;
                typeof(Control).GetMethod("OnClick", own).Invoke(toggle, new object[] { EventArgs.Empty });
                Settle();
                if (LogShown() != wanted) throw new InvalidOperationException("the log's toggle did not " + (wanted ? "show" : "fold away") + " the log");
            }

            /// Whether a text area - the page's log - is shown.
            private bool LogShown()
            {
                foreach (SoftTextArea area in All<SoftTextArea>(window)) if (area.Visible) return true;
                return false;
            }

            /// Whether the run's end has reached the window (its `running` false once the run is over).
            private bool Ended()
            {
                var field = typeof(InstallerWindow).GetField("running", Own);
                return field != null && field.FieldType == typeof(bool) && !(bool)field.GetValue(window);
            }

            /// The hover or pressed face of the control a frame names, as the pointer gives it - changed only when it changes,
            /// so a glide it starts goes on over the frames after (v0.6.26, audit-apng M6), as gui/WindowRender.cs gives one.
            private void Face(string hover, string pressed)
            {
                string name = pressed ?? hover;
                Control control = null;
                if (name != null)
                {
                    control = Target(name);
                    if (control == null) writer.Note("no control is called " + name);
                }
                bool down = control != null && pressed != null;
                if (control == faced && down == facedPressed) return;
                if (faced != null && faced != control && !faced.IsDisposed) SetFace(faced, false, false);
                if (control != null) SetFace(control, true, down);
                faced = control;
                facedPressed = down;
            }

            private const System.Reflection.BindingFlags Own = System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance;

            /// `control` given its face by its own change (gui/WindowRender.cs SetRenderFace): its Press, and its `hover` flag
            /// with the glide its pointer's coming and going starts (its Hover, or its SoftSurfaceGlide's Changed) - entering,
            /// the hover first; leaving, the press first. No event is raised. Outside a picture's clock, arrived at once.
            private static void SetFace(Control control, bool hover, bool pressed)
            {
                double clock = Transition.RenderMs;
                if (clock == Transition.Live) Transition.RenderMs = Transition.Arrived;
                try
                {
                    if (hover) { Hover(control, true); Press(control, pressed); }
                    else { Press(control, false); Hover(control, false); }
                }
                finally { Transition.RenderMs = clock; }
                control.Invalidate();
            }

            private static void Hover(Control control, bool over)
            {
                Type type = control.GetType();
                System.Reflection.FieldInfo hovered = type.GetField("hover", Own);
                if (hovered == null || hovered.FieldType != typeof(bool) || (bool)hovered.GetValue(control) == over) return;
                System.Reflection.MethodInfo own = type.GetMethod("Hover", Own, null, new[] { typeof(bool) }, null);
                if (own != null) { own.Invoke(control, new object[] { over }); return; }
                hovered.SetValue(control, over);
                foreach (System.Reflection.FieldInfo field in type.GetFields(Own))
                {
                    var glide = field.FieldType == typeof(SoftSurfaceGlide) ? field.GetValue(control) as SoftSurfaceGlide : null;
                    if (glide != null) glide.Changed(Motion.Duration);
                }
            }

            private static void Press(Control control, bool down)
            {
                System.Reflection.MethodInfo press = control.GetType().GetMethod("Press", Own, null, new[] { typeof(bool) }, null);
                if (press != null) press.Invoke(control, new object[] { down });
            }

            /// A control the plan names: `button.forward` is the page's primary button (Next, Install, Finish).
            private Control Target(string name)
            {
                if (name == "button.forward") return window.AcceptButton as Control;
                return null;
            }

            /// Pumps the window's messages until nothing moves.
            private void Settle()
            {
                var waited = Stopwatch.StartNew();
                int quiet = 0;
                while (waited.ElapsedMilliseconds < StepLimit)
                {
                    Application.DoEvents();
                    Application.RaiseIdle(EventArgs.Empty);
                    if (Transition.Moving > 0) quiet = 0;
                    else if (++quiet >= 3) return;
                    Thread.Sleep(5);
                }
                writer.Note("the " + window.Page + " page did not hold still");
            }

            /// The window as Windows shows it. Not DrawToBitmap: that prints every child window whole, past the parent
            /// that clips it on the screen - a text area's box is wider than its clip by Windows' own scroll bar, which
            /// the real window never shows (SoftTextArea, ListClip), and DrawToBitmap drew that bar beside the soft one.
            internal Bitmap Picture()
            {
                var picture = new Bitmap(window.ClientSize.Width, window.ClientSize.Height, PixelFormat.Format32bppArgb);
                window.Invalidate(true);
                using (Graphics g = Graphics.FromImage(picture))
                    Compose(g, window, Point.Empty, new Rectangle(Point.Empty, window.ClientSize));
                return picture;
            }

            /// `control` printed alone at `at`, inside `clip`, then each of its children over it, bottom of the z-order
            /// first, each inside its parent's client area as well: a child window shows only within its parent.
            private static void Compose(Graphics g, Control control, Point at, Rectangle clip)
            {
                Rectangle shown = Rectangle.Intersect(new Rectangle(at, control.Size), clip);
                if (shown.Width <= 0 || shown.Height <= 0 || !control.IsHandleCreated) return;
                using (var own = new Bitmap(control.Width, control.Height, PixelFormat.Format32bppRgb))
                {
                    using (Graphics paper = Graphics.FromImage(own))
                    {
                        IntPtr dc = paper.GetHdc();
                        try { SendMessage(control.Handle, WM_PRINT, dc, PrintOwn); }
                        finally { paper.ReleaseHdc(dc); }
                    }
                    g.SetClip(shown);
                    g.DrawImageUnscaled(own, at.X, at.Y);
                    g.ResetClip();
                }
                Point inside = ClientOffset(control);
                Rectangle client = Rectangle.Intersect(shown, new Rectangle(at.X + inside.X, at.Y + inside.Y,
                                                                            control.ClientSize.Width, control.ClientSize.Height));
                for (int i = control.Controls.Count - 1; i >= 0; i--)
                {
                    Control child = control.Controls[i];
                    if (!child.Visible) continue;
                    Compose(g, child, new Point(at.X + inside.X + child.Left, at.Y + inside.Y + child.Top), client);
                }
            }

            /// Where a control's client area starts inside its window rectangle: past its border, if it has one.
            private static Point ClientOffset(Control control)
            {
                Rect outer;
                var origin = new Point(0, 0);
                if (!GetWindowRect(control.Handle, out outer) || !ClientToScreen(control.Handle, ref origin)) return Point.Empty;
                return new Point(origin.X - outer.Left, origin.Y - outer.Top);
            }

            /// The bounds, in client coordinates, of every target the job names that shows now.
            internal Dictionary<string, object> Bounds(List<object> targets)
            {
                var found = new Dictionary<string, object>();
                foreach (object item in targets)
                {
                    string name = Convert.ToString(item, CultureInfo.InvariantCulture);
                    Control control = Target(name);
                    if (control == null || !control.Visible) continue;
                    int x = 0, y = 0;
                    for (Control c = control; c != null && c != window; c = c.Parent) { x += c.Left; y += c.Top; }
                    found[name] = new List<object> { (double)x, (double)y, (double)control.Width, (double)control.Height };
                }
                // Each text area shown, and where its box keeps Windows' own scroll bar - outside the clip, never seen:
                // what tests/test_install_motion_window.py holds a frame to.
                int number = 0;
                foreach (SoftTextArea area in All<SoftTextArea>(window))
                {
                    if (!area.Visible) continue;
                    Point where = InWindow(area), box = InWindow(area.Box);
                    int native = SystemInformation.VerticalScrollBarWidth;
                    found["area." + number] = new List<object> { (double)where.X, (double)where.Y, (double)area.Width, (double)area.Height };
                    found["native." + number] = new List<object> { (double)(box.X + area.Box.Width - native), (double)box.Y,
                                                                   (double)native, (double)area.Box.Height };
                    // Where its text stands: the first line shown, the lines there are and how many show.
                    found["scroll." + number] = new List<object> { (double)area.Offset, (double)area.Extent, (double)area.Viewport };
                    number++;
                }
                // v0.6.26 (audit-apng M6): how far the bar is drawn, 0 to 1, while it is shown: what the tests hold its glide to.
                if (bar.Visible && bar.Parent != null) found["bar.shown"] = new List<object> { bar.Shown };
                return found;
            }

            /// Where `control` stands in the window's client area.
            private Point InWindow(Control control)
            {
                int x = 0, y = 0;
                for (Control c = control; c != null && c != window; c = c.Parent) { x += c.Left; y += c.Top; }
                return new Point(x, y);
            }

            public void Dispose()
            {
                // A run still waiting is ended, so its worker does not outlive the window.
                Tell(InstallerFlow.NotStarted);
                window.Dispose();
            }
        }

        private static List<T> All<T>(Control root) where T : Control
        {
            var found = new List<T>();
            foreach (Control child in root.Controls)
            {
                if (child is T) found.Add((T)child);
                found.AddRange(All<T>(child));
            }
            return found;
        }

        private static T Find<T>(Control root) where T : Control
        {
            foreach (Control child in root.Controls)
            {
                if (child is T) return (T)child;
                T found = Find<T>(child);
                if (found != null) return found;
            }
            return null;
        }

        private static string Str(Dictionary<string, object> map, string key)
        {
            object value;
            return map != null && map.TryGetValue(key, out value) && value != null
                ? Convert.ToString(value, CultureInfo.InvariantCulture) : null;
        }

        private static int Int(Dictionary<string, object> map, string key)
        {
            return Convert.ToInt32(map[key], CultureInfo.InvariantCulture);
        }

        private static Dictionary<string, object> Map(Dictionary<string, object> map, string key)
        {
            object value;
            return map != null && map.TryGetValue(key, out value) ? value as Dictionary<string, object> : null;
        }

        private static List<object> Items(Dictionary<string, object> map, string key)
        {
            object value;
            return map != null && map.TryGetValue(key, out value) && value is List<object> ? (List<object>)value : new List<object>();
        }

        /// Writes each frame as the rectangle that changed since the one before - the first, and any after the window
        /// changed size, whole - as raw RGB, and frames.json: each frame's client size, rectangle and file, the bounds
        /// of its targets, what was noted. gui/WindowRender.cs's format, with the client size per frame.
        private sealed class Writer
        {
            private readonly string folder;
            private int[] previous;
            private int width, height;
            private readonly StringBuilder frames = new StringBuilder();
            private readonly List<object> notes = new List<object>();
            internal string Error;

            internal Writer(string folder) { this.folder = folder; }

            internal void Note(string text) { notes.Add(text); }

            internal void Failed(string text) { Error = text; }

            internal void Write(int index, Bitmap picture, Dictionary<string, object> bounds, string page)
            {
                bool resized = picture.Width != width || picture.Height != height;
                width = picture.Width;
                height = picture.Height;
                var pixels = new int[width * height];
                BitmapData data = picture.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
                try
                {
                    for (int y = 0; y < height; y++)
                        Marshal.Copy(new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), pixels, y * width, width);
                }
                finally { picture.UnlockBits(data); }
                int left = 0, top = 0, right = width - 1, bottom = height - 1;
                if (previous != null && !resized)
                {
                    left = width; top = height; right = -1; bottom = -1;
                    for (int y = 0; y < height; y++)
                        for (int x = 0; x < width; x++)
                        {
                            if (((pixels[y * width + x] ^ previous[y * width + x]) & 0xFFFFFF) == 0) continue;
                            if (x < left) left = x;
                            if (x > right) right = x;
                            if (y < top) top = y;
                            if (y > bottom) bottom = y;
                        }
                }
                string file = "";
                if (right >= left && bottom >= top)
                {
                    file = index.ToString("D5", CultureInfo.InvariantCulture) + ".rgb";
                    int wide = right - left + 1, tall = bottom - top + 1;
                    var raw = new byte[wide * tall * 3];
                    for (int y = 0; y < tall; y++)
                        for (int x = 0; x < wide; x++)
                        {
                            int pixel = pixels[(top + y) * width + left + x], at = (y * wide + x) * 3;
                            raw[at] = (byte)(pixel >> 16);
                            raw[at + 1] = (byte)(pixel >> 8);
                            raw[at + 2] = (byte)pixel;
                        }
                    File.WriteAllBytes(Path.Combine(folder, file), raw);
                }
                else { left = top = 0; right = bottom = -1; }
                var entry = new Dictionary<string, object>();
                entry["index"] = (double)index;
                entry["client"] = new List<object> { (double)width, (double)height };
                entry["box"] = new List<object> { (double)left, (double)top, (double)(right - left + 1), (double)(bottom - top + 1) };
                entry["file"] = file;
                entry["bounds"] = bounds;
                // v0.6.26 (audit-apng M6): the page the window shows - the Finish page comes once the bar's fill is over.
                entry["page"] = page;
                if (frames.Length > 0) frames.Append(",\n");
                frames.Append(Json.Write(entry));
                previous = pixels;
            }

            internal void Finish()
            {
                var text = new StringBuilder("{\"client\": [")
                    .Append(width.ToString(CultureInfo.InvariantCulture)).Append(", ")
                    .Append(height.ToString(CultureInfo.InvariantCulture)).Append("],\n\"dpi_scale\": ")
                    .Append(SettingsForm.DpiScale.ToString("R", CultureInfo.InvariantCulture)).Append(",\n\"notes\": ")
                    .Append(Json.Write(notes)).Append(",\n\"misses\": [],\n\"error\": ")
                    .Append(Error == null ? "null" : Json.Escape(Error))
                    .Append(",\n\"frames\": [\n").Append(frames).Append("\n]}\n");
                File.WriteAllText(Path.Combine(folder, "frames.json"), text.ToString(), new UTF8Encoding(false));
            }
        }
    }
    /// v0.6.20: the still a capture takes of the setup window, its corners cut as build/capture_window.ps1 cuts them -
    /// v0.6.24: and no title bar, the window's caption its own. The very members of gui/WindowRender.cs (SettingsForm),
    /// which this program does not compile: tests/test_pinned_stills.py holds each one to the window's, character for
    /// character.
    internal static class StillFrame
    {
        private static int[] Argb(Bitmap picture)
        {
            var pixels = new int[picture.Width * picture.Height];
            BitmapData data = picture.LockBits(new Rectangle(0, 0, picture.Width, picture.Height), ImageLockMode.ReadOnly,
                                               PixelFormat.Format32bppArgb);
            try
            {
                for (int y = 0; y < picture.Height; y++)
                    Marshal.Copy(new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), pixels, y * picture.Width, picture.Width);
            }
            finally { picture.UnlockBits(data); }
            return pixels;
        }

        /// The window as build/capture_window.ps1 photographs it, from the client area drawn here - v0.6.24: the whole window,
        /// its caption its own - opaque, with the corners Windows rounds cut, as that script cuts them (the same GDI+ fill of
        /// the same path, `radius` px, so the same pixels), its resolution `dpi`, as a capture's bitmap has the monitor's, so
        /// the PNG it is saved as says the same. Nothing of the screen is read.
        internal static Bitmap FramedStill(Bitmap client, int radius, int dpi)
        {
            int width = client.Width, height = client.Height;
            int[] pixels = Argb(client);
            for (int i = 0; i < pixels.Length; i++) pixels[i] = unchecked((int)0xFF000000) | (pixels[i] & 0xFFFFFF);
            using (var square = new Bitmap(width, height, PixelFormat.Format32bppArgb))
            {
                BitmapData data = square.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
                try
                {
                    for (int y = 0; y < height; y++)
                        Marshal.Copy(pixels, y * width, new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), width);
                }
                finally { square.UnlockBits(data); }
                Bitmap rounded = Rounded(square, radius);
                if (dpi > 0) rounded.SetResolution(dpi, dpi);
                return rounded;
            }
        }

        /// Whether the job's still is cut by the window's own corner (its "corner": "squircle"), as WindowRender's
        /// StillSquircle reads it.
        internal static bool Squircle(Dictionary<string, object> still)
        {
            object value;
            return still != null && still.TryGetValue("corner", out value) && value as string == "squircle";
        }

        /// v0.6.24 W5: the window as a still while it cuts its own outer corner: FramedStill's opaque client area, cut by
        /// CornerStill, its resolution `dpi`.
        internal static Bitmap SquircleStill(Bitmap client, int dpi)
        {
            int width = client.Width, height = client.Height;
            int[] pixels = Argb(client);
            for (int i = 0; i < pixels.Length; i++) pixels[i] = unchecked((int)0xFF000000) | (pixels[i] & 0xFFFFFF);
            using (var square = new Bitmap(width, height, PixelFormat.Format32bppArgb))
            {
                BitmapData data = square.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
                try
                {
                    for (int y = 0; y < height; y++)
                        Marshal.Copy(pixels, y * width, new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), width);
                }
                finally { square.UnlockBits(data); }
                Bitmap cut = CornerStill(square, dpi);
                if (dpi > 0) cut.SetResolution(dpi, dpi);
                return cut;
            }
        }

        /// v0.6.24 W5: `square` with the window's own outer corner as the screen shows it while Brand.WindowSquircle is on -
        /// the card's corner at the still's scale (`dpi`), the hairline and the edge its companion paints round the region,
        /// the corners clear (WindowShape.CutStill) - so a still and the screen agree (plans/v0624-stage1-design.md 5.6).
        internal static Bitmap CornerStill(Bitmap square, int dpi)
        {
            int width = square.Width, height = square.Height;
            // The class by its full name: inside SettingsForm a member named Shape (a test probe's helper) would hide it.
            var edge = new WindowShape.Edge(width, height, Palette.RadiusCard, global::AntigravityAutoResume.Shape.Smoothing,
                                            (dpi > 0 ? dpi : 96) / 96.0);
            int[] pixels = Argb(square);
            WindowShape.CutStill(pixels, edge, Palette.Line);
            var cut = new Bitmap(width, height, PixelFormat.Format32bppArgb);
            BitmapData data = cut.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.WriteOnly, PixelFormat.Format32bppArgb);
            try
            {
                for (int y = 0; y < height; y++)
                    Marshal.Copy(pixels, y * width, new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), width);
            }
            finally { cut.UnlockBits(data); }
            return cut;
        }

        /// `square` with its corners cut round, `radius` px, the corners left clear: build/capture_window.ps1's own steps -
        /// a new 32-bit ARGB bitmap, antialiased, high-quality pixel offsets, the four arcs filled through a texture of the
        /// picture - so a still drawn here and one captured on a monitor of that scale have the same corners.
        internal static Bitmap Rounded(Bitmap square, int radius)
        {
            int width = square.Width, height = square.Height;
            var rounded = new Bitmap(width, height, PixelFormat.Format32bppArgb);
            if (radius <= 0 || width <= 2 * radius || height <= 2 * radius)
            {
                using (Graphics g = Graphics.FromImage(rounded))
                {
                    g.CompositingMode = System.Drawing.Drawing2D.CompositingMode.SourceCopy;
                    g.DrawImage(square, new Rectangle(0, 0, width, height), 0, 0, width, height, GraphicsUnit.Pixel);
                }
                return rounded;
            }
            using (Graphics paint = Graphics.FromImage(rounded))
            using (var path = new System.Drawing.Drawing2D.GraphicsPath())
            using (var brush = new TextureBrush(square))
            {
                paint.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
                paint.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.HighQuality;
                int d = 2 * radius;
                path.AddArc(0, 0, d, d, 180, 90);
                path.AddArc(width - d, 0, d, d, 270, 90);
                path.AddArc(width - d, height - d, d, d, 0, 90);
                path.AddArc(0, height - d, d, d, 90, 90);
                path.CloseFigure();
                paint.FillPath(brush, path);
            }
            return rounded;
        }
    }
}
