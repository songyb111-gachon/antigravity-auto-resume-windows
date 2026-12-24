// The setup programs' window (v0.6.16): what a double-clicked AntigravityAutoResume-Setup-v<version>.exe shows instead of
// a console. The window itself is the product's (gui/InstallerWindow.cs, gui/InstallerFlow.cs, drawn with the
// window's [controls] in its [generated] palette - gui/window.sources); this file gives it what a setup program
// has and the settings window would have given it: the archive's edition, version and words, this machine's
// installation, the display's scale and Windows' text size, and the run itself (Setup.cs, InstallFrom).
//
// Nothing here writes anything. It reads the archive it carries, whether and which edition is installed where
// install.ps1 would install (InstallerFlow.InstalledAt), and Windows' theme and text size, as the settings window
// reads them. It starts the installer through Setup.cs alone, and once it has finished, if the person left
// "Open the Dashboard" on, the Dashboard of the installation it has just made, by its full path.
//
// C# 5 only: compiled by the in-box csc with Setup.cs (build/make_setup.py).
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.IO.Compression;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;
using AntigravityAutoResume;

namespace AntigravityAutoResumeSetup
{
    internal delegate int Installing(IList<string> switches, Action<string> heard, Action<double> unpacked);

    internal static class SetupWindow
    {
        internal const string Locales = "payload/app/src/antigravity_auto_resume/locales/";
        internal const string Manifest = "payload/app/plugin/plugin.json";
        internal const string Docs = "payload/app/docs/";
        internal const string Dashboard = "AntigravityAutoResumeSettings.exe";

