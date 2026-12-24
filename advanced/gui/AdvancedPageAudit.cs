// ADVANCED-EDITION-CODE: in the advanced edition's window, never the standard one's.
//
// Codex Auto Resume - the Advanced features page checking itself, on demand (advanced/gui/AdvancedPage.cs).
//
// Two entry points, as the standard window has LayoutAudit (gui/WindowAudit.cs), and run by
// advanced/tests/test_advanced_page_*.py (their shared harness is advanced/tests/pagecase.py), never by the window a
// person opens:
//
//   * AdvancedLayoutAudit lays the page out in one language at one scaling, each capability open in turn - the
//     report's card in every state a report can be in, and Pending with the reset rules scheduled - and reports
//     what is cut off, what has no name a screen
//     reader can say and a list that would scroll sideways, in the window's own measurements - the standard
//     audit's own checks (Audit, AuditSpoken, AuditPins, AuditList);
//   * AdvancedPageRun drives the page as a person would - a snapshot arriving, the tab pressed, a row chosen, a
//     button pressed, the dialog answered - with the bridge's replies and the dialog's answers given by the test, and
//     says what the page showed, what it sent, what it asked and what it told.
//
// The window is built as LayoutAudit builds it: never shown, not even a top-level window, and on a bridge rooted where
// nothing is, so nothing it does can reach a process. Its requests are answered from the test's replies instead
// (advancedScript), and its dialog is answered from the test's answers (AskAdvanced, TellAdvanced).
//
// C# 5 (the in-box compiler), as the rest of the window.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.IO;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        // ---------------------------------------------------------------- the tests' replies
        // Null in every window a person opens. In a window AdvancedPageRun drives: the replies the page's requests are
        // answered with, by command - or by "<command> <capability>" where a request names one - each list answered in
        // order and its last answer kept; the dialog's answers in order, none left being Cancel; and every request
        // made, question asked and notice told, written down.
        private Dictionary<string, List<object>> advancedScript;
        private readonly List<bool> advancedAnswers = new List<bool>();
        private readonly List<string> advancedSent = new List<string>();
        private readonly List<string> advancedAsked = new List<string>();
        private readonly List<string> advancedTold = new List<string>();
        // v0.6.22: each check box a question showed (Turn on's Keep it on), and the test's positions for the next ones.
        private readonly List<string> advancedAskedSwitches = new List<string>();
        private readonly List<bool> advancedSwitchAnswers = new List<bool>();
        // v0.6.23: while a test holds the replies ("hold"), the answers of the requests made, in order, until it lets go.
        private bool advancedHolding;
        private readonly List<MethodInvoker> advancedHeld = new List<MethodInvoker>();

        /// The test's reply to one request of the page's, and the request written down as "<command> <argument>".
        private Dictionary<string, object> AdvancedScripted(string command, string argument)
        {
            advancedSent.Add(command + " " + argument);
            string capability = null;
            // A core command the page asks with no argument (clear-history) names no capability.
            if (argument != null)
            {
                try { capability = Str(Json.Parse(argument) as Dictionary<string, object>, "capability"); }
                catch (FormatException) { }
            }
            List<object> replies;
            if (!(capability != null && advancedScript.TryGetValue(command + " " + capability, out replies)) &&
                !advancedScript.TryGetValue(command, out replies))
                return null;
            if (replies.Count == 0) return null;
            object reply = replies[0];
            if (replies.Count > 1) replies.RemoveAt(0);
            return reply as Dictionary<string, object>;
        }

        // ---------------------------------------------------------------- a window no one sees
        /// A window as LayoutAudit builds one, in the language of `stringsJson` at `scale`, handed to `use` and closed.
        private static void WithAdvancedWindow(string stringsJson, double scale, Action<SettingsForm> use)
        {
            System.Reflection.FieldInfo fallback = typeof(Control).GetField("defaultFont",
                System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static);
            Font defaultBefore = Control.DefaultFont;
            Font baseBefore = Soft.BaseFont;
            try
            {
                dpiScale = scale;
                float factor = (float)(scale / SystemScale);
                double read = TextScale.Read();
                Font box = TextScale.Apply(SystemFonts.MessageBoxFont, read, 1.0);
                var windowFont = new Font(box.FontFamily, box.SizeInPoints * factor, box.Style, GraphicsUnit.Point);
                Font fallen = TextScale.Apply(defaultBefore, read, 1.0);
                if (fallback != null)
                    fallback.SetValue(null, new Font(fallen.FontFamily, fallen.SizeInPoints * factor, fallen.Style, GraphicsUnit.Point));
                var catalog = Json.Parse(stringsJson) as Dictionary<string, object>;
                string nowhere = Path.Combine(Path.GetTempPath(), "antigravity-auto-resume-layout-audit-" + Guid.NewGuid().ToString("N"));
                using (var form = new SettingsForm(new PersistentBridge(nowhere, new Bridge(nowhere)), catalog, windowFont))
                {
                    form.auditing = true;
                    form.TopLevel = false;
                    form.MinimumSize = Size.Empty;
                    form.ClientSize = form.OpeningClient;
                    // On a screen as wide as anything needs, whatever this machine's is: the window holds its tabs on one
                    // row (HoldTabs), and the narrow screen is one the audit stands in on purpose (AuditNarrowestOn).
                    form.advancedScreen = int.MaxValue;
                    // v0.6.19: the window's own questions (core's Dialog: Clear history, a refusal's notice) answered as the
                    // page's are - from the scenario's answers, written down with them - and never shown on anyone's desktop.
                    SettingsForm driven = form;
                    DialogAnswers = delegate(string text, string affirm)
                    {
                        driven.advancedAsked.Add(text);
                        bool yes = driven.advancedAnswers.Count > 0 && driven.advancedAnswers[0];
                        if (driven.advancedAnswers.Count > 0) driven.advancedAnswers.RemoveAt(0);
                        return affirm != null && yes;
                    };
                    use(form);
                }
            }
            finally
            {
                DialogAnswers = null;
                dpiScale = SystemScale;
                if (fallback != null) fallback.SetValue(null, defaultBefore);
                Soft.BaseFont = baseBefore;
            }
        }

        // ---------------------------------------------------------------- the layout audit
        /// How many times the last AdvancedLayoutAudit laid the page out and looked, so that a quiet report is known to
        /// have looked at every capability.
        internal static int AdvancedAudited;

        /// Every place the page cuts something off, in the language of `stringsJson` and the page's words `wordsJson`
        /// (advanced-words' `words`) at `scale`: one line each, and an empty string when there is none.
        ///
        /// The list is `listingJson` (advanced-list's answer) and the statements `statementsJson`, {id: advanced-
        /// statement's answer}; what the capabilities keep is `keptJson`, {"advanced-rules": its answer, "advanced-samples":
        /// its answer, "advanced-watch-log": one answer every capability shows, "pending": the snapshot's pending list,
        /// "advanced-resets": its answer, "snapshot": the dashboard reply whose conversations the reset forms offer},
        /// shown on the cards of the capabilities that have them - and, where there are reset rules, on Pending. The
        /// page is laid out at the window's opening size with each capability open in turn - with what a policy refuses of
        /// it and every warning its statement carries - then each action open with its card in each of `reportsJson`'s
        /// states ([{"state", "built", "checked", "last", "told", "job", "login", "word"}], AdoptReportState), then with a
        /// list that could not be read. At each: the standard audit's Walk (anything cut off, a page that would scroll sideways, a field
        /// that is not a field high), a control with no name a screen reader can say, a pinned control out of its
        /// corner, and the list's columns wider than it is - and (v0.6.16 final) each Custom... dialog its choices open, as
        /// the Settings page's are audited (AuditOwnDialog). Last, the narrowest window there is, held to its tabs and its
        /// list (AuditNarrowest), on two screens that do not depend on this machine's: one as wide as anything needs,
        /// where the window is 800 wide less a sizable frame's 8 px each side, as the standard audit's narrowest
        /// (AuditReopenNote), or as wide as the tabs, this page's among them, where they need more (HoldTabs); and the
        /// narrowest screen the window opens on at this scaling, TextScale.NarrowestWidth wide - the text size is fitted
        /// so that one holds the standard window - where the tabs take a second row rather than be cut off.
        /// v0.6.20: the page laid out right to left against the page laid out left to right, mirrored (SettingsForm.MirrorCompare):
        /// every view AdvancedLayoutAudit lays out, in a language written right to left. One line for each place that differs.
        internal static string AdvancedMirrorAudit(string stringsJson, string wordsJson, string listingJson, string statementsJson,
                                                   string keptJson, string reportsJson, double scale)
        {
            return MirrorCompare(delegate
            {
                return AdvancedLayoutAudit(stringsJson, wordsJson, listingJson, statementsJson, keptJson, reportsJson, scale);
            });
        }

        internal static string AdvancedLayoutAudit(string stringsJson, string wordsJson, string listingJson, string statementsJson,
                                                   string keptJson, string reportsJson, double scale)
        {
            var findings = new List<string>();
            AdvancedAudited = 0;
            WithAdvancedWindow(stringsJson, scale, delegate(SettingsForm form)
            {
                var listing = Json.Parse(listingJson) as Dictionary<string, object>;
                var statements = Json.Parse(statementsJson) as Dictionary<string, object> ?? new Dictionary<string, object>();
                var kept = Json.Parse(keptJson) as Dictionary<string, object>;
                form.advancedRules = Map(kept, "advanced-rules");
                form.advancedSamples = Map(kept, "advanced-samples");
                form.advancedPending = Items(kept, "pending");
                form.advancedResets = Map(kept, "advanced-resets");
                // v0.6.20: the usage and token analytics' cards at their fullest (AdvancedAnalytics.cs).
                form.advancedAnalytics = Map(kept, "advanced-analytics");
                // The models gone on with, one of them no longer offered (AdvancedModels.cs).
                form.advancedModels = Map(kept, "advanced-models");
                form.modelsOffered = Map(form.advancedModels, "models");
                form.modelsUnread = true;
                // v0.6.20: the account card at its fullest (AdvancedAccount.cs).
                form.advancedAccount = Map(kept, "advanced-account");
                // v0.6.22: the saved accounts at their fullest (AdvancedAccounts.cs), drawn once the capability is offered.
                form.advancedAccounts = Map(kept, "advanced-accounts");
                // v0.6.22: this PC's name and folder and the other PCs at their fullest (AdvancedFleet.cs).
                form.advancedFleet = Map(kept, "advanced-fleet");
                // v0.6.23: the Python version card at its fullest (AdvancedPythons.cs), drawn once the capability is offered.
                form.advancedPython = Map(kept, "advanced-python");
                Dictionary<string, object> shot = Map(kept, "snapshot");
                form.AdoptAdvancedWords(Json.Parse(wordsJson) as Dictionary<string, object>);
                // The conversations the reset forms offer, and Pending's list, are the snapshot's.
                if (shot != null) form.ApplySnapshot(shot);
                form.ShowAdvancedList(listing);
                foreach (KeyValuePair<string, object> pair in statements)
                    form.ShowAdvancedStatement(pair.Key, pair.Value as Dictionary<string, object>);
                form.ShowAdvanced();
                form.AuditTabsHeld("advanced tabs", findings);
                var ids = new List<string>();
                foreach (object entry in Items(listing, "capabilities") ?? new List<object>())
                {
                    string id = Str(entry as Dictionary<string, object>, "id");
                    if (id != null) ids.Add(id);
                }
                // What each would have done while watched, at its fullest: one line for every answer the log names.
                foreach (string id in ids) form.advancedWatchLog[id] = Map(kept, "advanced-watch-log");
                // v0.6.16 final: and each customizable choice's Custom... dialog, once for each range and unit.
                var dialogsSeen = new HashSet<string>();
                foreach (string id in ids)
                {
                    form.OpenAdvanced(id);
                    form.FillAdvancedList();
                    form.AuditAdvanced("advanced/" + id, findings);
                    form.AuditCustomValues("advanced/" + id, dialogsSeen, findings);
                }
                var reports = Json.Parse(reportsJson) as List<object> ?? new List<object>();
                foreach (string id in ids)
                {
                    Dictionary<string, object> item = form.AdvancedItem(id);
                    if (!IsReport(item)) continue;
                    form.OpenAdvanced(id);
                    for (int n = 0; n < reports.Count; n++)
                    {
                        form.AdoptReportState(item, reports[n] as Dictionary<string, object>);
                        form.FillAdvancedList();
                        form.RefreshReport();
                        form.AuditAdvanced("advanced/" + id + "/report " + n, findings);
                    }
                    form.AdoptReportState(item, null);
                }
                // Pending's one list (AdvancedSchedule.cs, v0.6.19), with every reset rule still to act and every queued message
                // as rows after the recoveries, each kind chosen in turn with its own buttons showing; and History with the
                // completed messages at their fullest and Delete completed under them.
                if (form.advancedResets != null)
                {
                    form.advancedPrompts = Map(kept, "advanced-prompts");
                    form.ShowPage("pending");
                    form.FillScheduled();
                    form.AuditPendingKinds("pending/kinds", findings);
                    form.ShowPage("history");
                    form.AuditHistoryDone("history/done", findings);
                    form.ShowAdvanced();
                }
                // v0.6.19 (#50): early_reset's reading in Pending's Why it is waiting, saying the longest of its sentences in
                // this language - it has no line of its own (the owner's decision of 2026-10-24).
                form.ShowPage("pending");
                form.AuditEarly("pending/early", findings);
                form.ShowAdvanced();
                // v0.6.19 (the owner's decision of 2026-10-24): the Chat page, its tab the eighth in the strip.
                form.AuditChat("chat", findings);
                form.ShowAdvanced();
                // v0.6.19 (#50): the prompt queue's editor, built and never shown - for a time (its send mode showing), for
                // after this turn, and with the longest refusal said above its buttons.
                form.AuditEditor("editor", findings);
                // v0.6.20 (#50): Find a conversation's dialog, with names that fill the list and with the line it says.
                form.AuditFind("find", findings);
                // v0.6.20 (#50): a delivered message followed through - linked exactly with the longest chain, by time for a
                // series, not linked, and unread.
                form.AuditFollow("follow", findings);
                // v0.6.22: the Overview with its Other PCs list, full, and saying each way the folder can stand.
                form.AuditFleet("overview/other pcs", findings);
                form.ShowAdvanced();
                form.ShowAdvancedList(null);
                form.AuditAdvanced("advanced unread", findings);
                if (ids.Count > 0)
                {
                    form.ShowAdvancedList(listing);
                    form.OpenAdvanced(ids[0]);
                    form.AuditNarrowestOn(int.MaxValue, "advanced/" + ids[0] + " at the narrowest", findings);
                    form.AuditNarrowestOn(form.Px(TextScale.NarrowestWidth),
                                          "advanced/" + ids[0] + " at the narrowest on the narrowest screen", findings);
                }
            });
            return string.Join("\n", findings.ToArray());
        }

        /// The window as narrow as it goes on a screen `screen` px wide (HoldTabs), audited there (AuditNarrowest).
        ///
        /// Held from a window wider than any Windows allows here (SystemInformation.MaxWindowTrackSize), whose Width
        /// Windows has held to that while its client area is the one asked for - the state the larger scalings reach
        /// on a screen smaller than they are, which a window measuring its frame from the two read as a frame of
        /// -184 px at 200% on a screen 1440 wide (FrameWidth). So every scaling is held from it on every machine, not
        /// only those whose screen is smaller than the window, and the window is then made as wide as HoldTabs held it
        /// - not its MinimumSize read back, which Windows keeps within this machine's own screen.
        private void AuditNarrowestOn(int screen, string where, List<string> findings)
        {
            advancedScreen = screen;
            MinimumSize = Size.Empty;
            ClientSize = new Size(SystemInformation.MaxWindowTrackSize.Width + Px(100), ClientSize.Height);
            int least = HoldTabs();
            ClientSize = new Size(Math.Max(Px(800) - Px(16), least - FrameWidth), ClientSize.Height);
            FitTabs();
            AuditNarrowest(where, findings);
        }

        /// The width HoldTabs holds the window to, against what the strip needs as laid out on this machine (v0.6.19):
        /// with each shown tab the chosen one in turn - in nav_current, as ShowPage sets it, every other in nav - the
        /// held width is at least the strip's own preferred width with the bar's padding and the frame, or the strip
        /// has taken a second row. Both numbers are this machine's, so it holds wherever it runs; a reckoning a few
        /// pixels short (Spanish's Chat tab on GitHub's runner) is a finding.
        private void AuditTabsHeld(string where, List<string> findings)
        {
            var strip = advancedTab == null ? null : advancedTab.Parent as FlowLayoutPanel;
            if (strip == null) return;
            var fonts = new Dictionary<Control, Font>();
            foreach (Control control in strip.Controls) fonts[control] = control.Font;
            try
            {
                foreach (Control chosen in strip.Controls)
                {
                    if (!(chosen is NavButton) || !Soft.OwnVisible(chosen)) continue;
                    foreach (Control control in strip.Controls)
                        if (control is NavButton)
                            control.Font = Soft.RoleFont(control == chosen ? "nav_current" : "nav");
                    int held = HoldTabs();
                    int need = strip.GetPreferredSize(Size.Empty).Width + nav.Padding.Horizontal + FrameWidth;
                    if (held < need && !strip.WrapContents)
                        findings.Add(where + " :: with '" + chosen.Text + "' chosen the strip needs " + need
                                     + " px and the window is held to " + held);
                }
            }
            finally
            {
                foreach (KeyValuePair<Control, Font> pair in fonts) pair.Key.Font = pair.Value;
            }
        }

        /// The narrowest window, held to what it must never give up: every tab whole in the strip (the Walk of the
        /// strip), and the list's columns within it. The standard audit measures the pages at the opening size and the
        /// narrowest window only for the footer's note (AuditReopenNote); there, as on the standard pages, a row's label
        /// ends in an ellipsis and a line wraps.
        private void AuditNarrowest(string where, List<string> findings)
        {
            AdvancedAudited++;
            Materialise(this);
            PerformLayout();
            Walk(nav, where + "/" + AuditName(nav), findings);
            if (advancedList != null) AuditList(where + "/" + AuditName(advancedList), advancedList, findings);
        }

        /// The Overview with its Other PCs list (AdvancedFleet.cs), held to the standard audit's checks and to its width: as
        /// `advanced-fleet` has it at its fullest, then saying the longest thing the folder's stand can, with no rows.
        private void AuditFleet(string where, List<string> findings)
        {
            if (advancedFleet == null) return;
            Dictionary<string, object> fullest = advancedFleet;
            fleetOn = true;
            ShowPage("overview");
            foreach (string stand in new[] { "ok", "unset", "missing", "held", "not_ours", "inside" })
            {
                var answer = new Dictionary<string, object>(fullest);
                answer["stand"] = stand;
                if (stand != "ok") answer["peers"] = new List<object>();
                advancedFleet = answer;
                ShowFleet();
                AdvancedAudited++;
                Materialise(this);
                PerformLayout();
                Audit(where + "/" + stand, findings);
                AuditSpoken(where + "/" + stand, this, findings);
                if (fleetList != null) AuditList(where + "/" + stand + "/" + AuditName(fleetList), fleetList, findings);
            }
            advancedFleet = fullest;
            ShowFleet();
            fleetOn = false;
            ShowFleet();
        }

        /// The prompt queue's editor (AdvancedEditor.cs), built and never shown, held to the standard audit's checks: nothing
        /// cut off, nothing scrolling sideways, every control named - for a time, for after this turn, and refused.
        private void AuditEditor(string where, List<string> findings)
        {
            foreach (string when in new[] { "at_time", "after_turn" })
            {
                using (Form dialog = BuildEditor(null))
                {
                    dialog.TopLevel = false;
                    SelectChoice(editorWhen, when);
                    if (when == "after_turn") editorSaid.Text = PromptRefusal("queue_full");
                    ShowEditorState();
                    Materialise(dialog);
                    dialog.PerformLayout();
                    Walk(dialog, where + "/" + when, findings);
                    AuditSpoken(where + "/" + when, dialog, findings);
                    if (editorWords.Box.Font.SizeInPoints < Font.SizeInPoints + ReadingLarger - 0.01f)
                        findings.Add(where + " :: the words are not at the reading size");
                }
                ForgetEditor();
            }
        }

        /// Find a conversation's dialog (AdvancedFind.cs), built and never shown, held to the standard audit's checks: nothing
        /// cut off, nothing scrolling sideways, every control named - with the list full of long names, and with no row and
        /// the line that says why.
        private void AuditFind(string where, List<string> findings)
        {
            foreach (bool empty in new[] { false, true })
            {
                using (Form dialog = BuildFind())
                {
                    dialog.TopLevel = false;
                    for (int i = 0; i < (empty ? 0 : 12); i++)
                        findRows.Add(new KeyValuePair<string, string>("0a1b2c3d-00" + i.ToString("00") + "-7000-8000-000000000000",
                                                                      new string((char)('a' + i), 6) + " " + new string('x', 66)));
                    findFailed = empty;
                    ShowFound();
                    Materialise(dialog);
                    dialog.PerformLayout();
                    string at = where + (empty ? "/empty" : "/full");
                    Walk(dialog, at, findings);
                    string off = ListOffCard(findList);
                    if (off != null) findings.Add(at + " :: its list is not on a card: " + off);
                    AuditSpoken(at, dialog, findings);
                }
                ForgetFind();
            }
        }

        /// The follow-through's dialog (AdvancedFollow.cs), built and never shown, held to the standard audit's checks: nothing
        /// cut off, nothing scrolling sideways, every control named, its list on History's card - with the longest answers it
        /// gives: linked exactly through three cut-offs of three limits, linked by time for a series, not linked, and unread.
        private void AuditFollow(string where, List<string> findings)
        {
            foreach (string kind in new[] { "exact", "time", "none", "failed" })
            {
                using (Form dialog = BuildFollow(new string('x', 72)))
                {
                    dialog.TopLevel = false;
                    ShowFollow(AuditFollowAnswer(kind));
                    Materialise(dialog);
                    dialog.PerformLayout();
                    string at = where + "/" + kind;
                    Walk(dialog, at, findings);
                    string off = ListOffCard(followList);
                    if (off != null) findings.Add(at + " :: its list is not on a card: " + off);
                    AuditSpoken(at, dialog, findings);
                }
                ForgetFollow();
            }
        }

        /// What advanced-prompt-follow answers at its longest of `kind` (control/follow.py's shape): no person's words in it.
        private static Dictionary<string, object> AuditFollowAnswer(string kind)
        {
            var answer = new Dictionary<string, object>();
            answer["done"] = kind != "failed";
            answer["refusal"] = kind == "failed" ? "state_unavailable" : null;
            answer["link"] = kind == "failed" ? null : kind;
            answer["why"] = kind == "none" ? "not_found" : null;
            answer["sent_at"] = 1767225600.0;
            answer["delivered_at"] = 1767225660.0;
            answer["occurrence"] = kind == "time" ? 29.0 : 1.0;
            answer["occurrences"] = kind == "time" ? 30.0 : 1.0;
            var steps = new List<object>();
            string[] limits = { "300m,10080m", "10080m", "codex:primary_hint" };
            string[] states = { "recovery_failed", "outcome_unverified", "waiting_reset" };
            string[] stages = { "ended", "ended", "waiting" };
            int count = kind == "exact" ? 3 : kind == "time" ? 1 : 0;
            for (int i = 0; i < count; i++)
            {
                var step = new Dictionary<string, object>();
                step["category"] = "usage_limit";
                step["limit_type"] = limits[i];
                step["detected_at"] = 1767226500.0 + i * 20000;
                step["reset_at"] = 1767244500.0 + i * 20000;
                step["outcome_at"] = stages[i] == "waiting" ? null : (object)(1767246000.0 + i * 20000);
                step["code"] = states[i];
                step["stage"] = stages[i];
                steps.Add(step);
            }
            answer["steps"] = steps;
            answer["end"] = kind == "exact" ? "waiting" : kind == "time" ? "ended" : "unknown";
            return answer;
        }

        /// The follow-through's dialog, built and never shown, and what it showed written into `record`: its title, the line
        /// that says how it was linked, its columns and rows, whether its list is on a card, and its buttons.
        private void AnswerFollow(Form dialog, Dictionary<string, object> record)
        {
            record["title"] = dialog.Text;
            record["said"] = followSaid.Text;
            var columns = new List<object>();
            foreach (ColumnHeader column in followList.Columns) columns.Add(column.Text);
            record["columns"] = columns;
            record["rows"] = ListCells(followList);
            record["list_card"] = ListOffCard(followList) ?? "";
            // v0.6.24-beta.2: no button of its own (nothing to answer); Esc and the title row's X close it (SoftDialog).
            var buttons = new List<object>();
            foreach (Button button in DialogButtons(dialog)) buttons.Add(button.Text);
            record["buttons"] = buttons;
            record["accept"] = dialog.AcceptButton == null && dialog.CancelButton == null && dialog is SoftDialog;
            dialog.Close();
        }

        /// Pending's one list with a row of each kind chosen in turn - a recovery, a reset rule, a queued message - the standard
        /// audit's checks at each, with the list's columns, the buttons under it in one row and no tab strip above it.
        private void AuditPendingKinds(string where, List<string> findings)
        {
            AdvancedAudited++;
            if (currentPage != "pending") findings.Add(where + " :: Pending is not the page showing");
            IntPtr made = pendingList.Handle;
            // Schedule...'s place at each choice: one place, whatever is chosen (the owner, 2026-10-24).
            var places = new HashSet<int>();
            foreach (string kind in new[] { null, KindRule, KindMessage, "none" })
            {
                int index = -1;
                for (int i = 0; i < pendingList.Items.Count && index < 0; i++)
                    if (Str(pendingList.Items[i].Tag as Dictionary<string, object>, RowKindKey) == kind) index = i;
                if (index < 0 && kind != "none") continue;
                foreach (ListViewItem item in pendingList.Items) item.Selected = false;
                if (index >= 0) pendingList.Items[index].Selected = true;
                UpdatePendingButtons();
                ShowExplain();
                PerformLayout();
                if (scheduleAddButton != null && OwnVisible(scheduleAddButton)) places.Add(scheduleAddButton.Left);
                string at = where + "/" + (kind ?? "recovery");
                AuditList(at + "/" + AuditName(pendingList), pendingList, findings);
                // The buttons under the list on one line at the window's size, whatever the chosen row's kind (the
                // owner, 2026-10-24: a button that wraps to a line of its own is the row grown).
                int rows = ButtonLines(cancelAllButton.Parent);
                if (rows > 1)
                {
                    int needs = RowNeeds(cancelAllButton.Parent);
                    findings.Add(at + " :: the buttons under Pending's list take " + rows + " lines: they need " + needs +
                                 " px of the row's " + cancelAllButton.Parent.ClientSize.Width);
                }
                Audit(at, findings);
                AuditSpoken(at, this, findings);
                AuditPins(at, findings);
            }
            if (places.Count > 1) findings.Add(where + " :: Schedule... moves as the chosen row changes");
        }

        // A conversation the audit's Chat page is opened at: the fixtures' shape, nobody's.
        private const string AuditChatThread = "0a1b2c3d-0000-7000-8000-00000000c0de";

        /// The Chat page with a conversation of two long messages, their counts and a turn in progress, a message of the
        /// page's on its way and the box, its tab shown beside the other seven and marked as the chosen one: the standard
        /// audit's checks. It reads nothing (Offline): what it shows is put in place here.
        private void AuditChat(string where, List<string> findings)
        {
            AdvancedAudited++;
            bool tabShown = chatTab != null && OwnVisible(chatTab);
            if (chatTab != null && !tabShown)
            {
                chatTab.Visible = true;
                HoldTabs();
            }
            string keptThread = chatThread;
            Dictionary<string, object> keptView = chatView;
            chatThread = AuditChatThread;
            chatView = AuditChatView();
            var item = new Dictionary<string, object>();
            item["id"] = ChatId;
            item["state"] = StateArmed;
            ShowChat();
            FillChatPage(item);
            PerformLayout();
            if (currentPage != ChatPageName || chatTab == null || !chatTab.Current)
                findings.Add(where + " :: the Chat page is not the one showing, or its tab is not marked as chosen");
            Audit(where, findings);
            AuditSpoken(where, this, findings);
            AuditPins(where, findings);
            chatThread = keptThread;
            chatView = keptView;
            chatPageShown = null;
            if (chatTab != null && !tabShown)
            {
                chatTab.Visible = false;
                HoldTabs();
            }
        }

        /// What advanced-chat-read answers at its fullest, for the audit: a turn of a long message each way with its counts,
        /// running, and a message of the page's waiting.
        private Dictionary<string, object> AuditChatView()
        {
            string longest = Word("page.chat.limit", "The usage limit is full: this message waits and is sent when it resets.") + " " +
                             Word("page.chat.in_progress", "In progress - approvals are answered in Codex.");
            var you = new Dictionary<string, object>();
            you["from"] = "you";
            you["words"] = longest;
            var codex = new Dictionary<string, object>();
            codex["from"] = "codex";
            codex["words"] = longest + " " + longest;
            var counts = new Dictionary<string, object>();
            counts["commands"] = 12.0;
            counts["files"] = 7.0;
            var turn = new Dictionary<string, object>();
            turn["messages"] = new List<object> { you, codex };
            turn["counts"] = counts;
            turn["status"] = "inProgress";
            var waiting = new Dictionary<string, object>();
            waiting["state"] = "waiting";
            var view = new Dictionary<string, object>();
            view["turns"] = new List<object> { turn };
            view["messages"] = new List<object> { waiting };
            view["words_limit"] = 4000.0;
            var limit = new Dictionary<string, object>();
            limit["full"] = true;
            view["limit"] = limit;
            return view;
        }

        /// How wide a button row's visible buttons and the chosen row's group are together, with their margins.
        private int RowNeeds(Control row)
        {
            int needs = 0;
            foreach (Control control in row.Controls)
                if (OwnVisible(control) && (control is Button || control == kindButtons))
                    needs += control.Width + control.Margin.Horizontal;
            return needs;
        }

        /// How many lines the visible buttons of a button row stand on - those in a group within it too.
        private int ButtonLines(Control row)
        {
            var tops = new HashSet<int>();
            foreach (Control control in row.Controls)
            {
                if (!OwnVisible(control)) continue;
                if (control is Button) tops.Add(control.Top);
                else if (control == kindButtons) tops.Add(control.Top);
            }
            return tops.Count;
        }

        /// History with the completed messages listed after the recoveries and Delete completed under them: the standard
        /// audit's checks, with the list's columns.
        private void AuditHistoryDone(string where, List<string> findings)
        {
            AdvancedAudited++;
            if (currentPage != "history") findings.Add(where + " :: History is not the page showing");
            if (joinedDone.Count > 0 && (historyClear == null || !historyClear.Enabled))
                findings.Add(where + " :: Clear history is not offered beside the completed messages");
            AuditList(where + "/" + AuditName(historyList), historyList, findings);
            Audit(where, findings);
            AuditSpoken(where, this, findings);
            AuditPins(where, findings);
        }

        /// early_reset's reading in Pending's Why it is waiting, at its longest sentence, with the first usage-limited recovery
        /// chosen: the standard audit's checks - and none of the line it had until the owner's decision of 2026-10-24.
        private void AuditEarly(string where, List<string> findings)
        {
            AdvancedAudited++;
            Dictionary<string, object> longest = null;
            int widest = -1;
            foreach (string read in new[] { "available", "still_limited", "unknown", "not_read" })
            {
                var line = new Dictionary<string, object>();
                line["checked_at"] = 1767225600.0;
                line["read"] = read;
                line["available_at"] = 1767225300.0;
                line["confirm_at"] = 1767225600.0;
                line["lifted"] = false;
                int length = EarlyText(line).Length;
                if (length > widest)
                {
                    widest = length;
                    longest = line;
                }
            }
            earlyShown = longest;
            ShowExplain();
            PerformLayout();
            if (currentPage != "pending")
                findings.Add(where + " :: Pending is not the page showing");
            Audit(where, findings);
            AuditSpoken(where, this, findings);
            AuditPins(where, findings);
            earlyShown = null;
            ShowExplain();
        }

        /// How many tabs (NavButton) a page holds: a tab strip of its own, which Pending no longer has (the owner's decision
        /// of 2026-10-24).
        private static int StrayTabs(Control parent)
        {
            int found = 0;
            foreach (Control child in parent.Controls)
            {
                if (child is NavButton) found++;
                found += StrayTabs(child);
            }
            return found;
        }

        /// Whether `control` is `parent` or one of its descendants.
        private static bool Within(Control control, Control parent)
        {
            for (Control c = control; c != null; c = c.Parent)
                if (c == parent) return true;
            return false;
        }

        /// A control's children as an array, for a loop that may meet a control with none.
        private static Control[] ControlsOf(Control parent)
        {
            var found = new Control[parent.Controls.Count];
            parent.Controls.CopyTo(found, 0);
            return found;
        }

        private void AuditAdvanced(string where, List<string> findings)
        {
            AdvancedAudited++;
            if (currentPage != AdvancedPageName || advancedPage == null || !OwnVisible(advancedPage))
                findings.Add(where + " :: the page is not the one showing");
            if (advancedTab == null || !OwnVisible(advancedTab))
                findings.Add(where + " :: the page's tab is not showing");
            Audit(where, findings);
            AuditSpoken(where, this, findings);
            AuditPins(where, findings);
            if (advancedList != null) AuditList(where + "/" + AuditName(advancedList), advancedList, findings);
        }

        /// The report's card as `state` has it - on, watched or off, with what was written, checked, ended and said -
        /// or as nothing was ever done, for null: what the layout audit lays out (AdvancedLayoutAudit).
        private void AdoptReportState(Dictionary<string, object> item, Dictionary<string, object> state)
        {
            if (item != null)
            {
                string standing = Str(state, "state") ?? StateArmed;
                item["state"] = standing;
                item["stored"] = standing;
            }
            reportBuilt = Map(state, "built");
            reportChecked = Map(state, "checked");
            reportLast = Map(state, "last");
            reportTold = Str(state, "told");
            reportJobKind = Str(state, "job");
            reportJob = reportJobKind == null ? null : "audit";
            reportLoginText = Str(state, "login") ?? "";
            reportWordText = Str(state, "word") ?? "";
        }

        // ---------------------------------------------------------------- driving the page
        /// The page driven as a person would, from `scenarioJson`: {"answers": [the dialog's answers], "script": {command
        /// or "<command> <capability>": [replies, as the bridge gives them]}, "steps": [...]}. A step is one of
        ///   {"do": "snapshot", "reply": a dashboard reply}   read, as the window's clock reads one (ApplySnapshot)
        ///   {"do": "unavailable"}                             a read that failed (MarkUnavailable)
        ///   {"do": "show"}                                    the tab pressed
        ///   {"do": "page", "name": ...}                       another page's tab pressed
        ///   {"do": "example"}                                 See an example... pressed on the open capability: its view
        ///                                                     built and never shown, what it showed into "dialogs"
        ///   {"do": "choose", "id": ...}                       that capability's row chosen in the list
        ///   {"do": "press", "button": on|watch|off|all_off|   a button pressed, if it can be: the page's, Keep it on's
        ///    keep_on|send_again|let_go|report_write|          or the report card's - or (v0.6.20) the account card's
        ///    report_save|report_check|report_send|
        ///    account_switch|account_restart|account_later}
        ///   {"do": "type", "into": login|word, "text": ...}  text typed into one of the report's boxes, whole
        ///   {"do": "poll"}                                    the running report job read, as the page's clock reads it
        ///   {"do": "poll_account"}                            the account card read again, as its timer reads it (v0.6.20)
        ///   {"do": "tick_python"}                             the Python version card's timer ticks once (v0.6.23)
        ///   {"do": "save_to", "path": ...}                    the file the save dialog would answer with
        ///   {"do": "hourly", "value": n}                      the hourly limit chosen, and the pause after it over
        ///   {"do": "set_option", "key": ..., "value": n}      a choice made in that choice's drop-down
        ///   {"do": "rule", "tag": ..., "sampled": ...,        a new rule's fields filled - its code typed, or taken from the
        ///    "from": ..., "to": ..., "kind": ...}             samples' drop-down - and Add rule pressed, if it can be
        ///   {"do": "remove", "rule": n}                       that rule's Remove pressed, if it can be
        ///   {"do": "analytics_toggle", "project": key}        a project's Show or Hide conversations pressed ("" for Other)
        ///   {"do": "pick_model", "pool": ..., "model": id}     a model chosen in that quota's drop-down ("" for none)
        ///   {"do": "wording", "key": ..., "text": ...}         a wrap-up wording box filled and its Save words pressed
        ///   {"do": "custom_option", "key": ...,               Custom... chosen in that choice's drop-down, and its dialog -
        ///    "value": n | "cancel": true}                     built, never shown - given n and Use this value pressed, or
        ///                                                     Cancel pressed; what it said into "dialogs" (a clock's
        ///                                                     "value" its hour, with "minute" beside it, v0.6.20)
        ///   {"do": "send_now", "id": ...}                     that waiting recovery's Send now pressed, if it can be
        ///   {"do": "reset_add", "family": "bucket minutes",   a reset form filled - its window chosen first, then which
        ///    "ordinal": ..., "repeat": once|every,            one, how often and whether it asks, or the conversation and
        ///    "ask": own|ask, "thread": ..., "words": ...}     the words - and Add pressed, if it can be
        ///   {"do": "reset_cancel"|"reset_go_on"|              that rule's Cancel or Go on counting pressed on the page, or
        ///    "scheduled_cancel"|"scheduled_go_on", "rule": n} in Pending's scheduled group, if it can be
        ///   {"do": "credit_now", "rule": n | "family": ...}   a Use a reset credit now... pressed, if it can be
        ///   {"do": "ctrl-tab", "shift": bool}                 Ctrl+Tab, or Ctrl+Shift+Tab
        ///   {"do": "reply", "key": ..., "with": [...]}        what the bridge answers from now on
        ///   {"do": "answer", "with": [...]}                   what the person answers the next questions
        ///   {"do": "busy", "on": bool}                        another action under way, or over (SetBusy), as a request
        ///                                                     in flight holds the page
        ///   {"do": "hold", "on": bool}                        the bridge's answers held from now on, as a slow bridge holds
        ///                                                     them - or let go, each request's answer in turn (v0.6.23)
        ///   {"do": "chat_type", "text": ..., "caret": n,      the chat's box written in, its caret at n with `selected`
        ///    "selected": n}                                   characters chosen after it, as a person leaves it (v0.6.23)
        ///   {"do": "courier", "button": "save ntfy"}          a courier card's button pressed, if it can be (v0.6.20)
        ///   {"do": "remote", "button": "copy api"}            a remote card's button pressed ("copy api", "copy token", "token api", "pair telegram", "open notices"),
        ///                                                     what it copies kept (v0.6.22)
        ///   {"do": "courier_type", "into": "ntfy.url",       one of the courier card's boxes filled
        ///    "text": ...}
        ///   {"do": "look"}                                    what the page shows now, into "looks"
        ///   {"do": "reopen"}                                  the arguments a reopen would start the next window with,
        ///                                                     here (ReopenArguments), into "reopened"
        ///   {"do": "open", "arguments": "..."}                a window opened with these arguments: read as Main and
        ///                                                     BuildDashboard read them, and its first page shown as Load
        ///                                                     shows it
        /// What it returns is the page as it was left (Look), with every look taken, every request sent ("<command>
        /// <argument>"), every question asked, every notice told, each press of a button that could not be
        /// pressed, and each Custom... dialog opened (v0.6.16 final): its title, what it said above its number on
        /// opening and after Use this value, the number it opened with, its buttons, and what the Settings page's audit
        /// of its dialogs finds in it.
        internal static string AdvancedPageRun(string stringsJson, string scenarioJson)
        {
            var result = new Dictionary<string, object>();
            // v0.6.22: at the scale the scenario names ("scale", 1.0 for 100 %), or the system's.
            object scaled = Get(Json.Parse(scenarioJson) as Dictionary<string, object>, "scale");
            WithAdvancedWindow(stringsJson, scaled is double ? (double)scaled : SystemScale, delegate(SettingsForm form)
            {
                var scenario = Json.Parse(scenarioJson) as Dictionary<string, object> ?? new Dictionary<string, object>();
                form.advancedScript = new Dictionary<string, List<object>>();
                foreach (KeyValuePair<string, object> pair in Map(scenario, "script") ?? new Dictionary<string, object>())
                    form.advancedScript[pair.Key] = new List<object>(pair.Value as List<object> ?? new List<object>());
                foreach (object answer in Items(scenario, "answers") ?? new List<object>()) form.advancedAnswers.Add(Equals(answer, true));
                foreach (object position in Items(scenario, "switches") ?? new List<object>()) form.advancedSwitchAnswers.Add(Equals(position, true));
                var looks = new List<object>();
                var disabled = new List<object>();
                var reopened = new List<object>();
                var dialogs = new List<object>();
                foreach (object entry in Items(scenario, "steps") ?? new List<object>())
                {
                    var step = entry as Dictionary<string, object>;
                    string what = Str(step, "do");
                    if (what == "snapshot") form.ApplySnapshot(Map(step, "reply"));
                    else if (what == "unavailable") form.MarkUnavailable();
                    else if (what == "show")
                    {
                        form.ShowAdvanced();
                        Materialise(form);
                        form.PerformLayout();
                    }
                    else if (what == "page") form.ShowPage(Str(step, "name"));
                    // v0.6.20: See an example... pressed on the open capability, its view built and never shown; what it
                    // showed into "dialogs" (AdvancedExamples.cs ExampleLook).
                    else if (what == "example") dialogs.Add(form.ExampleLook());
                    else if (what == "choose") form.ChooseAdvanced(Str(step, "id"));
                    else if (what == "press")
                    {
                        string name = Str(step, "button");
                        Button button = name == "on" ? form.advancedOn : name == "watch" ? form.advancedWatch
                                      : name == "off" ? form.advancedOff : name == "all_off" ? form.advancedAllOff
                                      : name == "keep_on" ? form.keepOnButton : name == "send_again" ? form.sendAgainButton
                                      : name == "let_go" ? form.letGoButton
                                      : name == "account_switch" ? form.accountSwitch
                                      : name == "account_restart" ? form.accountRestart
                                      : name == "account_later" ? form.accountLater
                                      : name == "report_write" ? form.reportWrite : name == "report_save" ? form.reportSave
                                      : name == "report_check" ? form.reportCheck : name == "report_send" ? form.reportSend
                                      : name == "queue_go" ? form.queueAdd
                                      : name == "models_again" ? form.modelsAgain
                                      : name == "analytics_save" ? form.analyticsSave : null;
                        if (button == null || !button.Enabled || !OwnVisible(button)) disabled.Add(name);
                        else Pressed.Invoke(button, new object[] { EventArgs.Empty });
                    }
                    else if (what == "hourly")
                    {
                        if (form.advancedHourly == null || !form.advancedHourly.Enabled) disabled.Add("hourly");
                        else
                        {
                            form.advancedHourly.Spin.Value = Whole(Get(step, "value"));
                            if (form.hourlyTimer != null) form.hourlyTimer.Stop();
                            form.SetHourly(form.hourlyChosen);
                        }
                    }
                    else if (what == "set_option" && form.advancedSwitches.Exists(delegate(SoftCheck each) { return Equals(each.Tag, Str(step, "key")); }))
                    {
                        // An on/off choice (v0.6.16 final): its switch pressed where the value asked for is not the one it
                        // shows - as UI Automation presses it, its default action, or with "by": "keyboard" as Space does -
                        // and nothing sent where it is.
                        SoftCheck toggle = form.advancedSwitches.Find(delegate(SoftCheck each) { return Equals(each.Tag, Str(step, "key")); });
                        if (!toggle.Enabled) disabled.Add("set_option");
                        else if ((Whole(Get(step, "value")) == SwitchOn) != toggle.Checked)
                        {
                            if (Str(step, "by") == "keyboard")
                            {
                                KeyGoesDown.Invoke(toggle, new object[] { new KeyEventArgs(Keys.Space) });
                                KeyComesUp.Invoke(toggle, new object[] { new KeyEventArgs(Keys.Space) });
                            }
                            else toggle.AccessibilityObject.DoDefaultAction();
                        }
                    }
                    else if (what == "pick_model")
                    {
                        SoftCombo models = form.modelChoices.Find(delegate(SoftCombo each) { return Equals(each.Tag, Str(step, "pool")); });
                        int at = -1;
                        for (int n = 0; models != null && n < models.Items.Count; n++)
                            if (((Choice)models.Items[n]).Value == (Str(step, "model") ?? "")) at = n;
                        if (models == null || !models.Enabled || at < 0) disabled.Add("pick_model");
                        else
                        {
                            models.SelectedIndex = at;
                            form.PickModel(Str(step, "pool"), models);
                        }
                    }
                    else if (what == "set_option")
                    {
                        SoftCombo combo = form.advancedChoices.Find(delegate(SoftCombo each) { return Equals(each.Tag, Str(step, "key")); });
                        if (combo == null || !combo.Enabled) disabled.Add("set_option");
                        else
                        {
                            Choose(combo, Convert.ToString(Whole(Get(step, "value")), System.Globalization.CultureInfo.InvariantCulture));
                            Committed.Invoke(combo, new object[] { EventArgs.Empty });
                        }
                    }
                    else if (what == "rule")
                    {
                        if (form.ruleAdd == null || !form.ruleAdd.Enabled) disabled.Add("rule");
                        else
                        {
                            if (Str(step, "sampled") != null && form.ruleSampled != null)
                            {
                                Choose(form.ruleSampled, Str(step, "sampled"));
                                Committed.Invoke(form.ruleSampled, new object[] { EventArgs.Empty });
                            }
                            if (Str(step, "tag") != null) form.ruleTag.Box.Text = Str(step, "tag");
                            form.ruleFrom.Box.Text = Str(step, "from") ?? "";
                            form.ruleTo.Box.Text = Str(step, "to") ?? "";
                            if (Str(step, "kind") != null) Choose(form.ruleKind, Str(step, "kind"));
                            Pressed.Invoke(form.ruleAdd, new object[] { EventArgs.Empty });
                        }
                    }
                    else if (what == "custom_option")
                    {
                        string key = Str(step, "key") ?? "";
                        SoftCombo combo = form.advancedChoices.Find(delegate(SoftCombo each) { return Equals(each.Tag, key); });
                        if (combo == null || !combo.Enabled || !form.customPicks.ContainsKey(key)) disabled.Add("custom_option");
                        else
                        {
                            var record = new Dictionary<string, object>();
                            record["key"] = key;
                            var found = new List<string>();
                            form.AuditCustomValues("custom_option", new HashSet<string>(), found);
                            record["findings"] = new List<object>(found.ToArray());
                            Dictionary<string, object> answer = step;
                            form.customAnswer = delegate(Form dialog) { form.AnswerCustom(dialog, answer, record); };
                            try
                            {
                                Choose(combo, CustomChoice);
                                Committed.Invoke(combo, new object[] { EventArgs.Empty });
                            }
                            finally
                            {
                                form.customAnswer = null;
                            }
                            dialogs.Add(record);
                        }
                    }
                    else if (what == "wording")
                    {
                        SoftTextArea box;
                        Button save;
                        if (!form.wordingBoxes.TryGetValue(Str(step, "key") ?? "", out box) ||
                            !form.wordingSaves.TryGetValue(Str(step, "key") ?? "", out save) || !save.Enabled)
                            disabled.Add("wording");
                        else
                        {
                            box.Box.Text = Str(step, "text") ?? "";
                            Pressed.Invoke(save, new object[] { EventArgs.Empty });
                        }
                    }
                    else if (what == "send_now")
                    {
                        Button send = form.sendNowButtons.Find(delegate(Button each) { return Equals(each.Tag, Str(step, "id")); });
                        if (send == null || !send.Enabled) disabled.Add("send_now");
                        else Pressed.Invoke(send, new object[] { EventArgs.Empty });
                    }
                    else if (what == "reset_add")
                    {
                        if (form.resetAdd == null || form.resetFamily == null) disabled.Add("reset_add");
                        else
                        {
                            if (Str(step, "family") != null)
                            {
                                Choose(form.resetFamily, Str(step, "family"));
                                Committed.Invoke(form.resetFamily, new object[] { EventArgs.Empty });
                            }
                            foreach (KeyValuePair<string, SoftCombo> field in new Dictionary<string, SoftCombo> {
                                         { "ordinal", form.resetOrdinal }, { "repeat", form.resetRepeat }, { "ask", form.resetAsk },
                                         { "thread", form.resetConversation } })
                                if (Str(step, field.Key) != null && field.Value != null)
                                {
                                    Choose(field.Value, Str(step, field.Key));
                                    Committed.Invoke(field.Value, new object[] { EventArgs.Empty });
                                }
                            if (Str(step, "words") != null && form.resetWords != null) form.resetWords.Box.Text = Str(step, "words");
                            // v0.6.20 (#50): the conversation found by searching - Find a conversation... pressed and its
                            // dialog answered as "find" says, never shown; what it showed into "dialogs".
                            Dictionary<string, object> look = Map(step, "find");
                            if (look != null)
                            {
                                var found = new Dictionary<string, object>();
                                if (form.resetFind == null) disabled.Add("reset_find");
                                else
                                {
                                    form.findAnswer = delegate(Form finder) { form.AnswerFind(finder, look, found); };
                                    try { Pressed.Invoke(form.resetFind, new object[] { EventArgs.Empty }); }
                                    finally { form.findAnswer = null; }
                                    found["picked"] = form.resetConversation == null || form.resetConversation.SelectedItem == null
                                        ? null : ((Choice)form.resetConversation.SelectedItem).Value;
                                    found["offered"] = ItemsOf(form.resetConversation);
                                    dialogs.Add(found);
                                }
                            }
                            if (!form.resetAdd.Enabled) disabled.Add("reset_add");
                            else Pressed.Invoke(form.resetAdd, new object[] { EventArgs.Empty });
                        }
                    }
                    else if (what == "scheduled_cancel" || what == "scheduled_go_on")
                    {
                        // v0.6.19: the rule's row chosen on Pending's one list, then its Cancel or Go on pressed.
                        form.ChooseScheduledRow("rule " + Whole(Get(step, "rule")).ToString(System.Globalization.CultureInfo.InvariantCulture));
                        Button button = what == "scheduled_cancel" ? form.scheduleCancelButton : form.scheduleGoOnButton;
                        if (button == null || !button.Enabled) disabled.Add(what);
                        else Pressed.Invoke(button, new object[] { EventArgs.Empty });
                    }
                    else if (what == "history_select")
                    {
                        // v0.6.19: a History row chosen, as a click on it chooses it.
                        int index = (int)Number(step, "index");
                        if (form.historyList == null || index < 0 || index >= form.historyList.Items.Count) disabled.Add("history_select");
                        else
                        {
                            IntPtr made = form.historyList.Handle;
                            form.historyList.SelectedIndices.Clear();
                            form.historyList.Items[index].Selected = true;
                            form.UpdateHistoryButtons();
                        }
                    }
                    else if (what == "history_follow")
                    {
                        // v0.6.20 (#50): the chosen History row's Follow through... pressed ("by": "button", if it can be) or
                        // the row double-clicked ("by": "double") - the dialog answered, never shown; what it showed into
                        // "dialogs".
                        var record = new Dictionary<string, object>();
                        form.followAnswer = delegate(Form dialog) { form.AnswerFollow(dialog, record); };
                        try
                        {
                            if (Str(step, "by") == "double") form.FollowOpened(Selected(form.historyList));
                            else if (form.followButton == null || !form.followButton.Enabled || !OwnVisible(form.followButton))
                                disabled.Add("history_follow");
                            else Pressed.Invoke(form.followButton, new object[] { EventArgs.Empty });
                        }
                        finally
                        {
                            form.followAnswer = null;
                        }
                        if (record.Count > 0) dialogs.Add(record);
                    }
                    else if (what == "pending_open")
                    {
                        // v0.6.19: a double click on the chosen Pending row, as the list answers it (EditionRowOpened for a row
                        // of this edition's own) - the editor it opens answered as "editor" says, never shown.
                        var opened = Selected(form.pendingList);
                        var record = new Dictionary<string, object>();
                        Dictionary<string, object> answer = Map(step, "editor");
                        if (answer == null)
                        {
                            answer = new Dictionary<string, object>();
                            answer["press"] = "cancel";
                        }
                        form.editorAnswer = delegate(Form dialog) { form.AnswerEditor(dialog, answer, record); };
                        try
                        {
                            if (EditionRow(opened)) form.EditionRowOpened(opened);
                            else disabled.Add("pending_open");
                        }
                        finally
                        {
                            form.editorAnswer = null;
                        }
                        if (record.Count > 0) dialogs.Add(record);
                    }
                    else if (what == "pending_select")
                    {
                        // v0.6.19: a Pending row chosen, as a click on it chooses it - its Why it is waiting with it.
                        int index = (int)Number(step, "index");
                        if (form.pendingList == null || index < 0 || index >= form.pendingList.Items.Count) disabled.Add("pending_select");
                        else
                        {
                            // A list with no window of its own keeps no selection: given one first, as showing it would.
                            IntPtr made = form.pendingList.Handle;
                            form.pendingList.SelectedIndices.Clear();
                            form.pendingList.Items[index].Selected = true;
                            form.UpdatePendingButtons();
                            form.ShowExplain();
                        }
                    }
                    else if (what == "usage_asked") form.UsageAsked();
                    else if (what == "pending_none")
                    {
                        // v0.6.19: no Pending row chosen.
                        IntPtr made = form.pendingList.Handle;
                        foreach (ListViewItem item in form.pendingList.Items) item.Selected = false;
                        form.UpdatePendingButtons();
                    }
                    else if (what == "chat_tab") form.OpenChat();
                    else if (what == "chat_poll") form.ChatPoll();      // v0.6.20: the chat's two-second read, once
                    else if (what == "chat_send")
                    {
                        // v0.6.20: a message written in the chat's box and Send... pressed (answered as "answer" says).
                        form.chatDraft = Str(step, "text") ?? "";
                        form.SendChat();
                    }
                    else if (what == "chat_open")
                    {
                        // v0.6.19: the Advanced features card's Open the chat, pressed if it can be.
                        if (form.chatOpen == null || !form.chatOpen.Enabled) disabled.Add("chat_open");
                        else Pressed.Invoke(form.chatOpen, new object[] { EventArgs.Empty });
                    }
                    else if (what == "chat_argument")
                    {
                        // v0.6.19: the window started with `--chat=<conversation>`, as a notice's click starts it: read, then
                        // the page it opens on, as ReturnToAdvanced opens it once the edition has answered.
                        ChatArgumentParsed(Str(step, "argument"));
                        if (!form.OpenAskedChat()) disabled.Add("chat_argument");
                    }
                    else if (what == "scheduled_choose") form.ChooseScheduledRow(Str(step, "key"));
                    else if (what == "editor_shown")
                    {
                        // v0.6.24 final (live re-check 3, L5: Schedule... showed its window 2.5 s after the press): Schedule...
                        // pressed and its editor shown as a person's is - top level, held off the screen until painted, then
                        // faded in - but 30000 px off every screen and never activated, timed from the press (EditorShown).
                        var record = new Dictionary<string, object>();
                        var clock = System.Diagnostics.Stopwatch.StartNew();
                        form.editorShow = delegate(Form dialog) { form.EditorShown(dialog, clock, record); };
                        try
                        {
                            if (form.scheduleAddButton == null || !form.scheduleAddButton.Enabled) disabled.Add("editor_shown");
                            else Pressed.Invoke(form.scheduleAddButton, new object[] { EventArgs.Empty });
                        }
                        finally
                        {
                            form.editorShow = null;
                        }
                        record["closed"] = clock.Elapsed.TotalMilliseconds;
                        dialogs.Add(record);
                    }
                    else if (what == "timeline_shown")
                    {
                        // v0.6.24 final (L5): the Timeline - the dialog the editor is held to - built for the first recovery
                        // in Pending, shown and timed as the editor is (EditorShown), from the moment it is asked for.
                        var record = new Dictionary<string, object>();
                        record["kind"] = "timeline";
                        Dictionary<string, object> first = null;
                        foreach (object listed in Items(form.snapshot, "pending") ?? new List<object>())
                            if (first == null) first = listed as Dictionary<string, object>;
                        var events = new List<object>();
                        var happened = new Dictionary<string, object>();
                        happened["at"] = 1.8e9;
                        happened["code"] = "detected";
                        happened["to_code"] = "waiting_reset";
                        events.Add(happened);
                        var clock = System.Diagnostics.Stopwatch.StartNew();
                        if (first == null) disabled.Add("timeline_shown");
                        else using (Form dialog = form.BuildTimeline(first, events, null)) form.EditorShown(dialog, clock, record);
                        dialogs.Add(record);
                    }
                    else if (what == "scheduled_press")
                    {
                        // v0.6.19 (#50): one of the Scheduled tab's buttons pressed, if it can be - the editor it opens
                        // answered as "editor" says, never shown; what it showed into "dialogs".
                        string name = Str(step, "button");
                        Button button = name == "add" ? form.scheduleAddButton : name == "card_add" ? form.queueAdd
                                      : name == "edit" ? form.scheduleEditButton
                                      : name == "cancel" ? form.scheduleCancelButton : name == "go_on" ? form.scheduleGoOnButton
                                      : name == "clear" ? form.historyClear : null;
                        if (button == null || !button.Enabled) disabled.Add("scheduled_press " + name);
                        else
                        {
                            var record = new Dictionary<string, object>();
                            Dictionary<string, object> answer = Map(step, "editor");
                            if (answer == null)
                            {
                                answer = new Dictionary<string, object>();
                                answer["press"] = "cancel";
                            }
                            form.editorAnswer = delegate(Form dialog) { form.AnswerEditor(dialog, answer, record); };
                            try
                            {
                                Pressed.Invoke(button, new object[] { EventArgs.Empty });
                            }
                            finally
                            {
                                form.editorAnswer = null;
                            }
                            if (record.Count > 0)
                            {
                                record["saved"] = (double)form.editorSaved;
                                dialogs.Add(record);
                            }
                        }
                    }
                    else if (what == "reset_cancel" || what == "reset_go_on" || what == "credit_now")
                    {
                        List<Button> buttons = what == "reset_cancel" ? form.resetCancels : what == "reset_go_on" ? form.resetGoOns
                                             : form.creditNowButtons;
                        object key = Get(step, "rule") ?? Get(step, "family");
                        Button found = buttons.Find(delegate(Button each) { return Equals(each.Tag, key); });
                        if (found == null || !found.Enabled) disabled.Add(what);
                        else Pressed.Invoke(found, new object[] { EventArgs.Empty });
                    }
                    else if (what == "editor")
                    {
                        // v0.6.19 (#50): the editor opened - for a new message, or for the prompt `prompt` - filled and
                        // answered as `step` says, never shown; what it showed and said into "editors".
                        var record = new Dictionary<string, object>();
                        Dictionary<string, object> answer = step;
                        Dictionary<string, object> row = null;
                        if (Get(step, "prompt") != null)
                            foreach (object listed in Items(form.advancedPrompts, "prompts") ?? new List<object>())
                                if (Equals(Get(listed as Dictionary<string, object>, "prompt_id"), Get(step, "prompt")))
                                    row = listed as Dictionary<string, object>;
                        form.editorAnswer = delegate(Form dialog) { form.AnswerEditor(dialog, answer, record); };
                        try
                        {
                            form.OpenEditor(row);
                        }
                        finally
                        {
                            form.editorAnswer = null;
                        }
                        record["saved"] = (double)form.editorSaved;
                        dialogs.Add(record);
                    }
                    else if (what == "hold")
                    {
                        form.advancedHolding = Equals(Get(step, "on"), true);
                        if (!form.advancedHolding)
                        {
                            var held = new List<MethodInvoker>(form.advancedHeld);
                            form.advancedHeld.Clear();
                            foreach (MethodInvoker answer in held) answer();
                        }
                    }
                    else if (what == "chat_type")
                    {
                        if (form.chatWords == null) disabled.Add("chat_type");
                        else
                        {
                            TextBox box = form.chatWords.Box;
                            // A box with no window of its own keeps no caret: given one first, as showing it would.
                            IntPtr made = box.Handle;
                            box.Text = Str(step, "text") ?? "";
                            box.Select(Whole(Get(step, "caret")), Whole(Get(step, "selected")));
                        }
                    }
                    else if (what == "busy")
                    {
                        form.SetBusy(Equals(Get(step, "on"), true));
                        form.UpdateAdvancedButtons();
                    }
                    else if (what == "courier")
                    {
                        // v0.6.20: one of the courier card's buttons by its tag ("save ntfy", "test ntfy", "pair telegram").
                        Button found = form.courierButtons.Find(delegate(Button each) { return Equals(each.Tag, Str(step, "button")); });
                        if (found == null || !found.Enabled) disabled.Add("courier " + Str(step, "button"));
                        else Pressed.Invoke(found, new object[] { EventArgs.Empty });
                    }
                    else if (what == "remote")
                    {
                        // v0.6.22: one of the remote cards' buttons by its tag; what it copies goes to `remote_copied`,
                        // never the clipboard.
                        if (form.remoteCopied == null) form.remoteCopied = new List<string>();
                        Button found = form.remoteButtons.Find(delegate(Button each) { return Equals(each.Tag, Str(step, "button")); });
                        if (found == null || !found.Enabled) disabled.Add("remote " + Str(step, "button"));
                        else Pressed.Invoke(found, new object[] { EventArgs.Empty });
                    }
                    else if (what == "tick")
                    {
                        // v0.6.23: a row of the power tasks' or the saved accounts' card ticked, by its id.
                        List<CheckBox> rows = Str(step, "card") == "power" ? form.powerTaskRows : form.accountsRows;
                        CheckBox found = rows.Find(delegate(CheckBox each) { return Equals(each.Tag, Str(step, "id")); });
                        if (found == null || !found.Enabled) disabled.Add("tick " + Str(step, "id"));
                        else found.Checked = true;
                    }
                    else if (what == "read_card")
                    {
                        if (Str(step, "card") == "power") form.ReadPowerTasks(null);
                        else form.ReadAccounts(null);
                    }
                    else if (what == "courier_type")
                    {
                        // and one of its boxes, "<channel>.<field>", filled whole.
                        SoftTextArea box;
                        if (!form.courierBoxes.TryGetValue(Str(step, "into") ?? "", out box)) disabled.Add("courier_type " + Str(step, "into"));
                        else box.Box.Text = Str(step, "text") ?? "";
                    }
                    else if (what == "fleet_alias")
                    {
                        // v0.6.22: this PC's name typed into the card, and a folder as Windows' own dialog would hand it over.
                        if (form.fleetAlias == null) disabled.Add("fleet_alias");
                        else form.fleetAlias.Box.Text = Str(step, "text") ?? "";
                    }
                    else if (what == "fleet_folder") form.ChooseFleetFolder(Str(step, "path") ?? "");
                    else if (what == "fleet_folder_typed")
                    {
                        // and a folder typed or pasted into its box (the reachability audit's M14).
                        if (form.fleetFolder == null) disabled.Add("fleet_folder_typed");
                        else form.fleetFolder.Box.Text = Str(step, "text") ?? "";
                    }
                    else if (what == "fleet_save")
                    {
                        if (form.fleetSave == null || !form.fleetSave.Enabled) disabled.Add("fleet_save");
                        else Pressed.Invoke(form.fleetSave, new object[] { EventArgs.Empty });
                    }
                    else if (what == "run_stop")
                    {
                        Button stop = form.runStops.Find(delegate(Button each) { return Equals(each.Tag, Str(step, "key")); });
                        if (stop == null || !stop.Enabled) disabled.Add("run_stop");
                        else Pressed.Invoke(stop, new object[] { EventArgs.Empty });
                    }
                    else if (what == "analytics_toggle")
                    {
                        // v0.6.20: a project's Show conversations or Hide conversations pressed (AdvancedAnalytics.cs).
                        Button toggle = form.analyticsToggles.Find(delegate(Button each) { return Equals(each.Tag, Str(step, "project") ?? ""); });
                        if (toggle == null || !toggle.Enabled) disabled.Add("analytics_toggle");
                        else Pressed.Invoke(toggle, new object[] { EventArgs.Empty });
                    }
                    else if (what == "remove")
                    {
                        Button remove = form.ruleRemoves.Find(delegate(Button each) { return Equals(each.Tag, Get(step, "rule")); });
                        if (remove == null || !remove.Enabled) disabled.Add("remove");
                        else Pressed.Invoke(remove, new object[] { EventArgs.Empty });
                    }
                    else if (what == "ctrl-tab")
                    {
                        Keys keys = Keys.Control | Keys.Tab | (Equals(Get(step, "shift"), true) ? Keys.Shift : Keys.None);
                        var message = new Message();
                        // As a key reaches the window: its command keys first, then the key preview (BuildDashboard).
                        if (!form.ProcessCmdKey(ref message, keys)) form.OnKeyDown(new KeyEventArgs(keys));
                    }
                    else if (what == "type")
                    {
                        SoftTextArea box = Str(step, "into") == "word" ? form.reportWord : form.reportLogin;
                        if (box == null || !OwnVisible(box)) disabled.Add("type " + Str(step, "into"));
                        else box.Box.Text = Str(step, "text") ?? "";
                    }
                    else if (what == "poll") form.PollReport();
                    else if (what == "poll_python") form.ReadPython(null);    // v0.6.23: the Python version card reads itself.
                    else if (what == "tick_python") form.PollPython();     // and its timer's tick, which reads only on screen
                    else if (what == "poll_account") form.ReadAccount(null);    // v0.6.20: the account card read again
                    else if (what == "save_to") form.advancedSaveTo = Str(step, "path");
                    else if (what == "reply")
                        form.advancedScript[Str(step, "key") ?? ""] = new List<object>(Items(step, "with") ?? new List<object>());
                    else if (what == "answer")
                        foreach (object answer in Items(step, "with") ?? new List<object>()) form.advancedAnswers.Add(Equals(answer, true));
                    else if (what == "look") looks.Add(form.Look());
                    else if (what == "reopen")
                        reopened.Add(ReopenArguments(form.currentPage ?? form.firstPage, form.currentSection,
                                                     new Rectangle(100, 100, 1000, 700), false, "system", "soft", 1,
                                                     Padding.Empty, form.FocusName()));
                    else if (what == "open")
                    {
                        OpenRequest parsed = ParseArguments((Str(step, "arguments") ?? "").Split(' '));
                        form.request.Page = parsed.Page;
                        form.request.Focus = parsed.Focus;
                        // BuildDashboard's first page, and the page's note of it (DashboardBuilt); then Load's ShowPage.
                        if (parsed.Page != null) form.firstPage = parsed.Page;
                        form.advancedReturning = form.firstPage == AdvancedPageName;
                        form.ShowPage(form.firstPage);
                    }
                }
                foreach (KeyValuePair<string, object> pair in form.Look()) result[pair.Key] = pair.Value;
                result["looks"] = looks;
                result["sent"] = new List<object>(form.advancedSent.ToArray());
                result["asked"] = new List<object>(form.advancedAsked.ToArray());
                result["told"] = new List<object>(form.advancedTold.ToArray());
                result["choices"] = new List<object>(form.advancedAskedSwitches.ToArray());
                result["disabled"] = disabled;
                result["reopened"] = reopened;
                result["dialogs"] = dialogs;
            });
            return Json.Write(result);
        }

        /// A Custom... dialog (AdvancedUsage.cs AskCustom), built and never shown, answered as `step` says - its number set
        /// and Use this value pressed, or Cancel pressed - and what it said written into `record`.
        private void AnswerCustom(Form dialog, Dictionary<string, object> step, Dictionary<string, object> record)
        {
            NumericUpDown spin = ((SoftNumber)((SoftFlow)ownEditor).Controls[0]).Spin;
            var use = (Button)dialog.AcceptButton;
            var cancel = (Button)dialog.CancelButton;
            record["title"] = dialog.Text;
            record["hint"] = ownHint.Text;
            record["opened"] = (double)spin.Value;
            record["buttons"] = new List<object> { use.Text, cancel.Text };
            if (Equals(Get(step, "cancel"), true))
            {
                Pressed.Invoke(cancel, new object[] { EventArgs.Empty });
                return;
            }
            spin.Value = Whole(Get(step, "value"));
            // v0.6.20: a time of day of one's own (window_anchor's clock dialog): "value" its hour, "minute" its minute.
            if (Get(step, "minute") is double && ((SoftFlow)ownEditor).Controls.Count > 2)
                ((SoftNumber)((SoftFlow)ownEditor).Controls[2]).Spin.Value = Whole(Get(step, "minute"));
            Pressed.Invoke(use, new object[] { EventArgs.Empty });
            // Still open where the number was refused: what it says then, above the number.
            record["after"] = dialog.IsDisposed ? null : ownHint.Text;
        }

        /// The editor (AdvancedEditor.cs), built and never shown: what it opened with written into `record`, its fields filled
        /// as `step` says - "thread", "words", "when", "hour", "times", "depends", "mode" - and "press" save or cancel; then
        /// what it said, and whether it saved. v0.6.20 (#50 item 1): "images", files Add a picture... chooses - handed to it,
        /// never a file dialog shown - and "remove", the place of a thumbnail whose Remove is pressed then.
        private void AnswerEditor(Form dialog, Dictionary<string, object> step, Dictionary<string, object> record)
        {
            record["title"] = dialog.Text;
            record["conversations"] = ItemsOf(editorConversation);
            record["conversation_enabled"] = editorConversation.Enabled;
            record["words"] = editorWords.Box.Text;
            record["reading_points"] = (double)editorWords.Box.Font.SizeInPoints;
            record["window_points"] = (double)Font.SizeInPoints;
            record["when"] = ((Choice)editorWhen.SelectedItem).Value;
            record["mode"] = editorMode.Value;
            var modes = new List<object>();
            foreach (Control card in editorMode.Controls) modes.Add(card.Text);
            record["modes"] = modes;
            record["buttons"] = new List<object> { editorSave.Text, editorCancel.Text };
            record["accept"] = dialog.AcceptButton == editorSave;
            record["find_button"] = editorFind == null ? null : editorFind.Text;
            // v0.6.20 (#50): the conversation found by searching - Find a conversation... pressed and its dialog answered
            // as "find" says, never shown; what it showed, and what the picker then offered and held, into "find".
            Dictionary<string, object> look = Map(step, "find");
            if (look != null && editorFind != null)
            {
                var found = new Dictionary<string, object>();
                findAnswer = delegate(Form finder) { AnswerFind(finder, look, found); };
                try { Pressed.Invoke(editorFind, new object[] { EventArgs.Empty }); }
                finally { findAnswer = null; }
                found["picked"] = editorConversation.SelectedItem == null ? null : ((Choice)editorConversation.SelectedItem).Value;
                found["offered"] = ItemsOf(editorConversation);
                record["find"] = found;
            }
            foreach (KeyValuePair<string, SoftCombo> field in new Dictionary<string, SoftCombo> {
                         { "thread", editorConversation }, { "when", editorWhen }, { "hour", editorHour }, { "times", editorTimes },
                         { "depends", editorDepends } })
                if (Str(step, field.Key) != null)
                {
                    Choose(field.Value, Str(step, field.Key));
                    Committed.Invoke(field.Value, new object[] { EventArgs.Empty });
                }
            if (Str(step, "words") != null) editorWords.Box.Text = Str(step, "words");
            if (Str(step, "mode") != null) editorMode.Value = Str(step, "mode");
            record["images_before"] = (double)editorImages.Count;
            // v0.1.2: null where no picture can be sent, and the editor has no place for one.
            record["add_image"] = editorThumbs == null ? null : editorAddImage.Text;
            List<object> chosen = Items(step, "images");
            if (chosen != null && editorThumbs != null)
            {
                var files = new List<string>();
                foreach (object file in chosen) files.Add(file as string);
                editorChoose = delegate { return files.ToArray(); };
                try { Pressed.Invoke(editorAddImage, new object[] { EventArgs.Empty }); }
                finally { editorChoose = null; }
                record["said_on_add"] = editorSaid.Text;
            }
            record["thumbs_added"] = ThumbNames();
            if (Get(step, "remove") != null && editorThumbs != null)
            {
                int place = Whole(Get(step, "remove"));
                Control tile = place < editorThumbs.Controls.Count ? editorThumbs.Controls[place] : null;
                Button remove = tile == null ? null : tile.Controls[1] as Button;
                if (remove != null) Pressed.Invoke(remove, new object[] { EventArgs.Empty });
            }
            record["thumbs"] = ThumbNames();
            record["thumbs_shown"] = editorThumbs != null && OwnVisible(editorThumbs);
            record["thumbs_fit"] = editorThumbs == null || editorThumbs.Width <= editorThumbs.Parent.ClientSize.Width;
            record["add_enabled"] = editorThumbs != null && editorAddImage.Enabled;
            record["mode_shown"] = OwnVisible(editorMode);
            record["after_turn_shown"] = OwnVisible(editorAfterTurn);
            record["after_turn_says"] = editorAfterTurn.Text;
            // v0.6.20 (#50): When's choices, the steer's warning and what the buttons and fields say once filled.
            record["whens"] = ItemsOf(editorWhen);
            record["steer_shown"] = OwnVisible(editorSteerWarning);
            record["steer_warning"] = editorSteerWarning.Text;
            record["steer_colour"] = editorSteerWarning.ForeColor == Palette.Danger;
            record["buttons_after"] = new List<object> { editorSave.Text, editorCancel.Text };
            record["hour_enabled"] = editorHour.Enabled;
            record["depends_enabled"] = editorDepends.Enabled;
            record["blank"] = (double)EditorBlank();
            if (Str(step, "press") == "save")
            {
                if (!editorSave.Enabled) record["save_disabled"] = true;
                else Pressed.Invoke(editorSave, new object[] { EventArgs.Empty });
            }
            else Pressed.Invoke(editorCancel, new object[] { EventArgs.Empty });
            record["taken"] = dialog.DialogResult == DialogResult.OK;
            record["said"] = editorSaid.Text;
            record["blank_after"] = (double)EditorBlank();
            // A dialog Cancel closed has let go of its controls: what it said on the way (a picture refused) fits nowhere now.
            record["said_fits"] = editorSaid.Text.Length == 0 || editorBody.Parent == null ||
                editorSaid.Top + editorSaid.Height <= editorBody.Height && editorBody.Height <= editorBody.Parent.ClientSize.Height;
            // Where all of it is taller than the screen lets the editor be (a CI runner's 1024 by 768), it stands at that
            // height and what does not fit is scrolled to.
            record["at_most"] = editorDialog.ClientSize.Height >= EditorMost();
            // v0.6.22: never taller than the screen lets it be, ten pictures and all; and the pictures kept, in words.
            record["within_most"] = editorDialog.ClientSize.Height <= EditorMost();
            record["kept_line"] = editorKept == null ? null : editorKept.Text;
            record["words_after"] = editorWords.Box.Text;
        }

        /// The thumbnails' names, in order, each with whether it holds a drawn picture: "Picture 1:drawn".
        private List<object> ThumbNames()
        {
            var names = new List<object>();
            if (editorThumbs != null) foreach (Control tile in editorThumbs.Controls)
            {
                var picture = tile.Controls[0] as SoftThumb;
                names.Add(picture.AccessibleName + (picture.Image != null ? ":drawn" : ":blank"));
            }
            return names;
        }

        /// Find a conversation's dialog (AdvancedFind.cs), built and never shown, answered as `step` says - "search" typed into
        /// its box, "thread" chosen in its list, "press" cancel (else Use this conversation) - and what it showed written
        /// into `record`: its title, its list's rows before and after the search, the line it says, its buttons.
        private void AnswerFind(Form dialog, Dictionary<string, object> step, Dictionary<string, object> record)
        {
            record["title"] = dialog.Text;
            record["search_name"] = findSearch.Box.AccessibleName;
            record["column"] = findList.Columns[0].Text;
            record["list_card"] = ListOffCard(findList) ?? "";
            record["buttons"] = new List<object> { findUse.Text, findCancel.Text };
            record["accept"] = dialog.AcceptButton == findUse;
            record["use_before"] = findUse.Enabled;
            record["rows"] = FoundRows();
            if (Str(step, "search") != null) findSearch.Box.Text = Str(step, "search");
            record["rows_after"] = FoundRows();
            record["said"] = OwnVisible(findSaid) ? findSaid.Text : "";
            if (Str(step, "thread") != null)
            {
                // A list with no window of its own keeps no selection: given one first, as showing it would.
                IntPtr made = findList.Handle;
                foreach (ListViewItem item in findList.Items)
                    if (Str(item.Tag as Dictionary<string, object>, "thread_id") == Str(step, "thread"))
                    {
                        item.Selected = true;
                        FoundChosen();
                    }
            }
            record["use_enabled"] = findUse.Enabled;
            if (Str(step, "press") == "cancel") Pressed.Invoke(findCancel, new object[] { EventArgs.Empty });
            else if (findUse.Enabled) Pressed.Invoke(findUse, new object[] { EventArgs.Empty });
            record["taken"] = dialog.DialogResult == DialogResult.OK;
        }

        private List<object> FoundRows()
        {
            var rows = new List<object>();
            foreach (ListViewItem item in findList.Items) rows.Add(item.Text);
            return rows;
        }

        /// The empty band between the editor's fields and its buttons, in pixels at 96 DPI: the page under the fields less
        /// the fields.
        private int EditorBlank()
        {
            if (editorBody == null || editorBody.Parent == null) return -1;
            if (editorDialog != null) editorDialog.PerformLayout();
            editorBody.Parent.PerformLayout();
            return (int)Math.Round((editorBody.Parent.ClientSize.Height - editorBody.Height) / DpiScale);
        }

        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool ShowWindow(IntPtr window, int command);
        [System.Runtime.InteropServices.DllImport("dwmapi.dll")]
        private static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out int value, int size);
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        private static extern bool PostMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        /// The editor `dialog`, built, shown as ShowDialog shows a person's - its window made, then shown - but off every
        /// screen and never activated (SW_SHOWNOACTIVATE), and the milliseconds from the press on `clock`: built (the
        /// editor handed over to be shown), seen (DWM no longer holding it off: DWMWA_CLOAKED), opaque (its fade done, as
        /// the dialog recorded it, or seen where it does not fade); whether the wait cursor was on from the press to the
        /// show; closed after.
        private void EditorShown(Form dialog, System.Diagnostics.Stopwatch clock, Dictionary<string, object> record)
        {
            record["built"] = clock.Elapsed.TotalMilliseconds;
            record["waiting"] = UseWaitCursor;
            dialog.StartPosition = FormStartPosition.Manual;
            dialog.Location = new Point(-30000, -30000);
            IntPtr h = dialog.Handle;
            ShowWindow(h, 4);
            record["shown"] = clock.Elapsed.TotalMilliseconds;
            // Shown and still held off the screen: the cursor Windows would set over the window held disabled by its dialog
            // (HTERROR, as a modal dialog leaves it), over the window's caption and over the editor's title row.
            record["heldCursors"] = CursorsOver(h);
            // Off every screen it is sent no WM_PAINT (nothing of it can be seen), and would come on only by the dialog's
            // half-second fallback (SoftDialog.UncloakSoon): the first paint a screen asks for as it is shown, asked here.
            PostMessage(h, 0x000F, IntPtr.Zero, IntPtr.Zero);
            var soft = dialog as SoftDialog;
            record["fades"] = soft != null && soft.OpensWithFade;
            double seen = -1, opaque = -1;
            // Live re-check 5: how often the window's wait cursor was already off while the editor, uncloaked, was still
            // clear (its fade at alpha 0: nothing of it seen yet) - and whether it was off by its first frame above clear.
            int arrowWhileClear = 0;
            object waitAtFirstFrame = null;
            double waitOffAt = -1, firstFrameAt = -1;
            while (clock.ElapsedMilliseconds < 15000 && opaque < 0)
            {
                Application.DoEvents();
                int cloaked;
                bool held = DwmGetWindowAttribute(h, 14, out cloaked, 4) == 0 && cloaked != 0;
                if (waitOffAt < 0 && !UseWaitCursor) waitOffAt = clock.Elapsed.TotalMilliseconds;
                if (!held && soft != null && (bool)record["fades"])
                {
                    if (soft.FadeAlpha > 0 && firstFrameAt < 0) firstFrameAt = clock.Elapsed.TotalMilliseconds;
                    if (soft.FadeAlpha == 0 && !UseWaitCursor) arrowWhileClear++;
                    if (soft.FadeAlpha > 0 && waitAtFirstFrame == null) waitAtFirstFrame = UseWaitCursor;
                }
                if (!held && seen < 0) seen = clock.Elapsed.TotalMilliseconds;
                if (seen >= 0 && (soft == null || soft.SeenToOpaque >= 0)) opaque = seen + (soft == null ? 0 : soft.SeenToOpaque);
                System.Threading.Thread.Sleep(1);
            }
            record["arrowWhileClear"] = (double)arrowWhileClear;
            record["waitAtFirstFrame"] = waitAtFirstFrame;
            // How long before its first frame above clear the pointer was given back (negative: after it), in ms.
            record["arrowLead"] = waitOffAt < 0 || firstFrameAt < 0 ? 0 : firstFrameAt - waitOffAt;
            record["seen"] = seen;
            // On the screen: the pointer given back.
            record["seenCursors"] = CursorsOver(h);
            record["whole"] = opaque;  // "whole", not "opaque": the edition audit reads every advanced literal of six letters or more in the standard window, whose dialog has an opaqueAt
            dialog.Close();
        }

        /// Whether the cursor Windows' WM_SETCURSOR sets is the wait cursor: over the window while a dialog holds it
        /// disabled (HTERROR), over the window's caption ground (HTCAPTION) and over the editor's title row (HTCAPTION of
        /// the dialog `dialog`) - asked of each window as Windows asks it, the answer read from the thread's cursor.
        private List<object> CursorsOver(IntPtr dialog)
        {
            var said = new List<object>();
            foreach (KeyValuePair<IntPtr, int> ask in new[] {
                         new KeyValuePair<IntPtr, int>(Handle, 0xFFFE), new KeyValuePair<IntPtr, int>(Handle, 2),
                         new KeyValuePair<IntPtr, int>(dialog, 2) })
            {
                Cursor.Current = Cursors.Default;
                IntPtr where = (IntPtr)((0x0200 << 16) | ask.Value);
                SendMessage(ask.Key, 0x0020, ask.Key, where);
                said.Add(Cursor.Current == Cursors.WaitCursor);
            }
            return said;
        }

        // Control.OnClick, which raises Click as a press of the button does.
        private static readonly System.Reflection.MethodInfo Pressed =
            typeof(Control).GetMethod("OnClick", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);
        // Control.OnKeyDown and OnKeyUp, which a key pressed and let go on the focused control raises: Space on a switch.
        private static readonly System.Reflection.MethodInfo KeyGoesDown =
            typeof(Control).GetMethod("OnKeyDown", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);
        private static readonly System.Reflection.MethodInfo KeyComesUp =
            typeof(Control).GetMethod("OnKeyUp", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);
        // ComboBox.OnSelectionChangeCommitted, which a choice taken from the list raises.
        private static readonly System.Reflection.MethodInfo Committed =
            typeof(ComboBox).GetMethod("OnSelectionChangeCommitted", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);

        /// The item of `combo` whose value is `value` chosen, as a choice from its list chooses it.
        private static void Choose(ComboBox combo, string value)
        {
            for (int i = 0; i < combo.Items.Count; i++)
            {
                var choice = combo.Items[i] as Choice;
                if (choice != null && choice.Value == value) combo.SelectedIndex = i;
            }
        }

        private static List<object> ItemsOf(ComboBox combo)
        {
            var items = new List<object>();
            if (combo != null) foreach (object item in combo.Items) items.Add(item.ToString());
            return items;
        }

        /// The row for `id` chosen in the list, as a click on it chooses it.
        private void ChooseAdvanced(string id)
        {
            if (advancedList == null) return;
            foreach (ListViewItem item in advancedList.Items)
                if (Str(item.Tag as Dictionary<string, object>, "id") == id)
                {
                    item.Selected = true;
                    item.Focused = true;
                }
        }

        /// What the page shows: its tab, the page on screen, each row's name and state as the list draws them, the
        /// capability open, the text of each of its cards in order - its heading first - what each button may do, the
        /// note beside them, the number of requests made so far and the hourly limit's choices.
        private Dictionary<string, object> Look()
        {
            var look = new Dictionary<string, object>();
            look["tab"] = advancedTab == null ? null : advancedTab.Text;
            look["tab_visible"] = advancedTab != null && OwnVisible(advancedTab);
            look["page"] = currentPage;
            // Where a reopen would say the keyboard is (FocusName): on a window never shown, the tab of the page on screen.
            look["focus"] = FocusName();
            var rows = new List<object>();
            if (advancedList != null)
                foreach (ListViewItem item in advancedList.Items)
                {
                    var row = new List<object>();
                    // By index: the cell's type is named nowhere in the standard window's sources, and a name of this
                    // window's that the standard executable holds - as it holds that type's - is one build/edition_audit.py
                    // finds there (check d).
                    for (int cell = 0; cell < item.SubItems.Count; cell++) row.Add(item.SubItems[cell].Text);
                    row.Add(item.Selected);
                    rows.Add(row);
                }
            look["rows"] = rows;
            look["open"] = advancedOpen;
            var cards = new List<object>();
            if (advancedStack != null)
                foreach (Control card in advancedStack.Controls)
                {
                    var texts = new List<object>();
                    Texts(card, texts);
                    cards.Add(texts);
                }
            look["cards"] = cards;
            var buttons = new Dictionary<string, object>();
            if (advancedOn != null)
            {
                buttons["on"] = advancedOn.Enabled;
                buttons["watch"] = advancedWatch.Enabled;
                buttons["off"] = advancedOff.Enabled;
                buttons["all_off"] = advancedAllOff.Enabled;
            }
            look["buttons"] = buttons;
            look["note"] = advancedNote == null ? null : advancedNote.Text;
            // How many requests the page had made by then, so a test can tell which step made which.
            look["requests"] = (double)advancedSent.Count;
            // How many times the list's cells had been measured by then (FillAdvancedList).
            look["measures"] = (double)advancedMeasures;
            if (advancedHourly != null)
            {
                // A number in a well, as every limit on the Settings page is (SoftNumber): its least, its most, its value.
                var hourly = new Dictionary<string, object>();
                hourly["minimum"] = (double)advancedHourly.Spin.Minimum;
                hourly["maximum"] = (double)advancedHourly.Spin.Maximum;
                hourly["value"] = (double)advancedHourly.Spin.Value;
                look["hourly"] = hourly;
            }
            else look["hourly"] = null;
            // The open capability's choices - each one's drop-down, what it offers and what it shows - and the rules'
            // editor: what each rule's Remove names, the kinds and the samples' codes offered, and whether Add can be pressed.
            var choices = new List<object>();
            foreach (SoftCombo combo in advancedChoices)
            {
                var choice = new Dictionary<string, object>();
                choice["key"] = combo.Tag as string;
                choice["items"] = ItemsOf(combo);
                choice["value"] = combo.SelectedItem == null ? null : combo.SelectedItem.ToString();
                choice["enabled"] = combo.Enabled;
                choices.Add(choice);
            }
            look["choices"] = choices;
            // Its on/off choices (v0.6.16 final), each a switch: on or off as drawn, whether it can be pressed, and what a
            // screen reader is told - its name and its role.
            var switches = new List<object>();
            foreach (SoftCheck toggle in advancedSwitches)
            {
                var each = new Dictionary<string, object>();
                each["key"] = toggle.Tag as string;
                each["on"] = toggle.Checked;
                each["enabled"] = toggle.Enabled;
                each["name"] = toggle.AccessibleName;
                each["role"] = toggle.AccessibilityObject.Role.ToString();
                switches.Add(each);
            }
            look["switches"] = switches;
            if (ruleRemoves.Count > 0 || ruleAdd != null)
            {
                var editor = new Dictionary<string, object>();
                var removes = new List<object>();
                foreach (Button remove in ruleRemoves) removes.Add(remove.Tag);
                editor["removes"] = removes;
                editor["add"] = ruleAdd == null ? (object)null : ruleAdd.Enabled;
                editor["kinds"] = ItemsOf(ruleKind);
                editor["sampled"] = ItemsOf(ruleSampled);
                look["rules"] = editor;
            }
            else look["rules"] = null;
            // Keep it on's buttons - whether each can be pressed, or null where it is not shown - and the waiting
            // recoveries Send now offers, by their interruption ids.
            var kept = new Dictionary<string, object>();
            kept["keep_on"] = keepOnButton == null ? (object)null : keepOnButton.Enabled;
            kept["send_again"] = sendAgainButton == null ? (object)null : sendAgainButton.Enabled;
            kept["let_go"] = letGoButton == null ? (object)null : letGoButton.Enabled;
            look["kept"] = kept;
            // The models card's drop-downs, by quota: what each offers, what it shows and whether it can be used.
            var modelled = new Dictionary<string, object>();
            foreach (SoftCombo each in modelChoices)
            {
                var names = new List<object>();
                foreach (object entry in each.Items) names.Add(entry.ToString());
                modelled[(string)each.Tag] = new Dictionary<string, object> {
                    { "names", names }, { "shown", each.SelectedItem == null ? null : each.SelectedItem.ToString() }, { "enabled", each.Enabled } };
            }
            look["models"] = modelled;
            // v0.6.16-beta.4: the wrap-up's wording boxes, by key, with what each holds now.
            var wordings = new Dictionary<string, object>();
            foreach (KeyValuePair<string, SoftTextArea> box in wordingBoxes) wordings[box.Key] = box.Value.Box.Text;
            look["wordings"] = wordings;
            var previewed = new List<object>();
            foreach (Label line in previewLines) previewed.Add(line.Text);
            look["previews"] = previewed;
            var waiting = new List<object>();
            foreach (Button send in sendNowButtons) waiting.Add(send.Tag);
            look["send_now"] = waiting;
            // The turns run here: what each Stop... names (v0.6.16-beta.4); and Pending's and History's rows as the
            // lists draw them - each cell's text - where those pages are built.
            look["run_stops"] = Tags(runStops);
            // v0.6.20: the Overview's OpenAI status line, while it is shown (AdvancedCourier.cs), and the courier card's buttons.
            look["feed"] = feedValue != null && OwnVisible(feedValue) ? feedValue.Text : null;
            look["courier_buttons"] = Tags(courierButtons);
            // v0.6.23: the ticked rows of the two cards, each by its id.
            var ticked = new List<string>(PowerTasksPicked());
            ticked.AddRange(AccountsPicked());
            look["ticked"] = ticked.ConvertAll<object>(delegate(string id) { return id; });
            // v0.6.23: how far the open capability's column is scrolled, and where the courier's card stands in it.
            look["scrolled"] = advancedScroll == null ? 0.0 : (double)((ISoftScroller)advancedScroll).Offset;
            look["courier_top"] = (double)CourierCardTop();
            // v0.6.22: the Overview's Other PCs list while it shows, and the card's name, folder and Save.
            bool fleetShows = fleetCard != null && OwnVisible(fleetCard);
            look["fleet_shown"] = fleetShows;
            look["fleet_rows"] = fleetShows ? ListCells(fleetList) : new List<object>();
            look["fleet_said"] = fleetShows ? fleetSaid.Text : null;
            look["fleet_alias"] = fleetAlias == null ? null : fleetAlias.Box.Text;
            look["fleet_folder"] = fleetFolder == null ? null : fleetFolder.Box.Text;
            look["fleet_folder_line"] = fleetFolderLine == null ? null : fleetFolderLine.Text;
            look["fleet_save"] = fleetSave == null ? (object)null : fleetSave.Enabled;
            // v0.6.22: the remote cards' buttons, and what they copied.
            look["remote_buttons"] = Tags(remoteButtons);
            var copied = new List<object>();
            if (remoteCopied != null) foreach (string text in remoteCopied) copied.Add(text);
            look["remote_copied"] = copied;
            // v0.6.20: the account card's button - whether it can be pressed, or null where it is not offered.
            look["account_switch"] = accountSwitch == null ? (object)null : accountSwitch.Enabled;
            // v0.6.20 final: and its Restart Codex and Not now, after a sign-in - the same, each.
            look["account_restart"] = accountRestart == null ? (object)null : accountRestart.Enabled;
            look["account_later"] = accountLater == null ? (object)null : accountLater.Enabled;
            look["pending_rows"] = ListCells(pendingList);
            // Each cell of Pending's list past the conversation's that is drawn cut short, as "row/column": none while the
            // list has room for them whole (the owner, 2026-10-25: "5시간 한…", "매일 09:…"). Measured here from the words the
            // cell draws - a chip's in the Status column, the switch's column left out - never from what MeasureCells took.
            var cut = new List<object>();
            if (pendingList != null)
                for (int r = 0; r < pendingList.Items.Count; r++)
                    for (int c = 1; c < pendingList.Columns.Count && c < pendingList.Items[r].SubItems.Count; c++)
                    {
                        if (c == ResumeColumn) continue;
                        string drawn = pendingList.Items[r].SubItems[c].Text;
                        int whole = (c == 1 ? Soft.ChipSize(drawn, pendingList.Font).Width
                                     : TextRenderer.MeasureText(drawn, pendingList.Font, new Size(int.MaxValue, int.MaxValue),
                                                                TextFormatFlags.SingleLine).Width) + Px(14);
                        if (whole > pendingList.Columns[c].Width)
                            cut.Add(r.ToString(System.Globalization.CultureInfo.InvariantCulture) + "/" + c.ToString(System.Globalization.CultureInfo.InvariantCulture) + " " +
                                    drawn);
                    }
            look["pending_cut"] = cut;
            look["history_rows"] = ListCells(historyList);
            // The open reset action's form - what each drop-down offers and holds, the count of the words, whether Add can
            // be pressed - and the rules its Cancel, Go on counting and Use a reset credit now... buttons name; and
            // Pending's scheduled group: whether it shows, its lines and what its Cancel buttons name.
            if (resetAdd != null)
            {
                var resets = new Dictionary<string, object>();
                foreach (KeyValuePair<string, SoftCombo> field in new Dictionary<string, SoftCombo> {
                             { "families", resetFamily }, { "ordinals", resetOrdinal }, { "repeat", resetRepeat }, { "ask", resetAsk },
                             { "conversations", resetConversation } })
                {
                    resets[field.Key] = field.Value == null ? null : ItemsOf(field.Value);
                    resets[field.Key + "_chosen"] = field.Value == null || field.Value.SelectedItem == null ? null
                                                    : field.Value.SelectedItem.ToString();
                }
                resets["words"] = resetWords == null ? null : resetWords.Box.Text;
                resets["most"] = resetWords == null ? (object)null : (double)resetWords.Box.MaxLength;
                resets["count"] = resetCount == null ? null : resetCount.Text;
                resets["add"] = resetAdd.Enabled;
                resets["cancels"] = Tags(resetCancels);
                resets["go_ons"] = Tags(resetGoOns);
                resets["now"] = Tags(creditNowButtons);
                look["resets"] = resets;
            }
            else look["resets"] = null;
            // v0.6.19 (#50; the owner's decision of 2026-10-24): Pending's one list - each row's key and kind (none for a
            // recovery) and whether it is chosen - what each of this edition's buttons may do, Delete completed's words and
            // whether it shows, History's rows, the note beside Pending's buttons and History's, and whether anything on
            // Pending is a tab strip (none ever is).
            var scheduled = new Dictionary<string, object>();
            var keys = new List<object>();
            var kinds = new List<object>();
            var chosenKeys = new List<object>();
            if (pendingList != null)
                foreach (ListViewItem item in pendingList.Items)
                {
                    var tag = item.Tag as Dictionary<string, object>;
                    keys.Add(ListRowId(tag));
                    kinds.Add(Str(tag, RowKindKey));
                    if (item.Selected) chosenKeys.Add(ListRowId(tag));
                }
            scheduled["keys"] = keys;
            scheduled["kinds"] = kinds;
            scheduled["selected"] = chosenKeys;
            scheduled["history"] = ListCells(historyList);
            var historyKinds = new List<object>();
            if (historyList != null)
                foreach (ListViewItem item in historyList.Items) historyKinds.Add(Str(item.Tag as Dictionary<string, object>, RowKindKey));
            scheduled["history_kinds"] = historyKinds;
            var scheduleButtons = new Dictionary<string, object>();
            if (scheduleEditButton != null)
            {
                scheduleButtons["add"] = scheduleAddButton.Enabled && OwnVisible(scheduleAddButton);
                scheduled["add_left"] = OwnVisible(scheduleAddButton) ? (double)scheduleAddButton.Left : -1.0;
                scheduled["add_after_rescan"] = scheduleAddButton.Parent == rescanButton.Parent &&
                    scheduleAddButton.Parent.Controls.GetChildIndex(scheduleAddButton) ==
                    rescanButton.Parent.Controls.GetChildIndex(rescanButton) + 1;
                scheduleButtons["edit"] = scheduleEditButton.Enabled && OwnVisible(scheduleEditButton);
                scheduleButtons["cancel"] = scheduleCancelButton.Enabled && OwnVisible(scheduleCancelButton);
                scheduleButtons["go_on"] = scheduleGoOnButton.Enabled && OwnVisible(scheduleGoOnButton);
            }
            // History's Delete completed exists once History has been built.
            if (historyClear != null)
            {
                scheduleButtons["clear"] = historyClear.Enabled;
                scheduled["clear_text"] = historyClear.Text;
                // Clear history is History's one clearing action (the owner's decision of 2026-10-24): its buttons by
                // their words, as they show.
                var historyButtons = new List<object>();
                foreach (Control button in historyClear.Parent.Controls)
                    if (button is Button && OwnVisible(button)) historyButtons.Add(button.Text);
                scheduled["history_buttons"] = historyButtons;
                // v0.6.20 (#50): Follow through..., offered for a delivered message.
                scheduleButtons["follow"] = followButton != null && followButton.Enabled && OwnVisible(followButton);
            }
            scheduled["buttons"] = scheduleButtons;
            scheduled["note"] = pendingNote == null ? null : pendingNote.Text;
            scheduled["history_note"] = historyNote == null ? null : historyNote.Text;
            Control pendingPage;
            scheduled["tab_strip"] = pages.TryGetValue("pending", out pendingPage) && StrayTabs(pendingPage) > 0;
            scheduled["group_width"] = kindButtons == null ? 0.0 : (double)kindButtons.Width;
            var later = new List<object>();
            foreach (Button button in new[] { cancelAllButton, rescanButton })
                if (button != null) later.Add((double)button.Left);
            scheduled["later_lefts"] = later;
            look["scheduled"] = scheduled;
            // v0.6.19 (#50): early_reset's reading as Why it is waiting says it (none while it is off), and the panel's
            // whole sentence under its rows; and the buttons under Pending's list, by their words, as they show.
            var early = new Dictionary<string, object>();
            early["text"] = earlyShown == null ? null : EarlyText(earlyShown);
            look["early"] = early;
            look["explain_note"] = explainList == null ? null : explainList.Note;
            look["explain_empty"] = explainList == null ? null : explainList.Empty;
            var pendingButtons = new List<object>();
            if (cancelAllButton != null && cancelAllButton.Parent != null)
                foreach (Control control in cancelAllButton.Parent.Controls)
                    foreach (Control button in control is Button ? new[] { control } : ControlsOf(control))
                        if (button is Button && OwnVisible(button)) pendingButtons.Add(button.Text);
            look["pending_buttons"] = pendingButtons;
            // The gaps between the buttons under the list, left to right, in pixels at 96 DPI: one gap everywhere, the
            // chosen kind's group included (the owner, 2026-10-25).
            var spans = new List<int[]>();
            if (cancelAllButton != null && cancelAllButton.Parent != null)
            {
                cancelAllButton.Parent.PerformLayout();
                foreach (Control control in cancelAllButton.Parent.Controls)
                {
                    if (!(control is Button)) control.PerformLayout();
                    foreach (Control button in control is Button ? new[] { control } : ControlsOf(control))
                        if (button is Button && OwnVisible(button))
                        {
                            int left = button.Left + (control is Button ? 0 : control.Left);
                            spans.Add(new[] { left, left + button.Width });
                        }
                }
            }
            spans.Sort((x, y) => x[0].CompareTo(y[0]));
            var gaps = new List<object>();
            for (int i = 1; i < spans.Count; i++) gaps.Add((double)Math.Round((spans[i][0] - spans[i - 1][1]) / DpiScale));
            scheduled["gaps"] = gaps;
            look["retry_enabled"] = retryButton != null && retryButton.Enabled;
            look["button_lines"] = cancelAllButton == null || cancelAllButton.Parent == null ? 0.0
                                 : (double)ButtonLines(cancelAllButton.Parent);
            look["row_need"] = cancelAllButton == null ? 0.0 : (double)RowNeeds(cancelAllButton.Parent);
            look["row_width"] = cancelAllButton == null ? 0.0 : (double)cancelAllButton.Parent.ClientSize.Width;
            // v0.6.19 (the owner's decision of 2026-10-24): the Chat page - whether its tab shows and is marked as chosen,
            // whether the chat's own controls are on the Chat page or on the Advanced features page, the card's button
            // there, and the conversation the chat is at.
            var chat = new Dictionary<string, object>();
            chat["tab_shown"] = chatTab != null && OwnVisible(chatTab);
            chat["tab_current"] = chatTab != null && chatTab.Current;
            chat["on_page"] = chatConversation != null && chatPage != null && Within(chatConversation, chatPage);
            chat["on_advanced"] = chatConversation != null && advancedPage != null && Within(chatConversation, advancedPage);
            chat["link"] = chatOpen != null && Within(chatOpen, advancedPage);
            chat["thread"] = chatThread;
            // v0.6.23: whether the two-second read goes on, whether a view of the conversation is held, and the box
            // the message is written in - its words, its caret and what is chosen after it.
            chat["polling"] = chatTimer != null && chatTimer.Enabled;
            chat["viewed"] = chatView != null;
            chat["words"] = chatWords == null ? null : chatWords.Box.Text;
            chat["caret"] = chatWords == null ? 0.0 : (double)chatWords.Box.SelectionStart;
            chat["selected"] = chatWords == null ? 0.0 : (double)chatWords.Box.SelectionLength;
            // v0.6.20: the Dashboard header's light and headline - busy ("checking") while a message waits or is on its way.
            chat["light"] = stateDot.State;
            chat["headline"] = headline.Text;
            look["chat"] = chat;
            // v0.6.19 (#50): the prompt queue's card - its one line and Go to Scheduled.
            var queue = new Dictionary<string, object>();
            queue["go"] = queueAdd == null ? (object)null : (object)queueAdd.Enabled;
            look["queue"] = queue;
            // The report's card: what its boxes hold, what each of its buttons may do (null where there is none), the
            // job it is reading, what it said and how the last check or send ended, the text it shows in boxes that can
            // be selected (a link, a SHA-256), and how many holds on the window's reopen there are.
            var report = new Dictionary<string, object>();
            report["login"] = reportLogin == null ? null : reportLogin.Box.Text;
            report["word"] = reportWord == null ? null : reportWord.Box.Text;
            report["file"] = reportFile == null ? null : reportFile.Box.Text;
            var pressable = new Dictionary<string, object>();
            pressable["write"] = reportWrite == null ? null : (object)reportWrite.Enabled;
            pressable["save"] = reportSave == null ? null : (object)reportSave.Enabled;
            pressable["check"] = reportCheck == null ? null : (object)reportCheck.Enabled;
            pressable["send"] = reportSend == null ? null : (object)reportSend.Enabled;
            report["buttons"] = pressable;
            report["job"] = reportJob;
            report["kind"] = reportJobKind;
            report["told"] = reportTold;
            report["checked"] = Str(reportChecked, "status");
            report["last"] = Str(reportLast, "status");
            var boxes = new List<object>();
            if (advancedStack != null) Boxes(advancedStack, boxes);
            report["boxes"] = boxes;
            report["holds"] = (double)reopenHolds;
            look["report"] = report;
            return look;
        }

        private static List<object> ListCells(ListView list)
        {
            var rows = new List<object>();
            if (list != null)
                foreach (ListViewItem item in list.Items)
                {
                    var row = new List<object>();
                    for (int cell = 0; cell < item.SubItems.Count; cell++) row.Add(item.SubItems[cell].Text);
                    rows.Add(row);
                }
            return rows;
        }

        private static List<object> Tags(List<Button> buttons)
        {
            var tags = new List<object>();
            foreach (Button button in buttons) tags.Add(button.Tag);
            return tags;
        }

        /// The text of every read-only box in `control`, in order: what the page shows that a person can select.
        private static void Boxes(Control control, List<object> into)
        {
            var area = control as SoftTextArea;
            if (area != null && area.Box.ReadOnly) into.Add(area.Box.Text);
            foreach (Control child in control.Controls) Boxes(child, into);
        }

        /// The words a control shows, and those of everything in it, in order: a label's text, a callout's notice.
        private static void Texts(Control control, List<object> into)
        {
            var callout = control as SoftCallout;
            if (callout != null) into.Add(callout.Notice);
            else if (control is Label && !string.IsNullOrEmpty(control.Text)) into.Add(control.Text);
            foreach (Control child in control.Controls) Texts(child, into);
        }
    }
}
