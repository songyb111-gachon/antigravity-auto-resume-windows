// Antigravity Auto Resume - the installer window: a setup program's wizard, the Dashboard's update and the uninstall
// Add or remove programs runs, in the product's own material.
//
// One window, in the Dashboard's design - its cards on its ground, its buttons, switches and boxes, its light,
// its colours, type, corners and depth (Palette, Soft, the [controls]) - and none of its own. What it asks and
// what each answer becomes are InstallerFlow's; it only shows them and runs the installer the way it is given
// (Runner), on a worker, reading each line the installer prints for the bar, the step and the log.
//
// The layout is worked out here, not by a table: every page is a column of rows, each as tall as its words need
// at the card's width (Arrange), and the window as tall as its tallest page needs, so no page scrolls or cuts
// anything off in any language at any text size (build/setup/SetupWindow.cs audits it; tests/test_installer_window.py
// runs that audit in every language at every scaling and text size).

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Text;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed class InstallerWindow : Form
    {
        /// Runs the installer: on a worker thread, telling `line` each line it prints and `unpacked` how far a setup
        /// program's own unpacking is (0 to 1); returns its exit code, or InstallerFlow.StillRunning or NotStarted.
        internal delegate int Runner(InstallerFlow flow, Action<string> line, Action<double> unpacked);

        /// The words in another language, for the language picker; null where the window speaks one language only.
        internal delegate InstallerWords Speaker(string language);

        internal const int OpeningWidth = 600;
        /// v0.6.24: the window's opening height at text size 1; Fit keeps what the pages need where that is more.
        internal const int OpeningHeight = 600;
        /// The work area's height the window is held to, for the layout audit and its tests; 0 where the primary screen's is read.
        internal static int WorkHeightStandIn;

        private static int WorkHeight()
        {
            return WorkHeightStandIn > 0 ? WorkHeightStandIn : Screen.PrimaryScreen.WorkingArea.Height;
        }

        private readonly InstallerFlow flow;
        private readonly Runner runner;
        private readonly Speaker speaker;
        private readonly IEnumerable<string> given;
        private readonly Font baseFont;
        private InstallerWords words;

        private readonly Panel ground = new InstallerSheet(false);
        private readonly SoftCard header = new SoftCard();
        private readonly SoftCard body = new SoftCard();
        private readonly InstallerSheet sheet = new InstallerSheet(true);
        private readonly HaloDot light = new HaloDot();
        private readonly Label title = new Label();
        private readonly VersionLabel version = new VersionLabel();
        private readonly SoftButton forward = new SoftButton(true);
        private readonly SoftButton back = new SoftButton(false);
        private readonly SoftButton cancel = new SoftButton(false);
        private readonly InstallerBar bar = new InstallerBar();
        private readonly SoftTextArea logArea = new SoftTextArea();
        // What is new in the version an update goes to (v0.6.16): the Notes page, and an update's Options page.
        private readonly SoftTextArea notesArea = new SoftTextArea();
        // The Notes page's answer, which the run waits for on its worker (Ask).
        private readonly System.Threading.ManualResetEvent answered = new System.Threading.ManualResetEvent(false);
        private bool go;
        private readonly StringBuilder log = new StringBuilder();
        private readonly List<KeyValuePair<Control, int>> rows = new List<KeyValuePair<Control, int>>();

        private string page;
        private bool running, unconfirmed, previousRunning, closingAsked;
        // Closed, not only hidden (Shut).
        private bool shut;
        // v0.6.24 final (the owner, 2026-11-19): the log is shown from the start, under the Progress page's steps, and the
        // toggle hides it. A person's choice is the run's own - a window is made again for the next run - and lives only here.
        private bool logShown = true;
        // The fewest lines the Progress page's log shows: the window grows (Fit) rather than leave it less.
        private const int LogLeastLines = 4;
        // Option B (the owner's second choice, 2026-11-19): the window stays 600 high for every run, and the page makes the room
        // for the log's lines inside itself, evenly, as little as it needs (Arrange): each step's row, one line, is never
        // less than StepRowFloor px (at 96 dpi) high - 17 with the 2 px between rows is a pitch of 19 where it was 23, the
        // ring at its side being 18 - and the gaps above and below the list never less than StepGapFloor. Only what still does
        // not fit after that makes the window taller (Fit).
        private const int StepRowFloor = 17;
        private const int StepGapFloor = 6;
        // The watcher was not running before this update or repair and was left stopped (InstallerFlow.LeftStoppedLine).
        private bool leftStopped;
        // The watcher had ended unexpectedly before this update or repair and was started again (InstallerFlow.StartedAgainLine).
        private bool startedAgain;
        // `agy` was not found, so temporary stops are not continued (InstallerFlow.NoAgyLine).
        private bool noAgy;
        // Antigravity was open and held the files, so the run stopped before it changed anything (InstallerFlow.HeldLine,
        // HeldUninstallLine).
        private bool heldOpen;
        // What the Finish page says of the shortcut on the Desktop: what install.ps1 said of it (-DesktopShortcut given on
        // the command line), and what became of the Finish page's own box.
        private bool desktopFailed, desktopTaken;
        // The Finish page's box (v0.6.22), where there is one. When a change was refused, which one: the next Finish closes the
        // window rather than ask again for the same thing.
        private SoftCheck desktopBox;
        private string desktopRefused = "";
        // The installer opened again the Dashboard that was open before it (install.ps1): there is none to offer.
        private bool reopened;
        // Which buttons the page has. Kept here, not read back from Visible: a control answers false there until its
        // window is on screen, and the window is measured and audited before it is (Fit, InstallerAudit).
        private bool backShown, cancelShown, forwardShown;
        private int code = int.MinValue;
        // Where the work is (at), and the place of the milestone that began the step under way (reached), which a
        // progress line's share is measured from (InstallerProgress.Within).
        private double at, reached;
        private string step = "starting";
        private WrapLabel stepLabel, busyNote;
        // v0.6.24-beta.3 (the owner's option A, 2026-11-17): rows that stand in a mark's column at the card's leading edge -
        // the Welcome page's numbered points - each by the mark whose column it is in, and the mark beside the row it is
        // the first of. Made again with the page (Build), as its rows are.
        private readonly Dictionary<Control, StepMark> columns = new Dictionary<Control, StepMark>();
        private readonly Dictionary<Control, StepMark> marks = new Dictionary<Control, StepMark>();
        // The Ready page's rows of what is installed: the line said of each, by the name it stands beside (Beside).
        private readonly Dictionary<Control, Control> besides = new Dictionary<Control, Control>();
        // The Progress page's list of the run's steps (ListSteps): its rows, where they begin among the page's rows, what
        // they last said (so a progress line that changes nothing makes nothing again), and every step that has been under
        // way in this run - kept for the window's life, as the run's own record, whatever page shows.
        private readonly List<Control> stepRows = new List<Control>();
        // Which step each of those rows is (Restate).
        private readonly List<string> stepKeys = new List<string>();
        private int stepsAt;
        private string listed;
        private readonly List<string> under = new List<string>();

        /// The exit code of the run, or int.MinValue where none ran (the window was closed before it started).
        internal int Code { get { return code; } }

        /// Whether the window was closed - by a person, or for an update (OnFormClosed) - and not only hidden: WinForms ends
        /// a modal window's loop once it is hidden too, with no close.
        internal bool Shut { get { return shut; } }

        /// Whether the person left "Open the Dashboard" on, for a run that succeeded.
        /// An update opens the new Dashboard by itself: the Dashboard it was started from ran before it (v0.6.16).
        internal bool OpenDashboard
        {
            get
            {
                return code == 0 && flow.Mode != InstallerFlow.Uninstall && !reopened &&
                       (flow.Mode == InstallerFlow.Update || flow.OpenDashboard);
            }
        }

        internal InstallerFlow Flow { get { return flow; } }

        /// The whole log, as the installer printed it.
        internal string Log { get { return log.ToString(); } }

        internal InstallerWindow(InstallerFlow flow, InstallerWords words, Speaker speaker, Runner runner,
                                 IEnumerable<string> given, Font font)
        {
            this.flow = flow;
            this.words = words;
            this.speaker = speaker;
            this.runner = runner;
            this.given = given;
            baseFont = font ?? SystemFonts.MessageBoxFont;
            Text = "Antigravity Auto Resume";
            BackColor = Palette.Canvas;
            ForeColor = Palette.Ink;
            FormBorderStyle = FormBorderStyle.FixedSingle;
            MaximizeBox = false;
            // CenterScreen is the screen under the pointer; a picture (Soft.StillReady, build/capture_window.ps1) opens on the
            // primary screen instead, whose scale Program.Main took for it (SettingsForm.OpeningPointer, 2026-10-28).
            StartPosition = Soft.StillReady == null ? FormStartPosition.CenterScreen : FormStartPosition.Manual;
            AutoScaleMode = AutoScaleMode.None;
            Soft.TitleBar(this);
            try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath); }
            catch (Exception) { /* the window's own default icon */ }

            ground.Dock = DockStyle.Fill;
            Controls.Add(ground);
            foreach (SoftCard card in new[] { header, body })
            {
                card.ColumnCount = 1;
                card.RowCount = 1;
                card.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));
                card.RowStyles.Add(new RowStyle(SizeType.Percent, 100f));
                card.Padding = Pad(16, 16, 16, 16);
                ground.Controls.Add(card);
            }
            var head = new InstallerSheet(true);
            head.Dock = DockStyle.Fill;
            head.Margin = new Padding(0);
            header.Controls.Add(head, 0, 0);
            // The light spans the two lines it describes, in its own column, as the Dashboard's header has it.
            light.BackColor = Palette.Card;
            light.AccessibleName = "Antigravity Auto Resume";
            title.Text = "Antigravity Auto Resume";
            title.ForeColor = Palette.Ink;
            title.BackColor = Palette.Card;
            title.UseMnemonic = false;
            version.ForeColor = Palette.Secondary;
            version.BackColor = Palette.Card;
            head.Controls.Add(light);
            head.Controls.Add(title);
            head.Controls.Add(version);
            head.Layout += delegate { ArrangeHeader(head); };
            // v0.6.24: the window's caption buttons in the header card's top outer corner (gui/SoftChrome.cs); the ground,
            // the card, its light and its two lines drag the window.
            chrome = ChromeHost.Install(this, header, ground);
            // v0.6.24-beta.2: and the Dashboard's own outer corner (the owner, 2026-11-16), through the same call - only where
            // Brand.WindowSquircle and WindowShape.Wanted give one. A fixed window: its corner never adds a resize band.
            chrome.OwnCorner();
            chrome.Drag(head);
            chrome.Drag(light);
            chrome.Drag(title);
            chrome.Drag(version);

            sheet.Dock = DockStyle.Fill;
            sheet.Margin = new Padding(0);
            body.Controls.Add(sheet, 0, 0);

            back.Click += delegate { Go(-1); };
            forward.Click += delegate { Forward(); };
            cancel.Click += delegate { if (page == InstallerFlow.Notes) Answer(false); else Close(); };
            foreach (SoftButton button in new[] { cancel, back, forward })
            {
                button.AutoSize = true;
                button.AutoSizeMode = AutoSizeMode.GrowAndShrink;
                button.MinimumSize = new Size(Soft.Px(112), Soft.Px(Brand.ButtonHeight));
                button.Padding = Pad(Brand.ButtonPadLeft, 0, Brand.ButtonPadRight, 0);
                ground.Controls.Add(button);
            }
            AcceptButton = forward;

            // Word-wrapped, with the well's own scroll bar (SoftTextArea) and no other: a horizontal bar is Windows'
            // own, white on a dark window, never the product's (v0.6.16 acceptance, the owner: "not our design").
            logArea.Box.ReadOnly = true;
            notesArea.Box.ReadOnly = true;
            notesArea.Box.WordWrap = true;

            Adopt(words);
            page = flow.Pages()[0];
            ShowPage(page);
            if (flow.Mode == InstallerFlow.Update) Shown += delegate { Start(); };
        }

        private static int Px(int atNinetySix) { return Soft.Px(atNinetySix); }

        private static Padding Pad(int left, int top, int right, int bottom)
        {
            return new Padding(Px(left), Px(top), Px(right), Px(bottom));
        }

        // ------------------------------------------------------------------ words and size

        /// Speaks `next` from here on: its words, the face its letters need (Typeface.For) and a window as tall as
        /// its tallest page.
        private void Adopt(InstallerWords next)
        {
            words = next;
            // v0.6.20: mirrored in a language written right to left, as the Dashboard is (Mirror) - and back again when the
            // person picks another language here.
            Mirror.Window = Mirror.Language(words.Language);
            RightToLeft = Mirror.Window ? RightToLeft.Yes : RightToLeft.No;
            Font = Typeface.ForLanguage(baseFont, words.Catalog, words.Language);
            Soft.BaseFont = Font;
            title.Font = Soft.RoleFont("display");
            version.Font = Font;
            version.Set(string.IsNullOrEmpty(flow.Version) ? "" : "v" + flow.Version, words.EditionWord(flow.Edition));
            logArea.Font = Font;
            logArea.Box.Font = Font;
            notesArea.Font = Font;
            notesArea.Box.Font = Font;
            notesArea.Box.AccessibleName = words.Say("installer.update.whats_new", "What's new");
            logArea.Box.AccessibleName = words.Say("installer.log.name", "Log");
            cancel.Text = words.Say("action.cancel", "Cancel");
            back.Text = words.Say("installer.back", "Back");
            Fit();
        }

        /// The window's size: Width wide, and as tall as the tallest of its pages needs at that width.
        private void Fit()
        {
            bool held = HoldPainting();
            try { FitNow(); }
            finally { if (held) PaintWhole(); }
        }

        private void FitNow()
        {
            int width = Px(OpeningWidth);
            int inner = Inner(width);
            int tallest = 0;
            string showing = page;
            // v0.6.24-beta.3: measuring the Finish page of a run that has not ended (BuildFinish: a failure shows its log)
            // left the log shown on the Progress page from the start; the log is as it was after it.
            bool shown = logShown;
            foreach (string each in flow.Pages())
            {
                // Each page measured as it is shown: what a page holds can depend on which page is showing (WhatsNew,
                // and the notes' own height on the Notes page).
                page = each;
                Build(each);
                tallest = Math.Max(tallest, Place(inner, true));
            }
            logShown = shown;
            page = showing;
            // v0.6.24: 600 x 600 at text size 1 (the owner's choice of 2026-11-16): the pages need less than that, and the
            // content card takes the rest (OnLayout fills it down to the buttons, its page's rows kept at its top). A page
            // that needs more - a larger text size - keeps the height it needs, never cut.
            int needed = Px(16) + HeaderHeight() + Px(16) + tallest + Px(32) + Px(16) + Px(Brand.ButtonHeight) + Px(16);
            // v0.6.24 final (live re-check 3, L1): set only where it changes. Set again to the same size at the switch to
            // Finish, the window was 906 x 940 for a moment where it is 900 x 900 - the size worked out with a frame it
            // does not have, until its own caption took it back.
            var size = new Size(width, HeightFor(needed, WorkHeight()));
            if (ClientSize != size) ClientSize = size;
            if (StartPosition == FormStartPosition.Manual)
            {
                Rectangle primary = Screen.PrimaryScreen.WorkingArea;
                Location = new Point(primary.Left + (primary.Width - Width) / 2, primary.Top + (primary.Height - Height) / 2);
            }
            if (showing != null) ShowPage(showing);
        }

        /// The window's height: its 600 logical px, but never more than the work area it opens on holds (the 600 is for looks)
        /// - and always what the pages need, which is never cut. Pure.
        internal static int HeightFor(int needed, int workHeight)
        {
            int floor = workHeight > 0 ? Math.Min(Px(OpeningHeight), workHeight) : Px(OpeningHeight);
            return Math.Max(floor, needed);
        }

        private static int Inner(int width) { return width - Px(16) * 2 - Px(16) * 2; }

        private int HeaderHeight()
        {
            int lines = LineHeight(title) + LineHeight(version) + Px(2);
            return Math.Max(lines, Px(28)) + Px(32);
        }

        // One line of a header label, as GDI draws it: Font.Height is short of that by a pixel at larger sizes.
        private static int LineHeight(Label line)
        {
            return Math.Max(line.Font.Height, TextRenderer.MeasureText(string.IsNullOrEmpty(line.Text) ? "Ag" : line.Text,
                                                                       line.Font, new Size(int.MaxValue, 0),
                                                                       TextFormatFlags.NoPrefix).Height);
        }

        private void ArrangeHeader(Control head)
        {
            int column = Math.Max(Px(28), 2 * HaloDot.Extent + Px(12));
            int lineOne = LineHeight(title), lineTwo = LineHeight(version) + Px(2);
            int top = Math.Max(0, (head.Height - lineOne - lineTwo) / 2);
            // v0.6.20: mirrored, the light at the right and the two lines left of it (Mirror).
            bool mirrored = Mirror.Of(head);
            // v0.6.24: the two lines stop 8 px before the caption buttons, which stand in the card's padding and past it.
            int keep = chrome == null ? 0 : Math.Max(0, Px(Brand.CaptionInsetEnd) + chrome.GroupWidth + Px(8) - Px(16));
            int lines = Math.Max(1, head.Width - column - Px(8) - keep);
            light.SetBounds(Mirror.X(mirrored, head.Width, 0, column), 0, column, head.Height);
            title.SetBounds(Mirror.X(mirrored, head.Width, column + Px(8), lines), top, lines, lineOne);
            version.SetBounds(Mirror.X(mirrored, head.Width, column + Px(8), lines), top + lineOne + Px(2), lines, lineTwo - Px(2));
        }

        protected override void OnLayout(LayoutEventArgs levent)
        {
            base.OnLayout(levent);
            int width = ClientSize.Width, pad = Px(16);
            int headerHeight = HeaderHeight();
            header.SetBounds(pad, pad, width - 2 * pad, headerHeight);
            int buttonsTop = ClientSize.Height - pad - Px(Brand.ButtonHeight);
            body.SetBounds(pad, pad + headerHeight + pad, width - 2 * pad, Math.Max(1, buttonsTop - pad - (pad + headerHeight + pad)));
            int right = width - pad;
            foreach (SoftButton button in new[] { forward, back, cancel })
            {
                if (!Has(button)) continue;
                Size size = button.GetPreferredSize(Size.Empty);
                size = new Size(Math.Max(size.Width, button.MinimumSize.Width), Math.Max(size.Height, button.MinimumSize.Height));
                // v0.6.20: mirrored, Next at the left and the others right of it (Mirror).
                button.SetBounds(Mirror.X(Mirror.Of(this), width, right - size.Width, size.Width), buttonsTop, size.Width, size.Height);
                right -= size.Width + Px(9);
            }
        }

        // ------------------------------------------------------------------ pages

        private void Go(int by)
        {
            string[] pages = flow.Pages();
            int index = Array.IndexOf(pages, page) + by;
            if (index < 0 || index >= pages.Length) return;
            ShowPage(pages[index]);
        }

        private void Forward()
        {
            if (page == InstallerFlow.Finish && Held) { Again(); return; }
            if (page == InstallerFlow.Finish) { Finish(); return; }
            if (page == InstallerFlow.Notes) { Answer(true); return; }
            // Repair starts here; Remove goes on to the uninstall's question.
            if (page == InstallerFlow.Maintain && flow.Mode != InstallerFlow.Uninstall) { Start(); return; }
            if (page == InstallerFlow.Options || page == InstallerFlow.Confirm) { Start(); return; }
            Go(1);
        }

        internal string Page { get { return page; } }

        /// Builds `name` and shows it, with the buttons it has - on the screen in one go (HoldPainting, PaintWhole).
        internal void ShowPage(string name)
        {
            bool held = HoldPainting();
            try
            {
                page = name;
                Build(name);
                Arrange(Inner(ClientSize.Width > 0 ? ClientSize.Width : Px(OpeningWidth)));
                string[] pages = flow.Pages();
                int index = Array.IndexOf(pages, name);
                back.Visible = backShown = index > 0 && name != InstallerFlow.Progress && name != InstallerFlow.Finish &&
                                          name != InstallerFlow.Notes;
                // The Finish page of a run Antigravity stopped asks for an answer: Try again, or Close for later.
                bool again = name == InstallerFlow.Finish && Held;
                cancel.Visible = cancelShown = name != InstallerFlow.Finish || again;
                cancel.Enabled = name != InstallerFlow.Progress;
                forward.Visible = forwardShown = name != InstallerFlow.Progress;
                forward.Enabled = name != InstallerFlow.Options || flow.CanStart();
                cancel.Text = name == InstallerFlow.Notes ? words.Say("action.not_now", "Not now")
                            : again ? words.Say("action.close", "Close")
                            : words.Say("action.cancel", "Cancel");
                forward.Text = again ? words.Say("installer.try_again", "Try again")
                             : name == InstallerFlow.Finish && flow.Mode == InstallerFlow.Update && code == 0
                               ? words.Say("installer.done.open", "Open the Dashboard")
                             : name == InstallerFlow.Notes ? words.Say("installer.update", "Update")
                             : name == InstallerFlow.Finish ? words.Say("installer.finish", "Finish")
                             : name == InstallerFlow.Confirm ? words.Say("installer.remove", "Remove")
                             : name == InstallerFlow.Maintain ? (flow.Mode == InstallerFlow.Uninstall
                                                                 ? words.Say("installer.next", "Next")
                                                                 : words.Say("installer.maintain.repair", "Repair"))
                             : name == InstallerFlow.Options ? (flow.Upgrade && !flow.EditionChange
                                                                ? words.Say("installer.update", "Update")
                                                                : words.Say("action.install", "Install"))
                             : words.Say("installer.next", "Next");
                light.State = InstallerFlow.Light(flow.Mode, name, code, unconfirmed || leftStopped, previousRunning);
                PerformLayout();
                if (forwardShown && forward.Enabled) ActiveControl = forward;
            }
            finally { if (held) PaintWhole(); }
        }

        // ------------------------------------------------------------------ a page change in one frame
        // v0.6.24 final (live re-check 3, L1): after Repair two DXGI frames still showed the first page with two grey boxes
        // over it and a third the Progress page's head over its remains: the old page's controls went and the new page's
        // came, each painted on its own as the thread came to it. Every page change (ShowPage, and Fit, which measures every
        // page by building it) now holds the painting of everything in the window (WM_SETREDRAW on its ground) while the page
        // is swapped and laid out, then paints it all offscreen and puts it on the screen at once (WS_EX_COMPOSITED for that
        // one paint, RDW_UPDATENOW): the screen goes from the page before to the page after, whole.
        private int holding;
        // ListSteps holds the painting while it makes its rows again on the page on show; ShowStep lets it go.
        private bool stepsHeld;

        // What the hold is on: the window's ground for a page change, the page's sheet alone for its step list.
        private Control heldOn;

        private bool HoldPainting()
        {
            return HoldPainting(ground);
        }

        private bool HoldPainting(Control target)
        {
            if (holding > 0) { holding++; return true; }
            if (!target.IsHandleCreated || target.IsDisposed || !Visible || !target.Visible) return false;
            SendMessage(target.Handle, WmSetRedraw, IntPtr.Zero, IntPtr.Zero);
            heldOn = target;
            holding = 1;
            return true;
        }

        private void PaintWhole()
        {
            Control target = heldOn;
            if (--holding > 0 || target == null || target.IsDisposed || !target.IsHandleCreated) return;
            heldOn = null;
            SendMessage(target.Handle, WmSetRedraw, (IntPtr)1, IntPtr.Zero);
            long style = GetWindowLongPtr(target.Handle, GwlExStyle).ToInt64();
            bool already = (style & WsExComposited) != 0;
            if (!already) SetWindowLongPtr(target.Handle, GwlExStyle, new IntPtr(style | WsExComposited));
            try
            {
                RedrawWindow(target.Handle, IntPtr.Zero, IntPtr.Zero,
                             RdwInvalidate | RdwErase | RdwFrame | RdwAllChildren | RdwUpdateNow);
            }
            finally
            {
                if (!already && !target.IsDisposed) SetWindowLongPtr(target.Handle, GwlExStyle, new IntPtr(style));
            }
        }

        private const int WmSetRedraw = 0x000B, GwlExStyle = -20;
        private const long WsExComposited = 0x02000000;
        private const uint RdwFrame = 0x0400;

        [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
        private static extern IntPtr GetWindowLongPtr(IntPtr window, int index);

        [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
        private static extern IntPtr SetWindowLongPtr(IntPtr window, int index, IntPtr value);

        private void Build(string name)
        {
            sheet.SuspendLayout();
            // v0.6.23 (the second round's G4): what the last step made for itself is let go of - its words, links, choices and
            // callouts - once the event that changed the step is over; the log, the notes and the bar are the window's own
            // and stay.
            var made = new List<Control>();
            foreach (Control control in sheet.Controls)
                if (control != logArea && control != notesArea && control != bar) made.Add(control);
            sheet.Controls.Clear();
            LetGo(made);
            rows.Clear();
            columns.Clear();
            marks.Clear();
            besides.Clear();
            stepRows.Clear();
            stepKeys.Clear();
            listed = null;
            stepLabel = null;
            busyNote = null;
            desktopBox = null;
            // Not a seventh case: a string switch that long is compiled to a class named at random (build/normalize_pe.py).
            if (name == InstallerFlow.Maintain) BuildMaintain();
            else switch (name)
            {
                case InstallerFlow.Welcome: BuildWelcome(); break;
                case InstallerFlow.Options: BuildOptions(); break;
                case InstallerFlow.Confirm: BuildConfirm(); break;
                case InstallerFlow.Progress: BuildProgress(); break;
                case InstallerFlow.Notes: BuildNotes(); break;
                default: BuildFinish(); break;
            }
            foreach (KeyValuePair<Control, int> row in rows)
            {
                sheet.Controls.Add(row.Key);
                StepMark mark;
                if (marks.TryGetValue(row.Key, out mark)) sheet.Controls.Add(mark);
            }
            sheet.ResumeLayout(false);
        }

        /// Disposes `made`, after the event in hand: a click on one of them may be what changed the step.
        private void LetGo(List<Control> made)
        {
            if (made.Count == 0) return;
            MethodInvoker dispose = delegate { foreach (Control control in made) control.Dispose(); };
            if (IsHandleCreated && !IsDisposed) BeginInvoke(dispose);
            else dispose();
        }

        private void Row(Control control, int gap)
        {
            rows.Add(new KeyValuePair<Control, int>(control, Px(gap)));
        }

        /// A row in `column`'s column (v0.6.24-beta.3): indented past the mark, and, where `first`, with the mark beside it.
        private void Row(Control control, int gap, StepMark column, bool first)
        {
            Row(control, gap);
            columns[control] = column;
            if (first) marks[control] = column;
        }

        private WrapLabel Words(string text, string role, Color ink)
        {
            var label = new WrapLabel();
            label.Text = text ?? "";
            label.UseMnemonic = false;
            label.ForeColor = ink;
            label.BackColor = Palette.Card;
            label.Font = role == null ? Font : Soft.RoleFont(role);
            return label;
        }

        private SoftCheck Choice(string text, bool on, bool box, Action<bool> changed)
        {
            var check = new SoftCheck();
            check.Box = box;
            check.Wraps = true;
            check.Text = text;
            check.Checked = on;
            check.Font = Font;
            check.ForeColor = Palette.Ink;
            check.BackColor = Palette.Card;
            check.UseMnemonic = false;
            check.CheckedChanged += delegate { changed(check.Checked); };
            return check;
        }

        private void BuildWelcome()
        {
            Row(Words(words.Say("installer.welcome.heading", "Welcome"), "title", Palette.Ink), 0);
            Row(Words(words.Say("installer.welcome.what", "When an Antigravity conversation stops at a usage limit or a dropped connection, Antigravity Auto Resume carries it on by itself once it can."), null, Palette.Ink), 8);
            var guide = new SoftLink();
            guide.Text = words.Say("installer.welcome.guide", "Read the guide");
            guide.BackColor = Palette.Card;
            guide.Font = Font;
            guide.Click += delegate { OpenGuide(); };
            Row(guide, 8);
            // v0.6.24-beta.3 (the owner's option A, 2026-11-17): what it does, in three numbered points - the room the 600 x
            // 600 window gave this page, filled with what a person installing it for the first time wants to know.
            Point(1, words.Say("installer.welcome.notices", "It notices when one stops"),
                  words.Say("installer.welcome.notices_help", "It finds a conversation stopped by a usage limit, a dropped connection, a server error or another temporary failure."), 12);
            Point(2, words.Say("installer.welcome.resumes", "It carries on once it can"),
                  words.Say("installer.welcome.resumes_help", "Once the limit resets or the connection is back, it continues the same conversation from where it stopped."), 10);
            Point(3, words.Say("installer.welcome.message", "You choose the words it sends"),
                  words.Say("installer.welcome.message_help", "In Settings you choose the message it sends to carry on, and its language."), 10);
            if (speaker == null) return;
            Row(Words(words.Say("installer.language", "Language"), "label", Palette.Secondary), 16);
            var picker = new SoftCombo();
            picker.Font = Font;
            picker.AccessibleName = words.Say("installer.language", "Language");
            foreach (string locale in InstallerLanguages.Offered())
            {
                int index = picker.Items.Add(new LanguageItem(locale));
                if (locale == words.Language) picker.SelectedIndex = index;
            }
            picker.SelectedIndexChanged += delegate
            {
                var item = picker.SelectedItem as LanguageItem;
                if (item == null || item.Locale == words.Language) return;
                InstallerWords next = speaker(item.Locale);
                if (next != null) BeginInvoke((MethodInvoker)delegate { Adopt(next); });
            };
            Row(picker, 6);
        }

        /// The guide, in the person's browser: a link they follow, not a request this program makes.
        internal const string Guide = "https://github.com/songyb111-gachon/antigravity-auto-resume-windows/blob/main/docs/GUIDE.md";

        private static void OpenGuide()
        {
            try
            {
                var start = new ProcessStartInfo(Guide);
                start.UseShellExecute = true;
                Process.Start(start);
            }
            catch (Exception) { /* no browser: nothing to open it in */ }
        }

        /// One of the Welcome page's points: its number in a disc at the leading edge, its title in the name's weight and
        /// one line under it, both in the disc's column; the disc centred on the two (Lay).
        private void Point(int number, string title, string help, int gap)
        {
            var disc = new StepMark(StepMark.Kinds.Number, number.ToString(System.Globalization.CultureInfo.InvariantCulture));
            disc.Font = Soft.RoleFont("label");
            Row(Words(title, "name", Palette.Ink), gap, disc, true);
            Row(Words(help, null, Palette.Secondary), 0, disc, false);
        }

        private void BuildOptions()
        {
            Row(Words(words.Say("installer.options.heading", "Before it installs"), "title", Palette.Ink), 0);
            Row(Words(words.Say("installer.options.location", "Installed in"), "label", Palette.Secondary), 8);
            Row(Words(flow.Home, null, Palette.Ink), 2);
            if (flow.EditionChange)
            {
                string from = words.EditionWord(flow.Installed), to = words.EditionWord(flow.Edition);
                string change = words.Say("installer.options.edition_change", "The {from} edition is installed here, and this is the {to} edition.",
                                          "from", from, "to", to) + " " +
                                (flow.Edition == InstallerFlow.Advanced
                                 ? words.Say("installer.options.to_advanced", "Changing it keeps the settings and pending recoveries; every advanced feature starts off.")
                                 : words.Say("installer.options.to_standard", "Changing it keeps the settings and pending recoveries; the advanced features go, and their code with them."));
                Row(new SoftCallout(change), 16);
                Row(Choice(words.Say("installer.options.edition_confirm", "Change the edition"), flow.ChangeEdition, true,
                           delegate(bool on) { flow.ChangeEdition = on; forward.Enabled = flow.CanStart(); }), 10);
            }
            else if (flow.Upgrade)
                Row(Words(words.Say("installer.options.kept", "This updates the installation here. Your settings, everything waiting and your sign-in choice are kept."), null, Palette.Ink), 16);
            if (!flow.Upgrade)
                Row(Choice(words.Say("field.startup", "Run at Windows sign-in"), flow.StartAtSignIn, false,
                           delegate(bool on) { flow.StartAtSignIn = on; }), 16);
            Row(Words(words.Say("installer.options.plugin", "Setup copies the Antigravity plugin into Antigravity's plugin folder."), null, Palette.Secondary), 16);
            // An update says what it updates to, as the Dashboard's does (BuildNotes).
            if (flow.Upgrade && !flow.EditionChange && flow.NotesText != null) WhatsNew(16);
            // v0.6.24-beta.3 (the owner's option A): a first installation says what it puts on this PC. An update and a change
            // of edition already say what they keep and change, and what is new - the room is theirs.
            if (!flow.Upgrade) WhatIsInstalled(16);
            InsideNote(16);
        }

        /// What a first installation puts on this PC, one hairline row each - its name, and what it is beside it - and for the
        /// advanced edition what it adds (its Dashboard page and its skill, every feature off until it is turned on:
        /// installer.options.to_advanced). Then that no administrator rights are needed: the setup program asks for none
        /// (build/setup/setup.manifest, asInvoker) and install.ps1 needs none - it writes under the person's own profile and
        /// registers nothing outside the current user.
        private void WhatIsInstalled(int gap)
        {
            Row(Words(words.Say("installer.options.installed", "What is installed"), "label", Palette.Secondary), gap);
            Installed(words.Say("installer.options.watcher", "Watcher"),
                      words.Say("installer.options.watcher_help", "Watches for stopped conversations in the background"));
            Installed(words.Say("installer.options.dashboard", "Dashboard"),
                      words.Say("installer.options.dashboard_help", "Status, pending recoveries, history and settings"));
            Installed(words.Say("installer.options.plugin_name", "Antigravity plugin"),
                      words.Say("installer.options.plugin_help", "Continues conversations through Antigravity"));
            if (flow.Edition == InstallerFlow.Advanced)
                Installed(words.Say("installer.options.advanced", "Advanced features"),
                          words.Say("installer.options.advanced_help", "A Dashboard page and a skill; each feature starts off"));
            Row(Words(words.Say("installer.options.no_admin", "No administrator rights are needed"), null, Palette.Secondary), 8);
        }

        // One of them: its name in the name's weight, what it is beside it at the row's other end where both fit on one line
        // (below it otherwise), and a hairline under it.
        private void Installed(string name, string what)
        {
            var title = Words(name, "name", Palette.Ink);
            var line = Words(what, null, Palette.Secondary);
            Row(title, 8);
            Row(line, 2);
            besides[line] = title;
            Row(new InstallerRule(), 8);
        }

        /// The Finish page's box for a shortcut on the Desktop (v0.6.22, the owner: it comes last, as in an ordinary
        /// installer): what is true as the page opens, so off where there is no shortcut of ours. What it asks is done by
        /// the Finish button (Finish), never before. Where this installation's shortcut is already there (v0.6.23, the
        /// owner: "Add" ticked beside one that exists reads as if a second would be made) the box reads "Keep the
        /// shortcut on the desktop": ticked keeps it, unticked removes it, the same as ever. DesktopShortcutThere is read
        /// as a run ends (Ended, before ShowFinish), so the page is built after it on every path.
        private SoftCheck DesktopChoice()
        {
            string text = flow.DesktopShortcutThere
                ? words.Say("installer.done.desktop_shortcut_keep", "Keep the shortcut on the desktop")
                : words.Say("installer.done.desktop_shortcut", "Add a shortcut to the desktop");
            return Choice(text, flow.MakeDesktopShortcut, true, delegate(bool on) { flow.MakeDesktopShortcut = on; });
        }

        /// v0.6.17: a setup program that could not get out of another app's private view of Windows
        /// (HostApp.StuckInside) says, before it installs or removes anything, what Windows would keep inside that app.
        private void InsideNote(int gap)
        {
            if (HostApp.StuckInside == null) return;
            Row(new SoftCallout(words.Say("installer.inside_app",
                "This may have been started from inside {app}. If so, Windows would keep what it sets up or removes inside that app: the entry in Settings > Apps, the start at sign-in, the notifications' name, the link handler and the Start menu entry. If Settings > Apps lacks the entry afterwards, open the Dashboard from the Start menu and choose Repair installation.",
                "app", HostApp.Name(HostApp.StuckInside))), gap);
        }

        /// A setup program over its own version, installed already (v0.6.16, the owner): Repair - install it again in
        /// place, everything kept - or Remove, which goes on to the uninstall's own question. Repair is the default.
        private void BuildMaintain()
        {
            Row(Words(words.Say("installer.maintain.heading", "Version {version} is already installed", "version", flow.Version),
                      "title", Palette.Ink), 0);
            Row(Words(words.Say("installer.options.location", "Installed in"), "label", Palette.Secondary), 8);
            Row(Words(flow.Home, null, Palette.Ink), 2);
            Row(Way(false, words.Say("installer.maintain.repair", "Repair"),
                    words.Say("installer.maintain.repair_help", "Installs this version again in place. Your settings, everything waiting and your sign-in choice are kept.")), 16);
            Row(Way(true, words.Say("installer.remove", "Remove"),
                    words.Say("installer.maintain.remove_help", "Removes Antigravity Auto Resume from this PC. Next, you choose whether the settings and the recovery history go too.")), 8);
            InsideNote(16);
        }

        /// One of the Maintain page's two ways, chosen when it is the flow's own.
        private ChoiceCard Way(bool remove, string title, string help)
        {
            var way = new ChoiceCard(remove ? InstallerFlow.Uninstall : InstallerFlow.Install, title, help);
            way.Font = Font;
            way.ForeColor = Palette.Ink;
            way.BackColor = Palette.Card;
            way.UseMnemonic = false;
            way.Checked = (flow.Mode == InstallerFlow.Uninstall) == remove;
            way.CheckedChanged += delegate
            {
                if (!way.Checked) return;
                flow.Choose(remove);
                forward.Text = remove ? words.Say("installer.next", "Next") : words.Say("installer.maintain.repair", "Repair");
                Arrange(Inner(ClientSize.Width));
                PerformLayout();
            };
            return way;
        }

        private void BuildConfirm()
        {
            Row(Words(words.Say("installer.uninstall.heading", "Remove Antigravity Auto Resume"), "title", Palette.Ink), 0);
            Row(Words(words.Say("installer.uninstall.what", "Setup removes the watcher, its sign-in start, its Start menu entry and the Antigravity Auto Resume plugin folder."), null, Palette.Ink), 8);
            // Only where one of ours is there (InstallerFlow.KnowDesktopShortcut, read as the window opens).
            if (flow.DesktopShortcutThere)
                Row(Words(words.Say("installer.uninstall.desktop_shortcut", "Its shortcut on the desktop is removed too."), null, Palette.Ink), 6);
            Row(Words(words.Say("installer.options.location", "Installed in"), "label", Palette.Secondary), 16);
            Row(Words(flow.Home, null, Palette.Ink), 2);
            Row(Choice(words.Say("installer.uninstall.purge", "Also delete the settings and the recovery history"), flow.Purge, true,
                       delegate(bool on) { flow.Purge = on; }), 16);
            InsideNote(16);
        }

        private void BuildProgress()
        {
            string heading = flow.Mode == InstallerFlow.Uninstall ? words.Say("installer.progress.removing", "Removing")
                           : flow.Repair ? words.Say("installer.progress.repairing", "Repairing")
                           : flow.Another ? words.Say("installer.progress.another", "Installing another version")
                           : flow.Mode == InstallerFlow.Update || flow.UpdatesInstalled ? words.Say("installer.progress.updating", "Updating")
                           : words.Say("installer.progress.installing", "Installing");
            Row(Words(heading, "title", Palette.Ink), 0);
            stepLabel = Words(words.Step(step), null, Palette.Ink);
            Row(stepLabel, 8);
            bar.Value = at;
            bar.AccessibleName = heading;
            Row(bar, 10);
            // v0.6.24-beta.3 (the owner's option A): the steps this run goes through, under the bar (ListSteps). v0.6.24 final
            // (the owner, 2026-11-19): the log is under them, shown from the start, with its toggle above it as the Finish page
            // has it; it takes the room down to the buttons (Arrange), and hiding it moves nothing above it.
            stepsAt = rows.Count;
            ListSteps(false);
            Row(LogToggle(), 12);
            Row(logArea, 6);
            busyNote = Words(words.Say("installer.progress.busy", "It is still working. Closing now could leave half an installation, so the window stays until it has finished."), null, Palette.Secondary);
            busyNote.Visible = closingAsked;
            Row(busyNote, 8);
        }

        /// The list under the bar (v0.6.24-beta.3): every step of this run (InstallerProgress.Listed) - done, a filled
        /// disc with a check; under way, a ring with a dot and its name in the name's weight; still to come, an empty
        /// ring - as far as the installer's own lines have taken `step`, and never further. Made again only when what it
        /// says changes; `live`, on the page on show, it changes the page's rows in place.
        /// True where, on the page on show, it made its rows again and so holds the window's painting (HoldPainting) for
        /// the caller to let go once the rows are placed (PaintWhole): new rows come on the screen with the page, whole.
        private bool ListSteps(bool live)
        {
            List<string[]> now = InstallerProgress.Listed(flow.Mode, flow.Upgrade, flow.Unpacks, step, under);
            var said = new StringBuilder();
            foreach (string[] each in now) said.Append(each[0]).Append('=').Append(each[1]).Append(';');
            if (said.ToString() == listed) return false;
            listed = said.ToString();
            // v0.6.24 final (re-check 2): on the page on show, the same steps - only how far each is changed - are changed
            // in place: making 18 controls again took about 100 ms of the window's thread at every step.
            if (live && Restate(now)) return false;
            // Only the page's sheet: the rest of the window does not change, and a paint of it all held the thread ~100 ms.
            bool held = live && HoldPainting(sheet);
            stepsHeld |= held;
            var gone = new List<Control>();
            foreach (Control row in stepRows)
            {
                gone.Add(row);
                StepMark mark;
                if (marks.TryGetValue(row, out mark)) gone.Add(mark);
                marks.Remove(row);
                columns.Remove(row);
            }
            rows.RemoveRange(stepsAt, stepRows.Count);
            stepRows.Clear();
            stepKeys.Clear();
            foreach (string[] each in now)
            {
                bool done = each[1] == InstallerProgress.Done, going = each[1] == InstallerProgress.Now;
                var mark = new StepMark(done ? StepMark.Kinds.Done : going ? StepMark.Kinds.Now : StepMark.Kinds.Todo, null);
                mark.AccessibleName = done ? words.Say("installer.progress.done", "Done")
                                    : going ? words.Say("installer.progress.now", "Under way")
                                    : words.Say("installer.progress.todo", "Still to come");
                WrapLabel name = Words(words.StepName(each[0]), going ? "name" : null,
                                       going ? Palette.Ink : done ? Palette.Secondary : Palette.Muted);
                name.AccessibleDescription = mark.AccessibleName;
                rows.Insert(stepsAt + stepRows.Count, new KeyValuePair<Control, int>(name, Px(stepRows.Count == 0 ? 12 : 2)));
                columns[name] = mark;
                marks[name] = mark;
                stepRows.Add(name);
                stepKeys.Add(each[0]);
                if (live)
                {
                    sheet.Controls.Add(name);
                    sheet.Controls.Add(mark);
                }
            }
            if (!live) return held;
            foreach (Control control in gone) sheet.Controls.Remove(control);
            LetGo(gone);
            return held;
        }

        /// The rows of ListSteps set to say `now` where they are the same steps in the same order; false, and nothing
        /// changed, where they are not.
        private bool Restate(List<string[]> now)
        {
            if (now.Count != stepRows.Count || stepKeys.Count != stepRows.Count) return false;
            for (int i = 0; i < now.Count; i++)
                if (now[i][0] != stepKeys[i] || !marks.ContainsKey(stepRows[i])) return false;
            for (int i = 0; i < now.Count; i++)
            {
                bool done = now[i][1] == InstallerProgress.Done, going = now[i][1] == InstallerProgress.Now;
                Control name = stepRows[i];
                StepMark mark = marks[name];
                mark.Kind = done ? StepMark.Kinds.Done : going ? StepMark.Kinds.Now : StepMark.Kinds.Todo;
                mark.AccessibleName = done ? words.Say("installer.progress.done", "Done")
                                    : going ? words.Say("installer.progress.now", "Under way")
                                    : words.Say("installer.progress.todo", "Still to come");
                Font font = going ? Soft.RoleFont("name") : Font;
                if (!Equals(name.Font, font)) name.Font = font;
                name.ForeColor = going ? Palette.Ink : done ? Palette.Secondary : Palette.Muted;
                name.AccessibleDescription = mark.AccessibleName;
            }
            return true;
        }

        /// The update's own page (v0.6.16, the owner: an update should show itself): the version it goes from and to,
        /// and what is new in it, read from the archive it has downloaded and checked - before anything is installed.
        /// Update goes on; Later installs nothing.
        private void BuildNotes()
        {
            Row(Words(Versions(), "title", Palette.Ink), 0);
            WhatsNew(8);
        }

        private string Versions()
        {
            return string.IsNullOrEmpty(flow.From)
                ? "v" + flow.Version
                : words.Say("installer.update.heading", "v{from} \u2192 v{to}", "from", flow.From, "to", flow.Version);
        }

        private void WhatsNew(int gap)
        {
            if (page != InstallerFlow.Notes) Row(Words(Versions(), "label", Palette.Ink), gap);
            Row(Words(words.Say("installer.update.whats_new", "What's new"), "label", Palette.Secondary), page == InstallerFlow.Notes ? gap : 6);
            // As plain text to read, never the changelog's Markdown (InstallerNotes.Readable).
            notesArea.Box.Text = flow.NotesText != null ? InstallerNotes.Readable(flow.NotesText) : words.Say("installer.update.no_notes", "What is new in this version could not be read from the download.");
            Row(notesArea, 6);
        }

        /// The Notes page's answer, from its buttons or the window's close: Update goes on with the install, Later and
        /// a close end the run with nothing installed.
        private void Answer(bool update)
        {
            go = update;
            answered.Set();
            if (update) ShowPage(InstallerFlow.Progress);
            else forward.Enabled = cancel.Enabled = false;
        }

        /// Shows the Notes page with what is new, and waits for the person's answer: on the run's worker, never on the
        /// window's own thread. False when the window is gone.
        internal bool Ask(string notes)
        {
            // Asked once: a run started again (Again) goes on with the Update the person pressed.
            if (go) return true;
            Post(delegate
            {
                flow.NotesText = notes;
                ShowPage(InstallerFlow.Notes);
            });
            answered.WaitOne();
            return go;
        }

        private void BuildFinish()
        {
            Row(Words(flow.Another && code == 0
                      ? words.Say("installer.done.installed_version", "Installed v{version}", "version", flow.Version)
                      : flow.Mode == InstallerFlow.Update && code == 0
                      ? words.Say("installer.done.updated_to", "Updated to v{version}", "version", flow.Version)
                      : flow.Repair && code == 0 ? words.Say("installer.done.repaired", "Antigravity Auto Resume is repaired.")
                      : flow.UpdatesInstalled && code == 0 ? words.Say("installer.done.updated", "Antigravity Auto Resume is updated.")
                      : words.Outcome(flow.Mode, code), "title", Palette.Ink), 0);
            // The exit code, as the changelog promises it: a failure's headline says it already (Outcome), so it is a
            // line of its own after a success. The window's own codes - not started, still running - are none.
            if (code == 0) Row(Words(ExitCode(), null, Palette.Secondary), 8);
            if (flow.Mode == InstallerFlow.Update && code == 0 && !string.IsNullOrEmpty(flow.NotesText))
                Row(Words(InstallerNotes.Brief(flow.NotesText, 4), null, Palette.Secondary), 8);
            string more = code == 0 ? null : words.Explain(code);
            if (more != null) Row(Words(more, null, Palette.Ink), 8);
            if (Held)
                Row(new SoftCallout(words.Say("installer.done.antigravity_open", "Antigravity, or its command line agy, is using this product's files, so nothing was changed. Close Antigravity and every agy that is running, then press Try again.")), 12);
            if (code == 0 && unconfirmed)
                Row(new SoftCallout(words.Say("installer.done.unconfirmed", "The watcher could not be confirmed running, so nothing is being watched yet. Start it from the Dashboard.")), 12);
            if (code == 0 && leftStopped)
                Row(new SoftCallout(words.Say("installer.done.left_stopped", "The watcher was not running before, so it was left stopped and nothing is being watched yet. Start it with Start watcher on the Dashboard, or open Antigravity Auto Resume from the Start menu and start it there.")), 12);
            if (code == 0 && startedAgain && !leftStopped)
                Row(new SoftCallout(words.Say("installer.done.started_again", "The watcher had ended unexpectedly before, so it was started again and is running.")), 12);
            if (code == 0 && previousRunning)
                Row(new SoftCallout(words.Say("installer.done.previous_running", "The previous watcher is still finishing what it was doing. Once it has stopped, start the watcher from the Dashboard.")), 12);
            if (code == 0 && noAgy)
                Row(new SoftCallout(words.Say("desktop.agy_missing", "Without agy, tasks stopped by temporary errors (rate limits, server errors, timeouts) are not continued. Tasks stopped by a usage limit still are, after the reset.")), 12);
            if (code == 0 && desktopFailed)
                Row(new SoftCallout(words.Say("installer.done.desktop_failed", "The desktop shortcut could not be changed. Everything else went on as usual; the log says more.")), 12);
            if (code == 0 && desktopTaken)
                Row(new SoftCallout(words.Say("installer.done.desktop_taken", "Another shortcut with the same name is on the desktop. It was left as it is, and none was made.")), 12);
            if (code != 0 && code != InstallerFlow.StillRunning)
                Row(Words(words.Say("installer.done.read_log", "The log below is what the installer said."), null, Palette.Secondary), 8);
            // An update's Dashboard comes back by itself (OpenDashboard); a first installation asks.
            if (code == 0 && flow.Mode == InstallerFlow.Install && !reopened)
                Row(Choice(words.Say("installer.done.open", "Open the Dashboard"), flow.OpenDashboard, true,
                           delegate(bool on) { flow.OpenDashboard = on; }), 16);
            // v0.6.22: the shortcut on the Desktop is asked about last, as an ordinary installer does. Where there is no box
            // (a failed run, an uninstall) there is nothing to say of it but what install.ps1 said above.
            if (flow.OffersDesktopShortcut(code))
            {
                desktopBox = DesktopChoice();
                Row(desktopBox, code == 0 && flow.Mode == InstallerFlow.Install && !reopened ? 10 : 16);
            }
            if (code == 0) Row(LogToggle(), 16);
            else logShown = true;
            Row(logArea, 6);
        }

        private Control LogToggle()
        {
            var toggle = new SoftLink();
            toggle.Text = logShown ? words.Say("installer.log.hide", "Hide the log") : words.Say("installer.log.show", "Show the log");
            toggle.BackColor = Palette.Card;
            toggle.Font = Font;
            toggle.Click += delegate
            {
                logShown = !logShown;
                toggle.Text = logShown ? words.Say("installer.log.hide", "Hide the log") : words.Say("installer.log.show", "Show the log");
                // v0.6.23 (the design audit's second round, F12): it fades in, and out, where it stands - its room is kept, so
                // nothing else moves (SoftReveal). A step of its own is still one finished frame.
                if (logShown)
                {
                    logArea.Visible = true;
                    Arrange(Inner(ClientSize.Width));
                    // Lines that came while it was folded away are in it: it stands at its newest, as it follows them shown.
                    logArea.Box.SelectionStart = logArea.Box.TextLength;
                    logArea.Box.ScrollToCaret();
                    SoftReveal.Entered(logArea);
                }
                else SoftReveal.Leaving(logArea, delegate
                {
                    logArea.Visible = false;
                    Arrange(Inner(ClientSize.Width));
                });
            };
            return toggle;
        }

        /// Lays the page's rows out down the card at `width`; the height they need at least. The log is the one row that
        /// takes what the others leave (v0.6.24 final): never less than its own least (HeightAt), and the card's room down to
        /// the buttons where there is more. The note that the window stays open takes room only while it is shown, out of the
        /// log's (OnFormClosing makes the window taller where that leaves the log less than its least); a log that is folded
        /// away keeps its room, so showing it moves nothing else.
        internal int Arrange(int width)
        {
            return Place(width, false);
        }

        // `least`: the height the page needs at the very least, its step list as tight as the floors allow (what Fit measures);
        // otherwise the page as laid out in the room it has, tightened by the fewest px that make the log's least fit.
        private int Place(int width, bool least)
        {
            int room = Room(), limit = Px(12), tight = least ? limit : 0;
            int used = Lay(width, 0, tight);
            while (!least && used > room && tight < limit) used = Lay(width, 0, ++tight);
            if (!least && room > used) Lay(width, room - used, tight);
            return used;
        }

        /// The least height `control` needs where it is `wanted` high at its ease: a step's single line may be as short as
        /// StepRowFloor says, which is all the line takes; anything else needs what it asks.
        internal int Least(Control control, int wanted)
        {
            return stepRows.Contains(control) && wanted < 2 * FirstLine(control) ? Math.Min(wanted, StepRowLeast(control)) : wanted;
        }

        private int StepRowLeast(Control row)
        {
            return Math.Max(Px(StepRowFloor), FirstLine(row) + Px(1));
        }

        /// The height the page's rows have to stand in: the content card's, inside its padding, as OnLayout gives it.
        private int Room()
        {
            int pad = Px(16);
            int top = pad + HeaderHeight() + pad;
            int buttonsTop = ClientSize.Height - pad - Px(Brand.ButtonHeight);
            return Math.Max(0, Math.Max(1, buttonsTop - pad - top) - 2 * pad);
        }

        // One pass of Arrange: the rows laid out with `extra` more px for the log, and `tight` px less in each step's row and in
        // each of the two gaps beside the list (never below their floors); the height they take.
        private int Lay(int width, int extra, int tight)
        {
            int y = 0;
            bool afterSteps = false;
            // v0.6.24-beta.3: where the last mark beside a row ends - a row outside its column starts below it.
            int held = 0;
            bool mirrored = Mirror.Of(this);
            // Taken from Codex Auto Resume's v0.6.27 line (the maintainer, 2026-12-10: the numbers would be better centred):
            // a Welcome point's number disc is centred on its whole block - the title's top to the last line under it - once
            // the block's rows are laid.
            StepMark disc = null;
            int discTop = 0, discBottom = 0;
            foreach (KeyValuePair<Control, int> row in rows)
            {
                Control control = row.Key;
                control.Visible = Wanted(control);
                StepMark column;
                bool inColumn = columns.TryGetValue(control, out column);
                if (disc != null && (column != disc || marks.ContainsKey(control)))
                {
                    held = Math.Max(held, Centre(disc, discTop, discBottom));
                    disc = null;
                }
                if (!inColumn) y = Math.Max(y, held);
                Control name;
                if (besides.TryGetValue(control, out name) && Beside(control, name, width, mirrored, ref y)) continue;
                // The note, until someone tries to close the window, takes no room.
                if (control == busyNote && !closingAsked) continue;
                int gap = row.Value;
                bool step = stepRows.Count > 0 && stepRows.Contains(control);
                // The gap above the list's first step and the one above what follows its last: the toggle.
                if ((step && control == stepRows[0]) || afterSteps) gap = Math.Max(Math.Min(gap, Px(StepGapFloor)), gap - tight);
                afterSteps = step && control == stepRows[stepRows.Count - 1];
                y += gap;
                // A row in a mark's column stands past the mark and its gap, as wide as the rest of the card.
                int indent = inColumn ? column.Extent + column.Gap : 0;
                int height = HeightAt(control, Math.Max(1, width - indent)) + (control == logArea ? extra : 0);
                // A step's single line is as short as it can be (Least) by `tight` px, the same in every row.
                if (step && height < 2 * FirstLine(control)) height = Math.Max(Math.Min(height, StepRowLeast(control)), height - tight);
                int wide = control is SoftCombo ? Math.Min(width, Px(260)) : width - indent;
                // v0.6.20: a drop-down narrower than the card stands at its right when mirrored (Mirror).
                control.SetBounds(Mirror.X(mirrored, width, indent, wide), y, wide, height);
                StepMark mark;
                if (marks.TryGetValue(control, out mark))
                {
                    // Beside the row's first line, centred on it; at the card's leading edge, and on its right mirrored.
                    int size = mark.Extent, top = y + (FirstLine(control) - size) / 2;
                    mark.Visible = Wanted(control);
                    mark.SetBounds(Mirror.X(mirrored, width, 0, size), top, size, size);
                    held = Math.Max(held, top + size);
                    if (mark.Kind == StepMark.Kinds.Number)
                    {
                        disc = mark;
                        discTop = y;
                    }
                }
                if (disc != null && column == disc) discBottom = y + height;
                y += height;
                // A row beside a mark taller than its words is as tall as the mark, so two marks never touch.
                if (mark != null) y = Math.Max(y, mark.Bottom);
            }
            if (disc != null) held = Math.Max(held, Centre(disc, discTop, discBottom));
            return Math.Max(y, held);
        }

        // A Welcome point's disc moved to the middle of its block, `top` to `bottom`, where the block is as tall as the disc
        // at least (a shorter one keeps the disc beside its first line); where the disc ends.
        private static int Centre(StepMark disc, int top, int bottom)
        {
            int size = disc.Height;
            if (bottom - top >= size) disc.Top = top + (bottom - top - size) / 2;
            return disc.Bottom;
        }

        /// A line beside the name it is said of, at the row's other end - where the two fit on one line with a medium space
        /// between them; false, and nothing moved, where they do not, and the line is a row of its own under the name. The
        /// name is then only as wide as its words, so the two never overlap.
        private bool Beside(Control line, Control name, int width, bool mirrored, ref int y)
        {
            Size own = name.GetPreferredSize(Size.Empty), said = line.GetPreferredSize(Size.Empty);
            if (own.Width + Px(Brand.SpaceM) + said.Width > width) return false;
            int top = name.Top, height = Math.Max(name.Height, said.Height);
            name.SetBounds(Mirror.X(mirrored, width, 0, own.Width), top, own.Width, name.Height);
            line.SetBounds(Mirror.X(mirrored, width, width - said.Width, said.Width), top, said.Width, said.Height);
            y = top + height;
            return true;
        }

        // The height of a row's first line, as its words are drawn.
        private static int FirstLine(Control control)
        {
            return Math.Max(control.Font.Height, TextRenderer.MeasureText("Ag", control.Font, new Size(int.MaxValue, 0),
                                                                         TextFormatFlags.NoPrefix).Height);
        }

        private int HeightAt(Control control, int width)
        {
            // The log's least: LogLeastLines lines on the Progress page, where it takes the room the steps leave (Arrange); the
            // Finish page's, under its summary, as it has always been.
            if (control == logArea)
                return page == InstallerFlow.Progress ? LogLeastLines * FirstLine(logArea) + logArea.Padding.Vertical : Px(150);
            if (control == notesArea) return Px(page == InstallerFlow.Notes ? 220 : 140);
            if (control == bar) return Px(10);
            if (control is InstallerRule) return Soft.Hairline;
            if (control is SoftCombo) return SoftCombo.FieldHeight;
            if (control is ChoiceCard) return ((ChoiceCard)control).HeightFor(width);
            if (control is SoftLink) return control.GetPreferredSize(new Size(width, 0)).Height;
            return control.GetPreferredSize(new Size(width, 0)).Height;
        }

        // ------------------------------------------------------------------ the run

        /// Runs the installer on a worker and shows its progress; the Finish page once it has ended.
        private void Start()
        {
            if (running || code != int.MinValue) return;
            running = true;
            ShowPage(InstallerFlow.Progress);
            // v0.6.24 final (re-check 2): the Progress page on the screen at once, before the run has said anything.
            PaintNow();
            StartHearing();
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                int ended;
                try
                {
                    ended = runner(flow, Tell, TellUnpacked);
                }
                catch (Exception error)
                {
                    Tell(error.Message);
                    ended = InstallerFlow.NotStarted;
                }
                TellEnded(ended);
            });
        }

        /// Whether the run ended because Antigravity is open: the installer said so and stopped with a code of its own.
        private bool Held { get { return heldOpen && code != 0 && HasExitCode(code); } }

        /// Try again (the Finish page of a run Antigravity stopped): the same run once more, with the answers the person
        /// gave. The run before it stopped before it changed anything, so this one begins as that one did: what it said of
        /// itself is forgotten, its steps and its bar start over, and the log goes on under its lines.
        private void Again()
        {
            if (running || !Held) return;
            code = int.MinValue;
            heldOpen = unconfirmed = previousRunning = leftStopped = startedAgain = noAgy = false;
            desktopFailed = desktopTaken = reopened = closingAsked = false;
            at = reached = 0;
            step = "starting";
            under.Clear();
            bar.Restart();
            log.AppendLine();
            logArea.Box.AppendText(Environment.NewLine);
            Start();
        }

        // ------------------------------------------------------------------ what the run says, as the window takes it
        // v0.6.24 final (re-check 2 on the owner's install): after Repair the setup's first page hung half painted - two grey
        // boxes, no Cancel, no press taken - for 2 to more than 15 s, and the Progress page showed with 7 of its 9 steps
        // ticked; once a Show log press was not taken during the copy. The run itself was on a worker, but every line it
        // printed and every entry it unpacked (thousands: the bundled Python) was a BeginInvoke of its own, each a posted
        // message, and each of the unpacking's laid the page out again. Windows hands a thread its posted messages before
        // any input and before WM_PAINT, so while they came the window neither painted nor answered. Now the worker only
        // writes what it says into a list (Tell, TellUnpacked, TellEnded) and a timer of the window's - WM_TIMER comes after
        // input and paint - takes it in, in order, each turn no longer than HearBudget: the window paints and answers all
        // the way through. The steps still tick as the lines that begin them arrive, and the bar grows only with the counts
        // they carry (real progress only).
        private readonly object toldLock = new object();
        private readonly List<object> told = new List<object>();
        private Timer hearing;
        private StringBuilder logging;
        /// How often what the run said is taken in, and the most one turn spends on it, in ms.
        internal const int HearInterval = 30, HearBudget = 20;

        private sealed class RunEnded
        {
            internal readonly int Code;
            internal RunEnded(int code) { Code = code; }
        }

        /// A line the run printed, from its worker.
        private void Tell(string line)
        {
            lock (toldLock) told.Add(line ?? "");
        }

        /// How far a setup program's unpacking is, from its worker: of a row of shares only the last is kept.
        private void TellUnpacked(double share)
        {
            lock (toldLock)
            {
                if (told.Count > 0 && told[told.Count - 1] is double) told[told.Count - 1] = share;
                else told.Add(share);
            }
        }

        private void TellEnded(int ended)
        {
            lock (toldLock) told.Add(new RunEnded(ended));
        }

        private void StartHearing()
        {
            if (hearing == null)
            {
                hearing = new Timer();
                hearing.Interval = HearInterval;
                hearing.Tick += delegate { Hear(); };
            }
            hearing.Start();
        }

        /// What the run said since the last turn, taken in order: its lines into the log in one append, the last share of
        /// the unpacking onto the bar, its end last. Without a handle - between two showings of the window
        /// (SettingsForm.InstallPick shows it again after WinForms ended its modal loop) - it waits, and nothing is lost.
        private void Hear()
        {
            if (!IsHandleCreated || IsDisposed) return;
            var spent = Stopwatch.StartNew();
            var logged = new StringBuilder();
            logging = logged;
            try
            {
                while (spent.ElapsedMilliseconds < HearBudget)
                {
                    object next;
                    lock (toldLock)
                    {
                        if (told.Count == 0) break;
                        next = told[0];
                        told.RemoveAt(0);
                    }
                    var ended = next as RunEnded;
                    if (next is string) Heard((string)next);
                    else if (next is double) Unpacking((double)next);
                    else if (ended != null)
                    {
                        logging = null;
                        Logged(logged);
                        if (hearing != null) hearing.Stop();
                        Ended(ended.Code);
                        return;
                    }
                }
            }
            finally
            {
                logging = null;
                Logged(logged);
            }
        }

        private void Logged(StringBuilder logged)
        {
            if (logged.Length == 0 || logArea.IsDisposed) return;
            logArea.Box.AppendText(logged.ToString());
            logged.Length = 0;
        }

        /// The window drawn now, with everything in it, rather than when the thread's messages next leave room for it.
        private void PaintNow()
        {
            if (!IsHandleCreated || !Visible) return;
            try { RedrawWindow(Handle, IntPtr.Zero, IntPtr.Zero, RdwInvalidate | RdwErase | RdwAllChildren | RdwUpdateNow); }
            catch (Exception) { /* drawn when Windows next asks */ }
        }

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool RedrawWindow(IntPtr window, IntPtr rectangle, IntPtr region, uint flags);
        private const uint RdwInvalidate = 0x0001, RdwErase = 0x0004, RdwAllChildren = 0x0080, RdwUpdateNow = 0x0100;

        private void Post(MethodInvoker action)
        {
            // Without a handle - between two showings of the window (SettingsForm.InstallPick shows it again after
            // WinForms ended its modal loop) - what the run says is kept and told once it has one again: the run's
            // end is never lost (v0.6.18 acceptance, B2).
            lock (waiting)
            {
                if (!IsHandleCreated && !IsDisposed)
                {
                    waiting.Add(action);
                    return;
                }
            }
            try { if (IsHandleCreated && !IsDisposed) BeginInvoke(action); }
            catch (Exception) { /* the window is gone */ }
        }

        private readonly List<MethodInvoker> waiting = new List<MethodInvoker>();

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            MethodInvoker[] told;
            lock (waiting)
            {
                told = waiting.ToArray();
                waiting.Clear();
            }
            foreach (MethodInvoker action in told) BeginInvoke(action);
        }

        /// Whether the installer is still running: the window stays, and is shown again, until it is not.
        internal bool Running { get { return running; } }

        private const int WM_SHOWWINDOW = 0x0018;
        private const int SW_PARENTCLOSING = 1;

        /// The Dashboard minimized under the window - by a person's Show desktop, or by another program - hides the
        /// windows it owns (WM_SHOWWINDOW, SW_PARENTCLOSING), and WinForms ends a modal window's loop once it is
        /// hidden, with no close asked: the run went on unseen (v0.6.18 acceptance, B2). While it runs, the window
        /// stays where it is instead - and, shown modally over the Dashboard, on its finished page too.
        protected override void WndProc(ref Message m)
        {
            // v0.6.24: the window's own caption first (gui/SoftChrome.cs): its frame, what the pointer is over, its buttons.
            if (chrome != null && chrome.Intercept(ref m, PassOn)) return;
            // The finished page of a run its owner waits on (Modal) stays as well: hidden, its loop ended with no close and
            // the Dashboard took the page as closed - it opened the new version and closed, the page unread.
            if (m.Msg == WM_SHOWWINDOW && (running || Modal) && m.WParam == IntPtr.Zero &&
                m.LParam.ToInt64() == SW_PARENTCLOSING)
            {
                m.Result = IntPtr.Zero;
                return;
            }
            base.WndProc(ref m);
        }

        /// One line the installer printed: into the log, and onto the bar where it begins a step. A progress line
        /// (InstallerProgress.Variable) moves the bar within the step under way and is kept out of the log: it is the
        /// window's, not the person's to read.
        internal void Heard(string line)
        {
            if (InstallerProgress.IsProgress(line))
            {
                if (InstallerProgress.Progressed(flow.Mode, line, reached, step, ref at)) bar.Value = at;
                return;
            }
            log.AppendLine(line ?? "");
            // While Hear takes in what the run said, its words for the log go in one append at the end of the turn.
            if (logging != null) logging.Append(line ?? "").Append(Environment.NewLine);
            else logArea.Box.AppendText((line ?? "") + Environment.NewLine);
            string said = (line ?? "").Trim();
            if (said.StartsWith("The watcher could not be confirmed running", StringComparison.Ordinal)) unconfirmed = true;
            if (said.StartsWith("The previous version of the watcher was asked to stop", StringComparison.Ordinal)) previousRunning = true;
            if (said.StartsWith(InstallerFlow.LeftStoppedLine, StringComparison.Ordinal)) leftStopped = true;
            if (said.StartsWith(InstallerFlow.StartedAgainLine, StringComparison.Ordinal)) startedAgain = true;
            if (said.StartsWith(InstallerFlow.NoAgyLine, StringComparison.Ordinal)) noAgy = true;
            if (said.StartsWith(flow.Mode == InstallerFlow.Uninstall ? InstallerFlow.HeldUninstallLine : InstallerFlow.HeldLine,
                                StringComparison.Ordinal)) heldOpen = true;
            if (said.StartsWith("[ok] The Dashboard was opened again on the new version", StringComparison.Ordinal)) reopened = true;
            if (said.StartsWith(DesktopShortcut.FailedLine, StringComparison.Ordinal)) desktopFailed = true;
            if (said.StartsWith(DesktopShortcut.TakenLine, StringComparison.Ordinal)) desktopTaken = true;
            // Measured from the milestone, not from where a progress line took the bar: a step counted to its end stands
            // at the next milestone's place, and that milestone's line still begins its step.
            double place = reached;
            if (InstallerProgress.Advance(flow.Mode, line, ref place, ref step))
            {
                reached = place;
                at = Math.Max(at, place);
                ShowStep();
            }
        }

        private void Unpacking(double share)
        {
            double place = InstallerProgress.Unpacked((int)Math.Round(share * 1000), 1000);
            if (place <= at) return;
            at = reached = place;
            string now = share >= 1.0 ? "unpack" : share <= 0 ? "verify_setup" : "unpack";
            // v0.6.24 final (re-check 2): the page laid out again only where the step changes; within it, the bar alone.
            if (now == step && under.Contains(step)) { bar.Value = at; return; }
            step = now;
            ShowStep();
        }

        private void ShowStep()
        {
            bar.Value = at;
            if (!under.Contains(step)) under.Add(step);
            if (stepLabel == null) return;
            // v0.6.24 final (live re-check 3): where the list's rows are made again, they come on the screen at once, placed
            // (ListSteps holds the painting); a step that only changes how far each row is paints as it always did, and
            // never holds the thread for a paint of the whole window.
            stepsHeld = false;
            try
            {
                stepLabel.Text = words.Step(step);
                if (page == InstallerFlow.Progress) ListSteps(true);
                Arrange(Inner(ClientSize.Width));
            }
            finally
            {
                // Let go even where making the rows threw: held painting would leave the window unpainted for good.
                if (stepsHeld) PaintWhole();
                stepsHeld = false;
            }
        }

        private void Ended(int ended)
        {
            if (ended == InstallerFlow.Later || ended == InstallerFlow.HandedOver)
            {
                // Put off on the Notes page: nothing was installed, and there is nothing more to say. Or handed over to
                // the release's own setup program, whose window said it all.
                running = false;
                code = ended;
                Close();
                return;
            }
            running = false;
            code = ended;
            // The Finish page's box starts as what is true now, looked at now: the run may have made or kept the shortcut
            // (-DesktopShortcut given on the command line), and a repair or an update leaves one of ours where it was.
            if (flow.OffersDesktopShortcut(ended)) flow.KnowDesktopShortcut(DesktopShortcut.OursAt(flow.Home));
            // The log ends with the code the installer ended with, where it ended with one of its own.
            if (HasExitCode(ended))
            {
                log.AppendLine(ExitCode());
                logArea.Box.AppendText(ExitCode() + Environment.NewLine);
            }
            // The log stays as the person left it, shown unless they hid it; a run that failed shows it (BuildFinish).
            if (ended != 0) logShown = true;
            // A run that ended well fills the bar - a short glide where it may move, at once where it may not - and
            // the Finish page follows; any other ending leaves the bar where the work stopped.
            if (ended == 0)
            {
                at = 1.0;
                bar.Finish(ShowFinish);
            }
            else ShowFinish();
        }

        // The Finish page is measured again for what the run left it saying - a notice about the watcher, the failure's
        // own lines - so the window is as tall as it now needs.
        private void ShowFinish()
        {
            if (IsDisposed) return;
            page = InstallerFlow.Finish;
            Fit();
        }

        /// The Finish button (v0.6.22). The shortcut on the Desktop is done now, with the installation made: ticked makes
        /// this installation's, unticked removes it, and left as it was nothing changes. A change that is refused says so on
        /// this page in one line and the window stays; the next Finish closes it, unless the box was changed to something
        /// else meanwhile. Never a dialog.
        private void Finish()
        {
            string change = flow.OffersDesktopShortcut(code) ? flow.DesktopShortcutChange() : "";
            if (change.Length == 0 || change == desktopRefused) { Close(); return; }
            // Like a run: the window stays until the change has ended, and the button waits.
            running = true;
            forward.Enabled = false;
            string home = flow.Home;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                string said;
                int result = DesktopShortcut.Change(home, change == "make", out said);
                Post(delegate { Changed(change, result, said); });
            });
        }

        private void Changed(string change, int result, string said)
        {
            running = false;
            if (!string.IsNullOrEmpty(said))
                foreach (string line in said.Split('\n')) Heard("    " + line.TrimEnd('\r'));
            if (result == 0)
            {
                flow.DesktopShortcutThere = change == "make";
                Close();
                return;
            }
            desktopRefused = change;
            desktopFailed = result != DesktopShortcut.ExitTaken;
            desktopTaken = result == DesktopShortcut.ExitTaken;
            Heard(desktopTaken ? DesktopShortcut.TakenLine + ". It was left as it is, and none was made."
                               : DesktopShortcut.FailedLine + ". Nothing else was changed.");
            ShowFinish();
        }

        /// Whether `ended` is a code the installer ended with, rather than one of the window's own (not started, still
        /// running, put off).
        private static bool HasExitCode(int ended)
        {
            return ended != InstallerFlow.NotStarted && ended != InstallerFlow.StillRunning &&
                   ended != InstallerFlow.Later && ended != int.MinValue;
        }

        private string ExitCode()
        {
            return words.Say("installer.done.exit_code", "Exit code: {code}", "code",
                             code.ToString(System.Globalization.CultureInfo.InvariantCulture));
        }

        protected override void OnFormClosing(FormClosingEventArgs e)
        {
            // Never while the installer runs: half an installation is worse than a slow one. Windows signing out or
            // shutting down is not asked, and ends the installer with it.
            if (running && e.CloseReason == CloseReason.UserClosing && page == InstallerFlow.Notes)
            {
                // Closing the Notes page is Later: the run ends with nothing installed, and the window with it.
                e.Cancel = true;
                if (forward.Enabled) Answer(false);
                return;
            }
            // Any other close while it runs is refused the same way, Windows ending the session alone excepted: a raw
            // WM_CLOSE from another program arrives as TaskManagerClosing, and the Dashboard's own closing as
            // FormOwnerClosing. v0.6.18 acceptance: an older installer, run by Install another version..., closed the
            // pick's window part-way that way - the run went on unseen and the pick said it had failed.
            // The finished page of a run the Dashboard waits on (Modal) is the person's to close - its own buttons, its
            // caption, Alt+F4 - or Windows' as the session ends. A raw WM_CLOSE from another program (TaskManagerClosing) or
            // the Dashboard's own closing (FormOwnerClosing) leaves it standing.
            if (!running && Modal &&
                (e.CloseReason == CloseReason.TaskManagerClosing || e.CloseReason == CloseReason.FormOwnerClosing))
            {
                e.Cancel = true;
                return;
            }
            if (running && e.CloseReason != CloseReason.WindowsShutDown)
            {
                e.Cancel = true;
                closingAsked = true;
                if (busyNote != null)
                {
                    int needed = Arrange(Inner(ClientSize.Width)), room = Room();
                    // The note takes room from the log; where that leaves the log less than its least, the window is taller by
                    // the shortfall, as Fit makes it for a page that needs more.
                    if (needed > room)
                    {
                        ClientSize = new Size(ClientSize.Width, ClientSize.Height + needed - room);
                        PerformLayout();
                        Arrange(Inner(ClientSize.Width));
                    }
                }
                return;
            }
            base.OnFormClosing(e);
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            shut = true;
            answered.Set();
            base.OnFormClosed(e);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && hearing != null)
            {
                hearing.Stop();
                hearing.Dispose();
                hearing = null;
            }
            base.Dispose(disposing);
        }

        /// A window build/capture_window.ps1 started is never made the foreground window, as the Dashboard's is not
        /// (SettingsForm.ShowWithoutActivation): the capture reads the caption back and refuses an active one. A
        /// person's window is never given a capture's event, and opens as always.
        protected override bool ShowWithoutActivation
        {
            get { return Soft.StillReady != null || base.ShowWithoutActivation; }
        }

        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams created = base.CreateParams;
                if (Soft.StillReady != null) created.ExStyle |= 0x08000000;          // WS_EX_NOACTIVATE
                // v0.6.24: made at the size its ClientSize says, with no Windows caption (Chrome.Uncaption) - and no frame
                // at all while its outer corner is its own (v0.6.24-beta.2).
                Chrome.Uncaption(created, ClientSize, chrome != null && chrome.Frameless);
                return created;
            }
        }

        // ------------------------------------------------------------------ the window's own caption (v0.6.24)
        // No Windows title bar (gui/SoftChrome.cs): the caption buttons stand in the header card, the frame has no caption
        // and no top frame, and ClientSize means what it says - a Form works its window out from its styles, which still
        // count WS_CAPTION.
        private ChromeHost chrome;

        /// The window's caption, for the tests.
        internal ChromeHost CaptionHost { get { return chrome; } }

        private void PassOn(ref Message m)
        {
            base.WndProc(ref m);
        }

        private Padding OwnFrame()
        {
            // v0.6.24-beta.2: no frame at all while the window's outer corner is its own (gui/SoftWindowShape.cs).
            if (chrome != null && chrome.Frameless) return Padding.Empty;
            CreateParams created = CreateParams;
            return Chrome.Frame(created.Style, created.ExStyle);
        }

        protected override Size SizeFromClientSize(Size clientSize)
        {
            return Chrome.WindowSize(clientSize, OwnFrame());
        }

        protected override void SetClientSizeCore(int x, int y)
        {
            SuspendLayout();
            try
            {
                base.SetClientSizeCore(x, y);
                Size outer = SizeFromClientSize(new Size(x, y));
                if (Size != outer) Size = outer;
                // As Control.SetClientSizeCore keeps it: the client asked for, even where Form held the window to the
                // largest the screen allows (SystemInformation.MaxWindowTrackSize) - which a picture drawn at a pinned
                // scale then sizes itself past with SetWindowPos (WindowRender.OpenForRender).
                if (ClientSize != new Size(x, y)) UpdateBounds(Left, Top, Width, Height, x, y);
            }
            finally { ResumeLayout(true); }
        }

        protected override void SetBoundsCore(int x, int y, int width, int height, BoundsSpecified specified)
        {
            // Back from maximised or minimised at the size it had (ChromeHost.Restoring).
            if (chrome != null) chrome.Restoring(ref width, ref height, specified, CreateParams);
            base.SetBoundsCore(x, y, width, height, specified);
            if (IsHandleCreated) return;
            Size client = Chrome.ClientOf(Size, OwnFrame());
            if (client != ClientSize) UpdateBounds(Left, Top, Width, Height, client.Width, client.Height);
        }

        /// Every control on the page that is shown, for the layout audit.
        internal IEnumerable<Control> ShownRows()
        {
            foreach (KeyValuePair<Control, int> row in rows) if (Wanted(row.Key)) yield return row.Key;
        }

        // Whether a row is shown: every row but the log, while it is folded away, and the note that the window stays
        // open, until someone has tried to close it. The log keeps its room, so showing it moves nothing else.
        private bool Wanted(Control control)
        {
            if (control == logArea) return logShown;
            if (control == busyNote) return closingAsked;
            return true;
        }

        private bool Has(Control button)
        {
            return button == forward ? forwardShown : button == back ? backShown : button == cancel && cancelShown;
        }

        internal IEnumerable<Label> HeaderLines() { return new Label[] { title, version }; }

        internal Control Body { get { return sheet; } }
        internal IEnumerable<Control> Buttons()
        {
            foreach (Control button in new Control[] { forward, back, cancel }) if (Has(button)) yield return button;
        }

        /// Stands in a finished run, for the layout audit: its code and the log it would have.
        internal void Finished(int ended, string lines)
        {
            foreach (string line in (lines ?? "").Split('\n')) Heard(line.TrimEnd('\r'));
            Ended(ended);
        }

        private sealed class LanguageItem
        {
            internal readonly string Locale;
            internal LanguageItem(string locale) { Locale = locale; }
            public override string ToString()
            {
                string name;
                return InstallerLanguages.Endonyms.TryGetValue(Locale, out name) ? name : Locale;
            }
        }
    }

    /// A ground in the window's material: the canvas behind the cards, or a card's own colour inside one, seen
    /// through to the card (Ground).
    internal sealed class InstallerSheet : Panel, ISoftGround
    {
        internal InstallerSheet(bool onCard)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            BackColor = onCard ? Palette.Card : Palette.Canvas;
        }

        protected override void OnPaintBackground(PaintEventArgs e)
        {
            Ground.Paint(this, e);
        }
    }

    /// A hairline across the card, under each row of what is installed (v0.6.24-beta.3): the palette's line, a hairline
    /// thick, as the Dashboard's flat lists draw theirs.
    internal sealed class InstallerRule : Control
    {
        internal InstallerRule()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            TabStop = false;
            AccessibleRole = AccessibleRole.Separator;
            BackColor = Palette.Line;
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            e.Graphics.FillRectangle(Soft.Fill(Palette.Line), ClientRectangle);
        }
    }

    /// The mark at the leading edge of a row in the installer window (v0.6.24-beta.3, the owner's option A): a numbered disc
    /// - the Welcome page's points - or the state of one of the run's steps under the bar: done, a disc filled with the
    /// accent and the check box's own check on it; under way, a ring with a dot; still to come, an empty ring. The palette's
    /// colours on the card's ground, the check box's sizes and stroke (Brand), and nothing of its own.
    internal sealed class StepMark : Control
    {
        internal enum Kinds { Number, Done, Now, Todo }

        private Kinds kind;
        private readonly string number;

        internal StepMark(Kinds kind, string number)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            TabStop = false;
            AccessibleRole = AccessibleRole.Graphic;
            BackColor = Palette.Card;
            this.kind = kind;
            this.number = number ?? "";
        }

        /// v0.6.24 final (re-check 2): a step's mark changes in place as the run goes on (ListSteps), never made again.
        internal Kinds Kind
        {
            get { return kind; }
            set
            {
                if (kind == value) return;
                kind = value;
                Invalidate();
            }
        }

        /// How wide and tall it is: a check box for a step, and a disc that holds its number at any text size.
        internal int Extent
        {
            get
            {
                if (kind != Kinds.Number) return Soft.Px(Brand.CheckSize);
                return Math.Max(Soft.Px(Brand.SpaceXl), Font.Height + Soft.Px(Brand.SpaceS));
            }
        }

        /// The gap between it and the words beside it: a check box's, or the card's own medium space beside a disc.
        internal int Gap { get { return Soft.Px(kind == Kinds.Number ? Brand.SpaceM : Brand.CheckGap); } }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            Ground.PaintArea(this, g, ClientRectangle);
            int size = Math.Min(Width, Height);
            if (size <= 0) return;
            var face = new RectangleF((Width - size) / 2f, (Height - size) / 2f, size, size);
            float stroke = Soft.PxF(Brand.CheckStroke);
            var state = g.Save();
            g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            g.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.Half;
            if (kind == Kinds.Number || kind == Kinds.Done)
                g.FillEllipse(Soft.Fill(kind == Kinds.Number ? Palette.AccentSoft : Palette.Accent), face);
            else
            {
                var ring = RectangleF.Inflate(face, -stroke / 2f, -stroke / 2f);
                using (var pen = new Pen(kind == Kinds.Now ? Palette.Accent : Palette.Line, stroke))
                    g.DrawEllipse(pen, ring);
                if (kind == Kinds.Now)
                {
                    float dot = size * 0.22f;
                    g.FillEllipse(Soft.Fill(Palette.Accent), face.X + size / 2f - dot, face.Y + size / 2f - dot, dot * 2f, dot * 2f);
                }
            }
            if (kind == Kinds.Done)
            {
                // The check box's check (SoftCheck), at this mark's size.
                float at = size / (float)Brand.CheckSize;
                using (var pen = new Pen(Palette.OnAccent, stroke))
                {
                    pen.LineJoin = System.Drawing.Drawing2D.LineJoin.Miter;
                    g.DrawLines(pen, new[]
                    {
                        new PointF(face.X + Brand.CheckMarkStartX * at, face.Y + Brand.CheckMarkStartY * at),
                        new PointF(face.X + Brand.CheckMarkCornerX * at, face.Y + Brand.CheckMarkCornerY * at),
                        new PointF(face.X + Brand.CheckMarkEndX * at, face.Y + Brand.CheckMarkEndY * at),
                    });
                }
            }
            g.Restore(state);
            if (kind == Kinds.Number)
                TextRenderer.DrawText(g, number, Font, Rectangle.Round(face), Palette.Accent,
                                      TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter |
                                      TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.NoPadding);
        }
    }

    /// The installer's progress: a well, as a field is, filled with the accent as far as the installer has come.
    ///
    /// Two values: Value, where the work is, and Shown, what is drawn. Shown glides up to Value on a timer
    /// (InstallerProgress.Glide) and stops it once there; neither ever goes back. Nothing glides under a capture
    /// (Soft.StillReady: the pictures stay exact) or where it cannot be seen; with motion reduced the bar jumps, and
    /// redraws at most about once a second. v0.6.26 (audit-apng M6): in a picture's frames (Transition.RenderMs, the
    /// install motion) it glides on the picture's clock instead of its timer - each of its timer's steps taken in turn up
    /// to the frame's moment (RenderAt), and the run's end filled for its FinishSeconds before the Finish page - so the
    /// picture shows it moving as the window moves it.
    internal sealed class InstallerBar : Control
    {
        private double value, shown;
        private int said = -1;
        private readonly Timer timer = new Timer();
        private readonly Stopwatch clock = new Stopwatch();
        private long lastDrawn = -ReducedInterval;
        private MethodInvoker finished;
        private long finishStarted;

        /// The frame of the glide, in milliseconds (about 60 a second), and the redraw of a bar with motion reduced.
        internal const int GlideInterval = 16;
        internal const int ReducedInterval = 1000;

        internal InstallerBar()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            TabStop = false;
            AccessibleRole = AccessibleRole.ProgressBar;
            BackColor = Palette.Card;
            timer.Tick += delegate { Tick(); };
            clock.Start();
        }

        /// Where the work is, from 0 to 1: forward only.
        internal double Value
        {
            get { return value; }
            set
            {
                double next = Math.Max(0.0, Math.Min(1.0, value));
                if (next <= this.value + 0.0001) return;
                this.value = next;
                Follow();
            }
        }

        /// What the bar draws now, from 0 to 1.
        internal double Shown { get { return shown; } }

        /// Empty again, for a run started over (InstallerWindow.Again): the one way back it has.
        internal void Restart()
        {
            finished = null;
            Halt();
            value = shown = 0;
            said = -1;
            lastDrawn = -ReducedInterval;
            Invalidate();
        }

        /// Whether the bar's timer runs: only while what it draws has somewhere left to go.
        internal bool Moving { get { return timer.Enabled || rendered; } }

        // v0.6.26 (audit-apng M6): on a picture's clock, whether it is on its way (its timer never runs then).
        private bool rendered;

        // The moment a clock-driven step reads: the picture's (Transition.RenderMs) in a picture's frames, else its own clock.
        private long Now { get { return Transition.RenderMs >= 0 ? (long)Transition.RenderMs : clock.ElapsedMilliseconds; } }

        /// v0.6.26 (audit-apng M6): the bar at the picture's moment `ms`: every step its timer would have taken since the last
        /// - one each GlideInterval - taken in turn, each as Tick takes it, and the run's end (Finish) let go once its fill
        /// is over. Only in a picture's frames.
        internal void RenderAt(double ms)
        {
            while (rendered && lastTick + GlideInterval <= ms) TickAt(lastTick + GlideInterval);
        }

        /// The run ended well: the bar goes to the whole of it - a short glide, at most FinishSeconds, where it may
        /// move - and then `then` runs, at once where it may not.
        internal void Finish(MethodInvoker then)
        {
            value = 1.0;
            if (Mode() != Moves.Glide)
            {
                Show(1.0);
                Halt();
                if (then != null) then();
                return;
            }
            finished = then;
            finishStarted = Now;
            Run(GlideInterval);
        }

        internal enum Moves { None, Glide, Reduced }

        /// How the bar may move: not at all under a capture (the pictures stay exact) or where it is not seen, by
        /// jumps with motion reduced, gliding otherwise. Pure.
        internal static Moves MotionFor(bool capture, bool seen, bool reduced)
        {
            if (capture || !seen) return Moves.None;
            return reduced ? Moves.Reduced : Moves.Glide;
        }

        // How the bar may move now.
        private Moves Mode()
        {
            // In a picture's frames: gliding, as a person with Windows' animations on sees it, at once where set up arrived.
            if (Transition.RenderMs != Transition.Live) return Transition.RenderMs >= 0 ? Moves.Glide : Moves.None;
            Form form = FindForm();
            bool seen = IsHandleCreated && Visible && Soft.Shown(this) &&
                        (form == null || (form.Visible && form.WindowState != FormWindowState.Minimized));
            return MotionFor(Soft.StillReady != null, seen, seen && Soft.ReduceMotion);
        }

        private void Follow()
        {
            switch (Mode())
            {
                case Moves.Glide:
                    Run(GlideInterval);
                    break;
                case Moves.Reduced:
                    if (clock.ElapsedMilliseconds - lastDrawn >= ReducedInterval) { Show(value); Halt(); }
                    else Run(ReducedInterval);
                    break;
                default:
                    Halt();
                    Show(value);
                    break;
            }
        }

        private long lastTick;

        private void Run(int interval)
        {
            if (Transition.RenderMs >= 0)
            {
                if (rendered) return;
                rendered = true;
                lastTick = Now;
                return;
            }
            if (timer.Enabled && timer.Interval == interval) return;
            timer.Interval = interval;
            lastTick = clock.ElapsedMilliseconds;
            timer.Start();
        }

        private void Halt()
        {
            timer.Stop();
            rendered = false;
        }

        private void Tick()
        {
            TickAt(clock.ElapsedMilliseconds);
        }

        // One step of the glide at the moment `now`, in ms of the clock the bar runs on.
        private void TickAt(long now)
        {
            Moves mode = Mode();
            if (mode == Moves.Glide && !(finished != null && now - finishStarted >= (long)(InstallerProgress.FinishSeconds * 1000)))
                Show(InstallerProgress.Glide(shown, value, (now - lastTick) / 1000.0));
            else
                Show(value);
            lastTick = now;
            if (shown < value) return;
            Halt();
            MethodInvoker then = finished;
            finished = null;
            if (then != null) then();
        }

        // Draws `next`, forward only; the percent read out changes only when its whole number does.
        private void Show(double next)
        {
            if (next <= shown) return;
            shown = Math.Min(next, value);
            lastDrawn = clock.ElapsedMilliseconds;
            int percent = (int)Math.Round(shown * 100);
            if (percent != said)
            {
                said = percent;
                AccessibleDescription = percent.ToString(System.Globalization.CultureInfo.InvariantCulture) + "%";
                // v0.6.18: and said: a screen reader is told the bar moved, or it never hears the progress.
                if (IsHandleCreated)
                {
                    AccessibilityNotifyClients(AccessibleEvents.DescriptionChange, -1);
                    AccessibilityNotifyClients(AccessibleEvents.ValueChange, -1);
                }
            }
            Invalidate();
        }

        // Off the page, or the window going: no timer runs, and the bar shows where the work is.
        protected override void OnVisibleChanged(EventArgs e)
        {
            base.OnVisibleChanged(e);
            if (!Visible && timer.Enabled && finished == null) { Halt(); Show(value); }
        }

        protected override void OnParentChanged(EventArgs e)
        {
            base.OnParentChanged(e);
            if (Parent == null && timer.Enabled && finished == null) { Halt(); Show(value); }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing)
            {
                finished = null;
                timer.Stop();
                timer.Dispose();
            }
            base.Dispose(disposing);
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            Ground.PaintArea(this, g, ClientRectangle);
            Rectangle track = ClientRectangle;
            float radius = track.Height / 2f;
            Soft.InsetWell(g, track, radius, false);
            int filled = (int)Math.Round(track.Width * shown);
            if (filled <= 0) return;
            var face = new Rectangle(track.X, track.Y, Math.Max(track.Height, filled), track.Height);
            // v0.6.20: mirrored, the bar fills from the right (Mirror).
            face = Mirror.Within(Mirror.Of(this), track, face);
            var smoothing = g.SmoothingMode;
            g.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            using (System.Drawing.Drawing2D.GraphicsPath shape = Soft.Rounded(face, radius))
                g.FillPath(Soft.Fill(Palette.Accent), shape);
            g.SmoothingMode = smoothing;
        }
    }
}