        // A stop said before there is a window: Windows' own message box, in English, as Setup.cs says it.
        internal static void Tell(string text)
        {
            MessageBox.Show(text, "Antigravity Auto Resume", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }

        internal static int Run(byte[] archive, string[] arguments, Installing install)
        {
            Application.EnableVisualStyles();
            Application.SetCompatibleTextRenderingDefault(false);
            string home = InstallerFlow.HomeFrom(Environment.GetEnvironmentVariable("ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME"),
                                                 Environment.GetFolderPath(Environment.SpecialFolder.UserProfile));
            // The Dashboard's look: the theme, design and motion the installation here stores, as the Dashboard and the
            // uninstall window open in them - and where there is none, what the Dashboard does by default.
            string[] look = LookAt(home);
            Soft.ReduceMotionSetting = look[2] == "reduce";
            Palette.AdoptDesign(look[1]);
            Palette.Adopt(Theme.Current(look[0]));
            // Taken from Codex Auto Resume's v0.6.27 line: drawn at the scale of the monitor it opens on - CenterScreen puts
            // it on the pointer's - as the Dashboard and its uninstall window are (gui/SettingsRemove.cs, Look), not at the
            // scale Windows had at sign-in: on a 100% monitor beside a 200% laptop it came out twice too big. And as far
            // as that monitor's work area holds Windows' text size.
            Rectangle opening = OpeningPlace();
            SettingsForm.AdoptDisplayScale(SettingsForm.ScaleOfMonitor(opening));
            SettingsForm.ScaleDefaultFont();
            double read = TextScale.Read();
            SettingsForm.AdoptTextSize(TextScale.Fitting(read, Screen.FromRectangle(opening).WorkingArea.Size,
                                                         SettingsForm.DisplayScale));
            Font font = SettingsForm.AtDisplayScale(TextScale.Apply(SystemFonts.MessageBoxFont, read, SettingsForm.TextSize));

            Archive carried = new Archive(archive);
            string installed = InstallerFlow.InstalledAt(home);
            string from = installed == null ? "" : InstallerFlow.VersionOf(
                Read(Path.Combine(Path.Combine(Path.Combine(home, "app"), "plugin"), "plugin.json")));
            var flow = FlowFor(arguments, home, carried.Edition, installed, carried.Version, from);
            flow.KnowDesktopShortcut(DesktopShortcut.OursAt(home));
            string language = InstallerLanguages.FromSystem(InstallerLanguages.Preferred());
            // An update says from what to what, and what is new in the version this program carries (v0.6.16); a repair
            // of the same version has nothing new to say.
            if (flow.Upgrade && flow.Mode == InstallerFlow.Install && !flow.Maintaining) flow.NotesText = carried.Notes(language);
            var window = new InstallerWindow(flow, carried.Words(language), carried.Words,
                delegate(InstallerFlow answered, Action<string> heard, Action<double> unpacked)
                {
                    return install(answered.Switches(arguments), heard, unpacked);
                }, arguments, font);
            // In front when it opens: a window this program relaunched outside another app's view is created by the
            // shell or the WMI service, which do not give it the foreground (HostApp.Relaunch). Not a window
            // build/capture_window.ps1 started, which stays where it opened - the capture refuses a picture whose caption
            // is active (2026-10-20, the install motion's still) - as the Dashboard's reopen does (SettingsApp).
            if (Soft.StillReady == null) HostApp.BringToFront(window);
            Application.Run(window);
            if (window.OpenDashboard) OpenDashboard(flow.Home);
            return window.Code == int.MinValue ? Codes.Cancelled : window.Code;
        }

        /// Where the window opens, as a point on the virtual screen: the pointer, whose screen CenterScreen centres it on -
        /// or, while a picture is taken (Soft.StillReady, build/capture_window.ps1), the middle of the primary screen, where
        /// InstallerWindow puts it then, so a pointer on a monitor of another scaling never sets a picture's size (as
        /// SettingsForm.OpeningPointer in gui/SettingsApp.cs).
        internal static Rectangle OpeningPlace()
        {
            if (Soft.StillReady == null) return new Rectangle(Cursor.Position, new Size(1, 1));
            Rectangle primary = Screen.PrimaryScreen.WorkingArea;
            return new Rectangle(primary.Left + primary.Width / 2, primary.Top + primary.Height / 2, 1, 1);
        }

        /// What the window shows for the command line it was started with: the uninstall with -Uninstall, as Install.cmd
        /// runs it (the switch is the window's answer from then on, so it shows the uninstall rather than dropping it),
        /// and the installation otherwise; -SkipStartup, -AllowEditionChange and -Purge as its first answers. Over its
        /// own version (`from`, the installed one), installed already in its edition, it asks Repair or Remove first,
        /// as an ordinary program's installer does (v0.6.16, the owner); a newer version updates, as before.
        /// "Run at Windows sign-in" starts as the uninstall that kept this home's data left it (InstallerFlow.SignInLeftAt),
        /// on where nothing says otherwise. Pure but for that one record it reads.
        internal static InstallerFlow FlowFor(string[] arguments, string home, string edition, string installed, string version,
                                              string from)
        {
            string mode = InstallerFlow.Has(arguments, "-Uninstall") ? InstallerFlow.Uninstall : InstallerFlow.Install;
            // Same record as Get-PendingInstall. An older installer replaces the tagged
            // app tree, so its installation takes precedence over a stale record.
            const string pending = ".antigravity-auto-resume-installing";
            string app = Path.Combine(home ?? "", "app");
            string record = string.IsNullOrEmpty(home) ? null : Read(Path.Combine(home, pending));
            string[] fields = (record ?? "").TrimEnd('\r', '\n').Split(' ');
            bool interrupted = mode == InstallerFlow.Install && fields.Length == 4 &&
                (File.Exists(Path.Combine(app, pending)) ||
                 !File.Exists(Path.Combine(app, @"plugin\plugin.json")));
            if (interrupted)
            {
                installed = fields[0] == "first" || fields[0] == "first-advanced" ? null : fields[0];
                from = fields[3];
            }
            var flow = new InstallerFlow(mode, home, edition, installed, version);
            flow.StartAtSignIn = !InstallerFlow.Has(arguments, "-SkipStartup") && InstallerFlow.SignInLeftAt(home) != false;
            if (interrupted && installed == null)
            {
                flow.StartAtSignIn = fields[2] == "on" && !InstallerFlow.Has(arguments, "-SkipStartup");
            }
            flow.ChangeEdition = InstallerFlow.Has(arguments, "-AllowEditionChange");
            flow.Purge = InstallerFlow.Has(arguments, "-Purge");
            flow.From = from ?? "";
            // A setup program unpacks its archive first, whatever it then runs (v0.6.24-beta.3: the step list's first step).
            flow.Unpacks = true;
            flow.Maintaining = !interrupted && mode == InstallerFlow.Install && flow.Upgrade && !flow.EditionChange &&
                               flow.From.Length > 0 && flow.From == flow.Version;
            return flow;
        }

        /// The look the window opens in over the installation at `home`: its stored Theme preference, design and "reduce"
        /// or "" for its motion (Theme.Stored, as the Dashboard and the uninstall window read them) - or, with nothing
        /// stored, the Dashboard's own defaults, "system" and Soft. The acceptance's setup window opened dark, Windows'
        /// app mode, while the installation it updated was set to light. Pure but for the one file it reads.
        internal static string[] LookAt(string home)
        {
            string theme, design;
            bool reduce;
            Theme.Stored(home, out theme, out design, out reduce);
            return new[] { theme, design, reduce ? "reduce" : "" };
        }

        private static string Read(string path)
        {
            try { return File.Exists(path) ? File.ReadAllText(path, new UTF8Encoding(false)).TrimStart('\uFEFF') : null; }
            catch (Exception) { return null; }
        }

        // The Dashboard of the installation just made: its own program, by its full path, which is a window and
        // has no console - in front (v0.6.17): this program's window has just closed on Finish, and the Dashboard it
        // started opened behind the windows already there until this program let it come forward (HostApp). Where it
        // cannot be started, it is installed all the same, and the Start menu opens it.
        // Taken from Codex Auto Resume's v0.6.27 line: never beside one that is open already - opened from the Start menu
        // while the Finish page stood, still starting as it closed (seen after an update in the Dashboard; the Finish page
        // had the same race). An open window comes forward instead, and one still starting is left to show itself
        // (HandOver.OpenOnce, as the Dashboard's update opens the new one).
        private static void OpenDashboard(string home)
        {
            string exe = Path.Combine(home, Dashboard);
            if (!File.Exists(exe)) return;
            HandOver.OpenOnce(exe, home, null);
        }

        /// What the window reads from the archive it carries: its entries' names, its version and the catalogs.
        internal sealed class Archive
        {
            private readonly byte[] archive;
            private readonly Dictionary<string, InstallerWords> spoken = new Dictionary<string, InstallerWords>();
            internal readonly string Edition;
            internal readonly string Version;

            internal Archive(byte[] archive)
            {
                this.archive = archive;
                var names = new List<string>();
                using (ZipArchive zip = Open())
                    foreach (ZipArchiveEntry entry in zip.Entries) names.Add(entry.FullName);
                Edition = InstallerFlow.EditionOfEntries(names);
                Version = InstallerFlow.VersionOf(Text(Manifest));
            }

            private ZipArchive Open()
            {
                return new ZipArchive(new MemoryStream(archive, false), ZipArchiveMode.Read);
            }

            private string Text(string name)
            {
                try
                {
                    using (ZipArchive zip = Open())
                    {
                        ZipArchiveEntry entry = zip.GetEntry(name);
                        if (entry == null) return null;
                        using (var reader = new StreamReader(entry.Open(), new UTF8Encoding(false)))
                            return reader.ReadToEnd().TrimStart('\uFEFF');
                    }
                }
                catch (Exception)
                {
                    return null;
                }
            }

            /// What is new in the version it carries: its section of the changelog in the archive, the language's own
            /// where the archive has one (InstallerNotes).
            internal string Notes(string language)
            {
                string own = language == "en" ? null : Text(Docs + "CHANGELOG." + language + ".md");
                return InstallerNotes.Section(own ?? Text(Docs + "CHANGELOG.md"), Version);
            }

            /// The words of `language`, from the catalog the archive carries; English's where it has none.
            internal InstallerWords Words(string language)
            {
                InstallerWords words;
                if (spoken.TryGetValue(language, out words)) return words;
                var catalog = InstallerFlow.ParseObject(Text(Locales + language + ".json"));
                words = catalog == null && language != "en" ? Words("en") : new InstallerWords(catalog, language);
                spoken[language] = words;
                return words;
            }
        }
    }
}

namespace AntigravityAutoResume
{
    /// The setup program's stand-in for the settings window's scale (SettingsForm.DpiScale in gui/SettingsApp.cs),
    /// which the window's controls are drawn at: the scale of the monitor the window opens on, measured as the settings
    /// window measures it (AdoptDisplayScale, ScaleOfMonitor), times the text size the window is drawn at. The setup
    /// program has no settings window, so this is the whole of it.
    internal sealed partial class SettingsForm
    {
        [DllImport("user32.dll")]
        private static extern int GetDpiForSystem();

