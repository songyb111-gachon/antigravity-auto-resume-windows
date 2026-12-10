// Codex Auto Resume - reopening: what the window is told to come back as.
//
// A window speaks one language and draws one theme in one design. Its words are resolved and its
// colours decided as it opens, into hundreds of controls, and changing any of them in place would
// mean building every page again under a person looking at it. So when the Interface language,
// the theme it draws or (v0.6.10) the design it draws changes, the window closes and opens again
// in the new one, where it was: the same page and Settings section, the same bounds, maximized or not.
//
// It notices a change in three ways: a Save here; the settings changing anywhere else while it
// is open - the panel in Codex, Codex itself through MCP, another window - which it finds by
// looking at the settings file every two seconds and reading the settings through the bridge
// when it moved (WatchSettings); and, while the Theme is "system", Windows' app mode or High
// Contrast changing (WM_SETTINGCHANGE). It never reopens under unsaved edits: then a note in
// the save card says it will, and it does as soon as they are saved or put back. Nor while
// minimized, while an action is on its way, or under a dialog - it waits for those.
//
// The new window is a new process, started before this one closes. The window has no
// single-instance rule of its own, so nothing refuses it, and this one stays until the new one is
// on screen. (Since v0.6.20 the notification-area icon, its popup and a notification ask the window
// that is open to come forward first - win/handover.py and TakeOpenRequest below - and start one only
// where none takes it, and a start from the Start menu or of the program itself asks the same way
// before it builds anything (HandOverTo); a reopen asks nothing.) Its
// command line carries only checked values (ParseArguments), and a window it opens never
// reopens again for what it reads as it opens more than once in a row (ReopenDecision), so a
// disagreement between what it was started with and what it reads cannot become a loop. If the
// new process ends before it shows anything, this window stays and goes on as it was, and does
// not try again for that language and theme (FinishReopen).
//
// It opens where this one was: by the frame one sees, not the bounds, which reach past it by the
// resize border Windows keeps invisible (InvisibleFrame) - a window snapped or flush against an
// edge came back that border's width in from the edge. And the keyboard is where it was: on Save,
// after a save (FocusName).

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;
using System.Windows.Forms.Automation;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        internal const int KeepWindow = 0;
        internal const int ReopenWindow = 1;
        internal const int ReopenOnceSaved = 2;
        internal const int AdoptWhatWasRead = 3;
        /// How many reopens in a row may follow from what a window reads as it opens.
        internal const int MaxGeneration = 2;
        /// v0.6.23: what a reopen adds when the window opened in English because its words came late (Reopen), so the
        /// new window does not reopen for late words again (OpenRequest.ForLateWords, TakeLateWords).
        internal const string ReopenedForLateWords = "--late-words";

        private const int WM_SETTINGCHANGE = 0x001A;
        private const int WM_DPICHANGED = 0x02E0;
        private const int WM_ENTERSIZEMOVE = 0x0231;
        private const int WM_EXITSIZEMOVE = 0x0232;
        private const int SPI_SETHIGHCONTRAST = 0x0043;
        // DWMWA_EXTENDED_FRAME_BOUNDS: the frame the desktop draws of a window.
        private const int ExtendedFrameBounds = 9;
        /// The widest an invisible resize border is taken to be, in device pixels: it is a few pixels at any scaling.
        internal const int MaxFrame = 99;

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool EnableWindow(IntPtr window, bool enable);

        [System.Runtime.InteropServices.DllImport("dwmapi.dll")]
        private static extern int DwmGetWindowAttribute(IntPtr window, int attribute,
                                                        [System.Runtime.InteropServices.Out] int[] rectangle, int size);

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool IsWindowEnabled(IntPtr window);

        /// What a window that shows `openedLanguage`, `openedTheme` and `openedDesign` does once it knows the
        /// stored Interface language is `language`, the theme it would now draw is `theme` ("light", "dark"
        /// or "contrast") and the design it would now draw is `design` (Design.Drawn: none but Soft's under High
        /// Contrast). Pure, so the rule can be checked without a window.
        ///   * Nothing differs, or either side is not known: KeepWindow.
        ///   * Something differs and there are unsaved edits: ReopenOnceSaved.
        ///   * Something differs in the first read since it opened, and it was itself opened by
        ///     MaxGeneration reopens in a row: AdoptWhatWasRead - it stays, and compares with what it
        ///     read from then on. Two windows in a row that each read something other than what they
        ///     were started with is a disagreement a third would only repeat.
        ///   * Otherwise: ReopenWindow.
        internal static int ReopenDecision(string openedLanguage, string openedTheme, string openedDesign,
                                           string language, string theme, string design,
                                           bool dirty, bool firstRead, int generation)
        {
            bool changed = (openedLanguage != null && language != null && openedLanguage != language) ||
                           (openedTheme != null && theme != null && openedTheme != theme) ||
                           (openedDesign != null && design != null && openedDesign != design);
            if (!changed) return KeepWindow;
            if (dirty) return ReopenOnceSaved;
            if (firstRead && generation >= MaxGeneration) return AdoptWhatWasRead;
            return ReopenWindow;
        }

        /// The generation a reopen passes on: one more than this window's when what it read as it opened
        /// was the reason, and 1 for a change it saw afterwards - a new change, which starts a new count.
        internal static int NextGeneration(bool firstRead, int generation)
        {
            return firstRead ? Math.Max(1, Math.Min(9, generation + 1)) : 1;
        }

        /// Whether a true-or-false setting picks which items of a list apply - which kinds of
        /// interruption may be recovered, which events notify - and so is a check box. Anything else
        /// turns something that runs on or off - the notifications, the notification-area icon, reduced
        /// motion, running at sign-in - and is a switch. The same setting is the same kind on the popup
        /// and on the panel in Codex.
        internal static bool IsListItem(string name)
        {
            return name != null && (name.StartsWith("recover_", StringComparison.Ordinal) ||
                                    name.StartsWith("notify_", StringComparison.Ordinal));
        }

        /// The window's command line, checked. `--page=`, `--section=`, `--theme=` and `--design=` must name
        /// a page, a section, a Theme or a Design there is; `--bounds=` is four whole numbers, a position in the virtual
        /// screen's range and a size from 1 to 32767; `--frame=` is four whole numbers from 0 to MaxFrame;
        /// `--focus=` is a name IsFocusName accepts; `--reopened=` is one digit from 1 to 9;
        /// `--maximized` and `--settings` are flags. v0.6.23: `--dialog=` is a row and a dialog RowDialogRequest
        /// accepts, and opens Pending. Anything else, including a value that fails its
        /// check, is ignored, as an unknown argument always was.
        internal static OpenRequest ParseArguments(string[] arguments)
        {
            var request = new OpenRequest();
            if (arguments == null) return request;
            foreach (string argument in arguments)
            {
                if (string.IsNullOrEmpty(argument)) continue;
                string value;
                Rectangle bounds;
                if (argument == "--settings") request.Page = "settings";
                else if (argument == "--maximized") request.Maximized = true;
                else if ((value = After(argument, "--page=")) != null)
                {
                    if (Array.IndexOf(PageOrder, value) >= 0) request.Page = value;
                }
                else if ((value = After(argument, "--section=")) != null)
                {
                    if (Array.IndexOf(SectionOrder, value) >= 0) request.Section = value;
                }
                else if ((value = After(argument, "--theme=")) != null)
                {
                    if (value == Theme.System || value == Theme.Light || value == Theme.Dark) request.Theme = value;
                }
                else if ((value = After(argument, "--design=")) != null)
                {
                    // A design by its own name exactly: DesignOf answers anything else as Soft, and so differently.
                    if (Design.Preference(value) == value) request.Design = value;
                }
                else if ((value = After(argument, "--bounds=")) != null)
                {
                    if (ParseBounds(value, out bounds))
                    {
                        request.Bounds = bounds;
                        request.HasBounds = true;
                    }
                }
                else if ((value = After(argument, "--reopened=")) != null)
                {
                    if (value.Length == 1 && value[0] >= '1' && value[0] <= '9') request.Generation = value[0] - '0';
                }
                else if (argument == ReopenedForLateWords) request.ForLateWords = true;
                else if ((value = After(argument, "--frame=")) != null)
                {
                    Padding inset;
                    if (ParseFrame(value, out inset)) request.Frame = inset;
                }
                else if ((value = After(argument, "--focus=")) != null)
                {
                    if (IsFocusName(value)) request.Focus = value;
                }
                else if ((value = After(argument, "--dialog=")) != null)
                {
                    if (RowDialogRequest(value) != null) request.RowDialog = value;
                }
                ArgumentParsed(argument, request);
            }
            // A row's dialog is on Pending, whatever page was named beside it.
            if (request.RowDialog != null) request.Page = "pending";
            return request;
        }

        // ------------------------------------------------------------- a row's dialog, asked from the popup (v0.6.23)
        /// The dialogs of a Pending row the popup's row menu opens the window on (the owner, 2026-11-11: "대시보드 창
        /// 띄우기"): Message for this conversation... and Add (or Change) words for this time... - ui/tray/dashboard.py
        /// ROW_DIALOGS. The window's own dialog opens, for that row; the popup has no copy of either.
        internal static readonly string[] RowDialogs = { "message", "once_words" };

        /// `text` when it is `<dialog>:<interruption id>:<thread id>` exactly - a dialog of RowDialogs, an interruption id
        /// as the product makes one (64 lowercase hex digits) and a conversation's UUID in its canonical text (lowercase,
        /// hyphens at 8, 13, 18 and 23) - and null for anything else. Pure; the shape alone, since the record is checked
        /// when the dialog is to open (RowForDialog).
        internal static string RowDialogRequest(string text)
        {
            if (text == null || text.Length > 128) return null;
            string[] parts = text.Split(':');
            if (parts.Length != 3 || Array.IndexOf(RowDialogs, parts[0]) < 0) return null;
            if (parts[1].Length != 64) return null;
            foreach (char c in parts[1])
                if (!LowerHex(c)) return null;
            string thread = parts[2];
            if (thread.Length != 36) return null;
            for (int i = 0; i < thread.Length; i++)
            {
                bool hyphen = i == 8 || i == 13 || i == 18 || i == 23;
                if (hyphen ? thread[i] != '-' : !LowerHex(thread[i])) return null;
            }
            return text;
        }

        private static bool LowerHex(char c)
        {
            return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f');
        }

        /// Four whole numbers from 0 to MaxFrame, one or two digits each: an invisible resize border.
        private static bool ParseFrame(string text, out Padding inset)
        {
            inset = Padding.Empty;
            string[] parts = text.Split(',');
            if (parts.Length != 4) return false;
            var numbers = new int[4];
            for (int i = 0; i < parts.Length; i++)
            {
                string part = parts[i];
                if (part.Length < 1 || part.Length > 2) return false;
                for (int c = 0; c < part.Length; c++)
                    if (part[c] < '0' || part[c] > '9') return false;
                numbers[i] = int.Parse(part, NumberStyles.None, CultureInfo.InvariantCulture);
                if (numbers[i] > MaxFrame) return false;
            }
            inset = new Padding(numbers[0], numbers[1], numbers[2], numbers[3]);
            return true;
        }

        /// Whether `name` is a place FocusName gives: "save", "restore", "close" or "start"; "page." and a page;
        /// "section." and a Settings section; or "setting." and a setting's name - lower-case letters, digits
        /// and underscores, 64 at most.
        internal static bool IsFocusName(string name)
        {
            if (name == null) return false;
            if (name == "save" || name == "restore" || name == "close" || name == "start") return true;
            string rest = After(name, "page.");
            if (rest != null) return Array.IndexOf(PageOrder, rest) >= 0;
            rest = After(name, "section.");
            if (rest != null) return Array.IndexOf(SectionOrder, rest) >= 0;
            rest = After(name, "setting.");
            if (rest == null || rest.Length < 1 || rest.Length > 64) return false;
            foreach (char c in rest)
                if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_')) return false;
            return true;
        }

        private static string After(string argument, string prefix)
        {
            return argument.StartsWith(prefix, StringComparison.Ordinal) ? argument.Substring(prefix.Length) : null;
        }

        private static bool ParseBounds(string text, out Rectangle bounds)
        {
            bounds = Rectangle.Empty;
            string[] parts = text.Split(',');
            if (parts.Length != 4) return false;
            var numbers = new int[4];
            for (int i = 0; i < parts.Length; i++)
            {
                string part = parts[i];
                int start = part.StartsWith("-", StringComparison.Ordinal) ? 1 : 0;
                if (part.Length <= start || part.Length > 6) return false;
                for (int c = start; c < part.Length; c++)
                    if (part[c] < '0' || part[c] > '9') return false;
                numbers[i] = int.Parse(part, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture);
            }
            if (numbers[0] < -32768 || numbers[0] > 32767 || numbers[1] < -32768 || numbers[1] > 32767) return false;
            if (numbers[2] < 1 || numbers[2] > 32767 || numbers[3] < 1 || numbers[3] > 32767) return false;
            bounds = new Rectangle(numbers[0], numbers[1], numbers[2], numbers[3]);
            return true;
        }

        /// The command line a window that reopens itself starts the new one with: where it is - with the
        /// invisible border around its bounds, `frame` - the Theme preference and the Design stored, the
        /// generation (NextGeneration) and where the keyboard is (`focus`). Only what ParseArguments accepts is
        /// written, so every value reaches the new window as it was meant.
        internal static string ReopenArguments(string page, string section, Rectangle bounds, bool maximized,
                                               string theme, string design, int generation, Padding frame, string focus)
        {
            var arguments = new List<string>();
            if (page != null && Array.IndexOf(PageOrder, page) >= 0) arguments.Add("--page=" + page);
            if (section != null && Array.IndexOf(SectionOrder, section) >= 0) arguments.Add("--section=" + section);
            string text = string.Format(CultureInfo.InvariantCulture, "{0},{1},{2},{3}", bounds.X, bounds.Y, bounds.Width, bounds.Height);
            Rectangle checkedBounds;
            if (ParseBounds(text, out checkedBounds)) arguments.Add("--bounds=" + text);
            if (maximized) arguments.Add("--maximized");
            string inset = string.Format(CultureInfo.InvariantCulture, "{0},{1},{2},{3}", frame.Left, frame.Top, frame.Right, frame.Bottom);
            Padding checkedFrame;
            if (frame != Padding.Empty && ParseFrame(inset, out checkedFrame)) arguments.Add("--frame=" + inset);
            arguments.Add("--theme=" + Theme.Preference(theme));
            arguments.Add("--design=" + Design.Preference(design));
            arguments.Add("--reopened=" + Math.Max(1, Math.Min(9, generation)).ToString(CultureInfo.InvariantCulture));
            if (IsFocusName(focus)) arguments.Add("--focus=" + focus);
            ReopenArgumentsWritten(page, focus, arguments);
            // A window that could not get out of another app's view (v0.6.17): the new one stays where it is too, and
            // knows it - it does not try again in the middle of a reopen.
            if (HostApp.StuckInside != null) arguments.Add(HostApp.Outside);
            return string.Join(" ", arguments.ToArray());
        }

        /// Where a window asked to open at `wanted` goes, on a screen whose working area is `area`. The window
        /// is placed by the frame one sees: `wanted` less `frame`, the resize border Windows keeps invisible
        /// on its left, right and bottom, which may reach past the area as it does around a window snapped to
        /// it. That frame is as large as it was, but no larger than the area and no smaller than `minimum`, the
        /// bounds', allows, and moved only as far as it takes to be wholly on the screen. Pure.
        internal static Rectangle PlaceOnScreen(Rectangle wanted, Rectangle area, Size minimum, Padding frame)
        {
            int width = Math.Min(area.Width, Math.Max(minimum.Width - frame.Horizontal, wanted.Width - frame.Horizontal));
            int height = Math.Min(area.Height, Math.Max(minimum.Height - frame.Vertical, wanted.Height - frame.Vertical));
            int x = Math.Max(area.Left, Math.Min(wanted.X + frame.Left, area.Right - width));
            int y = Math.Max(area.Top, Math.Min(wanted.Y + frame.Top, area.Bottom - height));
            return new Rectangle(x - frame.Left, y - frame.Top, width + frame.Horizontal, height + frame.Vertical);
        }

        /// How far this window's bounds reach past the frame one sees: the resize border Windows 10 and 11 keep
        /// invisible on the left, right and bottom of a window (9 px at 150%, where it was measured), taken from
        /// the frame the desktop draws. Padding.Empty while it cannot be measured: not on screen, maximized or
        /// minimized, or an answer no border could be.
        private Padding InvisibleFrame()
        {
            if (!IsHandleCreated || !Visible || WindowState != FormWindowState.Normal) return Padding.Empty;
            try
            {
                var drawn = new int[4];
                if (DwmGetWindowAttribute(Handle, ExtendedFrameBounds, drawn, 4 * sizeof(int)) != 0) return Padding.Empty;
                Rectangle bounds = Bounds;
                int left = drawn[0] - bounds.Left, top = drawn[1] - bounds.Top;
                int right = bounds.Right - drawn[2], bottom = bounds.Bottom - drawn[3];
                bool border = left >= 0 && top >= 0 && right >= 0 && bottom >= 0 &&
                              left <= MaxFrame && top <= MaxFrame && right <= MaxFrame && bottom <= MaxFrame;
                return border ? new Padding(left, top, right, bottom) : Padding.Empty;
            }
            catch (Exception)
            {
                return Padding.Empty;
            }
        }

        /// Settings read through the bridge: what is stored now, compared with what the window shows.
        private void Observe(Dictionary<string, object> current, bool firstRead)
        {
            Remember(current);
            FollowPanelTheme(current);
            // Words that did not come from a reply - the bridge could not be asked, and the window speaks
            // its English fallback - are no language to reopen from.
            if (openedLanguage == null) openedLanguage = storedLanguage;
            CheckReopen(firstRead);
        }

        /// The panel's own theme, as it is stored now, in the drop-down that shows it. The window is not
        /// drawn in it, so a change made in the panel or by Codex reopens nothing, as a change of language
        /// or Theme does - but left alone the drop-down would go on showing the old choice, and because a
        /// Save leaves out a value still equal to the page's baseline (ChangesJson), the window could not
        /// even write the choice it showed. So the baseline and the drop-down both follow what is stored,
        /// the baseline first, so nothing measuring unsaved edits sees the two disagree. A choice the person
        /// has made here and not saved yet is theirs, and is left where it is.
        private void FollowPanelTheme(Dictionary<string, object> current)
        {
            Control editor;
            string was, stored = Str(current, "panel_theme");
            var combo = stored != null && editors.TryGetValue("panel_theme", out editor) ? editor as ComboBox : null;
            if (combo == null || baseline == null || !baseline.TryGetValue("panel_theme", out was)) return;
            var shown = combo.SelectedItem as Choice;
            if (Json.Escape(shown == null ? null : shown.Value) != was) return;
            for (int i = 0; i < combo.Items.Count; i++)
            {
                var item = combo.Items[i] as Choice;
                if (item == null || item.Value != stored) continue;
                baseline["panel_theme"] = Json.Escape(stored);
                if (combo.SelectedIndex != i) combo.SelectedIndex = i;
                ShowSaveLook();
                return;
            }
        }

        private void Remember(Dictionary<string, object> current)
        {
            storedLanguage = Str(current, "interface_language") ?? "system";
            storedTheme = Theme.Preference(Get(current, "theme"));
            storedDesign = Design.Preference(Get(current, "design"));
        }

        /// Decides, and does, what a change of language, theme or design asks of the window (ReopenDecision).
        private void CheckReopen(bool firstRead)
        {
            if (auditing || reopening || IsDisposed || !settingsRead) return;
            string theme = Theme.Current(storedTheme);
            string design = Design.Drawn(theme, storedDesign);
            int decision = ReopenDecision(openedLanguage, openedTheme, openedDesign, storedLanguage, theme, design,
                                          Dirty(), firstRead, DecidingGeneration());
            // Not again for the language, theme and design a new window was started for and never showed
            // (FinishReopen).
            if (decision != KeepWindow && storedLanguage == declinedLanguage && theme == declinedTheme &&
                design == declinedDesign)
                decision = KeepWindow;
            recheck = false;
            if (decision == AdoptWhatWasRead)
            {
                openedLanguage = storedLanguage;
                openedTheme = theme;
                openedDesign = design;
                decision = KeepWindow;
            }
            ShowReopenNote(decision == ReopenOnceSaved);
            // Unsaved edits are looked at again every second (StartClock), so putting them back reopens it.
            if (decision == ReopenOnceSaved) recheck = true;
            if (decision != ReopenWindow) return;
            // Not while it is minimized, an action is on its way, work outlasting its call is held, or a dialog is
            // open over it: then once that is over.
            if (WindowState == FormWindowState.Minimized || busy > 0 || reopenHolds > 0 || !IsHandleCreated ||
                !IsWindowEnabled(Handle))
            {
                recheck = true;
                return;
            }
            Reopen(firstRead);
        }

        /// The generation CheckReopen decides with (ReopenDecision): this window's, except while it is in English because
        /// its words came late (LateLanguage, TakeLateWords) - late words are no disagreement between two windows, and a
        /// window reopened twice for its theme kept English for good (AdoptWhatWasRead). v0.6.23. It cannot repeat: the
        /// window that reopen starts carries `--late-words` (MarkLateWords), and takes no late words of its own.
        private int DecidingGeneration()
        {
            return openedLanguage == LateLanguage ? 0 : request.Generation;
        }

        /// `arguments` for a reopen, with `--late-words` (ReopenedForLateWords) where this window is in English because its
        /// words came late: the new window reopens for late words no more (OpenRequest.ForLateWords). v0.6.23.
        private string MarkLateWords(string arguments)
        {
            return openedLanguage == LateLanguage ? arguments + " " + ReopenedForLateWords : arguments;
        }

        private void ShowReopenNote(bool show)
        {
            if (reopenNote == null) return;
            SetNote(reopenNote, show ? S("note.reopen_pending",
                "The window will reopen in the new language or theme once you save or discard your changes.") : "");
            reopenNote.Visible = show;
            // The save card as tall as the note needs, and back.
            if (reopenNoteShown == show) return;
            reopenNoteShown = show;
            if (fitFooter != null) fitFooter(this, EventArgs.Empty);
        }

        /// Whether the page holds edits that are not saved: an editor's value that is not what the page
        /// was built with or last saved, or a sign-in switch that is not what Windows has.
        private bool Dirty()
        {
            if (baseline == null) return false;
            foreach (KeyValuePair<string, string> pair in EditorValues())
            {
                string was;
                if (!baseline.TryGetValue(pair.Key, out was) || was != pair.Value) return true;
            }
            var startup = editors.ContainsKey("__startup") ? editors["__startup"] as CheckBox : null;
            return startup != null && startup.Checked != startupBaseline;
        }

        /// v0.6.23 (the final's live acceptance): Save in the accent only while the page holds an unsaved edit (Dirty), and
        /// raised as Close and Restore defaults are otherwise - as the panel's Save is quiet until there is something to
        /// save (panel.js renderFooter). It was the accent whenever it could be pressed: a window opened on Settings showed
        /// it grey while its reads were on their way (SetBusy) and blue a second later with nothing changed, which reads as
        /// "there are changes to save". Told by every editor as its value moves (WatchEdits), by the builds and the saves
        /// that set what an edit is measured from, and by the clock each second.
        private void ShowSaveLook()
        {
            var save = saveButton as SoftButton;
            if (save == null || save.IsDisposed) return;
            // Not while the editors are being built (EditorSteps): what an edit is measured from is set as the build ends.
            bool dirty = editorSteps == null && Dirty();
            if (save.Primary != dirty) save.Primary = dirty;
        }

        // The controls WatchEdits has told to call ShowSaveLook, each once; one leaves as it is disposed.
        private readonly HashSet<Control> watchedEdits = new HashSet<Control>();

        /// Every control under `root` whose value an edit moves - a check box or switch, a drop-down, a number, a text, a
        /// choice of cards - calls ShowSaveLook when it moves (v0.6.23). Each once, however often a build asks.
        private void WatchEdits(Control root)
        {
            foreach (Control control in root.Controls)
            {
                if (!watchedEdits.Contains(control))
                {
                    EventHandler moved = delegate { ShowSaveLook(); };
                    bool watched = true;
                    if (control is CheckBox) ((CheckBox)control).CheckedChanged += moved;
                    else if (control is ComboBox) ((ComboBox)control).SelectedIndexChanged += moved;
                    else if (control is NumericUpDown) ((NumericUpDown)control).ValueChanged += moved;
                    else if (control is TextBoxBase) control.TextChanged += moved;
                    else if (control is ChoiceGroup) ((ChoiceGroup)control).ValueChanged += moved;
                    else watched = false;
                    if (watched)
                    {
                        watchedEdits.Add(control);
                        Control gone = control;
                        control.Disposed += delegate { watchedEdits.Remove(gone); };
                    }
                }
                WatchEdits(control);
            }
        }

        /// Every editor's value as the JSON a Save sends for it.
        private Dictionary<string, string> EditorValues()
        {
            var values = new Dictionary<string, string>();
            foreach (KeyValuePair<string, Control> pair in editors)
            {
                if (pair.Key == "__startup") continue;
                var check = pair.Value as CheckBox;
                var spin = pair.Value as NumericUpDown;
                var combo = pair.Value as ComboBox;
                if (check != null) values[pair.Key] = check.Checked ? "true" : "false";
                else if (spin != null) values[pair.Key] = ((int)spin.Value).ToString(CultureInfo.InvariantCulture);
                else if (combo != null)
                {
                    var chosen = combo.SelectedItem as Choice;
                    // Custom... is no value (SettingsOwn.cs): while its dialog is open the setting is left as it was.
                    if (chosen != null && chosen.Value == OwnItem) continue;
                    values[pair.Key] = Json.Escape(chosen == null ? null : chosen.Value);
                }
            }
            foreach (KeyValuePair<string, Func<string>> pair in jsonValues)
                values[pair.Key] = pair.Value();
            return values;
        }

        /// The changes a Save sends: every value on the page, except the Interface language, the two
        /// themes and the Design while they are still what the page was built with - so saving something
        /// else never puts back a language, theme or design chosen somewhere else meanwhile. The window
        /// reopens in a new language, Theme or Design; the panel's own theme it follows in place
        /// (FollowPanelTheme).
        private string ChangesJson(Dictionary<string, string> values)
        {
            var changes = new StringBuilder("{");
            bool first = true;
            foreach (KeyValuePair<string, string> pair in values)
            {
                string was;
                if ((pair.Key == "interface_language" || pair.Key == "theme" || pair.Key == "panel_theme" ||
                     pair.Key == "design") &&
                    baseline != null &&
                    baseline.TryGetValue(pair.Key, out was) && was == pair.Value) continue;
                if (!first) changes.Append(',');
                first = false;
                changes.Append(Json.Escape(pair.Key)).Append(':').Append(pair.Value);
            }
            return changes.Append('}').ToString();
        }

        /// The settings file's time and size, or 0 when there is none: what WatchSettings compares.
        private long SettingsStamp()
        {
            try
            {
                var file = new FileInfo(Path.Combine(Path.Combine(installRoot ?? "", "config"), "settings.json"));
                return file.Exists ? file.LastWriteTimeUtc.Ticks * 31 + file.Length : 0;
            }
            catch (Exception)
            {
                return 0;
            }
        }

        /// Called every two seconds by the clock: when the settings file moved, the settings are read on a
        /// worker and compared with what the window shows (Observe). Not while this window's own action is
        /// on its way - a Save looks for itself - and one read at a time.
        private void WatchSettings()
        {
            if (auditing || reopening || readingSettings || busy > 0 || !settingsRead) return;
            long stamp = SettingsStamp();
            if (stamp == settingsStamp) return;
            settingsStamp = stamp;
            readingSettings = true;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                Dictionary<string, object> reply = null;
                try { reply = bridge.Call("settings", null); }
                catch (Exception) { reply = null; }
                MethodInvoker apply = delegate
                {
                    readingSettings = false;
                    var current = Ok(reply) ? Map(reply, "settings") : null;
                    if (current != null) Observe(current, false);
                };
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(apply); }
                catch (Exception) { readingSettings = false; }
            });
        }

        /// Windows' app mode or High Contrast changed: the theme the window would draw may have. v0.6.18: or the window
        /// is now on a monitor of another scale (WM_DPICHANGED) - moved there, or the monitor's scaling changed.
        protected override void WndProc(ref Message m)
        {
            if (m.Msg == WM_COPYDATA && TakeOpenRequest(ref m)) return;
            // v0.6.24: then the window's own caption (gui/SoftChrome.cs): its frame, what the pointer is over, its buttons -
            // before anything else the window handles. It answers none of the open request's messages.
            if (chrome != null && chrome.Intercept(ref m, PassOn)) return;
            // v0.6.24 final (L3): the start's marks (ANTIGRAVITY_AR_START_MARKS) - the first message after the window came on.
            if (StartMarks.On && !firstFrameMarked) MarkFirstFrame(m.Msg);
            if (m.Msg == WM_DPICHANGED)
            {
                // Taken here and not handed on: the window opens again at the new scale (CheckScale), and nothing of it
                // is stretched or moved meanwhile - .NET's own handling, where it applies, scales the fonts alone.
                m.Result = IntPtr.Zero;
                if (auditing || !shown) return;
                // The size it had at the scale it is drawn at, when no drag took it there (the monitor's scaling changed,
                // or a key moved it): nothing has resized it yet. A drag took it at its start (WM_ENTERSIZEMOVE).
                if (!scaleMoved && !sizing) drawnSize = SizeAtDrawnScale();
                scaleMoved = true;
                if (!sizing) BeginInvoke(new MethodInvoker(CheckScale));
                return;
            }
            // v0.6.24-beta.3 (M-CORNER re-check 10, item 4): reopening, the window takes no input (EnableWindow), so Windows
            // asks it alone for the pointer over any part of it, as HTERROR - and .NET gives it the arrow. Windows'
            // app-starting cursor instead, after Windows' own handling, so a press on it still sounds as before.
            if (m.Msg == WM_SETCURSOR && reopening)
            {
                base.WndProc(ref m);
                Cursor.Current = Cursors.AppStarting;
                m.Result = (IntPtr)1;
                return;
            }
            if (m.Msg == WM_ENTERSIZEMOVE)
            {
                sizing = true;
                // v0.6.18 B3: the size it has at the scale it is drawn at, before a drag can take it to a monitor of
                // another scale - where Windows resizes a per-monitor window to that monitor's scale itself, in the drag,
                // so the size a reopen reads afterwards has been scaled once already.
                if (!scaleMoved) drawnSize = SizeAtDrawnScale();
            }
            if (m.Msg == WM_EXITSIZEMOVE)
            {
                sizing = false;
                // Dragged to a monitor of another scale: opened again there once it is let go, not under the pointer.
                if (scaleMoved && !auditing) BeginInvoke(new MethodInvoker(CheckScale));
            }
            base.WndProc(ref m);
            if (m.Msg != WM_SETTINGCHANGE || auditing || !IsHandleCreated) return;
            bool colours = m.WParam.ToInt64() == SPI_SETHIGHCONTRAST;
            if (!colours && m.LParam != IntPtr.Zero)
            {
                try { colours = System.Runtime.InteropServices.Marshal.PtrToStringUni(m.LParam) == "ImmersiveColorSet"; }
                catch (Exception) { }
            }
            if (colours) BeginInvoke(new MethodInvoker(delegate { CheckReopen(false); }));
        }

        // ------------------------------------------------------------- asked to come forward (v0.6.20)
        // Issue #55: every open from the notification-area icon, its popup or a notification started one more window
        // beside this one. The watcher now asks first (win/handover.py): a WM_COPYDATA under OpenRequestMark whose bytes
        // are a page of PageOrder in UTF-16, or none - come forward where it is. This window answers OpenRequestTaken,
        // shows that page and comes to the front, and the watcher starts nothing. A window nobody uses refuses (the
        // audit's, one not yet on screen or already gone), and the watcher starts one as it always did; a capture's runs
        // from a scratch build, never the installed program the watcher asks.
        internal const int WM_COPYDATA = 0x004A;
        private const int WM_SETCURSOR = 0x0020;
        internal const long OpenRequestMark = 0x41415250;
        internal const int OpenRequestTaken = 0x4F50454E;
        private const int MessageFilterAllow = 1;

        [StructLayout(LayoutKind.Sequential)]
        private struct CopyData { public IntPtr Data; public int Size; public IntPtr Bytes; }

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool ChangeWindowMessageFilterEx(IntPtr window, int message, int action, IntPtr status);

        /// The page an open request's text asks for: "" to come forward where it is, a page of PageOrder, or null when
        /// it is neither, which this window does not take. Pure, so the rule can be checked without a window. v0.6.23: or
        /// "pending" and, on a second line, a row's dialog RowDialogRequest accepts (OpenRequestRow) - the popup's row menu.
        internal static string OpenRequestPage(string text)
        {
            if (text == null || text.Length == 0) return text;
            if (text.IndexOf('\n') >= 0) return OpenRequestRow(text) != null ? "pending" : null;
            return Array.IndexOf(PageOrder, text) >= 0 ? text : null;
        }

        /// The row's dialog an open request asks for (v0.6.23): its second line, after "pending", when RowDialogRequest
        /// accepts it; null for a request without one, or with anything else.
        internal static string OpenRequestRow(string text)
        {
            if (text == null) return null;
            int line = text.IndexOf('\n');
            if (line < 0 || text.Substring(0, line) != "pending") return null;
            return RowDialogRequest(text.Substring(line + 1));
        }

        /// The longest open request's text, in bytes: a page alone is at most 64, a page and a row's dialog 240.
        private const int OpenRequestBytes = 512;

        private bool TakeOpenRequest(ref Message m)
        {
            if (m.LParam == IntPtr.Zero) return false;
            CopyData copy;
            try { copy = (CopyData)Marshal.PtrToStructure(m.LParam, typeof(CopyData)); }
            catch (Exception) { return false; }
            if (copy.Data.ToInt64() != OpenRequestMark) return false;
            if (auditing || !shown || IsDisposed || Disposing) return false;
            string text = null;
            if (copy.Size == 0) text = "";
            else if (copy.Size > 0 && copy.Size <= OpenRequestBytes && copy.Size % 2 == 0 && copy.Bytes != IntPtr.Zero)
            {
                try { text = Marshal.PtrToStringUni(copy.Bytes, copy.Size / 2); }
                catch (Exception) { text = null; }
            }
            string page = OpenRequestPage(text);
            if (page == null) return false;
            string row = OpenRequestRow(text);
            m.Result = (IntPtr)OpenRequestTaken;
            // Answered first, so the watcher waits on nothing a page takes to show.
            BeginInvoke(new MethodInvoker(delegate { ComeForwardOn(page, row); }));
            return true;
        }

        /// On `page` ("" where it is) and in front. The page is left as it is under a dialog, which comes forward with it.
        /// v0.6.23: with `row`, that row's dialog is asked for once it is read again (AskRowDialog) - never under a dialog.
        private void ComeForwardOn(string page, string row)
        {
            if (IsDisposed) return;
            try { if (page.Length > 0 && page != currentPage && IsWindowEnabled(Handle)) ShowPage(page); }
            catch (Exception) { /* it comes forward on the page it shows */ }
            try { if (row != null && IsWindowEnabled(Handle)) AskRowDialog(row); }
            catch (Exception) { /* it comes forward on Pending */ }
            // Restored if minimized, then activated - which brings it to the front, as the watcher allowed it to.
            try
            {
                if (WindowState == FormWindowState.Minimized) WindowState = FormWindowState.Normal;
                Activate();
            }
            catch (Exception) { /* it is open, wherever Windows put it */ }
        }

        /// Once shown: a window that runs elevated still hears the watcher's request, which a window of a lower integrity
        /// level cannot send it otherwise.
        private void AcceptOpenRequests()
        {
            try { ChangeWindowMessageFilterEx(Handle, WM_COPYDATA, MessageFilterAllow, IntPtr.Zero); }
            catch (Exception) { /* it is asked only from its own level */ }
        }

        // ------------------------------------------------------------- started while one is open (v0.6.20)
        // The v0.6.20 final's live acceptance: the Start menu's shortcut, or the program itself, started a second Dashboard
        // beside the one on screen - #55 had only the watcher's opens ask first. A start by a person now asks the same way
        // (HandOverTo, as win/handover.py does): a window of this very program that is open takes the request - comes
        // forward on the page the command line names, or where it is - and this process ends before it builds anything.
        // Only a start whose command line an open request carries whole asks (HandsOverOnStart): a reopen (--reopened, the
        // old window is still on screen until the new one is), the chat a notice opens (--chat, --capability), a capture
        // (a picture's ready event, which SettingsApp.cs reads) and anything else start as they always did. A window of a
        // scratch build - a capture's, a test's - is another program and is never asked; the audit's window and one not yet
        // shown refuse (TakeOpenRequest). A window the installer opens again after an update is on the command line of a
        // reopen, but the window it replaces is gone, so it asks too (ReopenedAfterUpdate): one a person opened meanwhile takes it.
        private const int OpenRequestWait = 3000;          // the window answers at once and comes forward afterwards
        // What install.ps1 (Open-ClosedDashboard) adds to the reopen a closed window wrote: this start has no old window to
        // wait for, so it hands over to one that is open. One that hangs is not answered for (SmtoAbortIfHung) and the start
        // goes on. Every other parser of the command line ignores it, as an unknown argument always was.
        internal const string ReopenedAfterUpdate = "--after-update";

        // ------------------------------------------------------------- opened again behind the setup's Finish (v0.6.24)
        // The v0.6.24 final's live acceptance (J10): after a Repair the setup opened the Dashboard again (ReopenedAfterUpdate)
        // and it came up over the setup window's Finish page and hid it whole - a person might wait for a window they could
        // not see. Such a window now opens WITHOUT taking the activation (ShowWithoutActivation) and stands directly behind
        // the window in front, the setup's (HostApp.StandBehindFront): as its handle is made, before it is first shown, and
        // once more when it is shown. The Finish page stays in front and keeps the keyboard; when it is closed, Windows hands
        // the activation to the window next in the order, which is this one. An update is the same run (Open-ClosedDashboard)
        // and does the same. Every other start - a person's, the watcher's, a reopen of its own - opens as it always did.
        internal static bool OpensBehind;

        /// Whether a start with `arguments` opens behind the window in front: the installer's reopen after an update or a
        /// Repair (ReopenedAfterUpdate), never a capture's. Pure.
        internal static bool OpensBehindFor(string[] arguments, bool capture)
        {
            return !capture && arguments != null && Array.IndexOf(arguments, ReopenedAfterUpdate) >= 0;
        }

        // Whether the start's marks have the first frame and the first state (StartMarks).
        private bool firstFrameMarked, firstStateMarked;

        /// The first frame, for the start's marks: the first message the window handles itself once it is shown and its own
        /// corner's cloak has let go of it (WindowCorner.Painted), or its first WM_PAINT where it has no corner of its own.
        private void MarkFirstFrame(int message)
        {
            if (firstFrameMarked || !IsHandleCreated || !Visible) return;
            WindowCorner corner = WindowCorner.Of(this);
            if (corner != null ? corner.Cloaked : message != WmPaint) return;
            firstFrameMarked = true;
            StartMarks.Mark("first frame");
            StartMarks.Write();
        }

        private const int WmPaint = 0x000F;

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            if (OpensBehind) HostApp.StandBehindFront(Handle);
        }

        protected override void OnShown(EventArgs e)
        {
            if (OpensBehind) HostApp.StandBehindFront(Handle);
            base.OnShown(e);
        }

        private const int SmtoAbortIfHung = 0x0002;
        private const int GwOwner = 4;
        private const int QueryLimitedInformation = 0x1000;
        private const string FormsClass = "WindowsForms10.";

        private delegate bool EachWindow(IntPtr window, IntPtr data);

        [DllImport("user32.dll")]
        private static extern bool EnumWindows(EachWindow each, IntPtr data);

        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);

        [DllImport("user32.dll")]
        private static extern IntPtr GetWindow(IntPtr window, int command);

        [DllImport("user32.dll")]
        private static extern int GetWindowThreadProcessId(IntPtr window, out int process);

        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetClassName(IntPtr window, StringBuilder name, int size);

        [DllImport("user32.dll", EntryPoint = "SendMessageTimeoutW")]
        private static extern IntPtr SendOpenRequest(IntPtr window, int message, IntPtr wParam, ref CopyData data, int flags,
                                                     int milliseconds, out IntPtr answer);

        [DllImport("user32.dll", EntryPoint = "AllowSetForegroundWindow")]
        private static extern bool LetComeForward(int process);

        [DllImport("kernel32.dll", EntryPoint = "OpenProcess")]
        private static extern IntPtr OpenProcessToRead(int access, bool inherit, int process);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        private static extern bool QueryFullProcessImageName(IntPtr process, int flags, StringBuilder name, ref int size);

        [DllImport("kernel32.dll", EntryPoint = "CloseHandle")]
        private static extern bool CloseProcess(IntPtr process);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetLongPathName(string path, StringBuilder longer, int size);

        /// Whether a start with `arguments` asks a window that is open to take it: one a person made - the Start menu's
        /// shortcut, the program itself, the setup's Finish - whose command line names at most a page (`--page=`, the older
        /// `--settings`), opened again outside another app's view (HostApp.Outside) or not, and not a capture's. Pure.
        /// v0.6.23: and a row's dialog (`--dialog=`, RowDialogRequest), which the request carries on its second line.
        internal static bool HandsOverOnStart(string[] arguments, bool capture)
        {
            if (capture) return false;
            if (arguments == null || Array.IndexOf(arguments, ReopenedAfterUpdate) >= 0) return true;
            foreach (string argument in arguments)
            {
                if (string.IsNullOrEmpty(argument) || argument == HostApp.Outside || argument == "--settings") continue;
                if (argument.StartsWith("--page=", StringComparison.Ordinal) &&
                    Array.IndexOf(PageOrder, argument.Substring("--page=".Length)) >= 0) continue;
                if (argument.StartsWith("--dialog=", StringComparison.Ordinal) &&
                    RowDialogRequest(argument.Substring("--dialog=".Length)) != null) continue;
                return false;
            }
            return true;
        }

        /// The page a start that hands over asks for: the one its command line names, or "" - come forward where it is.
        /// v0.6.23: with a row's dialog, "pending" and that on a second line, as win/handover.py request_text writes it.
        internal static string HandOverPage(string[] arguments)
        {
            OpenRequest request = ParseArguments(HostApp.Without(arguments));
            if (request.RowDialog != null) return "pending\n" + request.RowDialog;
            string page = request.Page;
            return page != null && Array.IndexOf(PageOrder, page) >= 0 ? page : "";
        }

        /// True when a window of the program `exe` that is already open - in another process - took the request to come
        /// forward on `page` ("" where it is). Only top-level, visible, unowned Windows Forms windows of processes whose
        /// program is that very file are asked, as win/handover.py asks them. Nothing here throws: a question Windows
        /// cannot answer is a window not found, and the start goes on as it always did.
        internal static bool HandOverTo(string exe, string page)
        {
            try
            {
                string target = SameFile(exe);
                if (target == null) return false;
                int own = OwnProcess.Id;
                var asked = new List<KeyValuePair<IntPtr, int>>();
                var programs = new Dictionary<int, bool>();
                EachWindow each = delegate(IntPtr window, IntPtr data)
                {
                    try
                    {
                        if (!IsWindowVisible(window) || GetWindow(window, GwOwner) != IntPtr.Zero) return true;
                        int process;
                        GetWindowThreadProcessId(window, out process);
                        if (process == 0 || process == own) return true;
                        var kind = new StringBuilder(256);
                        if (GetClassName(window, kind, kind.Capacity) == 0 ||
                            !kind.ToString().StartsWith(FormsClass, StringComparison.Ordinal)) return true;
                        bool ours;
                        if (!programs.TryGetValue(process, out ours))
                        {
                            ours = string.Equals(SameFile(ProgramOf(process)), target, StringComparison.OrdinalIgnoreCase);
                            programs[process] = ours;
                        }
                        if (ours) asked.Add(new KeyValuePair<IntPtr, int>(window, process));
                    }
                    catch (Exception) { /* a window Windows cannot tell about is not ours */ }
                    return true;
                };
                EnumWindows(each, IntPtr.Zero);
                GC.KeepAlive(each);
                foreach (var pair in asked)
                    if (AskToComeForward(pair.Key, pair.Value, page ?? "")) return true;
            }
            catch (Exception) { /* none found: the start goes on */ }
            return false;
        }

        /// Whether a process other than this one runs the program `exe` - that very file, by its full path, as HandOverTo
        /// tells windows of it - whether or not it has a window on screen yet, and whatever version it is: the one question
        /// a Dashboard from before v0.6.20, which answers no open request, can still be asked (taken from Codex Auto
        /// Resume's v0.6.27 line). Nothing here throws: a process Windows cannot tell about is not that program.
        internal static bool RunsAlready(string exe)
        {
            try
            {
                string target = SameFile(exe);
                if (target == null) return false;
                int own = OwnProcess.Id;
                foreach (Process process in Process.GetProcessesByName(Path.GetFileNameWithoutExtension(target)))
                {
                    using (process)
                    {
                        try
                        {
                            if (process.Id != own &&
                                string.Equals(SameFile(ProgramOf(process.Id)), target, StringComparison.OrdinalIgnoreCase))
                                return true;
                        }
                        catch (Exception) { /* gone, or not to be read: not that program */ }
                    }
                }
            }
            catch (Exception) { /* none found */ }
            return false;
        }

        /// The program process `process` runs, by its full path, or null.
        private static string ProgramOf(int process)
        {
            IntPtr handle = OpenProcessToRead(QueryLimitedInformation, false, process);
            if (handle == IntPtr.Zero) return null;
            try
            {
                var name = new StringBuilder(32768);
                int size = name.Capacity;
                return QueryFullProcessImageName(handle, 0, name, ref size) ? name.ToString(0, size) : null;
            }
            finally { CloseProcess(handle); }
        }

        /// One spelling of a file's path whatever it was written as - long names, a full path - compared without case.
        private static string SameFile(string path)
        {
            if (string.IsNullOrEmpty(path)) return null;
            string full = Path.GetFullPath(path);
            var longer = new StringBuilder(32768);
            int length = GetLongPathName(full, longer, longer.Capacity);
            return length > 0 && length < longer.Capacity ? longer.ToString() : full;
        }

        /// Asks one window to come forward on `page`; true when it answered OpenRequestTaken.
        private static bool AskToComeForward(IntPtr window, int process, string page)
        {
            byte[] bytes = Encoding.Unicode.GetBytes(page);
            IntPtr buffer = Marshal.AllocHGlobal(Math.Max(1, bytes.Length));
            try
            {
                Marshal.Copy(bytes, 0, buffer, bytes.Length);
                var copy = new CopyData();
                copy.Data = new IntPtr(OpenRequestMark);
                copy.Size = bytes.Length;
                copy.Bytes = bytes.Length > 0 ? buffer : IntPtr.Zero;
                // A person just started it: this process may bring a window forward, and lets the window do it itself.
                try { LetComeForward(process); }
                catch (Exception) { /* the window still takes it, behind whatever is in front */ }
                IntPtr answer;
                IntPtr sent = SendOpenRequest(window, WM_COPYDATA, IntPtr.Zero, ref copy, SmtoAbortIfHung, OpenRequestWait,
                                              out answer);
                return sent != IntPtr.Zero && answer.ToInt64() == OpenRequestTaken;
            }
            finally { Marshal.FreeHGlobal(buffer); }
        }

        /// What a window drawn at `drawn` does once it is on a monitor whose scale is `now` (v0.6.18): KeepWindow at the
        /// same scale, or where the new one cannot be told (0); with unsaved edits, ReopenOnceSaved - it opens again at
        /// the new scale once they are saved or put back; otherwise ReopenWindow. Pure, so the rule can be checked
        /// without a second monitor.
        internal static int ScaleDecision(double drawn, double now, bool dirty)
        {
            if (now <= 0 || drawn <= 0 || Math.Abs(now - drawn) < 0.005) return KeepWindow;
            return dirty ? ReopenOnceSaved : ReopenWindow;
        }

        /// `bounds` of a window drawn at `drawn`, for one drawn at `now`: as wide and tall at the new scale as it was at
        /// the old, from the same top left corner. PlaceOnScreen then keeps it on the screen.
        internal static Rectangle ScaledBounds(Rectangle bounds, double drawn, double now)
        {
            if (drawn <= 0 || now <= 0) return bounds;
            double factor = now / drawn;
            return new Rectangle(bounds.X, bounds.Y, Math.Max(1, (int)Math.Round(bounds.Width * factor)),
                                 Math.Max(1, (int)Math.Round(bounds.Height * factor)));
        }

        /// The window's size as it is drawn - its restored size while maximized - for a reopen at another scale.
        private Size SizeAtDrawnScale()
        {
            return WindowState == FormWindowState.Normal ? Size : RestoreBounds.Size;
        }

        /// The bounds a window that stands at `at` opens again in at scale `now`, from the size it had while it was drawn
        /// at `drawn` (`drawnSize`, taken before anything resized it): that size at the new scale, ScaledBounds' rule, from
        /// where it stands now. Never from its size after the move: Windows has already scaled that once, in the drag,
        /// and scaling it again made 1522x1052 at 144 DPI 676x467 at 96 (v0.6.18 B3). Empty `drawnSize`: `current`'s.
        internal static Rectangle ReopenBounds(Rectangle current, Size drawnSize, double drawn, double now)
        {
            Size size = drawnSize.IsEmpty ? current.Size : drawnSize;
            Rectangle scaled = ScaledBounds(new Rectangle(current.Location, size), drawn, now);
            return scaled;
        }

        /// After WM_DPICHANGED (v0.6.18): the window opens again at the scale of the monitor it is on now (ScaleDecision),
        /// where it is and as large as it was there - never under unsaved edits, while minimized, an action is on its
        /// way or a dialog is open over it: the clock looks again once that is over (TickReopen). The new window reads
        /// its monitor's scale as it opens (Program.Main), so a window at the scale of its monitor stays.
        private void CheckScale()
        {
            if (!scaleMoved || sizing || auditing || reopening || IsDisposed || !IsHandleCreated) return;
            double now = WindowScale();
            int decision = ScaleDecision(DisplayScale, now, Dirty());
            recheckScale = false;
            if (decision == KeepWindow)
            {
                scaleMoved = false;
                return;
            }
            if (decision == ReopenOnceSaved || WindowState == FormWindowState.Minimized || busy > 0 || reopenHolds > 0 ||
                !IsWindowEnabled(Handle))
            {
                recheckScale = true;
                return;
            }
            scaleMoved = false;
            reopenScale = now;
            Reopen(false);
            // Not started: it stays as it is, and is not tried again until it moves again.
            if (!reopening) reopenScale = 0;
        }

        /// Starts this window again in what is stored, where it is, and closes this one once the new one
        /// is on screen - or after ten seconds, whatever it is doing. If the new one cannot be started,
        /// this one stays as it is: the old words and colours are better than no window.
        private void Reopen(bool firstRead)
        {
            if (reopening || auditing || rendering) return;
            bool normal = WindowState == FormWindowState.Normal;
            Rectangle bounds = normal ? Bounds : RestoreBounds;
            // v0.6.18: on a monitor of another scale (CheckScale), as large at that scale as it is at this one.
            if (reopenScale > 0) bounds = ReopenBounds(bounds, drawnSize, DisplayScale, reopenScale);
            // The invisible border as it is now; maximized, as it was last measured on screen, or as the window this
            // one replaced measured it.
            Padding measured = normal ? InvisibleFrame() : Padding.Empty;
            if (measured != Padding.Empty) invisibleFrame = measured;
            string arguments = ReopenArguments(currentPage ?? firstPage, currentSection, bounds,
                                               WindowState == FormWindowState.Maximized, storedTheme, storedDesign,
                                               NextGeneration(firstRead, request.Generation), invisibleFrame,
                                               reopenFocus ?? FocusName());
            arguments = MarkLateWords(arguments);
            Process started;
            try
            {
                var info = new ProcessStartInfo(typeof(SettingsForm).Assembly.Location, arguments);
                info.UseShellExecute = false;
                info.WorkingDirectory = installRoot;
                started = Process.Start(info);
            }
            catch (Exception)
            {
                return;
            }
            if (started == null) return;
            reopening = true;
            reopenLanguage = storedLanguage;
            reopenTheme = Theme.Current(storedTheme);
            reopenDesign = Design.Drawn(reopenTheme, storedDesign);
            recheck = false;
            ShowReopenNote(false);
            StopClock();
            // No more input here: anything typed now would be lost with this window.
            try { EnableWindow(Handle, false); }
            catch (Exception) { }
            // v0.6.24-beta.3 (M-CORNER re-check 10, item 4): and it says it is at work. The new window comes 1.2-2.6 s later,
            // and this one, taking no input, showed nothing meanwhile: now its light turns to the working light, as for an
            // action (Hero, BusyLight - the clock that writes it is stopped, so it is written now), and the pointer over it
            // is Windows' app-starting cursor (WndProc, WM_SETCURSOR).
            UpdateCountdowns();
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                bool shown = true;
                try
                {
                    // v0.6.24-beta.2 (M-CORNER re-check 8, item 5c): the new window on the screen, not only shown - a window
                    // with its own corner is shown cloaked and comes on once it has painted (WindowCorner.Cloak, Painted).
                    // Closed as soon as that one was shown, this one left no Dashboard on the screen for 0.6-1.0 s; now it
                    // stays, taking no input (EnableWindow above), until the new one is there in its place.
                    shown = AwaitWindow(delegate { started.Refresh(); return OnScreen(started.MainWindowHandle); },
                                        delegate { return started.HasExited; }, 10000, 50);
                }
                catch (Exception) { }
                finally { started.Dispose(); }
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(new MethodInvoker(delegate { FinishReopen(shown); })); }
                catch (Exception) { }
            });
        }

        /// Whether `window`, the main window of the process a reopen started, is on the screen: shown, and not held off it
        /// by its own cloak until its first paint (WindowCorner.HeldOff). The shell's cloak - another virtual desktop - is
        /// not waited for.
        internal static bool OnScreen(IntPtr window)
        {
            return window != IntPtr.Zero && !WindowCorner.HeldOff(window);
        }

        /// Waits for the window a reopen started: true once `hasWindow` says there is one, or once `milliseconds`
        /// have passed, whatever it is doing; false when `hasExited` says the process ended first. A window is
        /// looked for before an ending. Pure but for the wait, so both endings are checked without a process.
        internal static bool AwaitWindow(Func<bool> hasWindow, Func<bool> hasExited, int milliseconds, int step)
        {
            var waited = Stopwatch.StartNew();
            while (true)
            {
                if (hasWindow()) return true;
                if (hasExited()) return false;
                if (waited.ElapsedMilliseconds >= milliseconds) return true;
                System.Threading.Thread.Sleep(Math.Max(1, step));
            }
        }

        /// The end of a reopen. The new window came up (`shown`): this one closes. The new process ended before
        /// it showed anything: this one stays as it was - taking input again, its clock running - and does what
        /// a read or a save held back for the reopen (HoldForReopen), so the page follows the settings and a save
        /// still says it saved. It does not try again for the language and theme it could not reopen in, or a
        /// window that cannot start would be started over and over; a different change reopens it as ever.
        private void FinishReopen(bool shown)
        {
            if (shown)
            {
                Close();
                return;
            }
            reopening = false;
            reopenScale = 0;
            declinedLanguage = reopenLanguage;
            declinedTheme = reopenTheme;
            declinedDesign = reopenDesign;
            try { if (IsHandleCreated) EnableWindow(Handle, true); }
            catch (Exception) { }
            StartClock();
            // The light the watcher's state gives, back at once (v0.6.24-beta.3).
            UpdateCountdowns();
            MethodInvoker held = heldForReopen;
            heldForReopen = null;
            if (held != null) held();
        }

        /// Does `work` now or, while the window is reopening, once it is known to stay (FinishReopen): a window
        /// about to close has no page to fill and no save to confirm.
        private void HoldForReopen(MethodInvoker work)
        {
            if (reopening) heldForReopen += work;
            else work();
        }

        /// The control the keyboard is on, inside whichever containers hold it - a number field's own edit.
        private Control FocusedControl()
        {
            Control active = ActiveControl;
            for (var container = active as ContainerControl; container != null && container.ActiveControl != null;
                 container = container.ActiveControl as ContainerControl)
                active = container.ActiveControl;
            return active;
        }

        /// Where the keyboard is in this window, as a name a reopen passes on (`--focus=`, IsFocusName): a button of
        /// the save card, the header's Start button, a page's or a Settings section's tab, or a setting's editor.
        /// Anywhere else, the tab of the Settings section or page on screen, so a screen reader starts again at
        /// the page the person is on rather than at the first button of the window.
        internal string FocusName()
        {
            for (Control control = FocusedControl(); control != null && control != this; control = control.Parent)
            {
                if (control == saveButton) return "save";
                if (control == restoreButton) return "restore";
                if (control == startButton) return "start";
                foreach (KeyValuePair<string, NavButton> pair in navButtons)
                    if (pair.Value == control) return "page." + pair.Key;
                foreach (KeyValuePair<string, NavButton> pair in sectionButtons)
                    if (pair.Value == control) return "section." + pair.Key;
                foreach (KeyValuePair<string, Control> pair in editors)
                    if (pair.Value == control && IsFocusName("setting." + pair.Key)) return "setting." + pair.Key;
            }
            string page = currentPage ?? firstPage;
            return page == "settings" ? "section." + currentSection : "page." + page;
        }

        /// The control a FocusName names in this window, or null when there is none.
        internal Control FocusTarget(string name)
        {
            if (!IsFocusName(name)) return null;
            if (name == "save") return saveButton;
            if (name == "restore") return restoreButton;
            // v0.6.24-beta.2: the save card's Close is gone (the header's X closes the window); a reopen from a window before
            // it that had the keyboard there starts at the page's tab.
            if (name == "close") return null;
            if (name == "start") return startButton;
            NavButton tab;
            Control editor;
            string rest = After(name, "page.");
            if (rest != null) return navButtons.TryGetValue(rest, out tab) ? tab : null;
            rest = After(name, "section.");
            if (rest != null) return sectionButtons.TryGetValue(rest, out tab) ? tab : null;
            rest = After(name, "setting.");
            return editors.TryGetValue(rest, out editor) ? editor : null;
        }

        /// As a window that replaces another opens: the keyboard on the tab of the page it opens on, which is
        /// there already, until the control the old window had it on is built (FocusPending). A window a person
        /// opened keeps Windows' first control, as it always did.
        private void FocusInterim()
        {
            pendingFocus = request.Focus;
            NavButton tab;
            if (pendingFocus != null && navButtons.TryGetValue(currentPage ?? firstPage, out tab)) ActiveControl = tab;
        }

        /// Once the settings are read and the page built: the keyboard where the window this one replaces had it -
        /// unless the person has moved it since, or that control cannot take it, out of sight or unable to act.
        private void FocusPending()
        {
            string name = pendingFocus;
            pendingFocus = null;
            NavButton tab;
            if (name == null || !navButtons.TryGetValue(currentPage ?? firstPage, out tab) || FocusedControl() != tab) return;
            Control target = FocusTarget(name);
            if (target == null || target == tab) return;
            Control control = target;
            for (; control != null && control != this; control = control.Parent)
                if (!OwnVisible(control) || !control.Enabled) return;
            if (control == this) ActiveControl = target;
        }

        /// Work that outlasts the call that started it held, or let go: while any is held a reopen waits, as it waits
        /// for an action (CheckReopen), and the clock looks again once the last is let go (TickReopen). Never below none.
        private void HoldReopen(bool on)
        {
            reopenHolds = Math.Max(0, reopenHolds + (on ? 1 : -1));
        }

        /// Called every second by the clock.
        private void TickReopen()
        {
            if (ticks % 2 == 0) WatchSettings();
            if (recheck) CheckReopen(false);
            if (recheckScale) CheckScale();
            if (updateRearm) ListenForUpdateAgain();
        }

        // ------------------------------------------------------------------ an update from elsewhere (v0.6.16)
        // A setup program, or an update with -Silent, that replaces this installation asks its open windows to close
        // (install.ps1, Get-UpdateEventName): through the window's own close, as a person closes it. The window writes
        // where it is - its own reopen's arguments - for the installer to open the new version with, once it has run.
        // With unsaved Settings changes it keeps them and stays open, and says so (UpdateUnsavedFile): the installer
        // goes on, says that a window with unsaved changes stayed open - only then - and this window runs the previous
        // version until it is opened again; an uninstall stops before it removes anything. A window that answers
        // nothing - one of an earlier version, which does not listen - is closed by the installer as a person closes
        // it (install.ps1, Close-OwnedDashboard). The update this window started itself (InstallUpdate, InstallPick:
        // updatingHere) is never one it closes for: it opens the new version itself.

        /// What an update writes beside the settings, read by the installer once (install.ps1, Open-ClosedDashboard):
        /// one record for each window, named by its process, so two windows open again as two and neither's place is
        /// written over by the other's.
        internal static string UpdateReopenFile(int process)
        {
            return "reopen-after-update-" + process.ToString(CultureInfo.InvariantCulture) + ".txt";
        }

        /// The answer of a window that keeps unsaved Settings changes and stays open (install.ps1,
        /// Test-DashboardUnsaved), named by its process as its reopen record is.
        internal static string UpdateUnsavedFile(int process)
        {
            return "update-unsaved-" + process.ToString(CultureInfo.InvariantCulture) + ".txt";
        }

        /// Says, for the installer, that this window stays open for its unsaved changes: the one answer the installer
        /// reads as unsaved changes, so it never says so of a window that did not.
        private void AnswerUnsaved()
        {
            try
            {
                string config = Path.Combine(installRoot, "config");
                if (Directory.Exists(config))
                    File.WriteAllText(Path.Combine(config, UpdateUnsavedFile(OwnProcess.Id)), "unsaved",
                                      new UTF8Encoding(false));
            }
            catch (Exception) { /* unanswered: the installer treats it as a window that cannot be asked */ }
        }

        private System.Threading.EventWaitHandle updateClose;
        private System.Threading.RegisteredWaitHandle updateWait;
        /// While this window's own update runs: the close an installer asks for is not this window's to answer.
        private bool updatingHere;
        /// A request this window did not answer (CloseForUpdate returned early): it listens again once the installer has
        /// let the event go, so the next update finds it listening (ListenForUpdateAgain).
        private bool updateRearm;

        /// The event an update sets for the installation at `root`: the first sixteen hex digits of the SHA-256 of its
        /// full path in lower case, as UTF-8 - install.ps1's Get-UpdateEventName, the same. Pure.
        internal static string UpdateEventName(string root)
        {
            string full = Path.GetFullPath(root).TrimEnd('\\').ToLowerInvariant();
            using (var sha = System.Security.Cryptography.SHA256.Create())
            {
                byte[] hash = sha.ComputeHash(new UTF8Encoding(false).GetBytes(full));
                var hex = new StringBuilder("Local\\AntigravityAutoResume.CloseForUpdate.");
                for (int i = 0; i < 8; i++) hex.Append(hash[i].ToString("x2", CultureInfo.InvariantCulture));
                return hex.ToString();
            }
        }

        /// Listens for an update's request, once the window is on screen.
        private void WatchForUpdate()
        {
            if (auditing || installRoot == null) return;
            try
            {
                bool created;
                updateClose = new System.Threading.EventWaitHandle(false, System.Threading.EventResetMode.ManualReset,
                                                                    UpdateEventName(installRoot), out created);
                if (!created && SquattedEvent(updateClose))
                {
                    // Made first by someone this window takes no orders from: not listened to, as if it were not there.
                    updateClose.Dispose();
                    updateClose = null;
                    return;
                }
                updateWait = System.Threading.ThreadPool.RegisterWaitForSingleObject(updateClose, UpdateHeard, null, -1, true);
                FormClosed += delegate
                {
                    try { updateWait.Unregister(null); updateClose.Dispose(); }
                    catch (Exception) { }
                };
            }
            catch (Exception) { /* no event to listen on: an update leaves this window as it always did */ }
        }

        /// Whether an update event that existed before this window opened it was made by someone the window takes no
        /// orders from (v0.6.18, security M6) - the rule the watcher's own named objects follow (win/kernel.py): a label
        /// below Medium integrity, or an owner that is neither this account nor one only more rights can set (the
        /// administrators, Windows itself). A Low process - a browser's sandbox, say - or another account that made it
        /// first and set it would close every Dashboard as it opened. What cannot be read is not trusted.
        internal static bool SquattedEvent(System.Threading.WaitHandle handle)
        {
            IntPtr owner, group, dacl, sacl, descriptor;
            // SE_KERNEL_OBJECT; OWNER_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION
            if (GetSecurityInfo(handle.SafeWaitHandle, 6, 0x1 | 0x10, out owner, out group, out dacl, out sacl,
                                out descriptor) != 0)
                return true;
            try
            {
                string made = owner == IntPtr.Zero ? null
                    : new System.Security.Principal.SecurityIdentifier(owner).Value;
                using (var identity = System.Security.Principal.WindowsIdentity.GetCurrent())
                {
                    string me = identity.User == null ? null : identity.User.Value;
                    return !TrustedOwner(made, me) || IntegrityRid(sacl) < MediumIntegrity;
                }
            }
            catch (Exception) { return true; }
            finally { if (descriptor != IntPtr.Zero) LocalFree(descriptor); }
        }

        private const int MediumIntegrity = 0x2000;

        /// Whether an object owned by `owner` is this account's `user` own, or made by someone with more rights: the
        /// computer's administrators (an elevated process of this account) or Windows itself. Pure.
        internal static bool TrustedOwner(string owner, string user)
        {
            if (string.IsNullOrEmpty(owner) || string.IsNullOrEmpty(user)) return false;
            return owner == user || owner == "S-1-5-32-544" || owner == "S-1-5-18";
        }

        /// The mandatory label's level in a SACL as its last RID; none is Medium, as Windows treats it.
        private static int IntegrityRid(IntPtr sacl)
        {
            if (sacl == IntPtr.Zero) return MediumIntegrity;
            int count = Marshal.ReadInt16(sacl, 4) & 0xFFFF;               // ACL.AceCount
            IntPtr ace = sacl + 8;                                          // after the ACL header
            for (int i = 0; i < count; i++)
            {
                int size = Marshal.ReadInt16(ace, 2) & 0xFFFF;             // ACE_HEADER.AceSize
                if (Marshal.ReadByte(ace) == 0x11)                          // SYSTEM_MANDATORY_LABEL_ACE_TYPE
                {
                    string label = new System.Security.Principal.SecurityIdentifier(ace + 8).Value;
                    return int.Parse(label.Substring(label.LastIndexOf('-') + 1), CultureInfo.InvariantCulture);
                }
                if (size <= 0) break;
                ace += size;
            }
            return MediumIntegrity;
        }

        [DllImport("advapi32.dll", ExactSpelling = true)]
        private static extern uint GetSecurityInfo(Microsoft.Win32.SafeHandles.SafeWaitHandle handle, int objectType,
                                                   uint securityInfo, out IntPtr owner, out IntPtr group,
                                                   out IntPtr dacl, out IntPtr sacl, out IntPtr descriptor);

        [DllImport("kernel32.dll", ExactSpelling = true)]
        private static extern IntPtr LocalFree(IntPtr memory);

        /// The event was set: heard once (the wait is registered to run once), and answered on the window's own thread.
        private void UpdateHeard(object state, bool timedOut)
        {
            try { if (IsHandleCreated && !IsDisposed) BeginInvoke(new MethodInvoker(CloseForUpdate)); }
            catch (Exception) { }
        }

        /// Listens for the next update's request once this one's is over: the installer resets the event when it stops
        /// waiting (install.ps1), and a wait registered again while it is still set would hear the same request again
        /// at once. Looked at by the clock (TickReopen) while a request went unanswered.
        private void ListenForUpdateAgain()
        {
            try
            {
                if (updateClose == null || IsDisposed || updateClose.WaitOne(0)) return;
                updateRearm = false;
                if (updateWait != null) updateWait.Unregister(null);
                updateWait = System.Threading.ThreadPool.RegisterWaitForSingleObject(updateClose, UpdateHeard, null, -1, true);
            }
            catch (Exception) { /* not listening: an update leaves this window as it always did */ }
        }

        /// The update's request: where this window is, written for the installer, and the window's own close - unless
        /// it is this window's own update, or there are unsaved edits, which are never thrown away for an update. A
        /// request it does not answer leaves it listening for the next one (updateRearm).
        private void CloseForUpdate()
        {
            if (updatingHere || reopening || auditing || Dirty())
            {
                // Unsaved changes are the one reason it says: the others are moments, not answers.
                if (!updatingHere && !reopening && !auditing) AnswerUnsaved();
                updateRearm = true;
                return;
            }
            bool normal = WindowState == FormWindowState.Normal;
            string arguments = ReopenArguments(currentPage ?? firstPage, currentSection, normal ? Bounds : RestoreBounds,
                                               WindowState == FormWindowState.Maximized, storedTheme, storedDesign,
                                               NextGeneration(false, request.Generation), invisibleFrame, FocusName());
            try
            {
                string config = Path.Combine(installRoot, "config");
                if (Directory.Exists(config))
                    File.WriteAllText(Path.Combine(config, UpdateReopenFile(OwnProcess.Id)), arguments,
                                      new UTF8Encoding(false));
            }
            catch (Exception) { /* it closes all the same; the installer opens nothing it was not told of */ }
            Close();
        }
    }
}
