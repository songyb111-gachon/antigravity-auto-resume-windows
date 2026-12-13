// Desktop facts and the optional plugin-copy finding on the Diagnostics page.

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
            compatServer = Fact(facts, S("desktop.relay", "Desktop relay"));
            compatData = Fact(facts, S("desktop.agy", "Quota CLI (agy)"));
            ShowWaiting(compatSkeleton, 120, compatOverall, compatEngine, compatServer, compatData);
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
            // The skeleton: a view, or a read that failed, written now - the first read's wait is over.
            if (compatView != null || compatUnreadable) compatSkeleton.End();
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
            string state = Str(view, "relay") ?? "unknown";
            compatOverall.Text = Mirror.Embed(Str(view, "home") ?? unknown);
            compatEngine.Text = Str(view, "version") ?? unknown;
            compatServer.Text = S("desktop.relay." + state, unknown);
            compatData.Text = view == null ? unknown : Equals(Get(view, "agy_found"), true)
                ? S("check.found", "found") : S("check.not_found", "not found");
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
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                Dictionary<string, object> reply;
                try { reply = bridge.Call("compatibility", null); }
                catch (Exception) { reply = null; }
                MethodInvoker apply = delegate
                {
                    loadingCompat = false;
                    var view = Ok(reply) ? Map(reply, "compatibility") : null;
                    ApplyCompatibility(view);
                };
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(apply); }
                catch (Exception) { loadingCompat = false; }
            });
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

    }
}