        [StructLayout(LayoutKind.Sequential)]
        private struct NativeRect { public int Left, Top, Right, Bottom; }

        [DllImport("user32.dll")]
        private static extern IntPtr MonitorFromRect(ref NativeRect rect, int flags);

        [DllImport("shcore.dll")]
        private static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint dpiX, out uint dpiY);

        private const int MONITOR_DEFAULTTONEAREST = 2;
        private const int MDT_EFFECTIVE_DPI = 0;

        internal static readonly double SystemScale = MeasureDpiScale();
        private static double scale = SystemScale;
        private static double displayScale = SystemScale;
        internal static double TextSize = 1.0;

        internal static double DpiScale { get { return scale; } }

        /// The display's scale without the text size: the monitor's the window opens on (AdoptDisplayScale), the
        /// system's until one is adopted, or the one stood in (StandIn).
        internal static double DisplayScale { get { return displayScale; } }

        /// How much larger the controls' steps in points are drawn than Windows draws points (SettingsForm.FontFactor in
        /// gui/SettingsApp.cs): the monitor's scale over the sign-in's (AdoptDisplayScale) - Windows turns points into
        /// pixels at the sign-in scale whatever monitor the window is on - and in a picture drawn at a pinned scale, that
        /// scale's (build/motion/InstallerRender.cs, v0.6.20). 1 where the two are one.
        internal static float FontFactor = 1f;

