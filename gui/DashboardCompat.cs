// Desktop facts and the optional plugin-copy finding on the Diagnostics page, and the Antigravity Desktop
// compatibility data (the maintainer, 2026-12-14): its word for the Desktop version here - the word the watcher's gate
// reads, so the card says the gate's word (J13) - the data in force by its sequence, and the refresh.
//
// The refresh is the only thing here that reaches the network, and only when its button is pressed: the bridge runs
// this installation's own bootstrap (`-Compatibility`), which asks raw.githubusercontent.com for the one data file and
// hands it to the validator (`controlcli compat-import`). It can take minutes, so it goes over the one-shot bridge
// from a worker thread - never over the long-lived pipe the page is painted from. Every answer is said as itself:
// refreshed, refused (and why), unavailable, incomplete, failed, and busy while an installation or a repair is
// replacing the files it runs. Check for updates refreshes the data too, and says so here in the same words
// (CompatibilityLine, ReportCompatibilityLine).

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        private TableLayoutPanel BuildCompatibility()
        {
            // The skeleton: no view read yet - the first read's wait (LoadCompatibility, 0.7-1.5 s measured), begun
            // before the card is built so its bars' room is laid out with it, and ended as an answer or a failure is written.
            if (compatView == null && !compatUnreadable) compatSkeleton.Begin();
            TableLayoutPanel card = MakeCard(S("desktop.title", "Antigravity Desktop"));
            card.Margin = new Padding(0);
            TableLayoutPanel facts = Facts(card);
            compatOverall = Fact(facts, S("desktop.home", "Conversation folder"));
            compatEngine = Fact(facts, S("desktop.version", "Desktop version"));
            // What others report of that version, directly under it: one muted line, its words and its value both
            // in the secondary text colour, as the fact names are. No chip, no light, never the success or danger colour:
            // Reported stands beside the ladder and is never a step of it.
            compatReported = Fact(facts, S("compat.reported", "Reported by others"));
            compatReported.ForeColor = Secondary;
            // What this computer's own recoveries on that version came to, directly under what others report and drawn as it
            // is: a count to read, never a state's colour.
            compatLocal = Fact(facts, S("compat.local", "Worked here"));
            compatLocal.ForeColor = Secondary;
            compatWord = Fact(facts, S("desktop.compat", "Compatibility"));
            compatSource = Fact(facts, S("compat.data", "Data in force"));
            compatServer = Fact(facts, S("desktop.relay", "Desktop relay"));
            // How a continuation reaches Antigravity, under whether that way is open now.
            compatRoute = Fact(facts, S("compat.route", "Send route"));
            compatData = Fact(facts, S("desktop.agy", "Quota CLI (agy)"));
            ShowWaiting(compatSkeleton, 120, compatOverall, compatEngine, compatReported, compatLocal, compatWord, compatSource,
                        compatServer, compatRoute, compatData);
            // What is missing without `agy`, shown only while it is not found, and what the Reported and Worked here lines
            // mean, each shown only while its line carries counts.
            compatLegend = HelpText("");
            compatLegend.Margin = Pad(0, Brand.SpaceM, 0, 0);
            compatLegend.MaximumSize = System.Drawing.Size.Empty;
            card.Controls.Add(compatLegend);
            // The refresh, at the card's bottom left as every card's button is, and beside it what it last answered.
            var row = new SoftStack();
            row.ColumnCount = 2;
            row.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
            row.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100f));
            row.AutoSize = true;
            row.AutoSizeMode = AutoSizeMode.GrowAndShrink;
            row.Dock = DockStyle.Fill;
            row.Margin = Pad(0, LeadGap, 0, 0);
            row.BackColor = Card;
            compatButton = MakeButton(S("diag.compat_refresh", "Refresh compatibility data"), false, delegate { RefreshCompatibility(); });
            compatButton.Margin = new Padding(0);
            compatButton.Anchor = AnchorStyles.Left | AnchorStyles.Bottom;
            compatButton.Enabled = busy == 0;
            compatNote = Note();
            compatNote.AutoSize = true;
            compatNote.Anchor = AnchorStyles.Left | AnchorStyles.Right;
            compatNote.Margin = Pad(Brand.SpaceM, 0, 0, 0);
            compatNote.Text = compatSaid;
            row.Controls.Add(compatButton, 0, 0);
            row.Controls.Add(compatNote, 1, 0);
            card.Controls.Add(row);
            ShowCompatibility();
            return card;
        }

        private void ApplyCompatibility(Dictionary<string, object> view)
        {
            compatView = view;
            compatUnreadable = view == null;
            ShowCompatibility();
        }

        private void ShowCompatibility()
        {
            if (compatOverall == null) return;
            // v0.6.23: the page laid out once, after the card has been written (HoldPages).
            List<Control> held = HoldPages();
            // The skeleton: a view, or a read that failed, written now - the wait for it is over.
            EndCompatWait();
            // v0.6.24-beta.2 (M-CORNER re-check 8, odd item 1): and Diagnostics on screen too, as ShowPage shows a page -
            // its painting paused, everything in it that lays others out held while the card is written, let go innermost
            // first, then painted whole. Written line by line into the page on screen, each line laid the whole page out
            // again: the first answer after a first switch to Diagnostics held the window 0.7-1.5 s (v0.6.23 too), with
            // the page painted half between.
            Control page = CompatPageOnScreen();
            bool paused = page != null && Redraw(page, false);
            List<Control> inner = null;
            bool written = false;
            try
            {
                if (page != null)
                {
                    page.SuspendLayout();
                    inner = HoldWithin(page);
                }
                WriteCompatibility();
                written = true;
            }
            finally
            {
                LayOutHeld(held);
                if (page != null)
                {
                    // After a throw, let go without a layout, which may be what threw (as ShowPage does).
                    if (inner != null)
                    {
                        if (written) LetGoWithin(inner);
                        else for (int i = inner.Count - 1; i >= 0; i--) if (!inner[i].IsDisposed) inner[i].ResumeLayout(false);
                    }
                    if (!page.IsDisposed) page.ResumeLayout(written);
                    if (paused) Redraw(page, true);
                }
            }
            // The window, not the page alone: the page's redraw let on again leaves the page host under it to paint too.
            if (paused) PaintNow(this);
        }

        /// The Diagnostics page while it is the page on screen; null otherwise.
        private Control CompatPageOnScreen()
        {
            Control page;
            if (currentPage != "diagnostics" || !pages.TryGetValue("diagnostics", out page)) return null;
            return Soft.OwnVisible(page) && compatOverall != null && page.Contains(compatOverall) ? page : null;
        }

        private void WriteCompatibility()
        {
            var view = compatView;
            string unknown = S("diag.unknown", "unknown");
            compatOverall.Text = Mirror.Embed(Str(view, "home") ?? unknown);
            compatEngine.Text = view == null ? unknown : DesktopVersion(view, unknown);
            var reported = Map(view, "reported");
            compatReported.Text = ReportedLine(view != null, reported);
            var local = Map(view, "local");
            compatLocal.Text = LocalLine(view != null, local);
            compatRoute.Text = RouteLine(view != null);
            compatServer.Text = RelayText(view, unknown);
            compatData.Text = view == null ? unknown : Equals(Get(view, "agy_found"), true)
                ? S("check.found", "found") : S("check.not_found", "not found");
            // Unknown until a view says otherwise, and never compatible for a word this window does not know.
            string word = CompatState(Str(view, "compatibility"));
            compatWord.Text = S("compat.state." + word, word.ToLowerInvariant());
            compatSource.Text = view == null ? unknown : CompatData(Map(view, "compatibility_data"));
            var meanings = new List<string>();
            // What to do about a running app whose relay is not on: first, since nothing is sent meanwhile.
            if (RelayWord(view) == "no_answer")
                meanings.Add(S("desktop.relay_missing", "Antigravity is open, but this product's plugin does not answer there, so nothing is sent. Turn the plugin on in Antigravity, under Customizations > Installed, or restart Antigravity."));
            if (view != null && Equals(Get(view, "agy_found"), false))
                meanings.Add(S("desktop.agy_missing", "Without agy, tasks stopped by temporary errors (rate limits, server errors, timeouts) are not continued. Tasks stopped by a usage limit still are, after the reset."));
            if (view != null && Str(reported, "state") == "reported")
                meanings.Add(S("compat.reported.meaning", "Reported by others: how many of the reports other people filed for this exact Antigravity Desktop version saw a recovery work, saw one fail, or saw neither; a report that saw both is counted in each. They are not checks made on this computer, and they change nothing here."));
            if (view != null && Str(local, "state") == "counted")
                meanings.Add(S("compat.local.meaning", "Worked here: how many recoveries this product made on this computer, with this exact Antigravity Desktop version, worked, failed, or neither. They are counted from this computer's own records, are never sent anywhere, and change nothing: this is not a check, and it does not make a version verified."));
            SetLines(compatLegend, meanings);
        }

        /// What others report of the Antigravity Desktop version a view names (the view's `reported`), as the one line
        /// beside it: the counts, words first so no language needs a plural form; "none yet"; the counts file unreadable;
        /// or "-" when no view or no version is available. Only ever words and numbers - never a state colour.
        internal string ReportedLine(bool usable, Dictionary<string, object> reported)
        {
            if (!usable || reported == null) return "-";
            string state = Str(reported, "state");
            if (state == "none_yet") return S("compat.reported.none_yet", "none yet");
            if (state == "rejected") return S("compat.reported.rejected", "could not be read");
            if (state != "reported") return "-";
            string line = S("compat.reported.counts", "worked {worked} · failed {failed} · neither {neither}")
                .Replace("{worked}", Mirror.Embed(Count(Number(reported, "worked")))).Replace("{failed}", Mirror.Embed(Count(Number(reported, "failed"))))
                .Replace("{neither}", Mirror.Embed(Count(Number(reported, "neither"))));
            double both = Number(reported, "both");
            if (both > 0)
                line += " · " + S("compat.reported.both", "counted in both: {both}").Replace("{both}", Mirror.Embed(Count(both)));
            return line;
        }

        /// What this computer's own recoveries came to on the Antigravity Desktop version a view names (the view's `local`),
        /// in the form of the line above it: the counts, words first so no language needs a plural form; "none yet"; or "-"
        /// when no view or no version is available, or the records and the log cannot tell. Only ever words and numbers.
        internal string LocalLine(bool usable, Dictionary<string, object> local)
        {
            if (!usable || local == null) return "-";
            string state = Str(local, "state");
            if (state == "none_yet") return S("compat.local.none_yet", "none yet");
            if (state != "counted") return "-";
            return S("compat.local.counts", "recovered {recovered} · failed {failed} · neither {neither}")
                .Replace("{recovered}", Mirror.Embed(Count(Number(local, "recovered")))).Replace("{failed}", Mirror.Embed(Count(Number(local, "failed"))))
                .Replace("{neither}", Mirror.Embed(Count(Number(local, "neither"))));
        }

        /// How a continuation reaches Antigravity: through the plugin this product installs there, the one way there is -
        /// whether it is open now is the relay line's. "-" when no view is available, as the version is then.
        internal string RouteLine(bool usable)
        {
            return usable ? S("compat.route.relay", "through this product's Antigravity plugin") : "-";
        }

        /// The card's wait is over (compatSkeleton): something to show is in hand - a view, or a read that failed - and no
        /// refresh is asking GitHub for newer data: a view read meanwhile does not end the refresh's wait; the refresh's own
        /// answer does.
        private void EndCompatWait()
        {
            if (compatRefreshing) return;
            if (compatView != null || compatUnreadable) compatSkeleton.End();
        }

        /// Lines of text in a label that says nothing, and takes no room, while it has none.
        private static void SetLines(Label label, List<string> lines)
        {
            string text = string.Join(Environment.NewLine, lines.ToArray());
            if (label.Text != text) label.Text = text;
            bool any = text.Length > 0;
            if (Soft.OwnVisible(label) != any) label.Visible = any;
        }

        /// The relay's state as a person can act on it: on, unknown - and where it is off or its heartbeat is old, whether
        /// the app is closed, as it may be, or runs without this product's plugin answering, which turning the plugin off in
        /// Antigravity is. Told by where the version was read (compat/probes.py): `running` is the running app's. From a
        /// service that does not say where, the state itself.
        internal static string RelayWord(Dictionary<string, object> view)
        {
            string state = Str(view, "relay") ?? "unknown", from = Str(view, "version_source");
            if (from == null || (state != "off" && state != "stale")) return state;
            return from == "running" ? "no_answer" : "app_closed";
        }

        /// Its words; a state this window has no words for is said as `otherwise`, or as itself.
        private string RelayText(Dictionary<string, object> view, string otherwise = null)
        {
            string word = RelayWord(view);
            return S("desktop.relay." + word, otherwise ?? word);
        }

        /// The Desktop's version and where it was read: the running app's executable, the default folder's, or none
        /// (compat/probes.py) - any other word is none.
        private string DesktopVersion(Dictionary<string, object> view, string unknown)
        {
            string version = Str(view, "version") ?? unknown;
            string from = Str(view, "version_source");
            if (from != "running" && from != "default_folder") from = "none";
            string said = S("desktop.found." + from,
                            from == "running" ? "running app" : from == "default_folder" ? "default folder" : "not found");
            return S("desktop.version_from", "{version} ({source})").Replace("{source}", said)
                   .Replace("{version}", Mirror.Embed(version));
        }

        /// A compatibility word as the view carries it (compat/desktopdata.py, CompatState): one of the six, and anything
        /// else UNKNOWN, as the registry reads it - never shown as compatible (J13).
        internal static string CompatState(string word)
        {
            if (word == "VERIFIED" || word == "CHECKED" || word == "COMPATIBLE" || word == "FAILED_HERE"
                || word == "INCOMPATIBLE") return word;
            return "UNKNOWN";
        }

        /// Which data is in force: the data bundled with this version, data refreshed from GitHub, or none, with its
        /// sequence number.
        private string CompatData(Dictionary<string, object> data)
        {
            if (data == null) return "-";
            string source = Str(data, "source") ?? "none";
            if (source != "cache" && source != "bundled") source = "none";
            string said = S("compat.source." + source, source);
            object sequence = Get(data, "sequence");
            if (source == "none" || !(sequence is double)) return said;
            return S("compat.source_sequence", "{source}, #{sequence}").Replace("{source}", said)
                   .Replace("{sequence}", Mirror.Embed(((long)(double)sequence).ToString(CultureInfo.InvariantCulture)));
        }

        /// A count as the view carries it (a JSON number is a double here), written in digits whatever the language.
        private static string Count(double value)
        {
            if (double.IsNaN(value) || double.IsInfinity(value) || value < 0) value = 0;
            return ((long)value).ToString(CultureInfo.InvariantCulture);
        }

        private void LoadCompatibility()
        {
            if (compatOverall == null || loadingCompat || auditing) return;
            LoadPluginCopy();
            LoadStateAccess();
            LoadHostApp();
            loadingCompat = true;
            CallAsync("compatibility", null, delegate(Dictionary<string, object> reply)
            {
                loadingCompat = false;
                ApplyCompatibility(Ok(reply) ? Map(reply, "compatibility") : null);
            }, CardRead);
        }

        /// The refresh button: the data asked for once, from its one address, on the one-shot bridge from a worker thread
        /// (see the note at the top). Every other action waits while it runs, as it does for any action here, and what it
        /// answered is said beside the button.
        private void RefreshCompatibility()
        {
            if (compatRefreshing) return;
            compatRefreshing = true;
            SetBusy(true);
            SetCompatNote(S("diag.compat_refreshing", "Asking GitHub for the compatibility data..."));
            // The refresh takes seconds: past BusyHold, the card's values show their bars (compatSkeleton) until the new values
            // are written; the note above says what it asks.
            compatSkeleton.Begin();
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                string outcome;
                Dictionary<string, object> result;
                RunCompatibilityRefresh(bridge, out outcome, out result);
                MethodInvoker finish = delegate
                {
                    compatRefreshing = false;
                    SetBusy(false);
                    var view = Map(result, "compatibility");
                    if (view != null) ApplyCompatibility(view);
                    // No view in the answer: what the card held stands until the read below writes a new one.
                    else EndCompatWait();
                    object sequence = Get(result, "sequence");
                    SetCompatNote(CompatibilitySaid(outcome, sequence is double ? ((long)(double)sequence).ToString(CultureInfo.InvariantCulture) : "?",
                                                    Str(result, "reason")));
                    if (view == null) LoadCompatibility();
                };
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(finish); }
                catch (Exception) { }
            });
        }

        /// Runs the refresh and says which of six things happened. Busy first: an installation or a repair holds the
        /// installer's lock while it replaces the files the refresh would run, so the lock is looked at - taken and let
        /// go at once, never held for the refresh, so an installation that starts meanwhile is not turned away for it.
        private static void RunCompatibilityRefresh(PersistentBridge bridge, out string outcome, out Dictionary<string, object> result)
        {
            outcome = "failed";
            result = null;
            try
            {
                using (var gate = new System.Threading.Mutex(false, "Local\\AntigravityAutoResume.Install"))
                {
                    bool free;
                    try { free = gate.WaitOne(0); }
                    catch (System.Threading.AbandonedMutexException) { free = true; }
                    if (!free) { outcome = "busy"; return; }
                    gate.ReleaseMutex();
                }
                Dictionary<string, object> reply = bridge.CallOnce("compat-refresh", null);
                result = Ok(reply) ? Map(reply, "result") : null;
                outcome = CompatibilityOutcome(reply);
            }
            catch (Exception) { outcome = "failed"; }
        }

        /// The refresh's answer from the bridge's reply: `refreshed`, `refused`, `unavailable` or `incomplete` as it said
        /// it, and anything else - no reply, a refusal of the request, a word this window does not know - `failed`.
        internal static string CompatibilityOutcome(Dictionary<string, object> reply)
        {
            if (!Ok(reply)) return "failed";
            string answer = Str(Map(reply, "result"), "answer");
            if (answer == "refreshed" || answer == "refused" || answer == "unavailable" || answer == "incomplete") return answer;
            return "failed";
        }

        /// The `compatibility:` line an update check prints once github.com has answered - `refreshed <sequence>`,
        /// `refused <reason>` or `unavailable` (scripts/bootstrap.ps1) - as those words, or null when there is none or
        /// it says something else. The last one counts, as the `update:` line's does.
        internal static string CompatibilityLine(string printed)
        {
            string line = null;
            foreach (string raw in (printed ?? "").Replace("\r", "").Split('\n'))
            {
                string trimmed = raw.Trim();
                if (trimmed.StartsWith("compatibility: ", StringComparison.Ordinal)) line = trimmed.Substring("compatibility: ".Length);
            }
            if (line == null) return null;
            string[] words = line.Split(' ');
            if (words.Length == 1 && words[0] == "unavailable") return "unavailable";
            if (words.Length != 2) return null;
            if (words[0] == "refreshed" && Plain(words[1], true)) return line;
            if (words[0] == "refused" && Plain(words[1], false)) return line;
            return null;
        }

        // A sequence number (digits), or a refusal's code (lower-case letters and underscores), one to forty long.
        private static bool Plain(string word, bool digits)
        {
            if (word.Length == 0 || word.Length > 40) return false;
            foreach (char c in word)
                if (digits ? !(c >= '0' && c <= '9') : !((c >= 'a' && c <= 'z') || c == '_')) return false;
            return true;
        }

        /// What the update check's `compatibility:` line said, on the card, in the refresh's own words - the second
        /// request the check made, and its result - and the card read again, for the word the data in force says now.
        private void ReportCompatibilityLine(string line)
        {
            if (line != null)
            {
                string[] words = line.Split(' ');
                SetCompatNote(CompatibilitySaid(words[0], words[0] == "refreshed" ? words[1] : "?", words[0] == "refused" ? words[1] : null));
            }
            LoadCompatibility();
        }

        /// One sentence for what a refresh answered, from the refresh button or an update check.
        internal string CompatibilitySaid(string outcome, string sequence, string reason)
        {
            if (outcome == "refreshed")
                return S("diag.compat_refreshed", "Compatibility data #{sequence} is now in force.", "sequence", sequence);
            if (outcome == "refused")
                return S("diag.compat_refused", "The downloaded data was refused ({code}): {reason}. The data in force before still applies.")
                       .Replace("{code}", Mirror.Embed(reason ?? "?")).Replace("{reason}", RefusedBecause(reason));
            if (outcome == "unavailable")
                return S("diag.compat_unavailable", "The compatibility data could not be fetched, so nothing was changed.");
            if (outcome == "incomplete")
                return S("diag.compat_incomplete",
                         "Files this installation is made of are missing, so the data could not be refreshed. Install it again from the release archive.");
            if (outcome == "busy")
                return S("diag.compat_busy", "An installation or a repair is running. Refresh once it has finished.");
            return S("diag.compat_failed", "The refresh did not finish, so nothing was changed.");
        }

        /// Why the validator refused a file, in plain words: one of four, for the codes it can give
        /// (compat/desktopdata.py REFUSALS). The code itself is said beside it, for whoever asks for help with it.
        private string RefusedBecause(string code)
        {
            if (code == "rollback") return S("compat.refused.rollback", "it is older than the data already in force");
            if (code == "unreadable" || code == "not_a_json_file") return S("compat.refused.unreadable", "it could not be read");
            if (code == "write_failed") return S("compat.refused.not_saved", "it could not be saved on this computer");
            return S("compat.refused.invalid", "it is not valid compatibility data");
        }

        /// What the refresh last answered, beside its button: kept for a card built later, and said to a screen reader as
        /// it changes (NoteLabel).
        private void SetCompatNote(string text)
        {
            compatSaid = text ?? "";
            if (compatNote != null) SetNote(compatNote, compatSaid);
        }

        private void LoadPluginCopy()
        {
            if (diagPlugin == null) return;
            bridge.Queue(delegate
            {
                Dictionary<string, object> reply;
                try { reply = bridge.Call("plugin-copy", null); }
                catch (Exception) { reply = null; }
                MethodInvoker apply = delegate
                {
                    var result = Ok(reply) ? Map(reply, "result") : null;
                    string state = Str(result, "state");
                    if (result == null || Equals(Get(result, "matches"), true)) diagPlugin.Text = "";
                    else if (state == "missing") diagPlugin.Text = S("desktop.plugin.missing", "The Antigravity plugin copy is missing.");
                    else if (state == "other_installation") diagPlugin.Text = S("desktop.plugin.other_installation", "The Antigravity plugin points to another installation.");
                    else if (state == "present") diagPlugin.Text = S("desktop.plugin.mismatch", "The Antigravity plugin copy is from a different edition.");
                    else diagPlugin.Text = S("desktop.plugin.unreadable", "The Antigravity plugin copy's edition could not be read.");
                };
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(apply); }
                catch (Exception) { }
            });
        }
    }
}
