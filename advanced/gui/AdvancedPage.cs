// ADVANCED-EDITION-CODE: in the advanced edition's window, never the standard one's.
//
// Codex Auto Resume - the advanced edition's own page of the Dashboard: Advanced features.
//
// Every capability of this edition starts off, and stays off until a person turns it on - or has it
// watched first - one at a time, here and nowhere else, after reading its statement (the owner's rules of
// 2026-09-26). The bridge refuses every other actor (advanced/src/antigravity_auto_resume_advanced/arming.py);
// this page is the Dashboard that rule names. It lists every capability in the order advanced-list answers
// (registry.SHOWN_ORDER, the owner's of 2026-10-10: the compatibility report first), one flat row each - its
// name and its state in the registry's words - and the one that is open shows its statement
// in the person's language, what an administrator's Windows policy refuses of it, the warnings its statement
// carries now, and its limits, with the one limit a person may set: lower, and never above the registry's. Under its
// limits (v0.6.14), where it has them: its own choices, one drop-down each (advanced-option); the rules a person writes
// for Codex's error codes, each with what it did in 30 days, removed or added here (advanced-rules, advanced-rule-add,
// advanced-rule-remove); and the samples of failures nothing classified, codes and numbers only (advanced-samples).
// Each is written against the generation the page read, and a refusal is told in words. And (v0.6.14) a Keep it on
// card for one that is on or watched, and Send now's waiting recoveries (advanced/gui/AdvancedKeepOn.cs); and last,
// what one watched would have done, counted (advanced-watch-log, advanced/gui/AdvancedWatch.cs).
//
// Its place is after Settings, the last tab. The Dashboard's pages are gui/Dashboard.cs's PageOrder, and the
// window's navigation is that one strip of tabs: nothing in it is a place for an edition's page, and a Settings
// section would not do - the Settings page is saved with its Save button and is never read again under a person
// editing it, where this page acts at once and follows every read. A tab after the last moves none of the
// standard ones: the six keep the places they have in the standard window, and Ctrl+Tab goes on from Settings to
// this page and back to the Overview (ProcessCmdKey). The tab shows once this edition has answered with its
// words, which are its own catalogs' and not core's (the bridge's advanced-words); an installation whose
// advanced package could not be loaded answers nothing, and shows no page it could not act on.
//
// The page is built as Pending is, from the same parts: the list on its card, flat rows with a hairline between
// them and the state in its chip; beside it, the open capability's cards in a column that scrolls, as the
// Settings page's sections stand beside their list, made of the Settings page's cards, captions, help lines and
// rows, with what a policy refuses in the accent as Diagnostics says what needs noticing; and under both, the row
// of buttons that act on the chosen row, with what the last action did beside them. The window's own dialog asks.
// Nothing here draws anything the standard window does not draw.
//
// Turning a capability on, or watching it, asks first, in the window's own dialog, with the statement and every
// warning it carries (ArmQuestion); the safe answer is the default, so only the button that names the action says
// yes. What is sent is exactly what was shown - the generation the page read the list at, the statement's
// revision, its warnings and the Codex version it named (ArmArgument) - and when the bridge answers that something
// changed since, the page reads the list and the statement again and asks again, with what holds now - or, where what
// holds now cannot be asked for (it could not be read again, or an administrator's policy now refuses it), tells the
// person who said yes why nothing was turned on (ArmHeld). Turning off asks nothing: it only ever does less.
//
// A capability that is an action - the compatibility report - has a card of its own under its statement
// (advanced/gui/AdvancedReport.cs), and its limits say it sends nothing to Codex.
//
// advanced/gui/AdvancedPageAudit.cs is this page's audit, and the hooks its tests drive it through.
//
// C# 5 (the in-box compiler), as the rest of the window.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Globalization;
using System.Text;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        // ---------------------------------------------------------------- state
        // The page's name among the Dashboard's (currentPage, navButtons).
        private const string AdvancedPageName = "advanced";
        // The states, in the registry's words (vocabulary.ArmingState).
        private const string StateOff = "off", StateShadow = "shadow", StateArmed = "armed";
        // The list's column, in logical pixels, at the window's opening width and wider; narrower, it gives way to the
        // open capability's cards down to what its rows need (ShareAdvanced).
        private const int AdvancedListWidth = 360;
        // How many times a statement that changed while it was being read is shown again before the page stops
        // asking and says so.
        private const int AdvancedAsks = 3;
        // How long the hourly limit waits after the last change of its choice before it is sent: a keyboard that
        // walks through the choices sends the one it stops on.
        private const int HourlyPause = 700;

        private NavButton advancedTab;
        private Control advancedPage;
        private ListView advancedList;
        private Control advancedListCard;
        private TableLayoutPanel advancedSplit;
        private SoftPage advancedScroll;
        private TableLayoutPanel advancedStack;
        private NoteLabel advancedNote;
        private Button advancedOn, advancedWatch, advancedOff, advancedAllOff;
        private SoftNumber advancedHourly;
        private Timer hourlyTimer;
        // The hourly limit the person stopped on, which the pause sends whatever the cards were rebuilt to meanwhile.
        private int hourlyChosen;
        // The page's words (advanced-words): null until this edition has answered, and the tab shows only then.
        private Dictionary<string, object> advancedWords;
        // The list as last read (advanced-list's answer), or null when it could not be read.
        private Dictionary<string, object> advancedListing;
        // Each capability's statement as last read, in the person's language.
        private readonly Dictionary<string, Dictionary<string, object>> advancedStatements =
            new Dictionary<string, Dictionary<string, object>>();
        // The capability whose cards are showing; what they were built from; the status's `advanced` as last seen.
        private string advancedOpen, advancedShown, advancedBadge;
        private bool advancedAsking, advancedReading, advancedReadAgain, advancedFilling, hourlyFilling;
        // v0.6.16-beta.3: the round of a turn-on whose requirements' statements were read for it - read once a round.
        private int readNeedsAt = -1;
        // What waits for the read in flight to finish, in order (ReadAdvanced).
        private readonly List<MethodInvoker> advancedThen = new List<MethodInvoker>();
        // The font the list's cells were last measured in, and how many times they were (FillAdvancedList): every
        // snapshot with the page in front reads the list again, and the cells are measured only when a word changed.
        private Font advancedMeasuredFont;
        private int advancedMeasures;
        // The capabilities whose statement the last read of it could not read: their cards say so where the statement
        // would be, rather than leave Turn on and Watch first greyed with no reason given.
        private readonly HashSet<string> advancedUnread = new HashSet<string>();
        // The width of the working area of the screen the window is held to (HoldTabs): the screen's own, or one the
        // page's audit stands in (AdvancedLayoutAudit). 0 is the screen's.
        private int advancedScreen;
        // Whether this window replaces one that had this page on screen (ArgumentParsed), and shows it again once this
        // edition has answered (ReturnToAdvanced).
        private bool advancedReturning;
        // The rules for Codex's error codes and the samples of what nothing classified, as last read (advanced-rules,
        // advanced-samples), or null until they have been: their cards are built only from what was read.
        private Dictionary<string, object> advancedRules, advancedSamples;
        // The open capability's choices, its rules' Remove buttons and the editor of a new rule, as its cards were built.
        private readonly List<SoftCombo> advancedChoices = new List<SoftCombo>();
        // Its on/off choices (v0.6.16 final), each the Dashboard's own switch, as they were built.
        private readonly List<SoftCheck> advancedSwitches = new List<SoftCheck>();
        private readonly List<Button> ruleRemoves = new List<Button>();
        private SoftTextArea ruleTag, ruleFrom, ruleTo;
        private SoftCombo ruleKind, ruleSampled;
        private Button ruleAdd;
        private bool choiceFilling;
        // The kinds of temporary failure a rule may name, in core's order (failures.TRANSIENT): never a usage limit.
        private static readonly string[] RuleKinds =
            { "network_transient", "timeout", "rate_limit_transient", "server_5xx", "stream_interrupted" };
        // A code of Codex's as a rule names it (failures.TAG_SHAPE), checked before it is sent.
        private static readonly System.Text.RegularExpressions.Regex RuleTagShape =
            new System.Text.RegularExpressions.Regex("^[A-Za-z][A-Za-z0-9]{0,63}$");

        // ---------------------------------------------------------------- joining the window
        partial void DashboardBuilt()
        {
            NavButton settings;
            if (!navButtons.TryGetValue("settings", out settings) || settings.Parent == null) return;
            // A tab as BuildDashboard makes each of its own, at the end of the same strip, hidden until the words.
            var tab = new NavButton();
            tab.Font = Soft.RoleFont("nav");
            tab.AutoSize = true;
            tab.AutoSizeMode = AutoSizeMode.GrowAndShrink;
            tab.FlatStyle = FlatStyle.Flat;
            tab.FlatAppearance.BorderSize = 0;
            tab.ForeColor = Secondary;
            tab.Padding = settings.Padding;
            tab.Margin = settings.Margin;
            tab.Cursor = Cursors.Hand;
            tab.UseVisualStyleBackColor = false;
            tab.Visible = false;
            tab.Click += delegate { ShowAdvanced(); };
            settings.Parent.Controls.Add(tab);
            navButtons[AdvancedPageName] = tab;
            advancedTab = tab;
            // v0.6.19: the Chat tab right of it, shown only while chat is on (AdvancedChat.cs).
            AddChatTab(tab);
            // A window that replaces one with this page on screen opens on the Overview, as the standard window opens
            // on a page it does not have, and comes back here once the page can be shown (ReturnToAdvanced).
            advancedReturning = firstPage == AdvancedPageName || firstPage == ChatPageName;
            // The strip as tall as its rows where it has had to take two (HoldTabs): again whenever the window's width
            // or font changes, after the standard window's own fitting of it to one row.
            nav.SizeChanged += delegate { FitTabs(); };
            FontChanged += delegate { FitTabs(); };
            // Asked once the window opens, as its other reads are; a window the layout audit builds never opens.
            // v0.6.24 final: the words this installation answered last time first, so the tab is in the first frame.
            Load += delegate
            {
                if (auditing) return;
                AdoptCachedAdvancedWords();
                ReadAdvancedWords();
            };
        }

        partial void SnapshotApplied(Dictionary<string, object> reply)
        {
            if (reply == null) return;
            // The recoveries waiting now, which Send now's card offers (AdvancedKeepOn.cs).
            advancedPending = Items(reply, "pending");
            // The turns run here now, which the running capabilities' card lists (AdvancedRuns.cs, v0.6.16-beta.4).
            RunsApplied(reply);
            // v0.6.20: OpenAI's status on the Overview, while the status feed says something is wrong (AdvancedCourier.cs).
            FeedApplied(reply);
            // v0.6.22: the Overview's Other PCs list, while See your other PCs is on (AdvancedFleet.cs).
            FleetApplied(reply);
            // early_reset's line on Pending, while the status carries it (AdvancedEarly.cs, v0.6.19 #50).
            EarlyApplied(reply);
            // The reset window_anchor's last start fixed, for its card (AdvancedAnchor.cs, v0.6.20).
            AnchorApplied(reply);
            // The reset rules waiting, read again when the status's counts of them change (AdvancedResets.cs).
            ResetCountsApplied(reply);
            if (advancedWords == null)
            {
                // Until this edition has answered: asked again with each read, as the window's reads go on.
                ReadAdvancedWords();
                return;
            }
            // The status carries this edition's badge (surfaces.badge): a change there is a capability turned on or
            // off, here or anywhere, and the list is read again. While the page is on screen it follows every read.
            string badge = AdvancedWritten(Map(Map(reply, "status"), "advanced"));
            bool changed = badge != advancedBadge;
            advancedBadge = badge;
            if (changed || currentPage == AdvancedPageName) ReadAdvanced(null);
        }

        /// Ctrl+Tab from Settings comes here, and from here goes on to the Overview; Ctrl+Shift+Tab the other way. Every
        /// other key, and every other page's Ctrl+Tab, is the standard window's (BuildDashboard).
        protected override bool ProcessCmdKey(ref Message msg, Keys keyData)
        {
            if (advancedWords != null && advancedTab != null && (keyData & ~Keys.Shift) == (Keys.Control | Keys.Tab))
            {
                bool back = (keyData & Keys.Shift) == Keys.Shift;
                string first = PageOrder[0], last = PageOrder[PageOrder.Length - 1];
                if (currentPage == AdvancedPageName)
                {
                    ShowPage(back ? last : first);
                    return true;
                }
                if (currentPage == (back ? first : last))
                {
                    ShowAdvanced();
                    return true;
                }
            }
            return base.ProcessCmdKey(ref msg, keyData);
        }

        // ---------------------------------------------------------------- words
        /// One of this page's words, in the person's language, or `fallback` before this edition has answered.
        private string Word(string key, string fallback)
        {
            object value;
            if (advancedWords != null && advancedWords.TryGetValue(key, out value) && value is string && ((string)value).Length > 0)
                return (string)value;
            return fallback;
        }

        private string Word(string key, string fallback, string token, object replacement)
        {
            // v0.6.20: the value one run in a sentence written right to left (Mirror.Embed).
            return Word(key, fallback).Replace("{" + token + "}", Mirror.Embed(Convert.ToString(replacement, CultureInfo.CurrentCulture)));
        }

        /// A capability's name as the page lists it; its id where no catalog has one.
        private string AdvancedName(string id)
        {
            return Word("name." + id, id ?? "");
        }

        /// A state in the registry's words: Off, Watching, On.
        /// v0.6.16-beta.3: whether a capability is on or watched - what a reset action, Keep a conversation going and Queue
        /// messages for later may be set up for: watched, its rows are evaluated and journalled, never acted on.
        internal static bool Standing(Dictionary<string, object> item)
        {
            string state = Str(item, "state");
            return state == StateArmed || state == StateShadow;
        }

        /// A row's state in the list as text in the flat row, nothing drawn: for one kept on (KeptOn), Keep it on alone -
        /// the owner's word for it (v0.6.16-beta.4: kept on is on, so "On · kept on" said it twice).
        private string ListState(Dictionary<string, object> row)
        {
            return KeptOn(row) ? Word("page.keep_on", "Keep it on") : StateWord(Str(row, "state"));
        }

        private string StateWord(string state)
        {
            if (state == StateArmed) return Word("state.armed", "On");
            if (state == StateShadow) return Word("state.shadow", "Watching");
            return Word("state.off", "Off");
        }

        /// The colour a state's chip is drawn in, always beside its word: on as a recovery that worked, watched as
        /// what is waiting, off as what is deliberately quiet.
        private static Color StateTone(string state)
        {
            if (state == StateArmed) return Palette.Success;
            if (state == StateShadow) return Palette.Waiting;
            return Palette.Paused;
        }

        /// This page's words from advanced-words, and the tab that shows it with them.
        private void AdoptAdvancedWords(Dictionary<string, object> words)
        {
            if (words == null) return;
            advancedWords = words;
            RewordPendingButtons();
            if (advancedTab == null) return;
            advancedTab.Text = Word("page.nav", "Advanced features");
            advancedTab.AccessibleName = advancedTab.Text;
            // v0.6.24 final (J9): the Chat tab's words too, whose room the row keeps until the list says whether it shows.
            if (chatTab != null) chatTab.Text = Word("page.chat.nav", "Chat");
            advancedTab.Visible = true;
            HoldTabs();
            ReturnToAdvanced();
            // v0.6.23: this page made ready too, if the standard ones were before these words came.
            PreparePagesLater();
        }

        /// The window no narrower than its tabs, this page's among them. The standard strip neither wraps nor scrolls,
        /// and in some languages the standard six fill nearly all of the standard window's narrowest width (800), so a
        /// seventh would be cut off there: the narrowest this window goes is as wide as the strip, and never wider than
        /// the screen it is on (KeepOnScreen). A window narrower than that is made that wide.
        ///
        /// A screen narrower than the strip - a 4:3, 5:4 or portrait one at a large Windows text size, which the window's
        /// text size is fitted to as if it had six tabs (TextScale.Fitting) - cannot hold it on one row at any width, and
        /// a tab past the strip's edge could be reached only with Ctrl+Tab. There the strip takes a second row, every
        /// tab whole, rather than make the person's text smaller; on any screen that holds it the strip is the one row
        /// the standard window has.
        ///
        /// What it returns is the width it holds the window to, frame included: what the tabs need, or the screen's.
        private int HoldTabs()
        {
            Control strip = advancedTab == null ? null : advancedTab.Parent;
            if (strip == null) return MinimumSize.Width;
            // One row of the tabs as the strip lays them out: each shown tab at the width a button of its words, padding
            // and the regular tab font prefers, with its margins - and the most any one of them grows when it is the
            // chosen tab, in nav_current (ShowPage) - measured on buttons of their own, never added to any control
            // (TabWidth). v0.6.19: TextRenderer's widths of the words, which this was reckoned from before, were a few
            // pixels short of the buttons' own on GitHub's runner, and Spanish's Chat tab was cut off there.
            int row = 0, heaviest = 0;
            // v0.6.24 final (J9): with the room of a tab not shown yet whose showing is not known (TabsHeld, the Chat tab).
            var held = new List<NavButton>();
            TabsHeld(held);
            foreach (Control control in strip.Controls)
            {
                var tab = control as NavButton;
                if (tab == null || (!Soft.OwnVisible(tab) && !held.Contains(tab))) continue;
                int regular = TabWidth(tab, Soft.RoleFont("nav"));
                row += regular + tab.Margin.Horizontal;
                heaviest = Math.Max(heaviest, TabWidth(tab, Soft.RoleFont("nav_current")) - regular);
            }
            int least = row + heaviest + strip.Padding.Horizontal + nav.Padding.Horizontal + FrameWidth;
            int room = ScreenRoom();
            bool rows = least > room;
            if (rows) least = room;
            var flow = strip as FlowLayoutPanel;
            if (flow != null && flow.WrapContents != rows)
            {
                flow.WrapContents = rows;
                FitTabs();
            }
            if (MinimumSize.Width < least) MinimumSize = new Size(least, MinimumSize.Height);
            // The layout audit stands in a screen as wide as anything needs (advancedScreen), but Windows still holds a
            // form's Width to the largest window this machine's screen allows (SystemInformation.MaxWindowTrackSize): on
            // GitHub's runner, whose screen is small, the window stayed narrower than its tabs, the Chat tab 3 px past the
            // strip (v0.6.19-beta's CI) - a window no screen of that size shows, where the tabs take a second row. As
            // AuditNarrowestOn does, the audit asks for the client area itself, which Windows keeps as asked.
            if (auditing && advancedScreen > 0 && ClientSize.Width < least - FrameWidth)
                ClientSize = new Size(least - FrameWidth, ClientSize.Height);
            return least;
        }

        /// The width `tab` prefers in `font`: a button of its own with the tab's words and padding, set as every tab is
        /// (DashboardBuilt), asked as the strip asks a tab - and disposed, never added to any control.
        private static int TabWidth(NavButton tab, Font font)
        {
            using (var scratch = new NavButton())
            {
                scratch.Font = font;
                scratch.Text = tab.Text;
                // At the room a tab keeps at either side of its name (TabPadX), not the room it has now: where the version's
                // pill needs the room the tabs are drawn closer (FitVersionPill, v0.6.24), and the window is held no
                // narrower for that - its pages keep the width they had.
                scratch.Padding = new Padding(Soft.Px(TabPadX), tab.Padding.Top, Soft.Px(TabPadX), tab.Padding.Bottom);
                scratch.AutoSize = true;
                scratch.AutoSizeMode = AutoSizeMode.GrowAndShrink;
                scratch.FlatStyle = FlatStyle.Flat;
                scratch.FlatAppearance.BorderSize = 0;
                scratch.UseVisualStyleBackColor = false;
                return scratch.GetPreferredSize(Size.Empty).Width;
            }
        }

        /// What the window's frame adds to its width, as Windows works it out from the window's style
        /// (SizeFromClientSize) - not its Width less its ClientSize.Width, which is the frame only while Windows has
        /// given the window the size it was asked for. No form is wider than the largest window the screen allows
        /// (SystemInformation.MaxWindowTrackSize), and one asked to be wider keeps the client area it was asked for
        /// inside a Width held to that: on a screen 1440 wide, the window at 200% measured a frame of -184 px, its
        /// tabs 184 px narrower than they are, and kept them on one row cut off where they needed two (v0.6.11-beta.3).
        private int FrameWidth
        {
            get { return SizeFromClientSize(Size.Empty).Width; }
        }

        /// The width of the working area of the screen the window is on, or of the one the audit stands in.
        private int ScreenRoom()
        {
            if (advancedScreen > 0) return advancedScreen;
            try { return Screen.FromControl(this).WorkingArea.Width; }
            catch (Exception) { return int.MaxValue; }
        }

        /// The strip of tabs as tall as its rows at the width it has, where it takes more than one (HoldTabs); one row is
        /// the standard window's own fitting, left as it is.
        private void FitTabs()
        {
            var strip = advancedTab == null ? null : advancedTab.Parent as FlowLayoutPanel;
            if (strip == null || !strip.WrapContents) return;
            int width = nav.ClientSize.Width - nav.Padding.Horizontal;
            if (width <= 0) return;
            int height = strip.GetPreferredSize(new Size(width, 0)).Height + nav.Padding.Vertical;
            if (nav.Height != height) nav.Height = height;
        }

        /// A window that replaced one with this page on screen - reopened for a theme, a language or Windows' colours
        /// (Reopen) - shows it again as soon as it can, with the keyboard on its tab where that window had it there,
        /// unless the person has gone to another page meanwhile.
        private void ReturnToAdvanced()
        {
            if (!advancedReturning || advancedWords == null) return;
            advancedReturning = false;
            if (currentPage != null && currentPage != PageOrder[0]) return;
            NavButton opened;
            bool keyed = request.Focus == "page." + AdvancedPageName && navButtons.TryGetValue(PageOrder[0], out opened) &&
                         FocusedControl() == opened;
            // v0.6.19: a notice's click to a conversation's chat (`--chat=`), or a window reopened on the Chat page.
            if (OpenAskedChat()) return;
            ShowAdvanced();
            if (keyed && advancedTab.CanFocus) ActiveControl = advancedTab;
        }

        /// The window's command line as ParseArguments reads it, with this page's name where a page or the keyboard's
        /// place may be named: `--page=advanced` and `--focus=page.advanced`, which the standard window ignores - and
        /// (v0.6.16) `--capability=<id>`, the capability open when the list is first read, where the list has it.
        static partial void ArgumentParsed(string argument, OpenRequest request)
        {
            if (argument == "--page=" + AdvancedPageName) request.Page = AdvancedPageName;
            else if (argument == "--page=" + ChatPageName) request.Page = ChatPageName;      // v0.6.19: the Chat page
            else if (argument == "--focus=page." + AdvancedPageName) request.Focus = "page." + AdvancedPageName;
            else if (ChatArgumentParsed(argument)) { }      // v0.6.19: the chat at one conversation (AdvancedChat.cs)
            else if (argument.StartsWith(CapabilityArgument, StringComparison.Ordinal))
            {
                string id = argument.Substring(CapabilityArgument.Length);
                if (CapabilityShape.IsMatch(id)) askedCapability = id;
            }
        }

        // The capability the command line asked to be open (`--capability=`), until the list is read; a capability's id
        // as the registry spells them.
        private const string CapabilityArgument = "--capability=";
        private static readonly System.Text.RegularExpressions.Regex CapabilityShape =
            new System.Text.RegularExpressions.Regex("^[a-z][a-z_]{0,63}$");
        private static string askedCapability;

        /// What a window that reopens itself passes on, with this page where it is the one on screen or where the
        /// keyboard is: the standard arguments name only the standard window's pages.
        static partial void ReopenArgumentsWritten(string page, string focus, List<string> arguments)
        {
            if (page == AdvancedPageName) arguments.Insert(0, "--page=" + AdvancedPageName);
            else if (page == ChatPageName) arguments.Insert(0, "--page=" + ChatPageName);
            if (focus == "page." + AdvancedPageName) arguments.Add("--focus=" + focus);
        }

        // ---------------------------------------------------------------- showing the page
        private void ShowAdvanced()
        {
            if (advancedWords == null) return;
            // v0.6.23 (perffix): pressed while it is being made ready ahead, made ready first and shown then, as Settings is
            // (FinishFirst); built in the click only where it is not on its way.
            if (FinishFirst(AdvancedPageName, ShowAdvanced)) return;
            if (urgentPage != null) StopUrgent();
            // What making it ready ahead holds of it let go first, as ShowPage lets go of a standard page's.
            if (preparing == AdvancedPageName)
            {
                PutBackAllRows();
                LetGoAll();
            }
            currentPage = AdvancedPageName;
            // As ShowPage shows a page: painting held while one page is hidden and this one shown, every page staying
            // in the host once built.
            bool paused = Redraw(pageHost, false);
            try
            {
                Control page = AdvancedPageBuilt();
                // The save bar is Settings' alone, as ShowPage sets it (Dashboard.cs): hidden before the page is laid out, so the
                // page has the room - after Settings it stood empty at the window's foot here (the owner, 2026-11-18).
                if (Soft.OwnVisible(footer)) footer.Visible = false;
                pageHost.SuspendLayout();
                foreach (Control other in pageHost.Controls)
                    if (other != page) other.Visible = false;
                page.SuspendLayout();
                page.Visible = true;
                page.ResumeLayout(true);
                pageHost.ResumeLayout(false);
                pageHost.PerformLayout();
                foreach (var pair in navButtons)
                {
                    bool here = pair.Key == AdvancedPageName;
                    pair.Value.ForeColor = here ? Ink : Secondary;
                    pair.Value.Font = Soft.RoleFont(here ? "nav_current" : "nav");
                    pair.Value.Current = here;
                }
                if (saveButton != null) saveButton.Visible = false;
                if (restoreButton != null) restoreButton.Visible = false;
            }
            finally
            {
                if (paused) Redraw(pageHost, true);
            }
            FitAdvancedStack();
            UpdateAdvancedButtons();
            if (Offline) return;
            ReadAdvanced(null);
            if (advancedScript == null && (snapshot == null || snapshotAge.ElapsedMilliseconds >= FreshMilliseconds)) RefreshNow();
        }

        /// Whether nothing is to be read: a window the layout audit builds, with no replies of a test's to read.
        private bool Offline
        {
            get { return auditing && advancedScript == null; }
        }

        /// v0.6.23: the page made ready ahead of its first visit, once this edition has answered with its words, as the
        /// standard pages are (PrepareNext); never while it is the page on screen. Not while AdvancedReadyAhead is false:
        /// built ahead in one turn, the open feature's cards came in one turn of 480-630 ms on an installation that had run
        /// for months (the live acceptance, 2026-11-11), which no step of making a page ready may take. v0.6.23 (perffix):
        /// built ahead in three steps (AdvancedSteps) with what they make held from laying itself out (HeldAsBuilt), and
        /// then made ready as every page is, its controls made and laid out a slice a turn. Built on the click instead, its
        /// first press took 650-750 ms on the owner's installation (the tracer, 2026-11-14) and 560-1450 on months of
        /// scratch data with a real bridge.
        partial void EditionPageNamed(List<string> prepared, ref string name)
        {
            if (!AdvancedReadyAhead) return;
            if (name == null && advancedWords != null && currentPage != AdvancedPageName && !prepared.Contains(AdvancedPageName) &&
                (advancedPage == null || !advancedPage.IsHandleCreated))
                name = AdvancedPageName;
        }

        private static readonly bool AdvancedReadyAhead = true;

        partial void EditionPageFor(string name, ref Control page)
        {
            if (name == AdvancedPageName && advancedWords != null) page = AdvancedPageBuilt();
        }

        /// v0.6.23 (perffix): the steps the page is built ahead in, before it has been built at all.
        partial void EditionPageSteps(string name, ref Func<PageBuild, IEnumerator<bool>> steps)
        {
            if (name == AdvancedPageName && advancedWords != null && advancedPage == null) steps = AdvancedSteps;
        }

        /// The page built as AdvancedPageBuilt builds it, in the same order, a part a step: its frame (in the page host,
        /// hidden), its list, the open feature's cards.
        private IEnumerator<bool> AdvancedSteps(PageBuild build)
        {
            build.Page = AdvancedFrame();
            yield return true;
            FillAdvancedList();
            yield return true;
            ShowAdvancedDetail();
        }

        /// The page, built the first time it is shown, as the standard pages are (PageFor) - or, begun ahead (AdvancedSteps),
        /// finished now, and what its steps held let go now that it is whole.
        private Control AdvancedPageBuilt()
        {
            PageBuild begun;
            if (pageBuilds.TryGetValue(AdvancedPageName, out begun))
            {
                pageBuilds.Remove(AdvancedPageName);
                PageBuild before = buildHolding;
                buildHolding = begun;
                try { while (begun.Steps.MoveNext()) { } }
                catch (Exception)
                {
                    LetGoBuilt(begun);
                    throw;
                }
                finally { buildHolding = before; }
                LetGoBuilt(begun);
                return advancedPage;
            }
            if (advancedPage != null) return advancedPage;
            AdvancedFrame();
            FillAdvancedList();
            ShowAdvancedDetail();
            return advancedPage;
        }

        /// The page's frame - the list's card, the column the open feature's cards go in, the buttons under them - put in
        /// the page host, hidden, with the column fitted to its width: the page before its list is filled.
        private Control AdvancedFrame()
        {
            var page = (SoftPage)Page();
            // The list's card on the page, and the open capability's cards in a column that scrolls, which keeps the
            // room for their lift itself, as a Settings section does: so the page keeps it only where the list's card
            // is, and the two cards' tops are level.
            Padding room = PageRoom();
            page.Padding = new Padding(room.Left, 0, 0, room.Bottom);

            advancedList = List(Word("page.nav", "Advanced features"),
                                Col(Word("page.col_feature", "Feature"), 220),
                                Col(Word("page.col_state", "State"), 120));
            // Its state chip in the state's own colour (DrawAdvancedCell); every other cell as every list's.
            advancedList.DrawSubItem -= DrawCell;
            advancedList.DrawSubItem += DrawAdvancedCell;
            advancedList.SelectedIndexChanged += delegate
            {
                if (advancedFilling) return;
                string chosen = SelectedAdvanced();
                if (chosen != null) OpenAdvanced(chosen);
                // Nothing chosen - a click under the rows, or the moment between one row and the next - leaves the open
                // capability chosen, once the list has finished choosing: its cards are what the buttons act on, and
                // the list says which it is.
                else if (IsHandleCreated)
                    BeginInvoke(new MethodInvoker(delegate { if (SelectedAdvanced() == null) FillAdvancedList(); }));
            };
            Control listCard = ListCard(advancedList);
            listCard.Margin = new Padding(0, room.Top, 0, 0);
            advancedListCard = listCard;

            var stack = HeldAsBuilt(new SoftStack());
            // Not docked, and as wide as its column less a scroll bar whether or not one shows (FitAdvancedStack),
            // as a Settings section is (FitSections).
            stack.Location = Point.Empty;
            stack.Anchor = AnchorStyles.Top | AnchorStyles.Left;
            stack.ColumnCount = 1;
            stack.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));
            stack.GrowStyle = TableLayoutPanelGrowStyle.AddRows;
            stack.AutoSize = true;
            stack.AutoSizeMode = AutoSizeMode.GrowAndShrink;
            stack.Font = Font;
            stack.Padding = new Padding(room.Left, room.Top, room.Right, Math.Max(0, room.Bottom - Px(Brand.PageGap)));
            advancedStack = stack;
            var scroll = HeldAsBuilt(new SoftPage());
            scroll.Dock = DockStyle.Fill;
            scroll.Margin = new Padding(0);
            scroll.Controls.Add(stack);
            scroll.Scrolls = true;
            scroll.FadeTop = room.Top;
            scroll.SizeChanged += delegate { FitAdvancedStack(); };
            advancedScroll = scroll;

            var split = HeldAsBuilt(new SoftStack());
            split.Dock = DockStyle.Fill;
            split.ColumnCount = 2;
            split.RowCount = 1;
            split.Margin = new Padding(0);
            split.ColumnStyles.Add(new ColumnStyle(SizeType.Absolute, Px(AdvancedListWidth)));
            split.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));
            split.RowStyles.Add(new RowStyle(SizeType.Percent, 100f));
            split.Controls.Add(listCard, 0, 0);
            split.Controls.Add(scroll, 1, 0);
            advancedSplit = split;
            split.SizeChanged += delegate { ShareAdvanced(); };

            // Under both, as Pending's are under its list: what can be done with the chosen row, then what can only
            // reduce what runs, for all of it - and what the last action did, in words, until the next.
            FlowLayoutPanel row = ButtonRow();
            advancedOn = MakeButton(Word("page.turn_on", "Turn on"), false, delegate { ArmAdvanced(advancedOpen, StateArmed, 0); });
            advancedWatch = MakeButton(Word("page.watch", "Watch first"), false, delegate { ArmAdvanced(advancedOpen, StateShadow, 0); });
            advancedOff = MakeButton(Word("page.turn_off", "Turn off"), false, delegate { DisarmAdvanced(advancedOpen); });
            advancedAllOff = MakeButton(Word("page.all_off", "Turn every advanced feature off"), false, delegate { AllOffAdvanced(); });
            foreach (Button button in new[] { advancedOn, advancedWatch, advancedOff, advancedAllOff })
            {
                button.Margin = Pad(0, 0, 9, 0);
                row.Controls.Add(button);
            }
            advancedNote = Note();
            row.Controls.Add(advancedNote);

            page.Controls.Add(split);
            page.Controls.Add(row);
            page.Visible = false;
            pageHost.Controls.Add(page);
            advancedPage = page;
            FitAdvancedStack();
            return page;
        }

        /// The list's column: AdvancedListWidth at the window's opening width and wider, and in a narrower window three
        /// eighths of the page, down to what its rows and headings need whole - the cards beside it are what is read,
        /// and a narrow window left them too little room for a limit's value beside its name (as Pending's
        /// explanation gives way to its list's headings).
        private void ShareAdvanced()
        {
            if (advancedSplit == null || advancedList == null || advancedListCard == null) return;
            int[] cells;
            cellWidths.TryGetValue(advancedList, out cells);
            int needed = advancedListCard.Padding.Horizontal;
            for (int i = 0; i < advancedList.Columns.Count; i++)
                needed += Math.Max(HeadingWidth(advancedList, i), cells != null && i < cells.Length ? cells[i] : 0);
            int width = Math.Max(needed, Math.Min(Px(AdvancedListWidth), advancedSplit.ClientSize.Width * 3 / 8));
            width = Math.Min(width, Px(AdvancedListWidth));
            if ((int)advancedSplit.ColumnStyles[0].Width != width) advancedSplit.ColumnStyles[0].Width = width;
        }

        /// The open capability's column as wide as it is less the scroll bar's gutter, whether or not the bar shows,
        /// so its cards are laid out again only when the window's width changes (FitSections).
        private void FitAdvancedStack()
        {
            if (advancedScroll == null || advancedStack == null) return;
            int width = advancedScroll.Width - SoftBar.Gutter;
            if (width <= Px(160)) return;
            if (advancedStack.MinimumSize.Width == width && advancedStack.MaximumSize.Width == width) return;
            // In the order that never has the minimum above the maximum.
            if (width < advancedStack.MinimumSize.Width)
            {
                advancedStack.MinimumSize = new Size(width, 0);
                advancedStack.MaximumSize = new Size(width, 0);
            }
            else
            {
                advancedStack.MaximumSize = new Size(width, 0);
                advancedStack.MinimumSize = new Size(width, 0);
            }
        }

        // ---------------------------------------------------------------- reading
        private void ReadAdvancedWords()
        {
            if (advancedAsking || (advancedWords != null && !advancedWordsCached)) return;
            advancedAsking = true;
            AdvancedCall("advanced-words", LocaleArgument(null), false, delegate(Dictionary<string, object> reply)
            {
                advancedAsking = false;
                Dictionary<string, object> result = AdvancedResult(reply);
                if (!AdvancedDone(result))
                {
                    // The words it opened with were the last answer's: this edition does not answer now, so its page goes,
                    // as a window that never had them shows none, and the next read asks again (SnapshotApplied).
                    if (advancedWordsCached) ForgetCachedAdvancedWords();
                    return;
                }
                advancedWordsCached = false;
                Dictionary<string, object> words = Map(result, "words");
                AdoptAdvancedWords(words);
                AdvancedWordsCache.Write(installRoot, AdvancedWordsKey(), words);
                ReadAdvanced(null);
            });
        }

        // v0.6.24 final: whether the words the page has are the cache's, from before this edition's own answer.
        private bool advancedWordsCached;

        /// v0.6.24 final (the live re-check 4, M2: 4 starts of 5): the tab and the page's words as this installation's
        /// edition answered them last time, before the window's first frame. The tab waited for advanced-words, which comes
        /// with the bridge's first answers; once the window's first frame came 1.5 s after its start, sooner than those, the
        /// tab row ended at Settings on the screen and the Advanced features tab joined it 0.24-0.55 s later. The words are
        /// kept for exactly what they were answered for (AdvancedWordsKey); the answer that comes is taken as it always was
        /// (ReadAdvancedWords) - its tab's words anew, the page made ready, a window reopened on it brought back to it - and
        /// kept for the next window. Nothing kept, or kept for anything else: the tab comes with the answer, as before.
        private void AdoptCachedAdvancedWords()
        {
            if (advancedWords != null || advancedTab == null) return;
            Dictionary<string, object> words = AdvancedWordsCache.Read(installRoot, AdvancedWordsKey());
            if (words == null) return;
            advancedWords = words;
            advancedWordsCached = true;
            RewordPendingButtons();
            advancedTab.Text = Word("page.nav", "Advanced features");
            advancedTab.AccessibleName = advancedTab.Text;
            if (chatTab != null) chatTab.Text = Word("page.chat.nav", "Chat");
            advancedTab.Visible = true;
            HoldTabs();
        }

        /// The cached words let go of: this edition did not answer for them.
        private void ForgetCachedAdvancedWords()
        {
            advancedWordsCached = false;
            advancedWords = null;
            if (advancedTab == null) return;
            if (currentPage == AdvancedPageName || currentPage == ChatPageName) ShowPage(PageOrder[0]);
            advancedTab.Visible = false;
            HoldTabs();
        }

        /// What this page's words are kept for: the window's own words' key (StringsCache.Key: this installation, its
        /// Interface language and Windows' languages), the language the page asks in (LocaleArgument), and a digest of
        /// every file of this edition its words are read from - its catalogs and statement.py. Null where the window's
        /// words had no key.
        private string AdvancedWordsKey()
        {
            if (openedKey == null) return null;
            try
            {
                var key = new StringBuilder(openedKey).Append("|advanced-words ").Append(LocaleArgument(null));
                string package = System.IO.Path.Combine(System.IO.Path.Combine(System.IO.Path.Combine(installRoot, "app"), "src"),
                                                        "antigravity_auto_resume_advanced");
                var files = new List<string>();
                string locales = System.IO.Path.Combine(package, "locales");
                if (System.IO.Directory.Exists(locales)) files.AddRange(System.IO.Directory.GetFiles(locales, "*.json"));
                files.Sort(StringComparer.OrdinalIgnoreCase);
                files.Add(System.IO.Path.Combine(package, "statement.py"));
                using (var sha = System.Security.Cryptography.SHA256.Create())
                    foreach (string file in files)
                        key.Append('|').Append(System.IO.Path.GetFileName(file)).Append(' ')
                           .Append(System.IO.File.Exists(file) ? Convert.ToBase64String(sha.ComputeHash(System.IO.File.ReadAllBytes(file))) : "-");
                return key.ToString();
            }
            catch (Exception) { return null; }
        }

        /// The list, and then the open capability's statement, read again; `then` once both have been shown. One read
        /// at a time: asked for during one, it is made again when that one ends, and everything waiting runs after it.
        private void ReadAdvanced(MethodInvoker then)
        {
            if (advancedWords == null) return;
            if (then != null) advancedThen.Add(then);
            if (advancedReading)
            {
                advancedReadAgain = true;
                return;
            }
            advancedReading = true;
            advancedReadAgain = false;
            AdvancedCall("advanced-list", "{}", false, delegate(Dictionary<string, object> reply)
            {
                ShowAdvancedList(AdvancedResult(reply));
                string id = advancedOpen;
                if (id == null || advancedListing == null)
                {
                    AdvancedReadDone();
                    return;
                }
                AdvancedCall("advanced-statement", LocaleArgument(id), false, delegate(Dictionary<string, object> answer)
                {
                    ShowAdvancedStatement(id, AdvancedResult(answer));
                    ReadAdvancedKept(id, AdvancedReadDone);
                });
            });
        }

        /// What the open capability keeps, read after its statement where it has any: the rules for Codex's error codes
        /// (advanced-rules) and the samples of failures nothing classified (advanced-samples); then, for every one but an
        /// action, what it would have done while watched (advanced-watch-log); and the reset rules (advanced-resets) for
        /// the two reset actions; `done` once all are shown.
        private void ReadAdvancedKept(string id, MethodInvoker done)
        {
            Dictionary<string, object> item = AdvancedItem(id);
            // The reset actions' rules (advanced-resets) last, for the two that have them - and (v0.6.15-beta) the
            // conversations kept going (advanced-keep-going) and the queued prompts (advanced-prompts), for theirs.
            if (IsResets(id))
            {
                MethodInvoker after = done;
                done = delegate { ReadResets(after); };
            }
            if (id == KeepGoingId)
            {
                MethodInvoker after = done;
                done = delegate { ReadKeepGoing(after); };
            }
            if (id == PromptQueueId)
            {
                MethodInvoker after = done;
                done = delegate { ReadPrompts(after); };
            }
            // v0.6.20: the courier's card (AdvancedCourier.cs).
            if (id == PushId)
            {
                MethodInvoker after = done;
                done = delegate { ReadCourier(after); };
            }
            // v0.6.20: the usage and token analytics' numbers (AdvancedAnalytics.cs).
            if (id == AnalyticsId)
            {
                MethodInvoker after = done;
                done = delegate { ReadAnalytics(after); };
            }
            // The models pool_switch goes on with (AdvancedModels.cs): in every state, so one can be picked before it is on.
            if (id == PoolSwitchId)
            {
                MethodInvoker after = done;
                done = delegate { ReadModels(after); };
            }
            // v0.6.20: the account signed in (AdvancedAccount.cs) - asked only while the capability is on or watched, so
            // off, Codex is not asked which account is signed in.
            if (id == AccountId && Standing(item))
            {
                MethodInvoker after = done;
                done = delegate { ReadAccount(after); };
            }
            // v0.6.20: the conversations running now and the tasks the power action waits for (AdvancedPowerTasks.cs) -
            // asked only while the capability is on or watched.
            if (id == PowerTasksId && Standing(item))
            {
                MethodInvoker after = done;
                done = delegate { ReadPowerTasks(after); };
            }
            // v0.6.22: this PC's name and folder (AdvancedFleet.cs) - off, the answer is the state's alone: no folder is touched.
            if (id == FleetId)
            {
                MethodInvoker after = done;
                done = delegate { ReadFleet(after); };
            }
            // v0.6.23: the Python version card (AdvancedPythons.cs) - this PC alone is read; python.org only on a press.
            if (id == PythonId && Standing(item))
            {
                MethodInvoker after = done;
                done = delegate { ReadPython(after); };
            }
            // v0.6.22: the saved accounts of the automatic account switch (AdvancedAccounts.cs) - asked in every state, and
            // on account_switch's column too, so a saved sign-in can be deleted while the switch is off or hidden.
            if (id == AccountsId || id == AccountId)
            {
                MethodInvoker after = done;
                done = delegate { ReadAccounts(after); };
            }
            // v0.6.22: the loopback API's address and token (AdvancedRemote.cs) - asked only while it is on or watched.
            if (id == ApiId && Standing(item))
            {
                MethodInvoker after = done;
                done = delegate { ReadApi(after); };
            }
            // v0.6.22: Telegram's paired chat (AdvancedRemote.cs) - asked only while it is on or watched.
            if (id == TelegramId && Standing(item))
            {
                MethodInvoker after = done;
                done = delegate { ReadTelegram(after); };
            }
            // v0.6.16-beta.4: the wrap-up's own wordings (AdvancedUsage.cs).
            if (id == WrapUpId)
            {
                MethodInvoker after = done;
                done = delegate { ReadWordings(after); };
            }
            bool rules = Equals(Get(item, "rules_editor"), true), samples = Equals(Get(item, "samples"), true);
            MethodInvoker readWatch = delegate
            {
                if (IsAction(item))
                {
                    done();
                    return;
                }
                AdvancedCall("advanced-watch-log", WatchArgument(id), false, delegate(Dictionary<string, object> reply)
                {
                    Dictionary<string, object> result = AdvancedResult(reply);
                    advancedWatchLog[id] = AdvancedDone(result) ? result : null;
                    ShowAdvancedDetail();
                    done();
                });
            };
            MethodInvoker readSamples = delegate
            {
                if (!samples)
                {
                    readWatch();
                    return;
                }
                AdvancedCall("advanced-samples", "{}", false, delegate(Dictionary<string, object> reply)
                {
                    Dictionary<string, object> result = AdvancedResult(reply);
                    advancedSamples = AdvancedDone(result) ? result : null;
                    ShowAdvancedDetail();
                    readWatch();
                });
            };
            if (!rules)
            {
                readSamples();
                return;
            }
            AdvancedCall("advanced-rules", "{}", false, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                advancedRules = AdvancedDone(result) ? result : null;
                ShowAdvancedDetail();
                readSamples();
            });
        }

        private void AdvancedReadDone()
        {
            advancedReading = false;
            if (advancedReadAgain)
            {
                ReadAdvanced(null);
                return;
            }
            var waiting = new List<MethodInvoker>(advancedThen);
            advancedThen.Clear();
            foreach (MethodInvoker next in waiting) next();
        }

        /// A list as advanced-list answers it, or null where it could not be read: shown, with the first capability
        /// open when none is.
        private void ShowAdvancedList(Dictionary<string, object> result)
        {
            bool read = AdvancedDone(result) && Items(result, "capabilities") != null;
            advancedListing = read ? result : null;
            if (read && AdvancedItem(advancedOpen) == null)
            {
                // The one the command line asked for (`--capability=`), where the list has it; the first otherwise.
                advancedOpen = AdvancedItem(askedCapability) != null ? askedCapability : null;
                askedCapability = null;
                foreach (object entry in advancedOpen != null ? new List<object>() : Items(result, "capabilities"))
                {
                    advancedOpen = Str(entry as Dictionary<string, object>, "id");
                    if (advancedOpen != null) break;
                }
            }
            FillAdvancedList();
            ShowAdvancedDetail();
            // v0.6.19 (#50): Pending's tabs follow whether the prompt queue stands (AdvancedSchedule.cs).
            ScheduleListingApplied();
            // v0.6.22: the status feed's one reading when the window opens (AdvancedCourier.cs).
            FeedListingApplied();
        }

        /// A statement as advanced-statement answers it; one that could not be read is none, and nothing can be turned
        /// on or watched from a statement nobody has read.
        private void ShowAdvancedStatement(string id, Dictionary<string, object> result)
        {
            if (AdvancedDone(result) && Str(result, "capability") == id)
            {
                advancedStatements[id] = result;
                advancedUnread.Remove(id);
            }
            else
            {
                advancedStatements.Remove(id);
                advancedUnread.Add(id);
            }
            ShowAdvancedDetail();
        }

        /// The capability the list holds under `id`, as last read, or null.
        private Dictionary<string, object> AdvancedItem(string id)
        {
            if (id == null) return null;
            foreach (object entry in Items(advancedListing, "capabilities") ?? new List<object>())
            {
                var item = entry as Dictionary<string, object>;
                if (Str(item, "id") == id) return item;
            }
            return null;
        }

        private Dictionary<string, object> AdvancedStatement(string id)
        {
            Dictionary<string, object> statement;
            return id != null && advancedStatements.TryGetValue(id, out statement) ? statement : null;
        }

        private string SelectedAdvanced()
        {
            if (advancedList == null || advancedList.SelectedItems.Count == 0) return null;
            return Str(advancedList.SelectedItems[0].Tag as Dictionary<string, object>, "id");
        }

        private void OpenAdvanced(string id)
        {
            if (id == null || id == advancedOpen) return;
            advancedOpen = id;
            ShowAdvancedDetail();
            if (!Offline) ReadAdvanced(null);
        }

        // ---------------------------------------------------------------- the list
        /// Every capability in the order advanced-list answers (registry.SHOWN_ORDER), one row each: its name, and its
        /// state in a chip. Rows are only rewritten where they changed, so the selection and the focus stay where the person left them.
        private void FillAdvancedList()
        {
            UpdateChatTab();
            if (advancedList == null) return;
            var rows = new List<Dictionary<string, object>>();
            foreach (object entry in Items(advancedListing, "capabilities") ?? new List<object>())
            {
                var row = entry as Dictionary<string, object>;
                if (row != null && Str(row, "id") != null) rows.Add(row);
            }
            advancedFilling = true;
            try
            {
                bool same = advancedList.Items.Count == rows.Count;
                bool measure = advancedMeasuredFont != advancedList.Font || !cellWidths.ContainsKey(advancedList);
                for (int i = 0; same && i < rows.Count; i++)
                    same = Str(advancedList.Items[i].Tag as Dictionary<string, object>, "id") == Str(rows[i], "id");
                if (!same)
                {
                    advancedList.BeginUpdate();
                    advancedList.Items.Clear();
                    foreach (var row in rows)
                    {
                        var item = new ListViewItem(AdvancedName(Str(row, "id")));
                        item.SubItems.Add(ListState(row));
                        item.Tag = row;
                        advancedList.Items.Add(item);
                    }
                    advancedList.EndUpdate();
                    measure = true;
                }
                else
                {
                    for (int i = 0; i < rows.Count; i++)
                    {
                        ListViewItem item = advancedList.Items[i];
                        item.Tag = rows[i];
                        string state = ListState(rows[i]);
                        if (item.SubItems[1].Text == state) continue;
                        item.SubItems[1].Text = state;
                        measure = true;
                    }
                    advancedList.Invalidate();
                }
                foreach (ListViewItem item in advancedList.Items)
                {
                    bool open = Str(item.Tag as Dictionary<string, object>, "id") == advancedOpen;
                    if (item.Selected != open) item.Selected = open;
                    if (open && advancedList.FocusedItem == null) item.Focused = true;
                }
                // The same rows in the same words measure the same widths: measured again only when one changed.
                if (measure)
                {
                    MeasureCells(advancedList);
                    advancedMeasuredFont = advancedList.Font;
                    advancedMeasures++;
                }
            }
            finally
            {
                advancedFilling = false;
            }
            ShareAdvanced();
        }

        /// A row's cell as every list's (DrawCell), but the state's chip in the state's own colour.
        private void DrawAdvancedCell(object sender, DrawListViewSubItemEventArgs e)
        {
            var row = e.Item.Tag as Dictionary<string, object>;
            if (e.ColumnIndex != 1 || row == null)
            {
                DrawCell(sender, e);
                return;
            }
            var list = (ListView)sender;
            bool selected = e.Item.Selected;
            Color back = !selected ? Card : Palette.Contrast ? Palette.AccentSoft : Palette.Inset;
            e.Graphics.FillRectangle(Soft.Fill(back), e.Bounds);
            e.Graphics.FillRectangle(Soft.Fill(Line), e.Bounds.Left, e.Bounds.Bottom - Soft.Hairline, e.Bounds.Width, Soft.Hairline);
            var cell = new Rectangle(e.Bounds.X + Px(10), e.Bounds.Y, Math.Max(0, e.Bounds.Width - Px(14)), e.Bounds.Height);
            Color tone = Palette.Contrast && selected ? SystemColors.HighlightText : StateTone(Str(row, "state"));
            Soft.Chip(e.Graphics, cell, e.SubItem == null ? "" : e.SubItem.Text, list.Font, tone, back);
        }

        // ---------------------------------------------------------------- the open capability
        /// What bounds an action other than the report, in its Limits card: each its own sentence, or null where it has
        /// none to state. (Until v0.6.23 every action showed Longer reset messages' sentence, python_choice's included.)
        private string ActionLimits(string id)
        {
            if (id == "long_reset_message")
                return Word("page.long_limits",
                    "It sends nothing itself. While it is on, a message at a reset may be as long as one continuation can be, " +
                    "not only {n} characters. Many double quotes or emoji make it a little less, and a message that does not " +
                    "fit is refused when you write it.",
                    "n", 2000);
            if (id == PythonId)
                return Word("page.python.limits",
                    "It sends nothing to Antigravity, so it has no sending limits. It reads python.org only when you press a button, and keeps at most one chosen Python beside the bundled one.");
            return null;
        }

        /// The open capability's cards, built again only when what they show changed.
        private void ShowAdvancedDetail()
        {
            if (advancedStack == null) return;
            Dictionary<string, object> item = AdvancedItem(advancedOpen);
            Dictionary<string, object> statement = item == null ? null : AdvancedStatement(advancedOpen);
            string shown = (advancedListing == null ? "unread" : "read") + "|" + AdvancedWritten(item) + "|" +
                           AdvancedWritten(statement) + "|" + (advancedUnread.Contains(advancedOpen ?? "") ? "unreadable" : "") + "|" +
                           AdvancedWritten(Get(advancedListing, "policy")) + "|" +
                           AdvancedWritten(Get(advancedListing, "global_hourly")) + "|" +
                           (Equals(Get(item, "rules_editor"), true) ? AdvancedWritten(advancedRules) : "") + "|" +
                           (Equals(Get(item, "samples"), true) ? AdvancedWritten(advancedSamples) : "") + "|" +
                           WatchShown(advancedOpen) + "|" +
                           KeptShown(item) + "|" +
                           (IsReport(item) ? ReportShown() : "") + "|" +
                           ResetsShown(item) + "|" + KeepGoingShown(item) + "|" + QueueShown(item) + "|" +
                           WordingsShown(item) + "|" + RunsShown(item) + "|" + CourierShown(item) + "|" + AnalyticsShown(item)
                           + "|" + ModelsShown(item)
                           + "|" + AnchorShownText(item) + "|" + AccountShown(item) + "|" + PowerTasksShown(item) + "|" + AccountsShown(item)
                           + "|" + RemoteShown(item) + "|" + FleetCardShown(item) + "|" + PythonShown(item);
            if (shown == advancedShown)
            {
                UpdateAdvancedButtons();
                return;
            }
            advancedShown = shown;
            bool focused = advancedStack.ContainsFocus;
            string reportFocus = focused ? ReportFocus() : null, resetFocus = focused ? ResetFocus() : null;
            // v0.6.23: the Python version card, rebuilt with each read of a running download, keeps the keyboard's place.
            List<int> pythonPlace = focused && advancedOpen == PythonId ? PlaceOf(advancedStack, FocusedControl()) : null;
            advancedStack.SuspendLayout();
            var old = new List<Control>();
            foreach (Control control in advancedStack.Controls) old.Add(control);
            advancedStack.Controls.Clear();
            foreach (Control control in old) control.Dispose();
            advancedStack.RowStyles.Clear();
            advancedHourly = null;
            advancedChoices.Clear();
            advancedSwitches.Clear();
            ForgetCustomEntries();
            ruleRemoves.Clear();
            ruleTag = ruleFrom = ruleTo = null;
            ruleKind = ruleSampled = null;
            ruleAdd = null;
            keepOnButton = sendAgainButton = letGoButton = null;
            sendNowButtons.Clear();
            ForgetReportCard();
            ForgetResetCard();
            ForgetKeepGoingCard();
            ForgetCourierCard();
            ForgetAnalyticsCard();
            ForgetModelsCard();
            ForgetQueueCard();
            ForgetPowerTasksCard();
            ForgetAccountsCard();
            ForgetFleetCard();
            ForgetPythonCard();
            ForgetRemoteCard();
            if (item == null)
            {
                TableLayoutPanel card = NewGroup(Word("page.nav", "Advanced features"), advancedStack);
                card.Controls.Add(HelpText(advancedListing == null ? Word("page.unavailable", "The advanced features cannot be read right now.")
                                                                    : Word("page.choose", "Choose a feature to read what it does.")));
            }
            else BuildAdvancedCards(item, statement);
            advancedStack.ResumeLayout(true);
            if (advancedScroll != null) advancedScroll.PerformLayout();
            UpdateAdvancedButtons();
            // A limit that was being chosen is gone with the cards it was on: the keyboard goes back to the list - or,
            // in the report's card or a reset form, to the box or button it was on, where that is still there to take it;
            // on the Python version card, to the control in the same place of the cards as built again.
            if (focused && !FocusReport(reportFocus) && !FocusResets(resetFocus) && !FocusPlace(pythonPlace) &&
                advancedList != null && advancedList.CanFocus)
                advancedList.Focus();
        }

        private void BuildAdvancedCards(Dictionary<string, object> item, Dictionary<string, object> statement)
        {
            string id = Str(item, "id");
            // Its name and where it stands; what an administrator refuses of it; and what its statement warns of now.
            TableLayoutPanel head = NewGroup(AdvancedName(id), advancedStack);
            TableLayoutPanel facts = Facts(head);
            Fact(facts, Word("page.col_state", "State")).Text = ListState(item);
            // v0.6.20: the reset window_anchor's last start fixed, right under where it stands (AdvancedAnchor.cs).
            BuildAnchorLine(item, head);
            // That it turned itself off, and why, where it did - a tripwire, or a new version of Codex - in the accent, as
            // what a policy refuses is: a person who turned it on finds it off, and is told it was not someone else. Right
            // under where it stands, before Keep it on, which (v0.6.16-beta.4) an off capability is offered too.
            string tripped = TrippedText(item);
            if (tripped != null)
            {
                Label line = HelpText(tripped);
                line.ForeColor = Accent;
                line.Margin = Pad(0, Brand.SpaceS, 0, 0);
                head.Controls.Add(line);
            }
            // v0.6.16-beta.3: whether it is kept on, right under where it stands (AdvancedKeepOn.cs); the owner found it too
            // far down the page, under its statement and its limits.
            BuildKeepOn(item, head);
            // What a kept-on capability noted in place of turning itself off (K8), in the accent beside it: turning it on
            // again is how the person confirms again.
            string kept = KeptText(item);
            if (kept != null)
            {
                Label line = HelpText(kept);
                line.ForeColor = Accent;
                line.Margin = Pad(0, Brand.SpaceS, 0, 0);
                head.Controls.Add(line);
            }
            // What an administrator's policy refuses, in the accent, as Diagnostics says what needs noticing under its facts
            // (diagUpgrade, diagPlugin). Lines rather than callouts: a callout holds each of its words whole, and this
            // column is narrower than the compatibility card's, where a sentence of Japanese - one word to it - fits.
            string refused = PolicyRefusal(id);
            if (refused != null)
            {
                Label line = HelpText(refused);
                line.ForeColor = Accent;
                line.Margin = Pad(0, Brand.SpaceS, 0, 0);
                head.Controls.Add(line);
            }
            // v0.6.22: how it stands on this Codex (autocheck.grade), above the warnings: measured by a person, or checked
            // automatically, in words that tell the two apart.
            string checkLine = CheckLine(statement);
            if (checkLine != null)
            {
                Label line = HelpText(checkLine);
                line.ForeColor = Ink;
                line.Margin = Pad(0, Brand.SpaceS, 0, 4);
                head.Controls.Add(line);
            }
            // Each warning under their title, as a field of the statement is under its own, and the note that none of
            // them stops the person under them.
            Dictionary<string, object> warnings = Map(statement, "warnings");
            List<object> said = Items(warnings, "items");
            if (said != null && said.Count > 0)
            {
                head.Controls.Add(Caption(Str(warnings, "title") ?? "Warnings"));
                foreach (object entry in said)
                {
                    var warning = entry as Dictionary<string, object>;
                    string text = Str(warning, "text") ?? Str(warning, "warning");
                    if (string.IsNullOrEmpty(text)) continue;
                    Label line = HelpText(text);
                    line.ForeColor = Ink;
                    line.Margin = Pad(0, 2, 0, 4);
                    head.Controls.Add(line);
                }
                string note = Str(warnings, "note");
                if (!string.IsNullOrEmpty(note)) head.Controls.Add(HelpText(note));
            }

            // Its statement: the five fields, each under its title, in the person's language - the standards it departs
            // from among them, glossed in words. One that could not be read says so where it would be: it is why Turn on
            // and Watch first cannot be pressed.
            if (statement == null && advancedUnread.Contains(id))
            {
                TableLayoutPanel about = NewGroup(Word("page.about", "About this feature"), advancedStack);
                about.Controls.Add(HelpText(Word("page.statement_unavailable",
                    "What this feature does cannot be read right now, so it cannot be turned on or watched.")));
            }
            if (statement != null)
            {
                TableLayoutPanel about = NewGroup(Word("page.about", "About this feature"), advancedStack);
                bool first = true;
                foreach (object entry in Items(statement, "fields") ?? new List<object>())
                {
                    var field = entry as Dictionary<string, object>;
                    string title = Str(field, "title"), text = Str(field, "text");
                    if (string.IsNullOrEmpty(text)) continue;
                    Label caption = Caption(title ?? "");
                    if (first) caption.Margin = Pad(0, 0, 0, 4);
                    first = false;
                    Label body = HelpText(text);
                    body.ForeColor = Ink;
                    about.Controls.Add(caption);
                    about.Controls.Add(body);
                }
                // v0.1.2: with another capability on that changes what this one does, one line for each (pairs.py).
                foreach (object interaction in Items(item, "interaction_keys") ?? new List<object>())
                {
                    string together = interaction is string ? Word((string)interaction, "") : "";
                    if (together.Length > 0) about.Controls.Add(HelpText(together));
                }
                // v0.6.16-beta.3: what it needs on (registry.CapabilityDef.requires), which turning it on turns on too.
                string needs = NamesOf(Items(item, "requires"));
                if (needs.Length > 0) about.Controls.Add(HelpText(Word("page.requires", "Needs: {names}", "names", needs)));
                // v0.6.20 (the owner, 2026-10-29): its before and after, drawn by this window from sample data
                // (AdvancedExamples.cs) - the last thing in the card, in one place for every capability.
                BuildExampleButton(about, id);
            }
            else exampleButton = null;

            // The report's card - what a person starts it doing - under its statement (AdvancedReport.cs).
            if (IsReport(item)) BuildReportCard(item);

            // Its limits, and the one a person may set for every capability together: lower, never above the registry's.
            // An action has no ceilings of its own: it sends nothing to Codex, and says what bounds it instead, each in its
            // own words (ActionLimits).
            TableLayoutPanel limits = NewGroup(Word("page.limits", "Limits"), advancedStack);
            if (IsReport(item))
                limits.Controls.Add(HelpText(Word("page.action_limits",
                    "It sends nothing to Antigravity. A report goes to GitHub only when you type send, and the project takes one report per GitHub login for each Antigravity version.")));
            else if (IsAction(item))
            {
                string bounds = ActionLimits(Str(item, "id"));
                if (bounds != null) limits.Controls.Add(HelpText(bounds));
            }
            else if (Str(item, "id") == "usage_pause")
                // It sends nothing, so the day's numbers never bind it; what does is said instead.
                limits.Controls.Add(HelpText(Word("page.pause_limits",
                    "It sends nothing itself, so no daily limit applies to it. A window it holds is let go when it resets.")));
            else
            {
                TableLayoutPanel numbers = Facts(limits);
                Dictionary<string, object> ceilings = Map(item, "ceilings");
                Fact(numbers, Word("page.per_day", "Sends a day, all conversations together")).Text = CeilingText(Get(ceilings, "per_day"));
                Fact(numbers, Word("page.per_conversation", "Sends a day in any one conversation")).Text = CeilingText(Get(ceilings, "per_conversation"));
                if (Equals(Get(item, "sends"), false))
                    limits.Controls.Add(HelpText(Word("page.nominal", "It sends nothing itself, so these limits never come into play.")));
            }
            advancedHourly = HourlyNumber();
            limits.Controls.Add(NewRow(Word("page.hourly", "Sends an hour, all advanced features together"), advancedHourly));
            limits.Controls.Add(HelpText(Word("page.hourly_note", "You can lower this limit. It never goes above {n}.", "n", HourlyMost())));

            // Under its limits (v0.6.14): Send now's waiting recoveries. Keep it on is in the head card (v0.6.16-beta.3).
            BuildSendNow(item);
            // The turns run here now, each with its Stop (v0.6.16-beta.4, AdvancedRuns.cs), and the button to the Chat page
            // (v0.6.19, AdvancedChat.cs: the chat is a page of its own).
            BuildRuns(item);
            BuildChatLink(item);
            // The reset actions' rules and the form they are added with (AdvancedResets.cs); the conversations kept going
            // and the queued prompts (v0.6.15-beta) - each while its capability is on or, from v0.6.16-beta.3, watched.
            BuildResets(item);
            BuildKeepGoing(item);
            // v0.6.20: where notices go and which (AdvancedCourier.cs).
            BuildCourier(item);
            BuildQueue(item);
            // v0.6.20: the usage and token analytics' pace and tokens, and Save as CSV... (AdvancedAnalytics.cs).
            BuildAnalytics(item);
            // The models gone on with when a quota is used up (AdvancedModels.cs).
            BuildModels(item);
            // v0.6.20: the Codex account signed in, and how to switch it (AdvancedAccount.cs).
            BuildAccount(item);
            // v0.6.20: the tasks the power action waits for, or the form they are picked with (AdvancedPowerTasks.cs).
            BuildPowerTasks(item);
            // v0.6.22: the saved accounts the automatic switch moves between, and their buttons (AdvancedAccounts.cs).
            BuildAccounts(item);
            // v0.6.22: this PC's name and folder among the person's PCs (AdvancedFleet.cs).
            BuildFleet(item);
            // v0.6.23: which Python this runs on (AdvancedPythons.cs).
            BuildPython(item);
            // v0.6.22: the loopback API's address and token (AdvancedRemote.cs).
            BuildRemote(item);

            // Its own choices, the rules a person writes for Codex's error codes and the samples of what nothing classified,
            // each only for a capability that has them - the last two once they have been read.
            // v0.6.20: less push_notices' channel and event switches, which the courier's card shows (AdvancedCourier.cs).
            List<object> options = WithoutCourierChoices(Items(item, "options"));
            if (options != null && options.Count > 0) BuildAdvancedChoices(id, options);
            if (Equals(Get(item, "rules_editor"), true) && advancedRules != null) BuildAdvancedRules();
            if (Equals(Get(item, "samples"), true) && advancedSamples != null) BuildAdvancedSamples();

            // Last, what it would have done while watched (AdvancedWatch.cs): after every other card, so it moves none.
            BuildAdvancedWatch(item);
        }

        // ---------------------------------------------------------------- choices, rules and samples
        /// A capability's own choices (registry.Option), one drop-down each at what the list says it is now - or, for an
        /// on/off choice, the switch every on-or-off setting of the window is; a choice made is sent at once
        /// (advanced-option), with the generation the page read.
        private void BuildAdvancedChoices(string id, List<object> options)
        {
            TableLayoutPanel card = NewGroup(Word("page.options", "Choices"), advancedStack);
            foreach (object entry in options)
            {
                var option = entry as Dictionary<string, object>;
                string key = Str(option, "key");
                if (key == null) continue;
                if (IsSwitchChoice(key))
                {
                    // v0.6.20-beta.4: Start right after a reset reads as on where the list carries no value for it (AdvancedAnchor.cs).
                    BuildAdvancedSwitch(id, key, key == "anchor_after_reset" ? AnchorAfterResetOn(option)
                                                                            : Whole(Get(option, "value")) == SwitchOn, card);
                    continue;
                }
                var combo = new SoftCombo();
                combo.Width = Px(key == "pool_return_mode" ? 230 : 160);
                IgnoreWheel(combo);
                int value = Whole(Get(option, "value")), index = -1;
                choiceFilling = true;
                try
                {
                    foreach (object choice in Items(option, "choices") ?? new List<object>())
                    {
                        int number = Whole(choice);
                        if (number == value) index = combo.Items.Count;
                        combo.Items.Add(new Choice(number.ToString(CultureInfo.InvariantCulture), OptionText(key, number)));
                    }
                    // v0.6.16-beta.4 (f): a number of one's own beside the presets - shown as it is where it is one - and
                    // Custom... last, which opens the Settings page's dialog for one (v0.6.16 final, AdvancedUsage.cs).
                    if (CustomRange(option) != null)
                    {
                        if (index < 0 && value > 0)
                        {
                            index = combo.Items.Count;
                            combo.Items.Add(new Choice(value.ToString(CultureInfo.InvariantCulture), OptionText(key, value)));
                        }
                        combo.Items.Add(new Choice(CustomChoice, Word("page.option.custom", "Custom...")));
                    }
                    if (index >= 0) combo.SelectedIndex = index;
                }
                finally
                {
                    choiceFilling = false;
                }
                string label = Word("page.option." + key, key);
                combo.AccessibleName = label;
                combo.Tag = key;
                SoftCombo chosen = combo;
                combo.SelectionChangeCommitted += delegate { SetAdvancedOption(id, key, chosen); };
                card.Controls.Add(NewRow(label, combo));
                advancedChoices.Add(combo);
                WatchCustom(id, key, label, CustomRange(option), Items(option, "choices"), combo);
            }
            // v0.6.16 final: a capability with both its windows switched off says it acts on neither (AdvancedUsage.cs).
            BuildNoWindowNote(options, card);
            // v0.6.16-beta.4: the wrap-up's Custom wording, under its drop-downs (AdvancedUsage.cs).
            BuildWordings(id, options, card);
        }

        // A switch's two values (registry SWITCH: 1 on, 2 off).
        private const int SwitchOn = 1, SwitchOff = 2;

        /// Whether a choice is on or off (registry SWITCH): Include the reset time, Continue after the reset, and each window
        /// acted on or not.
        private static bool IsSwitchChoice(string key)
        {
            // v0.6.19 (#50): and open_to_send's Also start Codex; v0.6.20: window_anchor's Start right after a reset.
            return key == "wrap_reset_time" || key == "wrap_after_reset" || key == "open_start_codex" ||
                   key == "anchor_after_reset" ||
                   key.StartsWith("window_", StringComparison.Ordinal);
        }

        /// An on/off choice as the Dashboard's own switch (NewCheck, as Settings draws its switches), in the row a drop-down
        /// stood in - its label at the left, the switch where the drop-down's right edge was. It moves only once the change
        /// is taken: a press sends the other value, and the page, read again, draws what holds (AutoCheck off, as the power
        /// action's switch is). A CheckButton, so the keyboard's Space and UI Automation's Toggle press it too.
        private void BuildAdvancedSwitch(string id, string key, bool on, TableLayoutPanel card)
        {
            string label = Word("page.option." + key, key);
            var toggle = (SoftCheck)NewCheck("", on, false);
            toggle.AutoCheck = false;
            toggle.AutoSize = false;
            toggle.Size = new Size(Px(Brand.SwitchWidth), toggle.GetPreferredSize(Size.Empty).Height);
            toggle.AccessibleName = label;
            toggle.Tag = key;
            SoftCheck pressed = toggle;
            toggle.Click += delegate { SwitchAdvancedOption(id, key, pressed); };
            card.Controls.Add(NewRow(label, toggle));
            advancedSwitches.Add(toggle);
        }

        /// A switch pressed: the other value sent, as a drop-down's choice is (SetAdvancedOptionValue).
        private void SwitchAdvancedOption(string id, string key, CheckBox toggle)
        {
            if (choiceFilling || advancedListing == null || busy > 0) return;
            int other = toggle.Checked ? SwitchOff : SwitchOn;
            SetAdvancedOptionValue(id, key, other.ToString(CultureInfo.InvariantCulture));
        }

        /// One value of a choice as the drop-down shows it: hours with their unit, a count as a number.
        private string OptionText(string key, int value)
        {
            if (key == "ceiling_hours") return Word("page.option.hours", "{n} h", "n", value);
            // v0.6.20: window_anchor's times of day, Off or HH:MM (AdvancedAnchor.cs).
            if (IsAnchorTime(key)) return AnchorTimeText(value);
            // v0.6.16-beta.3 (issue #29): the meter's spacing, a stage's percentage, the wrap-up's wording.
            if (key == "poll_minutes" || key == "open_idle_minutes" || key == "feed_minutes") return Word("page.option.minutes", "{n} min", "n", value);
            if (key == "wrap_style")
                return Word("page.option.style." + value.ToString(CultureInfo.InvariantCulture),
                            value == 1 ? "Short" : value == 3 ? "Detailed" : value == 4 ? "With the numbers" :
                            value == 5 ? "Custom" : "Standard");
            if (key == "pool_return_mode")
                return value == 2 ? Word("page.option.pool_return_mode.2", "Stay on the model picked here")
                                  : Word("page.option.pool_return_mode.1", "Go back to the first model");
            if (key == "pool_min_percent" || key.StartsWith("warn_", StringComparison.Ordinal) || key.StartsWith("wrap_", StringComparison.Ordinal) ||
                key.StartsWith("pause_", StringComparison.Ordinal) || key.StartsWith("stop_words_", StringComparison.Ordinal))
                return Word("page.option.percent", "{n}%", "n", value);
            return value.ToString(CultureInfo.CurrentCulture);
        }

        private void SetAdvancedOption(string id, string key, SoftCombo combo)
        {
            var choice = combo.SelectedItem as Choice;
            if (choiceFilling || choice == null) return;
            if (choice.Value == CustomChoice)
            {
                OpenCustom(key, combo);                          // (f): the number is asked for in its dialog
                return;
            }
            if (advancedListing == null || busy > 0) return;
            SetAdvancedOptionValue(id, key, choice.Value);
        }

        /// One choice sent as `value` - a preset, or (v0.6.16-beta.4) a number of one's own - against the generation the page
        /// read; the drop-down then shows what holds.
        private void SetAdvancedOptionValue(string id, string key, string value)
        {
            string argument = "{\"capability\":" + Json.Escape(id) + ",\"key\":" + Json.Escape(key) + ",\"value\":" + value +
                              ",\"generation\":" + AdvancedGeneration() + "}";
            string name = AdvancedName(id);
            AdvancedCall("advanced-option", argument, true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                // The drop-down shows what holds after, whatever it was left on.
                advancedShown = null;
                if (AdvancedDone(result))
                    SetNote(advancedNote, Str(result, "warning") == "stop_before_words"
                        // v0.6.16-beta.4 (j): taken, and said what it may do - never refused.
                        ? Word("page.warn.stop_before_words", "Saved. The forced stop is below the stop the wrap-up's words ask for, so it may stop Codex before Codex stops itself.")
                        : Word("page.done.option", "{name} uses this from now on.", "name", name));
                ReadAdvanced(null);
                if (!AdvancedDone(result)) TellAdvanced(KeptRefusal(Str(result, "refusal")));
            });
        }

        /// The rules, oldest first: each one's code, status numbers, kind and what it did in 30 days, with a button that
        /// removes it; then, while there is room for one, a new rule's code - typed, or taken from the codes the samples
        /// saw - its status numbers, if any, and its kind, in core's words for the kinds.
        private void BuildAdvancedRules()
        {
            TableLayoutPanel card = NewGroup(Word("page.rules", "Rules"), advancedStack);
            List<object> rules = Items(advancedRules, "rules") ?? new List<object>();
            if (rules.Count == 0) card.Controls.Add(HelpText(Word("page.rules.none", "No rules yet.")));
            foreach (object entry in rules)
            {
                var rule = entry as Dictionary<string, object>;
                if (rule == null) continue;
                Label line = HelpText(RuleText(rule));
                line.ForeColor = Ink;
                line.Margin = Pad(0, 6, 0, 2);
                card.Controls.Add(line);
                if (Equals(Get(rule, "known"), true))
                {
                    Label known = HelpText(Word("page.rule.known", "The product knows this code now, so the rule no longer applies."));
                    known.ForeColor = Accent;
                    known.Margin = Pad(0, 0, 0, 2);
                    card.Controls.Add(known);
                }
                int id = Whole(Get(rule, "rule"));
                Button remove = MakeButton(Word("page.rule.remove", "Remove"), false, delegate { RemoveAdvancedRule(id); });
                remove.Tag = (double)id;
                remove.AccessibleName = Word("page.rule.remove", "Remove") + " " + (Str(rule, "tag") ?? "");
                remove.Anchor = AnchorStyles.Left | AnchorStyles.Top;
                remove.Margin = Pad(0, 2, 0, 8);
                card.Controls.Add(remove);
                ruleRemoves.Add(remove);
            }
            if (rules.Count >= Math.Max(1, Whole(Get(advancedRules, "limit"))))
            {
                card.Controls.Add(HelpText(Word("page.rules.full", "There are ten rules. Remove one to add another.")));
                return;
            }
            card.Controls.Add(Caption(Word("page.rule.add", "Add rule")));
            string code = Word("page.rule.code", "Codex error code");
            ruleTag = OneLine(code, 200, 64);
            card.Controls.Add(NewRow(code, ruleTag));
            List<object> tags = Items(advancedRules, "tags") ?? new List<object>();
            if (tags.Count > 0)
            {
                string seen = Word("page.rule.sampled", "Seen in the samples");
                var sampled = new SoftCombo();
                sampled.Width = Px(200);
                IgnoreWheel(sampled);
                foreach (object tag in tags)
                    if (tag is string) sampled.Items.Add(new Choice((string)tag, (string)tag));
                sampled.AccessibleName = seen;
                SoftCombo chosen = sampled;
                sampled.SelectionChangeCommitted += delegate
                {
                    var choice = chosen.SelectedItem as Choice;
                    if (choice != null && ruleTag != null) ruleTag.Box.Text = choice.Value;
                };
                card.Controls.Add(NewRow(seen, sampled));
                ruleSampled = sampled;
            }
            string status = Word("page.rule.status", "Status numbers (optional)");
            ruleFrom = OneLine(status, 60, 3);
            ruleTo = OneLine(status, 60, 3);
            card.Controls.Add(NewRow(status, StatusPair(ruleFrom, ruleTo)));
            string kind = Word("page.rule.kind", "Treat as");
            ruleKind = new SoftCombo();
            ruleKind.Width = Px(200);
            IgnoreWheel(ruleKind);
            foreach (string each in RuleKinds) ruleKind.Items.Add(new Choice(each, S("reason." + each, each)));
            ruleKind.SelectedIndex = 0;
            ruleKind.AccessibleName = kind;
            card.Controls.Add(NewRow(kind, ruleKind));
            ruleAdd = MakeButton(Word("page.rule.add", "Add rule"), false, delegate { AddAdvancedRule(); });
            ruleAdd.Anchor = AnchorStyles.Left | AnchorStyles.Top;
            ruleAdd.Margin = Pad(0, 6, 0, 0);
            card.Controls.Add(ruleAdd);
        }

        /// One rule in words: its code, its status numbers or any, its kind in core's words, and its uses in 30 days.
        private string RuleText(Dictionary<string, object> rule)
        {
            object from = Get(rule, "status_from"), to = Get(rule, "status_to");
            string statuses = from is double && to is double
                ? Whole(from).ToString(CultureInfo.InvariantCulture) + "\u2013" + Whole(to).ToString(CultureInfo.InvariantCulture)
                : Word("page.rule.any_status", "any status");
            string category = Str(rule, "category") ?? "";
            return (Str(rule, "tag") ?? "") + " \u00b7 " + statuses + " \u00b7 " + S("reason." + category, category) + " \u00b7 " +
                   Word("page.rule.hits", "Used in 30 days") + ": " + Whole(Get(rule, "hits")).ToString(CultureInfo.CurrentCulture);
        }

        /// A one-line text box in a well, a field high, as the log's search box is.
        private SoftTextArea OneLine(string name, int width, int length)
        {
            var box = new SoftTextArea();
            box.Font = Font;
            box.Box.Font = Font;
            box.OneLine = true;                 // issue #34: the line centred, never cut off
            box.Box.MaxLength = length;
            box.Box.AccessibleName = name;
            box.Width = Px(width);
            box.Height = SoftCombo.FieldHeight;
            box.Margin = new Padding(0);
            return box;
        }

        /// The two status numbers side by side, a dash between them.
        private Control StatusPair(Control from, Control to)
        {
            var pair = new TableLayoutPanel();
            pair.ColumnCount = 3;
            pair.RowCount = 1;
            pair.AutoSize = true;
            pair.AutoSizeMode = AutoSizeMode.GrowAndShrink;
            pair.BackColor = Card;
            pair.Margin = new Padding(0);
            pair.Padding = new Padding(0);
            var dash = new Label();
            dash.AutoSize = true;
            dash.Text = "\u2013";
            dash.ForeColor = Secondary;
            dash.Anchor = AnchorStyles.Left;
            dash.Margin = Pad(6, 0, 6, 0);
            from.Margin = to.Margin = new Padding(0);
            pair.Controls.Add(from, 0, 0);
            pair.Controls.Add(dash, 1, 0);
            pair.Controls.Add(to, 2, 0);
            return pair;
        }

        private void AddAdvancedRule()
        {
            if (busy > 0 || advancedListing == null || ruleTag == null || ruleKind == null) return;
            string tag = ruleTag.Box.Text.Trim();
            if (!RuleTagShape.IsMatch(tag))
            {
                TellAdvanced(KeptRefusal("rule_shape"));
                return;
            }
            string from = ruleFrom.Box.Text.Trim(), to = ruleTo.Box.Text.Trim();
            int low = 0, high = 0;
            bool ranged = from.Length > 0 || to.Length > 0;
            if (ranged && !(int.TryParse(from, NumberStyles.None, CultureInfo.InvariantCulture, out low) &&
                            int.TryParse(to, NumberStyles.None, CultureInfo.InvariantCulture, out high)))
            {
                TellAdvanced(KeptRefusal("rule_range"));
                return;
            }
            var kind = ruleKind.SelectedItem as Choice;
            if (kind == null) return;
            string argument = "{\"tag\":" + Json.Escape(tag) +
                              ",\"status_from\":" + (ranged ? low.ToString(CultureInfo.InvariantCulture) : "null") +
                              ",\"status_to\":" + (ranged ? high.ToString(CultureInfo.InvariantCulture) : "null") +
                              ",\"category\":" + Json.Escape(kind.Value) + ",\"generation\":" + AdvancedGeneration() + "}";
            AdvancedCall("advanced-rule-add", argument, true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                if (AdvancedDone(result)) SetNote(advancedNote, Word("page.done.rule_added", "The rule was added."));
                ReadAdvanced(null);
                if (!AdvancedDone(result)) TellAdvanced(KeptRefusal(Str(result, "refusal")));
            });
        }

        private void RemoveAdvancedRule(int rule)
        {
            if (busy > 0 || advancedListing == null) return;
            string argument = "{\"rule\":" + rule.ToString(CultureInfo.InvariantCulture) + ",\"generation\":" + AdvancedGeneration() + "}";
            AdvancedCall("advanced-rule-remove", argument, true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                if (AdvancedDone(result)) SetNote(advancedNote, Word("page.done.rule_removed", "The rule was removed."));
                ReadAdvanced(null);
                if (!AdvancedDone(result)) TellAdvanced(KeptRefusal(Str(result, "refusal")));
            });
        }

        /// The generation the list was read at, as a request names it.
        private string AdvancedGeneration()
        {
            return Whole(Get(advancedListing, "generation")).ToString(CultureInfo.InvariantCulture);
        }

        /// A refusal of a choice or a rule in words (vocabulary.Refusal): each of a rule's, a choice not offered, the
        /// list changed meanwhile, a state that could not be written - and anything else, that it was refused.
        private string KeptRefusal(string refusal)
        {
            if (refusal == "rule_shape")
                return Word("page.refused.rule_shape", "An error code is letters and digits, starting with a letter, at most 64.");
            if (refusal == "rule_known")
                return Word("page.refused.rule_known", "The product already knows this code, so a rule cannot change what it does.");
            if (refusal == "rule_decision")
                return Word("page.refused.rule_decision", "This code may name something a person decides, such as a policy, a budget or a permission, so no rule can retry it.");
            if (refusal == "rule_range")
                return Word("page.refused.rule_range", "Status numbers go from 100 to 599, the first no larger than the second.");
            if (refusal == "rule_overlap")
                return Word("page.refused.rule_overlap", "Another rule already covers this code and these status numbers.");
            if (refusal == "rules_full")
                return Word("page.rules.full", "There are ten rules. Remove one to add another.");
            if (refusal == "option_order")
                return Word("page.refused.option_order", "For each window, the warning must be at or below the wrap-up, and the wrap-up below the stop its words ask for. Nothing was changed.");
            if (refusal == "option_invalid")
                return Word("page.refused.option", "That choice is not one this feature offers. Nothing was changed.");
            if (refusal == "stale_generation" || refusal == "unknown_rule")
                return Word("page.refused.choice", "Something changed while you were choosing, so nothing was changed. Choose again.");
            if (refusal == null || refusal == "state_unavailable")
                return Word("page.refused.unavailable", "The advanced features could not be changed right now. Nothing was changed.");
            return Word("page.refused.other", "That request was refused. Nothing was changed.");
        }

        /// The samples of the last 30 days, one line for each code, status number and form: how many times.
        private void BuildAdvancedSamples()
        {
            TableLayoutPanel card = NewGroup(Word("page.samples", "Failures it could not classify, last 30 days"), advancedStack);
            List<object> samples = Items(advancedSamples, "samples") ?? new List<object>();
            if (samples.Count == 0) card.Controls.Add(HelpText(Word("page.samples.none", "None seen yet.")));
            foreach (object entry in samples)
            {
                var sample = entry as Dictionary<string, object>;
                if (sample == null) continue;
                object status = Get(sample, "status");
                string text = Word("page.sample.code", "Error code") + ": " + (Str(sample, "tag") ?? Word("page.sample.no_code", "(no code)")) +
                              " \u00b7 " + Word("page.sample.status", "Status") + ": " +
                              (status is double ? Whole(status).ToString(CultureInfo.InvariantCulture) : "-") +
                              " \u00b7 " + Word("page.sample.count", "Times") + ": " +
                              Whole(Get(sample, "count")).ToString(CultureInfo.CurrentCulture);
                Label line = HelpText(text);
                line.ForeColor = Ink;
                line.Margin = Pad(0, 2, 0, 4);
                card.Controls.Add(line);
            }
        }

        private static string CeilingText(object value)
        {
            return value is double ? ((int)(double)value).ToString(CultureInfo.CurrentCulture) : "-";
        }

        /// What an administrator's Windows policy refuses of `id`, in words, or null (policy.py, as the list carries it).
        private string PolicyRefusal(string id)
        {
            Dictionary<string, object> policy = Map(advancedListing, "policy");
            if (policy == null) return null;
            if (Equals(Get(policy, "forbid"), true))
                return Word("page.policy.forbid", "Your administrator's Windows policy turns off every advanced feature on this PC. None can be turned on or watched.");
            List<object> allowed = Items(policy, "allowed");
            if (allowed != null && !allowed.Contains(id))
                return Word("page.policy.not_allowed", "Your administrator's Windows policy does not allow this feature on this PC. It cannot be turned on or watched.");
            if (Equals(Get(policy, "force_shadow"), true))
                return Word("page.policy.shadow_only", "Your administrator's Windows policy lets this feature be watched, not turned on.");
            return null;
        }

        /// What an administrator's Windows policy refuses of asking for `state` of `id`, in words, or null where it
        /// refuses nothing of it: every state where it forbids the capability, and "on" where it lets it only be watched.
        private string PolicyRefusalOf(string id, string state)
        {
            if (!PolicyAdmits(id)) return PolicyRefusal(id);
            if (state == StateArmed && Equals(Get(Map(advancedListing, "policy"), "force_shadow"), true)) return PolicyRefusal(id);
            return null;
        }

        /// That `item` turned itself off, and why, in words - a tripwire (arming.TRIPWIRES) or a new version of Codex -
        /// or null where it is not off, or a person or the edition's entry turned it off.
        private string TrippedText(Dictionary<string, object> item)
        {
            if ((Str(item, "stored") ?? StateOff) != StateOff) return null;
            string by = Str(item, "by"), reason = Str(item, "reason");
            if (by != "tripwire" && by != "engine_change") return null;
            string said = null;
            if (reason == "measurement_failed")
                said = Word("page.tripped.measurement_failed", "It turned itself off because a measurement of what it relies on failed.");
            else if (reason == "auto_check_failed")
                said = Word("page.tripped.auto_check_failed", "It turned itself off because an automatic check found that this version of Codex no longer offers a call it makes.");
            else if (reason == "failed_here")
                said = Word("page.tripped.failed_here", "It turned itself off because a compatibility check of what it relies on failed on this computer.");
            else if (reason == "incompatible")
                said = Word("page.tripped.incompatible", "It turned itself off because the compatibility data says what it relies on does not work with this version of Codex.");
            else if (reason == "local_check_failed")
                said = Word("page.tripped.local_check_failed", "It turned itself off because a check on this computer found that this version of Codex lacks what it relies on.");
            else if (reason == "submission_unknown")
                said = Word("page.tripped.submission_unknown", "It turned itself off because it could not prove that a continuation it sent arrived.");
            else if (reason == "hook_exception")
                said = Word("page.tripped.hook_exception", "It turned itself off after an error of its own.");
            else if (reason == "statement_changed")
                said = Word("page.tripped.statement_changed", "It turned itself off because what it does has changed. Read it again before you turn it on.");
            else if (reason == "engine_changed")
                said = Word("page.tripped.engine_changed", "It turned itself off because the version of Codex changed. Turn it on again for this version if you want it.");
            else if (reason == "duplicate_seen")
                said = Word("page.tripped.duplicate_seen", "It turned itself off because a continuation it sent again was found twice.");
            else if (reason == "not_delivered_on_open")
                said = Word("page.tripped.not_delivered_on_open", "Turned off: a conversation was opened and Codex did not run the message queued for it.");
            else if (reason == "requirement_off")
                said = Word("page.tripped.requirement_off", "Turned off: a feature it needs is no longer on.");
            else if (reason == "not_dispatched_by_session")
                said = Word("page.tripped.not_dispatched_by_session", "Turned off: a terminal or VS Code session did not take a message queued for it in time.");
            else if (reason == "refused_by_codex")
                said = Word("page.tripped.refused_by_codex", "Turned off: Codex refused to start a turn with no words.");
            else if (reason == "bad_codes")
                said = Word("page.tripped.bad_codes", "Turned off: five wrong pairing codes were sent to your bot.");
            else if (reason == "wrong_model_answered")
                said = Word("page.tripped.wrong_model_answered", "Turned off: another model answered than the one asked for. Nothing was sent again.");
            return said ?? Word("page.tripped", "It turned itself off.");
        }

        private bool PolicyAdmits(string id)
        {
            Dictionary<string, object> policy = Map(advancedListing, "policy");
            if (policy == null) return true;
            List<object> allowed = Items(policy, "allowed");
            return !Equals(Get(policy, "forbid"), true) && (allowed == null || allowed.Contains(id));
        }

        /// What each button may do now: Turn on and Watch first once the statement they show has been read, where an
        /// administrator's policy allows it and the capability is not already so; Turn off while it is stored as
        /// anything but off; every feature off at any time. None while another action is under way.
        private void UpdateAdvancedButtons()
        {
            bool idle = busy == 0;
            if (advancedAllOff != null) advancedAllOff.Enabled = idle;
            Dictionary<string, object> item = AdvancedItem(advancedOpen);
            bool read = item != null && AdvancedStatement(advancedOpen) != null;
            string state = Str(item, "state") ?? StateOff, stored = Str(item, "stored") ?? StateOff;
            bool admits = item != null && PolicyAdmits(Str(item, "id"));
            bool forced = Equals(Get(Map(advancedListing, "policy"), "force_shadow"), true);
            if (advancedOn != null) advancedOn.Enabled = idle && read && admits && !forced && state != StateArmed;
            if (advancedWatch != null) advancedWatch.Enabled = idle && read && admits && state != StateShadow;
            if (advancedOff != null) advancedOff.Enabled = idle && item != null && stored != StateOff;
            if (advancedHourly != null) advancedHourly.Enabled = idle && advancedListing != null;
            bool listed = idle && advancedListing != null;
            foreach (SoftCombo combo in advancedChoices) combo.Enabled = listed;
            foreach (SoftCheck toggle in advancedSwitches) toggle.Enabled = listed;
            foreach (Button remove in ruleRemoves) remove.Enabled = listed;
            if (ruleAdd != null) ruleAdd.Enabled = listed;
            UpdateKeptButtons(idle);
            UpdateRunButtons(idle);
            UpdateWordingButtons(idle);
            UpdateResetButtons(idle);
            UpdateKeepGoingButtons(idle);
            UpdateCourierButtons(idle);
            UpdateAnalyticsButtons(idle);
            UpdateModelChoices(idle);
            UpdateQueueButtons(idle);
            UpdateAccountButtons(idle);
            UpdatePowerTasksButtons(idle);
            UpdateAccountsButtons(idle);
            UpdateFleetButtons(idle);
            UpdatePythonButtons(idle);
            UpdateRemoteButtons(idle);
            UpdateReportButtons();
        }

        // ---------------------------------------------------------------- the hourly limit
        /// The highest the limit for every capability together may be: the registry's (GLOBAL_HOURLY).
        private int HourlyMost()
        {
            return Math.Max(1, Whole(Get(advancedListing, "global_hourly_default")));
        }

        /// The number, from 1 to the registry's limit, at what the list says it is now: a number with a ceiling, edited as
        /// the Settings page edits every one (SoftNumber, its spin box held to the schema's minimum and maximum). A value
        /// is sent once the person stops on it (HourlyPause).
        private SoftNumber HourlyNumber()
        {
            var number = new SoftNumber();
            NumericUpDown spin = number.Spin;
            GiveTextRoom(spin);
            int most = HourlyMost(), now = Math.Max(1, Math.Min(most, Whole(Get(advancedListing, "global_hourly"))));
            hourlyFilling = true;
            try
            {
                spin.Minimum = 1;
                spin.Maximum = most;
                spin.Value = now;
            }
            finally
            {
                hourlyFilling = false;
            }
            IgnoreWheel(spin);
            spin.AccessibleName = Word("page.hourly", "Sends an hour, all advanced features together");
            spin.ValueChanged += delegate
            {
                if (hourlyFilling) return;
                hourlyChosen = (int)spin.Value;
                if (hourlyTimer == null)
                {
                    hourlyTimer = new Timer();
                    hourlyTimer.Interval = HourlyPause;
                    hourlyTimer.Tick += delegate
                    {
                        hourlyTimer.Stop();
                        SetHourly(hourlyChosen);
                    };
                    Disposed += delegate { hourlyTimer.Dispose(); };
                }
                hourlyTimer.Stop();
                hourlyTimer.Start();
            };
            return number;
        }

        /// The limit for every capability together set to `value`, from 1 to the registry's, with the generation the
        /// page read the list at.
        private void SetHourly(int value)
        {
            if (advancedListing == null || busy > 0 || value < 1 || value > HourlyMost() ||
                value == Whole(Get(advancedListing, "global_hourly")))
                return;
            string argument = "{\"global_hourly\":" + value.ToString(CultureInfo.InvariantCulture) +
                              ",\"generation\":" + Whole(Get(advancedListing, "generation")).ToString(CultureInfo.InvariantCulture) + "}";
            AdvancedCall("advanced-ceiling", argument, true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                // The choice shows what holds after, whatever it was left on.
                advancedShown = null;
                if (AdvancedDone(result))
                    SetNote(advancedNote, Word("page.done.hourly", "All advanced features together now send at most {n} an hour.", "n", value));
                ReadAdvanced(null);
                if (!AdvancedDone(result))
                    TellAdvanced(Str(result, "refusal") == "stale_generation"
                                 ? Word("page.refused.hourly", "Something changed while you were choosing, so the limit stays as it was. Choose again.")
                                 : AdvancedRefusal(result));
            });
        }

        // ---------------------------------------------------------------- turning on, watching, turning off
        /// Asks the person to turn `id` on (`state` armed) or watch it (shadow), with its statement and every warning
        /// it carries as the page shows them, and sends exactly that. `round` counts the times it was asked again
        /// because something changed after it was shown.
        private void ArmAdvanced(string id, string state, int round)
        {
            ArmAdvanced(id, state, round, false);
        }

        /// With `keep` (v0.6.16-beta.4, the owner's "Keep it on turns it on"): turn it on and keep it on, in this one
        /// confirmation - Keep it on's warning before the statement it confirms, and keep_on sent with the arm.
        ///
        /// Without it, Turn on (v0.6.22, the owner's 2026-11-08): the dialog carries Keep it on as a check box under its
        /// words, ticked unless the person unticks it - ticked, the arm carries keep_on as the card's Keep it on... sends it;
        /// unticked, it is turned on plainly. Where its own compatibility check failed here the box is unticked and cannot be
        /// moved, with why, and it is turned on plainly: Keep it on is refused there, turning it on never is.
        private void ArmAdvanced(string id, string state, int round, bool keep)
        {
            // Asked again, after something changed: what holds now may not be askable at all, and the person who said
            // yes is told why nothing was turned on (ArmHeld). The first time, the button could not have been pressed.
            string held = ArmHeld(id, state);
            if (held != null)
            {
                if (round > 0) TellAdvanced(held);
                return;
            }
            Dictionary<string, object> item = AdvancedItem(id), statement = AdvancedStatement(id);
            string name = AdvancedName(id);
            // v0.6.16-beta.3: what it needs and is not on now is turned on with it, in this one confirmation - each
            // one's statement read first, and shown in the same dialog (registry.CapabilityDef.requires).
            List<string> needs = state == StateArmed ? Strings(Items(item, "requires_off")) : new List<string>();
            List<string> unread = needs.FindAll(delegate(string need) { return AdvancedStatement(need) == null; });
            if (unread.Count > 0)
            {
                if (round > 0 && readNeedsAt == round)
                {
                    TellAdvanced(Word("page.refused.unread", "Something changed after this was shown, and how it stands now could not be read, so nothing was turned on. Try again in a moment."));
                    return;
                }
                readNeedsAt = round;
                ReadNeeds(unread, delegate { ArmAdvanced(id, state, round, keep); });
                return;
            }
            var needed = new List<Dictionary<string, object>>();
            foreach (string need in needs) needed.Add(AdvancedStatement(need));
            // What is sent is decided here, from what the dialog is about to show, and from nothing read later.
            string argument = ArmArgument(id, state, Whole(Get(advancedListing, "generation")), statement, needed);
            if (keep) argument = argument.Substring(0, argument.Length - 1) + ",\"keep_on\":true}";
            string affirm = keep ? Affirm(Word("page.keep_on.turn_on", "Keep it on..."))
                          : state == StateArmed ? Word("page.turn_on", "Turn on") : Word("page.watch", "Watch first");
            string question = ArmQuestion(name, state, statement, round > 0, needs, needed);
            CheckBox choice = null;
            Func<bool, string> follow = null;
            if (!keep && state == StateArmed)
            {
                bool keepable = !FailedHere(statement);
                choice = NewCheck(Word("page.keep_on", "Keep it on"), keepable, true);
                choice.Enabled = keepable;
                string asked = question;
                string line = !keepable
                    ? Word("page.confirm.keep_failed_here", "A compatibility check of what it relies on failed on this computer, so it cannot be kept on: Keep it on, below, is unticked, and it is turned on without it.")
                    : Word("page.confirm.keep_choice", "Keep it on, below, is ticked: it will not turn itself off. When what it does changes, a warning appears, a part of it fails, a continuation it sent cannot be proven to have arrived, or Antigravity is updated, it stays on and this page tells you. Untick Keep it on and it turns itself off when something it relies on goes wrong.");
                // Taken from Codex Auto Resume's v0.6.27 line: what the line says of the box is true whatever the box shows
                // (a live check saw it say "is ticked" after the person had unticked it): one sentence for the box ticked,
                // another for it unticked, the dialog switching between them as the box changes (Dialog's `follow`). Where
                // it cannot be ticked there is only the one, which says so.
                string unticked = line;
                if (keepable)
                {
                    unticked = Word("page.confirm.keep_choice_off", "Keep it on, below, is unticked: it turns itself off when something it relies on goes wrong. Tick Keep it on and it will not turn itself off: when what it does changes, a warning appears, a part of it fails, a continuation it sent cannot be proven to have arrived, or Antigravity is updated, it stays on and this page tells you.");
                    if (needs.Count > 0)
                    {
                        string needsLine = " " + Word("page.confirm.keep_needs", "What it needs is kept on with it, or not, as this one is.");
                        line += needsLine;
                        unticked += needsLine;
                    }
                }
                string ticked = line;
                if (keepable) follow = delegate(bool on) { return KeepChoiceQuestion(asked, on ? ticked : unticked); };
                question = keepable ? follow(choice.Checked) : KeepChoiceQuestion(asked, line);
            }
            if (keep)
                question = Word("page.confirm.keep_on", "Keep {name} on? It will not turn itself off. When what it does changes, a warning appears, a part of it fails, a continuation it sent cannot be proven to have arrived, or Antigravity is updated, it stays on and this page tells you; a part that fails skips only that one recovery. You can always turn it off here, from Antigravity or with every advanced feature at once. Its limits stay, and your administrator's policy still applies.", "name", name)
                           + Environment.NewLine + Environment.NewLine + question;
            // The safe answer is the default: Enter and Escape leave it as it is, and only the button that names the
            // action says yes (Dialog, as the update check's offer of a pre-release asks).
            if (!AskAdvanced(question, affirm, choice, follow)) return;
            bool kept = keep || (choice != null && choice.Enabled && choice.Checked);
            if (kept && !keep) argument = argument.Substring(0, argument.Length - 1) + ",\"keep_on\":true}";
            AdvancedCall("advanced-arm", argument, true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                if (AdvancedDone(result))
                {
                    string done = kept && needs.Count > 0
                                  ? Word("page.done.keep_on_with", "{name} is kept on, and so is what it needs: {names}.", "name", name)
                                    .Replace("{names}", NamesOf(needs))
                                  : kept ? Word("page.done.keep_on", "{name} is kept on.", "name", name)
                                  : state != StateArmed ? Word("page.done.watch", "{name} is being watched. It does nothing yet.", "name", name)
                                  : needs.Count > 0 ? Word("page.done.on_with", "{name} is on, and so is what it needs: {names}.", "name", name)
                                                      .Replace("{names}", NamesOf(needs))
                                  : Word("page.done.on", "{name} is on.", "name", name);
                    SetNote(advancedNote, done);
                    ReadAdvanced(null);
                    return;
                }
                string refusal = Str(result, "refusal");
                if (refusal == "requirement_refused" || StaleRefusal(refusal))
                    foreach (string need in needs) advancedStatements.Remove(need);    // read again before asking again
                if ((StaleRefusal(refusal) || refusal == "requirement_refused") && round + 1 < AdvancedAsks)
                {
                    // Something changed after the page showed it - a capability turned off elsewhere, a new statement, a
                    // warning, a Codex version: what holds now is read, and asked about again - or, where it cannot be,
                    // the person is told why not.
                    ReadAdvanced(delegate { ArmAdvanced(id, state, round + 1, keep); });
                    return;
                }
                ReadAdvanced(null);
                TellAdvanced(AdvancedRefusal(result));
            });
        }

        /// Whether a statement carries the warning that its own compatibility check failed on this computer: Keep it on is
        /// refused there (arming.arm, FAILED_HERE), so Turn on's check box is unticked and cannot be moved.
        private static bool FailedHere(Dictionary<string, object> statement)
        {
            foreach (object entry in Items(Map(statement, "warnings"), "items") ?? new List<object>())
                if (Str(entry as Dictionary<string, object>, "warning") == "failed_here") return true;
            return false;
        }

        /// The Turn on question with Keep it on's line after its first paragraph - what is asked - so it is read before the
        /// statements, wherever the words scroll.
        private static string KeepChoiceQuestion(string question, string line)
        {
            string gap = Environment.NewLine + Environment.NewLine;
            int first = question.IndexOf(gap, StringComparison.Ordinal);
            return first < 0 ? question + gap + line : question.Substring(0, first) + gap + line + question.Substring(first);
        }

        /// Why `state` of `id` cannot be asked for now, in words, or null where it can: another action under way, or the
        /// page on another capability, means it changed under the person; a list or a statement that could not be read
        /// means it could not be shown again; and an administrator's policy says what it refuses, as the page does.
        private string ArmHeld(string id, string state)
        {
            if (busy > 0 || advancedOpen != id)
                return Word("page.refused.changed", "It kept changing while you read it, so nothing was turned on. Try again in a moment.");
            if (advancedListing == null || AdvancedItem(id) == null || AdvancedStatement(id) == null)
                return Word("page.refused.unread", "Something changed after this was shown, and how it stands now could not be read, so nothing was turned on. Try again in a moment.");
            return PolicyRefusalOf(id, state);
        }

        /// The advanced-arm request for what the page shows: the capability, the state asked for, the statement's
        /// revision, the generation the list was read at, the Codex version the statement named (null where it named
        /// none), and the words of every warning it carried - which the person confirms by saying yes.
        internal static string ArmArgument(string id, string state, int generation, Dictionary<string, object> statement)
        {
            return ArmArgument(id, state, generation, statement, null);
        }

        /// With `needed` (v0.6.16-beta.3): the statement of each requirement it turns on with it, sent as `also` - each
        /// one's id, revision, the words of its warnings and the Codex version it named - which the one yes confirms.
        internal static string ArmArgument(string id, string state, int generation, Dictionary<string, object> statement,
                                           List<Dictionary<string, object>> needed)
        {
            string main = ArmFields(id, state, generation, statement);
            if (needed == null || needed.Count == 0) return main + "}";
            var text = new StringBuilder(main).Append(",\"also\":[");
            for (int index = 0; index < needed.Count; index++)
            {
                Dictionary<string, object> need = needed[index];
                if (index > 0) text.Append(',');
                text.Append("{\"capability\":").Append(Json.Escape(Str(need, "capability") ?? ""))
                    .Append(",\"revision\":").Append(Whole(Get(need, "revision")).ToString(CultureInfo.InvariantCulture))
                    .Append(",\"engine_version\":");
                string version = Str(need, "engine_version");
                text.Append(version == null ? "null" : Json.Escape(version)).Append(",\"warnings\":").Append(WarningWords(need)).Append('}');
            }
            return text.Append("]}").ToString();
        }

        /// The words of every warning a statement carries, as a JSON list.
        private static string WarningWords(Dictionary<string, object> statement)
        {
            var text = new StringBuilder("[");
            bool first = true;
            foreach (object entry in Items(Map(statement, "warnings"), "items") ?? new List<object>())
            {
                string word = Str(entry as Dictionary<string, object>, "warning");
                if (word == null) continue;
                if (!first) text.Append(',');
                first = false;
                text.Append(Json.Escape(word));
            }
            return text.Append(']').ToString();
        }

        /// The advanced-arm request's own fields, without its closing brace.
        private static string ArmFields(string id, string state, int generation, Dictionary<string, object> statement)
        {
            var text = new StringBuilder("{\"capability\":").Append(Json.Escape(id))
                .Append(",\"state\":").Append(Json.Escape(state))
                .Append(",\"revision\":").Append(Whole(Get(statement, "revision")).ToString(CultureInfo.InvariantCulture))
                .Append(",\"generation\":").Append(generation.ToString(CultureInfo.InvariantCulture))
                .Append(",\"engine_version\":");
            string version = Str(statement, "engine_version");
            text.Append(version == null ? "null" : Json.Escape(version)).Append(",\"warnings\":").Append(WarningWords(statement));
            return text.ToString();
        }

        /// The question the dialog asks: that something changed, when it did; what is asked; every warning, with its
        /// title and the note under them; for "on", the Codex version it is for; and the statement's five fields.
        private string ArmQuestion(string name, string state, Dictionary<string, object> statement, bool changed)
        {
            return ArmQuestion(name, state, statement, changed, new List<string>(), new List<Dictionary<string, object>>());
        }

        /// With what it needs (v0.6.16-beta.3): after its own statement, the sentence that turning it on turns them on
        /// too, and each one's statement under its name - every statement the one yes confirms, in the one dialog.
        private string ArmQuestion(string name, string state, Dictionary<string, object> statement, bool changed,
                                   List<string> needs, List<Dictionary<string, object>> needed)
        {
            string gap = Environment.NewLine + Environment.NewLine;
            var text = new StringBuilder();
            if (changed) text.Append(Word("page.confirm.changed", "Something changed since this was shown. This is how it stands now.")).Append(gap);
            text.Append(state == StateArmed
                        ? Word("page.confirm.on", "Turn on {name}?", "name", name)
                        : Word("page.confirm.watch", "Watch {name} first? It is asked wherever it would act and notes what it would have done, but does nothing.", "name", name));
            if (needs.Count > 0)
                text.Append(gap).Append(Word("page.confirm.requires", "It needs {names}, so turning it on turns that on too. What each one does is below; this one yes turns them all on.",
                                             "names", NamesOf(needs)));
            AppendStatement(text, state, statement);
            for (int index = 0; index < needs.Count && index < needed.Count; index++)
            {
                text.Append(gap).Append(Word("page.confirm.requirement", "Needed by it: {name}", "name", AdvancedName(needs[index])));
                AppendStatement(text, state, needed[index]);
            }
            return text.ToString();
        }

        /// What a capability's statement says of how it stands on this Codex, in the words that keep "measured by a person"
        /// and "checked automatically" apart (autocheck.grade), or null for a grade with no line of its own: its warnings
        /// say it.
        private string CheckLine(Dictionary<string, object> statement)
        {
            Dictionary<string, object> check = Map(statement, "check");
            string grade = Str(check, "grade"), version = Str(check, "version");
            if (grade == "measured")
                return Word("page.check.measured", "Compatible: measured by a person on this Codex.");
            if (grade == "auto_checked" && version != null)
                return Word("page.check.auto_checked", "Compatible: checked automatically on this Codex, which still offers every call it makes. The check cannot see how Codex behaves; a person last measured that on {version}.", "version", version);
            if (grade == "auto_checked")
                return Word("page.check.auto_checked_whole", "Compatible: checked automatically on this Codex. That check covers everything its measurement asks, so no person needed to measure it.");
            if (grade == "offered_only")
                return Word("page.check.offered_only", "An automatic check found that this Codex still offers the calls it makes. That cannot show what it relies on, so it still needs measuring by a person.");
            if (grade == "failed_still_offered")
                return Word("page.check.failed_still_offered", "An automatic check found that this Codex still offers the calls it makes. That does not undo the failed measurement: only a person measuring it again can.");
            return null;
        }

        /// A statement as the dialog shows it: every warning, with its title and the note under them; for "on", the
        /// Codex version it is for; and its five fields.
        private void AppendStatement(StringBuilder text, string state, Dictionary<string, object> statement)
        {
            string gap = Environment.NewLine + Environment.NewLine;
            string checkLine = CheckLine(statement);
            if (checkLine != null) text.Append(gap).Append(checkLine);
            Dictionary<string, object> warnings = Map(statement, "warnings");
            List<object> said = Items(warnings, "items");
            if (said != null && said.Count > 0)
            {
                text.Append(gap).Append(Str(warnings, "title") ?? "Warnings");
                foreach (object entry in said)
                {
                    var warning = entry as Dictionary<string, object>;
                    text.Append(Environment.NewLine).Append("• ").Append(Str(warning, "text") ?? Str(warning, "warning") ?? "");
                }
                string note = Str(warnings, "note");
                if (!string.IsNullOrEmpty(note)) text.Append(Environment.NewLine).Append(note);
            }
            string version = Str(statement, "engine_version");
            if (state == StateArmed && version != null)
                text.Append(gap).Append(Word("page.confirm.version", "You are turning it on for Antigravity {version}. A new version of Antigravity turns it off until you turn it on again.", "version", version));
            foreach (object entry in Items(statement, "fields") ?? new List<object>())
            {
                var field = entry as Dictionary<string, object>;
                string body = Str(field, "text");
                if (string.IsNullOrEmpty(body)) continue;
                text.Append(gap).Append(Str(field, "title") ?? "").Append(Environment.NewLine).Append(body);
            }
        }

        /// The ids in `entries`, as strings, in their order.
        private static List<string> Strings(List<object> entries)
        {
            var found = new List<string>();
            foreach (object entry in entries ?? new List<object>())
                if (entry is string && ((string)entry).Length > 0) found.Add((string)entry);
            return found;
        }

        /// The capabilities `ids` names, by their names, joined with commas.
        private string NamesOf(List<object> ids)
        {
            return NamesOf(Strings(ids));
        }

        private string NamesOf(List<string> ids)
        {
            return string.Join(", ", ids.ConvertAll(delegate(string capability) { return AdvancedName(capability); }).ToArray());
        }

        /// The statements of `ids` read, one after another, each kept where it was read; then `then`.
        private void ReadNeeds(List<string> ids, MethodInvoker then)
        {
            if (ids.Count == 0)
            {
                then();
                return;
            }
            string need = ids[0];
            AdvancedCall("advanced-statement", LocaleArgument(need), false, delegate(Dictionary<string, object> answer)
            {
                Dictionary<string, object> result = AdvancedResult(answer);
                if (AdvancedDone(result) && Str(result, "capability") == need) advancedStatements[need] = result;
                ReadNeeds(ids.GetRange(1, ids.Count - 1), then);
            });
        }

        private void DisarmAdvanced(string id)
        {
            if (AdvancedItem(id) == null || busy > 0) return;
            string name = AdvancedName(id);
            AdvancedCall("advanced-disarm", "{\"capability\":" + Json.Escape(id) + "}", true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                // v0.6.16-beta.3: what needed it was turned off first, and is named first.
                string also = NamesOf(Items(result, "also_off"));
                if (AdvancedDone(result))
                    SetNote(advancedNote, also.Length > 0
                            ? Word("page.done.also_off", "{names} turned off first, because it needs {name}. Then {name} turned off.", "name", name)
                                  .Replace("{names}", also)
                            : Word("page.done.off", "{name} is off.", "name", name));
                ReadAdvanced(null);
                if (!AdvancedDone(result)) TellAdvanced(AdvancedRefusal(result));
            });
        }

        private void AllOffAdvanced()
        {
            if (busy > 0) return;
            AdvancedCall("advanced-disarm-all", "{}", true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                if (AdvancedDone(result)) SetNote(advancedNote, Word("page.done.all_off", "Every advanced feature is off."));
                ReadAdvanced(null);
                if (!AdvancedDone(result)) TellAdvanced(AdvancedRefusal(result));
            });
        }

        /// A refusal in words (vocabulary.Refusal). An administrator's policy says what it refuses; a confirmation that
        /// went on changing, that it did; a state that could not be written, or a bridge that did not answer, that
        /// nothing could be changed; anything else, that the request was refused.
        private string AdvancedRefusal(Dictionary<string, object> result)
        {
            string refusal = Str(result, "refusal");
            if (refusal == "forbidden_by_policy")
                return Word("page.policy.forbid", "Your administrator's Windows policy turns off every advanced feature on this PC. None can be turned on or watched.");
            if (refusal == "not_allowed_by_policy")
                return Word("page.policy.not_allowed", "Your administrator's Windows policy does not allow this feature on this PC. It cannot be turned on or watched.");
            if (refusal == "shadow_forced_by_policy")
                return Word("page.policy.shadow_only", "Your administrator's Windows policy lets this feature be watched, not turned on.");
            if (StaleRefusal(refusal))
                return Word("page.refused.changed", "It kept changing while you read it, so nothing was turned on. Try again in a moment.");
            // v0.6.26 (audit R3): what it needs could not be turned on with it - its own sentence, not "refused".
            if (refusal == "requirement_refused")
                return Word("page.refused.requirement", "What this feature needs could not be turned on with it, so nothing was turned on. Try again in a moment.");
            if (refusal == "failed_here")
                return Word("page.refused.failed_here", "A compatibility check of what it relies on failed on this computer, so it cannot be kept on. You can still turn it on.");
            if (refusal == "requirement_failed_here")
                return Word("page.refused.requirement_failed_here", "A feature this one needs failed a compatibility check on this computer, so neither was turned on.");
            if (refusal == null || refusal == "state_unavailable")
                return Word("page.refused.unavailable", "The advanced features could not be changed right now. Nothing was changed.");
            return Word("page.refused.other", "That request was refused. Nothing was changed.");
        }

        /// Whether a refusal says only that what the person confirmed no longer holds, which they can confirm again.
        private static bool StaleRefusal(string refusal)
        {
            return refusal == "stale_generation" || refusal == "stale_revision" || refusal == "stale_confirmation";
        }

        private static bool AdvancedDone(Dictionary<string, object> result)
        {
            return result != null && Equals(Get(result, "done"), true);
        }

        // ---------------------------------------------------------------- asking and telling
        /// The window's own dialog, with the safe answer the default (Dialog); a test's answer in a window a test drives.
        private bool AskAdvanced(string question, string affirm)
        {
            return AskAdvanced(question, affirm, null);
        }

        /// With `choice` (v0.6.22): the check box the dialog shows under its words, left as the person left it. In a window a
        /// test drives, how it was shown is written down ("<words> [box|switch] ticked|unticked[ disabled]") and the test's
        /// next position, if any, moves one that can be moved.
        private bool AskAdvanced(string question, string affirm, CheckBox choice)
        {
            return AskAdvanced(question, affirm, choice, null);
        }

        /// With `follow` (taken from Codex Auto Resume's v0.6.27 line): the words for the box as it stands, asked again
        /// whenever the box changes (Dialog). In a window a test drives, the words written down are those for the box as
        /// the test leaves it.
        private bool AskAdvanced(string question, string affirm, CheckBox choice, Func<bool, string> follow)
        {
            if (advancedScript == null) return Dialog(question, affirm, S("action.cancel", "Cancel"), choice, false, follow);
            if (choice != null)
            {
                var soft = choice as SoftCheck;
                advancedAskedSwitches.Add(choice.Text + (soft != null && soft.Box ? " [box]" : " [switch]") +
                                          (choice.Checked ? " ticked" : " unticked") + (choice.Enabled ? "" : " disabled"));
                if (advancedSwitchAnswers.Count > 0)
                {
                    if (choice.Enabled) choice.Checked = advancedSwitchAnswers[0];
                    advancedSwitchAnswers.RemoveAt(0);
                }
            }
            if (choice != null && follow != null) question = follow(choice.Checked);
            advancedAsked.Add(question);
            bool yes = advancedAnswers.Count > 0 && advancedAnswers[0];
            if (advancedAnswers.Count > 0) advancedAnswers.RemoveAt(0);
            return yes;
        }

        /// A notice in the window's own dialog (Tell); written down in a window a test drives.
        private void TellAdvanced(string text)
        {
            if (advancedQuiet) return;
            if (advancedScript == null) Tell(text);
            else advancedTold.Add(text);
        }

        // ---------------------------------------------------------------- the bridge
        /// A reply's `result` - what this edition answered - or null where the bridge refused or could not answer.
        private static Dictionary<string, object> AdvancedResult(Dictionary<string, object> reply)
        {
            return Ok(reply) ? Map(reply, "result") : null;
        }

        /// The argument of a request in the person's language: the Interface language the window's words were
        /// resolved for, `system` included, which the bridge resolves as it resolves core's (surfaces._locale).
        private string LocaleArgument(string capability)
        {
            var text = new StringBuilder("{");
            if (capability != null) text.Append("\"capability\":").Append(Json.Escape(capability));
            // v0.6.23 (the final's live acceptance): a window that opened in English because its words came late
            // (openedLate) asks this page's words in English too - it asked in the stored language, and the page's tab,
            // its Chat tab and its Pending buttons were Korean on an English window - until it reopens in its own.
            string locale = openedLate ? "en" : openedLanguage;
            if (!string.IsNullOrEmpty(locale))
                text.Append(capability != null ? "," : "").Append("\"locale\":").Append(Json.Escape(locale));
            return text.Append("}").ToString();
        }

        /// One request of this page's, on a worker as every bridge call is, its reply handed back on this thread. An
        /// action holds every other action until it is answered (SetBusy); a read does not. In a window a test drives,
        /// answered at once from the test's replies (AdvancedScripted).
        private void AdvancedCall(string command, string argument, bool action, Action<Dictionary<string, object>> done)
        {
            if (advancedScript != null)
            {
                Dictionary<string, object> scripted = AdvancedScripted(command, argument);
                MethodInvoker answer = delegate
                {
                    if (Str(scripted, "error_code") == PersistentBridge.ReconnectingCode) AdvancedReconnecting(action, done, scripted);
                    else done(scripted);
                    UpdateAdvancedButtons();
                };
                // A test's answers held, as a slow bridge holds them, until the test lets them go (AdvancedPageRun "hold").
                if (advancedHolding) advancedHeld.Add(answer);
                else answer();
                return;
            }
            if (auditing) return;
            if (action) SetBusy(true);
            UpdateAdvancedButtons();
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                Dictionary<string, object> reply;
                // v0.6.19: only the long-lived bridge carries this edition's calls (PersistentBridge.CallAdvanced).
                try { reply = bridge.CallAdvanced(command, argument, action); }
                catch (Exception error) { reply = Failure(error); }
                MethodInvoker finish = delegate
                {
                    if (action) SetBusy(false);
                    if (Str(reply, "error_code") == PersistentBridge.ReconnectingCode) AdvancedReconnecting(action, done, reply);
                    else
                    {
                        advancedReconnectTold = false;
                        done(reply);
                    }
                    UpdateAdvancedButtons();
                };
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(finish); }
                catch (Exception) { }
            });
        }

        // v0.6.19: whether the reconnecting note has been said since the last call the long-lived bridge answered.
        private bool advancedReconnectTold;
        // While a reconnecting answer is handed to its page: the page's own refusal is not said over it.
        private bool advancedQuiet;

        /// The long-lived bridge could not be reached for this call (PersistentBridge.CallAdvanced), so nothing was
        /// carried out by this call. The page is handed the answer as any refusal, with its own words held back, and
        /// the person is told once in the one note every page shares - after an action every time, since a click is
        /// what tries the connection again.
        private void AdvancedReconnecting(bool action, Action<Dictionary<string, object>> done, Dictionary<string, object> reply)
        {
            string words = S("note.reconnecting", "The connection to this product's service is being restored. Try again in a moment.");
            advancedQuiet = true;
            try { done(reply); }
            finally { advancedQuiet = false; }
            if (advancedNote != null) SetNote(advancedNote, words);
            if (action || !advancedReconnectTold) TellAdvanced(words);
            advancedReconnectTold = true;
        }

        /// A reply's part written out, to compare with what was shown; "" for one that cannot be.
        private static string AdvancedWritten(object value)
        {
            try { return Json.Write(value); }
            catch (FormatException) { return ""; }
        }
    }
    /// v0.6.24 final: the Advanced features page's words as this edition last answered them (advanced-words), kept so the
    /// window's first frame has the page's tab (SettingsForm.AdoptCachedAdvancedWords). Kept beside the window's own words
    /// (StringsCache), in the installation's config\ - the folder the product writes and uninstalling with -Purge removes -
    /// under the key they were answered for; a key that differs, or a file that cannot be read, is no words. Written beside
    /// the old file and moved over it, as the window's own words are.
    internal static class AdvancedWordsCache
    {
        private static string PathIn(string root)
        {
            return System.IO.Path.Combine(System.IO.Path.Combine(root, "config"), "advanced-words-cache.json");
        }

        /// The words kept for exactly `key`, or null.
        internal static Dictionary<string, object> Read(string root, string key)
        {
            if (key == null || root == null) return null;
            try
            {
                string path = PathIn(root);
                if (!System.IO.File.Exists(path)) return null;
                var entry = Json.Parse(System.IO.File.ReadAllText(path, Encoding.UTF8)) as Dictionary<string, object>;
                object stored, words;
                if (entry == null || !entry.TryGetValue("key", out stored) || !(stored is string) || (string)stored != key) return null;
                if (!entry.TryGetValue("words", out words)) return null;
                var map = words as Dictionary<string, object>;
                return map != null && map.Count > 0 ? map : null;
            }
            catch (Exception)
            {
                return null;
            }
        }

        /// Keeps `words` under `key`, in the installation's own config\ only.
        internal static void Write(string root, string key, Dictionary<string, object> words)
        {
            if (key == null || root == null || words == null || words.Count == 0) return;
            string temporary = null;
            try
            {
                string path = PathIn(root);
                string folder = System.IO.Path.GetDirectoryName(path);
                if (!System.IO.Directory.Exists(folder)) return;
                var entry = new Dictionary<string, object>();
                entry["key"] = key;
                entry["words"] = words;
                string text = Json.Write(entry);
                if (System.IO.File.Exists(path) && System.IO.File.ReadAllText(path, Encoding.UTF8) == text) return;
                temporary = System.IO.Path.Combine(folder, "advanced-words-cache." +
                                                   OwnProcess.Id.ToString(CultureInfo.InvariantCulture) + ".tmp");
                System.IO.File.WriteAllText(temporary, text, new UTF8Encoding(false));
                if (System.IO.File.Exists(path)) System.IO.File.Replace(temporary, path, null);
                else System.IO.File.Move(temporary, path);
                temporary = null;
            }
            catch (Exception) { }
            finally
            {
                try { if (temporary != null && System.IO.File.Exists(temporary)) System.IO.File.Delete(temporary); }
                catch (Exception) { }
            }
        }
    }
}