        /// Whether this is such a picture (SettingsForm.RenderPinned in gui/WindowRender.cs): never in the setup program.
        internal static bool RenderPinned;

        internal static void AdoptTextSize(double drawn)
        {
            TextSize = Math.Max(1.0, drawn);
            scale = displayScale * TextSize;
        }

        /// Taken from Codex Auto Resume's v0.6.27 line: draws the window from here on at `monitor`, the scale of the
        /// monitor it opens on (ScaleOfMonitor), in place of the one Windows had at sign-in (SystemScale), its fonts at
        /// FontFactor with it - as the settings window's AdoptDisplayScale. Before AdoptTextSize, and before the window
        /// is made (SetupWindow's Run, above).
        ///
        /// The manifest says per-monitor v2 (build/setup/setup.manifest), so Windows never stretches the window's pixels
        /// for a monitor: drawn at the sign-in scale, the window was twice too big on a 100% monitor beside a 200%
        /// laptop, and half size the other way. Moved to a monitor of another scale once it is open, it keeps the scale
        /// it opened at: the installer window lays out its pages at one scale when it is made (InstallerWindow), and a
        /// setup program, unlike the Dashboard (WindowReopen, WM_DPICHANGED), cannot open it again mid-run. Windows sends
        /// it WM_DPICHANGED, which it leaves to Windows Forms; nothing is resized, as with the Dashboard's uninstall window
        /// (gui/SettingsRemove.cs).
        internal static void AdoptDisplayScale(double monitor)
        {
            displayScale = monitor >= 0.5 ? monitor : SystemScale;
            scale = displayScale * TextSize;
            FontFactor = (float)(displayScale / SystemScale);
        }

        /// The scale of the monitor most of `area` is on (1 at 96 DPI), as Windows has it now; SystemScale where it
        /// cannot say (no shcore.dll before Windows 8.1, or a monitor that answers nothing).
        internal static double ScaleOfMonitor(Rectangle area)
        {
            try
            {
                var rect = new NativeRect();
                rect.Left = area.Left;
                rect.Top = area.Top;
                rect.Right = Math.Max(area.Right, area.Left + 1);
                rect.Bottom = Math.Max(area.Bottom, area.Top + 1);
                IntPtr monitor = MonitorFromRect(ref rect, MONITOR_DEFAULTTONEAREST);
                uint x, y;
                if (monitor != IntPtr.Zero && GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, out x, out y) == 0 && x >= 48)
                    return x / 96.0;
            }
            catch (Exception) { /* no shcore.dll: the sign-in scale */ }
            return SystemScale;
        }

        /// `font` at FontFactor: itself where that is 1 (SettingsForm.AtDisplayScale in gui/SettingsApp.cs).
        internal static Font AtDisplayScale(Font font)
        {
            float factor = FontFactor;
            if (font == null || Math.Abs(factor - 1f) < 0.001f) return font;
            return new Font(font.FontFamily, font.SizeInPoints * factor, font.Style, GraphicsUnit.Point);
        }

        /// Control.DefaultFont, which an unparented control measures in, at FontFactor too (SettingsForm.ScaleDefaultFont
        /// in gui/SettingsApp.cs). Once, before the window is made; nothing where the factor is 1.
        internal static void ScaleDefaultFont()
        {
            if (Math.Abs(FontFactor - 1f) < 0.001f) return;
            try
            {
                System.Reflection.FieldInfo fallback = typeof(Control).GetField("defaultFont",
                    System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static);
                if (fallback != null) fallback.SetValue(null, AtDisplayScale(Control.DefaultFont));
            }
            catch (Exception) { /* measured in Windows' own size: a few pixels off, never a failure */ }
        }

        /// Stands another scaling in, for the layout audit (InstallerAudit).
        internal static void StandIn(double displayScale, double text)
        {
            TextSize = Math.Max(1.0, text);
            SettingsForm.displayScale = displayScale;
            scale = displayScale * TextSize;
        }

        private static double MeasureDpiScale()
        {
            try
            {
                int dpi = GetDpiForSystem();
                if (dpi >= 96) return dpi / 96.0;
            }
            catch (Exception) { /* before Windows 10 1607 */ }
            return 1.0;
        }
    }

    /// The installer window checking its own layout, as the settings window's LayoutAudit does: every page of every
    /// way it is shown, in one language at one scaling and text size, built and never shown. One line for each
    /// thing cut off or out of place; nothing when there is none. tests/test_installer_window.py runs it in every
    /// language at every scaling and text size.
    internal static class InstallerAudit
    {
        internal static string LayoutAudit(string catalogJson, string language, double displayScale, double text)
        {
            var findings = new List<string>();
            Font baseBefore = Soft.BaseFont;
            try
            {
                SettingsForm.StandIn(displayScale, text);
                Font box = TextScale.Apply(SystemFonts.MessageBoxFont, 1.0, text);
                var font = new Font(box.FontFamily, (float)(box.SizeInPoints * displayScale / SettingsForm.SystemScale),
                                    box.Style, GraphicsUnit.Point);
                var words = new InstallerWords(Json.Parse(catalogJson) as Dictionary<string, object>, language);
                string home = @"C:\Users\ExampleUser\.antigravity-auto-resume";
                var cases = new List<KeyValuePair<string, InstallerFlow>>();
                cases.Add(Case("first", new InstallerFlow(InstallerFlow.Install, home, InstallerFlow.Standard, null, "0.6.16")));
                cases.Add(Case("update", new InstallerFlow(InstallerFlow.Install, home, InstallerFlow.Advanced, InstallerFlow.Advanced, "0.6.16")));
                cases.Add(Case("edition", new InstallerFlow(InstallerFlow.Install, home, InstallerFlow.Standard, InstallerFlow.Advanced, "0.6.16")));
                cases.Add(Case("edition-advanced", new InstallerFlow(InstallerFlow.Install, home, InstallerFlow.Advanced, InstallerFlow.Standard, "0.6.16")));
                var repair = new InstallerFlow(InstallerFlow.Install, home, InstallerFlow.Standard, InstallerFlow.Standard, "0.6.16");
                repair.Maintaining = true;
                cases.Add(Case("repair", repair));
                var remove = new InstallerFlow(InstallerFlow.Install, home, InstallerFlow.Standard, InstallerFlow.Standard, "0.6.16");
                remove.Maintaining = true;
                remove.Choose(true);
                cases.Add(Case("repair-remove", remove));
                cases.Add(Case("dashboard-update", new InstallerFlow(InstallerFlow.Update, home, InstallerFlow.Standard, InstallerFlow.Standard, "0.6.16")));
                // Install another version... (v0.6.18): an older version of the other edition, run as the update is.
                var pick = new InstallerFlow(InstallerFlow.Update, home, InstallerFlow.Advanced, InstallerFlow.Standard, "0.6.11-beta.2");
                pick.Another = true;
                cases.Add(Case("dashboard-pick", pick));
                cases.Add(Case("uninstall", new InstallerFlow(InstallerFlow.Uninstall, home, InstallerFlow.Standard, InstallerFlow.Standard, "0.6.16")));
                var desktop = new InstallerFlow(InstallerFlow.Uninstall, home, InstallerFlow.Standard, InstallerFlow.Standard, "0.6.16");
                desktop.DesktopShortcutThere = true;
                cases.Add(Case("uninstall-desktop", desktop));
                foreach (KeyValuePair<string, InstallerFlow> each in cases)
                {
                    // An update's pages carry what is new: a changelog section, its lines as long as the real ones.
                    // A pick prints no notes (scripts/bootstrap.ps1: -AskFirst is the update's alone): none to carry.
                    if (each.Value.Another) each.Value.From = "0.6.16";
                    else if (each.Value.Upgrade && !each.Value.EditionChange || each.Value.Mode == InstallerFlow.Update)
                    {
                        each.Value.From = "0.6.15";
                        each.Value.NotesText = SampleNotes;
                    }
                    foreach (int ended in Endings())
                    for (int pass = 0; pass < (ended == 0 || ended == 1 ? 2 : 1); pass++)
                    {
                        using (var window = new InstallerWindow(each.Value, words, delegate(string other) { return words; },
                                                                delegate { return 0; }, null, font))
                        {
                            bool again = pass == 1;
                            string where = each.Key + "/" + (ended == int.MinValue ? "pages" : "finish " + ended) + (!again ? "" : ended == 0 ? " started again" : " held");
                            if (ended == int.MinValue)
                            {
                                foreach (string page in each.Value.Pages())
                                {
                                    window.ShowPage(page);
                                    Check(window, where + "/" + page, findings);
                                }
                                continue;
                            }
                            window.Finished(ended, ended == 0
                                ? "The watcher could not be confirmed running, so nothing is being watched yet.\n" +
                                  "The previous version of the watcher was asked to stop and is still finishing\n" +
                                  DesktopShortcut.FailedLine + "\n" + DesktopShortcut.TakenLine + "\n" + InstallerFlow.NoAgyLine + "\n" +
                                  // Never both in one run: one finish has the left-stopped box, the other the started-again one.
                                  (again ? InstallerFlow.StartedAgainLine + "update (in this sign-in, not by a stop or a restart), so it was started again and is running."
                                         : InstallerFlow.LeftStoppedLine + "update, so it was left stopped; nothing is being watched yet.")
                                // A failure, and the one Antigravity caused by being open: its box, and Try again beside Close.
                                : again ? "  " + InstallerFlow.HeldLine + "; the program files were not replaced.\n       " +
                                          InstallerFlow.HeldUninstallLine + "."
                                : "  [x]  Something did not work.");
                            Check(window, where, findings);
                        }
                    }
                }
            }
            catch (Exception error)
            {
                findings.Add("the audit itself failed: " + error);
            }
            finally
            {
                Soft.BaseFont = baseBefore;
            }
            return string.Join("\n", findings);
        }

        // ------------------------------------------------------------------ the window mirrored (v0.6.20)
        // What MirrorAudit records while LayoutAudit runs: each control on each page and finish, by where it was checked
        // and its place among its parents' controls - [x, y, width, height, the parent's width, a line of words?]. Null
        // while nothing records.
        private static Dictionary<string, int[]> recorded;
        // Whether a control itself is visible, whatever its parents are: the window is never shown.
        private static readonly System.Reflection.MethodInfo OwnState =
            typeof(Control).GetMethod("GetState", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);
        private static List<string> recordedOrder;

        /// How many controls the last MirrorAudit compared, so that a quiet report is known to have looked.
        internal static int AuditedMirror;

        /// Every place where the window laid out right to left is not the window laid out left to right, mirrored - as the
        /// settings window's SettingsForm.MirrorAudit holds the Dashboard: every page and finish LayoutAudit lays out, in a
        /// language written right to left, laid out once as if it read left to right (Mirror.Never) and once as it is.
        /// Each control must stand where the first layout had it mirrored across its parent, within a pixel, as wide
        /// (a line of words: its leading edge) and as tall; and the audit right to left must report nothing.
        internal static string MirrorAudit(string catalogJson, string language, double displayScale, double text)
        {
            var findings = new List<string>();
            AuditedMirror = 0;
            Dictionary<string, int[]> across, back;
            List<string> order;
            bool never = Mirror.Never;
            try
            {
                Mirror.Never = true;
                recorded = new Dictionary<string, int[]>();
                recordedOrder = new List<string>();
                LayoutAudit(catalogJson, language, displayScale, text);
                across = recorded;
                order = recordedOrder;
                Mirror.Never = false;
                recorded = new Dictionary<string, int[]>();
                recordedOrder = new List<string>();
                string report = LayoutAudit(catalogJson, language, displayScale, text);
                back = recorded;
                if (!Mirror.Window) findings.Add("the language is not written right to left: nothing was mirrored");
                if (report.Length > 0) findings.Add("laid out right to left, the layout audit reports: " + report.Replace("\n", " | "));
            }
            finally
            {
                Mirror.Never = never;
                recorded = null;
                recordedOrder = null;
            }
            foreach (string key in back.Keys)
                if (!across.ContainsKey(key)) findings.Add(key + " :: shows only right to left");
            foreach (string key in order)
            {
                int[] ltr = across[key], rtl;
                if (!back.TryGetValue(key, out rtl))
                {
                    findings.Add(key + " :: is not there right to left");
                    continue;
                }
                AuditedMirror++;
                int expected = ltr[4] - ltr[0] - ltr[2];
                bool words = rtl[5] != 0 && Math.Abs(rtl[2] - ltr[2]) > 1;
                bool aside = words ? Math.Abs(rtl[0] + rtl[2] - (ltr[4] - ltr[0])) > 1
                                   : Math.Abs(rtl[0] - expected) > 1 || Math.Abs(rtl[2] - ltr[2]) > 1;
                if (ltr[4] != rtl[4] || aside || Math.Abs(rtl[1] - ltr[1]) > 1 || Math.Abs(rtl[3] - ltr[3]) > 1)
                    findings.Add(key + " :: stands at " + rtl[0] + "," + rtl[1] + "," + rtl[2] + "," + rtl[3] + " in " + rtl[4] +
                                 ", not mirrored from " + ltr[0] + "," + ltr[1] + "," + ltr[2] + "," + ltr[3] + " in " + ltr[4] +
                                 " (x " + expected + ")");
            }
            return string.Join("\n", findings);
        }

        private static void Record(string where, Control parent, Control window)
        {
            RecordOf(where + " ", parent);
        }

        private static void RecordOf(string path, Control parent)
        {
            for (int index = 0; index < parent.Controls.Count; index++)
            {
                Control child = parent.Controls[index];
                if (OwnState != null ? !(bool)OwnState.Invoke(child, new object[] { 2 }) : !child.Visible) continue;
                string here = path + "/" + index + ":" + child.GetType().Name;
                Rectangle bounds = child.Bounds;
                if (!recorded.ContainsKey(here)) recordedOrder.Add(here);
                recorded[here] = new[] { bounds.X, bounds.Y, bounds.Width, bounds.Height, parent.ClientSize.Width,
                                         child is Label ? 1 : 0 };
                // A text area's clip holds Windows' own box, which it does not mirror (SoftTextArea); a number's parts
                // are Windows' own.
                if (child is ListClip || child is UpDownBase) continue;
                RecordOf(here, child);
            }
        }

        // The pages, then a finish of each kind. Added one by one: a constant array would give the program a class
        // with a random name (build/normalize_pe.py).
        private static List<int> Endings()
        {
            var endings = new List<int>();
            endings.Add(int.MinValue);
            endings.Add(0);
            endings.Add(1);
            endings.Add(InstallerFlow.EditionChangeRefused);
            endings.Add(InstallerFlow.StillRunning);
            return endings;
        }

        private const string SampleNotes =
            "v0.6.16 - The installer has a window of its own, and an update shows what is new before it installs\n\n" +
            "**Both editions.** The setup programs, the Dashboard's update and the uninstall in Settings > Apps show " +
            "the installer window, in the Dashboard's design and the person's language, at every text size.\n" +
            "- After an update everything that ran before runs again, on the new version, by itself.\n" +
            "- A watcher the person had stopped is left stopped.\n";

        private static KeyValuePair<string, InstallerFlow> Case(string name, InstallerFlow flow)
        {
            return new KeyValuePair<string, InstallerFlow>(name, flow);
        }

        /// The page on show: every row inside the card and as wide as its words need at most, every button inside
        /// the window and clear of the others, the header's two lines whole, and every control a person can act on
        /// with a name a screen reader says.
        private static void Check(InstallerWindow window, string where, List<string> findings)
        {
            window.PerformLayout();
            Control body = window.Body;
            int width = body.Parent.Width - body.Parent.Padding.Horizontal;
            int height = body.Parent.Height - body.Parent.Padding.Vertical;
            int used = window.Arrange(width);
            // v0.6.20: and where everything stands, while MirrorAudit records.
            if (recorded != null) Record(where, window, window);
            if (used > height) findings.Add(where + " :: the page needs " + used + " px and its card holds " + height);
            foreach (Control control in window.ShownRows())
            {
                string name = control.GetType().Name + "'" + Short(control.Text) + "'";
                if (control.Right > width) findings.Add(where + " :: " + name + " reaches past the card by " + (control.Right - width) + " px");
                Size wanted = control.GetPreferredSize(new Size(control.Width, 0));
                if ((control is WrapLabel || control is SoftCheck || control is SoftCallout) && wanted.Width > control.Width)
                    findings.Add(where + " :: " + name + " needs " + wanted.Width + " px and has " + control.Width);
                // A step of the Progress page's list is a line, and may be as short as that (InstallerWindow.Least).
                if ((control is WrapLabel || control is SoftCheck || control is SoftCallout) && window.Least(control, wanted.Height) > control.Height)
                    findings.Add(where + " :: " + name + " needs " + wanted.Height + " px high and has " + control.Height);
                if (control is LinkLabel)
                {
                    Size line = TextRenderer.MeasureText(control.Text, control.Font, new Size(int.MaxValue, 0), TextFormatFlags.NoPrefix);
                    if (line.Width > control.Width && line.Height >= control.Height)
                        findings.Add(where + " :: " + name + " needs " + line.Width + " px and has " + control.Width);
                }
                if (control is SoftCombo && control.Height != SoftCombo.FieldHeight)
                    findings.Add(where + " :: the language picker is " + control.Height + " px high, not " + SoftCombo.FieldHeight);
                if ((control is SoftCheck || control is SoftCombo || control is LinkLabel) &&
                    string.IsNullOrEmpty(control.AccessibleName) && string.IsNullOrEmpty(control.Text))
                    findings.Add(where + " :: " + name + " has no name a screen reader says");
            }
            // v0.6.20: mirrored (Mirror), the buttons run from the left - Next first - and its twin checks the other side.
            bool mirrored = Mirror.Of(window);
            int left = int.MaxValue, right = int.MinValue;
            foreach (Control button in window.Buttons())
            {
                Size wanted = button.GetPreferredSize(Size.Empty);
                if (wanted.Width > button.Width) findings.Add(where + " :: button '" + button.Text + "' needs " + wanted.Width + " px and has " + button.Width);
                if (mirrored ? button.Right > window.ClientSize.Width - Soft.Px(16) : button.Left < Soft.Px(16))
                    findings.Add(where + " :: button '" + Short(button.Text) + "' runs past the window's " + (mirrored ? "right" : "left") + " side");
                if (mirrored ? button.Left < right : button.Right > left)
                    findings.Add(where + " :: button '" + button.Text + "' overlaps the one beside it");
                left = Math.Min(left, button.Left);
                right = Math.Max(right, button.Right);
                if (button.Bottom > window.ClientSize.Height) findings.Add(where + " :: button '" + button.Text + "' is below the window");
            }
            foreach (Label line in window.HeaderLines())
            {
                Size needed = TextRenderer.MeasureText(line.Text, line.Font, new Size(int.MaxValue, 0), TextFormatFlags.NoPrefix);
                if (needed.Width > line.Width) findings.Add(where + " :: the header's '" + Short(line.Text) + "' needs " + needed.Width + " px and has " + line.Width);
                if (needed.Height > line.Height) findings.Add(where + " :: the header's '" + Short(line.Text) + "' needs " + needed.Height + " px high and has " + line.Height);
            }
        }

        private static string Short(string text)
        {
            text = (text ?? "").Replace("\r", " ").Replace("\n", " ");
            return text.Length > 40 ? text.Substring(0, 40) : text;
        }
    }
}
