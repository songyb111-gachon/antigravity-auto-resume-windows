// Codex Auto Resume - what a button on the Dashboard does, and what the taskbar is told.
//
// Retry now, cancel, give attempts back, follow the thread, pause; the failure the window
// acknowledges; the statistics it loads and the timeline a row opens.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Globalization;
using System.IO;
using System.Text;
using System.Threading.Tasks;
using System.Windows.Forms;
using System.Windows.Forms.Automation;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        // ---------------------------------------------------------------- the window's own message box
        /// What Windows' message box was, in the material the rest of this window is made of.
        ///
        /// It was the last native piece here. Windows' box is a square grey sheet with a system font and
        /// a title bar that ignores the theme - in dark it is a white card in the middle of a dark window
        /// - and its buttons say "Yes" and "No", which name nothing. This one says what will happen: the
        /// words of the button that was pressed to ask. The panel settled that pattern first (confirmOff:
        /// the action's own label beside `action.cancel`), so both halves of the product ask the same way.
        ///
        /// No new words were needed for it. A notice closes with `action.close`; a question affirms with
        /// the label its caller already has and dismisses with `action.cancel` - or with `action.close`
        /// where those two would be the same word, as they are for the Pending page's own Cancel.
        private bool Say(string text, string affirm)
        {
            return Dialog(text, affirm, null);
        }

        /// Say, and the one question whose safe answer is the default (v0.6.11): with `away`, the
        /// dismissing button says those words, wears the accent and is what Enter presses and where the
        /// keyboard starts, while the button that acts keeps its place on the right. The update check's
        /// offer of a pre-release asks this way, so a reflex Enter keeps the version that is installed.
        private bool Dialog(string text, string affirm, string away)
        {
            return Dialog(text, affirm, away, null);
        }

        /// With `choice` (v0.6.22): a switch or a check box on its own row between the words and the buttons, read by
        /// the caller once the dialog has closed - the Advanced features page's Keep it on, under its Turn on.
        private bool Dialog(string text, string affirm, string away, CheckBox choice)
        {
            return Dialog(text, affirm, away, choice, false);
        }

        /// The words of a question or a notice (Dialog), in the window's font and ink, measured and drawn in the lines a
        /// WrapLabel draws: between words in Korean, as everywhere else in the window (Soft.Wrap).
        private WrapLabel QuestionWords(string text)
        {
            var words = new WrapLabel();
            words.Text = text ?? "";
            words.Font = Font;
            words.ForeColor = Ink;
            words.UseMnemonic = false;     // an ampersand in a conversation's name is a letter
            words.AutoSize = true;
            return words;
        }

        /// A question whose action deletes, cancels or cannot be undone (v0.6.24-beta.2, the owner 2026-11-17): the keyboard
        /// starts on the dismissal and Enter presses it, as the power action's question does, so an Enter at once never
        /// does the action; each button keeps its look - the action its accent.
        private bool ConfirmCarefully(string question, string affirm)
        {
            return question == null || Dialog(question, affirm, null, null, true);
        }

        /// With `startOnDismiss` (ConfirmCarefully): the keyboard starts on the dismissal, and Enter presses it.
        private bool Dialog(string text, string affirm, string away, CheckBox choice, bool startOnDismiss)
        {
            return Dialog(text, affirm, away, choice, startOnDismiss, null);
        }

        /// With `follow` (taken from Codex Auto Resume's v0.6.27 line): the words as they are for the choice's state - asked
        /// with the box as it is now when the dialog opens, and again each time the person ticks or unticks it - so a
        /// sentence about the box is true whatever the box shows. The dialog is made as tall and as wide as the taller
        /// and the wider of the two readings, so switching never resizes it or cuts a line off.
        private bool Dialog(string text, string affirm, string away, CheckBox choice, bool startOnDismiss,
                            Func<bool, string> follow)
        {
            if (choice == null) follow = null;
            if (follow != null) text = follow(choice.Checked);
            // The tests' answers to the window's questions, in place of the dialog (null for every window a person opens):
            // a test that drives a click through its handler must never show a dialog on anyone's desktop.
            if (DialogAnswers != null) return DialogAnswers(text, affirm);
            using (var dialog = new SoftDialog())
            {
                dialog.Text = "Antigravity Auto Resume";
                dialog.Font = Font;
                dialog.BackColor = Canvas;
                dialog.ForeColor = Ink;
                // In the window's theme, title bar and all.
                Soft.DialogBar(dialog);
                dialog.FormBorderStyle = FormBorderStyle.FixedDialog;
                dialog.StartPosition = FormStartPosition.CenterParent;
                dialog.MinimizeBox = false;
                dialog.MaximizeBox = false;
                dialog.ShowInTaskbar = false;

                // A measure a sentence is read at, not a box stretched to whatever it holds: the words
                // wrap inside it, and a short one still gets a dialog wide enough to look deliberate.
                int pad = Px(16);
                // v0.6.24-beta.2 (live re-check 7): measured and drawn as the window's other words are (WrapLabel) -
                // Korean wraps only between its words; Windows' own wrapping broke them inside a word (있/는, 그다/음).
                WrapLabel words = QuestionWords(text);
                Size measured = words.GetPreferredSize(new Size(Px(420), 0));
                if (follow != null)
                {
                    Size other = QuestionWords(follow(!choice.Checked)).GetPreferredSize(new Size(Px(420), 0));
                    measured = new Size(Math.Max(measured.Width, other.Width), Math.Max(measured.Height, other.Height));
                }
                int width = Math.Max(Px(300), measured.Width);
                // And a height a dialog can be. A refusal carries the local service's own sentence
                // under the translated one, and that sentence is whatever was raised - a path, a stack,
                // a page of it. Past this the words go in a well and scroll there, on the window's own
                // bar, rather than making a dialog taller than the screen it opens on.
                int tallest = Px(240);
                bool scrolls = measured.Height > tallest;
                int room = scrolls ? tallest : measured.Height;

                // v0.6.24-beta.2 (the owner's layout A, 2026-11-16): the words on the dialog's one card, which holds its
                // buttons too (SoftDialog.Gather) - in a well where they scroll.
                Control body;
                SoftTextArea well = null;
                if (scrolls)
                {
                    well = new SoftTextArea();
                    well.Dock = DockStyle.Fill;
                    well.Font = Font;
                    well.Box.Font = Font;
                    well.Box.ReadOnly = true;
                    well.Box.Text = text ?? "";
                    // Read from the top, unselected. A text box takes the focus a dialog hands its first
                    // control and answers it by selecting everything it holds, which reads as a page of
                    // highlighted text nobody asked to highlight - and leaves the well wearing the focus
                    // ring while the button that closes it has none.
                    dialog.Shown += delegate { well.Box.Select(0, 0); };
                    well.Box.AccessibleName = "Antigravity Auto Resume";
                    body = well;
                }
                else
                {
                    words.AutoSize = false;
                    words.Dock = DockStyle.Fill;
                    body = words;
                }
                dialog.Controls.Add(DialogBodyCard(body));
                if (follow != null)
                {
                    EventHandler followed = delegate
                    {
                        string now = follow(choice.Checked);
                        words.Text = now;
                        if (well != null) well.Box.Text = now;
                    };
                    choice.CheckedChanged += followed;
                    // Let go as the dialog closes: the caller reads the box after the dialog is gone, and the box keeps no
                    // handler that writes into the dialog's words.
                    dialog.FormClosed += delegate { choice.CheckedChanged -= followed; };
                }
                // Docked under the words, above the buttons (added after it, so docked first): in the card under the words,
                // SoftDialog.LineGap below them.
                int chosen = 0;
                if (choice != null)
                {
                    var row = new Panel();
                    row.BackColor = Card;
                    row.Dock = DockStyle.Bottom;
                    choice.Dock = DockStyle.Top;
                    row.Controls.Add(choice);
                    chosen = Px(SoftDialog.LineGap) + choice.PreferredSize.Height + choice.Margin.Vertical;
                    row.Height = chosen;
                    width = Math.Max(width, choice.PreferredSize.Width);
                    dialog.Controls.Add(row);
                }

                bool said = false;
                FlowLayoutPanel buttons = null;
                Button accept = null, dismiss = null;
                bool careful = affirm != null && away != null;
                // A notice has nothing to answer (the owner, 2026-11-16): no button of its own - the title row's X closes it,
                // and so does Esc (SoftDialog).
                if (affirm != null)
                {
                    buttons = ButtonRow();
                    buttons.FlowDirection = FlowDirection.RightToLeft;
                    accept = MakeButton(affirm, !careful, delegate { said = true; dialog.Close(); });
                    if (!careful)
                    {
                        away = S("action.cancel", "Cancel");
                        if (string.Equals(away, affirm, StringComparison.CurrentCultureIgnoreCase))
                            away = S("action.close", "Close");
                    }
                    dismiss = MakeButton(away, careful, delegate { dialog.Close(); });
                    // Right to left, so the button that does the thing is the rightmost.
                    buttons.Controls.Add(accept);
                    buttons.Controls.Add(dismiss);
                    dialog.Controls.Add(buttons);
                    // Enter presses the accent button: the one that acts, or where the safe answer is the
                    // default, the one that does not - and the dismissal wherever the action cannot be taken back
                    // (startOnDismiss), the action keeping its accent.
                    Button first = careful || startOnDismiss ? dismiss : accept;
                    dialog.AcceptButton = first;
                    dialog.CancelButton = dismiss;     // which is also what Escape presses
                    // The keyboard starts on that button, not on the words: a dialog hands the focus to its
                    // first control, and where the words are in a well that is the well.
                    dialog.ActiveControl = first;
                }

                // The words, the card round them and its lift's room, the choice, and the buttons as they stand in the card
                // (SoftDialog.ButtonsAbove over them) - ButtonRow's own 12 px over them on the ground are that gap.
                int across = width + 2 * pad + Px(24);
                int foot = buttons == null ? 0 : buttons.GetPreferredSize(new Size(width, 0)).Height;
                dialog.ClientSize = new Size(across, Px(16) + Px(12) + room + chosen + Px(12) + Px(17) + foot);
                dialog.ShowDialog(this);
                return said;
            }
        }

        // A confirmation that names the conversation it acts on. The row is the one read at
        // the click, and so is the id the action is sent with: what the person agrees to and
        // what is done are the same record, whatever a refresh does to the list meanwhile.
        private string Named(string key, string fallback, Dictionary<string, object> row)
        {
            return S(key, fallback, "name", Conversation(row));
        }

        private void Report(Dictionary<string, object> reply)
        {
            if (Ok(reply)) return;
            // Every refusal carries a code from a closed set, and the catalog has that code's
            // sentence in the language this window is speaking. The English sentence beside it
            // comes from the local service and stays underneath, because it is what a bug
            // report needs - except where it would only repeat the line above it.
            string code = Str(reply, "error_code");
            string english = Convert.ToString(Get(reply, "error"), CultureInfo.InvariantCulture);
            // The generic code is the exception: it is what a refusal carries when the
            // sentence beside it is the informative half - a setting naming the bounds it
            // refused, say - so translating it would replace the only useful words with
            // "the request could not be completed".
            string said = code == NoAnswerCode
                        ? S("action.no_answer", "No answer came, so it may or may not have been done. Look before you do it again.")
                        : string.IsNullOrEmpty(code) || code == "request_failed" ? null : S("error." + code, null);
            string lead = said ?? S("action.failed", "That could not be done.");
            Tell(lead + (said != null || string.IsNullOrEmpty(english)
                         ? "" : Environment.NewLine + Environment.NewLine + english));
        }

        // This window's own word, never the local service's: an action went to it and no answer came back.
        private const string NoAnswerCode = "no_answer";

        private static Dictionary<string, object> Failure(Exception error)
        {
            var reply = new Dictionary<string, object>();
            reply["ok"] = false;
            reply["error"] = error.Message;
            if (error is PersistentBridge.NoAnswer) reply["error_code"] = NoAnswerCode;
            return reply;
        }

        private static string IdArgument(Dictionary<string, object> row)
        {
            return "{\"interruption_id\":" + Json.Escape(Str(row, "interruption_id")) + "}";
        }

        private void RetryNow()
        {
            var row = Selected(pendingList);
            if (row == null) return;
            string key = Str(row, "interruption_id");
            CallAsync("retry-now", IdArgument(row), delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                var result = Map(reply, "result");
                pendingNoteFor = key;
                // v0.6.19 (issue #50): for a usage reset still ahead the click asks for one usage reading - or says the
                // watcher is not running to take it; a later time a person chose is said apart from the quota's.
                string check = Str(result, "usage_check");
                double eligible = Number(result, "eligible_at");
                pendingNoteText = check == "asked"
                    ? S("retry.checking_usage", "Checking usage now. If Antigravity says the limit has lifted, the recovery goes on through every check; otherwise it waits for the reset Antigravity gave.")
                    : check == "not_running"
                    ? S("retry.not_running", "The watcher is not running, so usage was not checked. It waits for the reset Antigravity gave.")
                    : check != null
                    ? NotCheckedText(check)
                    : eligible > Now() + 1 && Number(row, "reset_at") >= eligible
                    ? S("retry.later", "The usage reset is later; the watcher checks then. A task already waiting for you still needs Let it continue.")
                    : eligible > Now() + 1
                    ? S("retry.postponed", "It waits until a later time, one you chose or the end of the time you have to object; Retry now does not shorten that and reads no usage.")
                    : Equals(Get(result, "woke"), true)
                    ? S("retry.checking", "Checking now. Every safety check still applies; nothing is sent unless they all pass.")
                    : S("retry.next_poll", "The watcher looks at its next check. Every safety check still applies.");
                // The advanced edition: with early_reset on, this reading counts as one of its two (AdvancedEarly.cs).
                if (check == "asked")
                {
                    UsageAsked();
                }
                ShowPendingNote();
                RefreshAfterChange();
            });
        }

        // ------------------------------------------------------------ a row's own menu (v0.6.11)
        /// Fills the Pending row menu for `row`, the task it was opened on. False when there is none.
        private bool FillRowMenu(Dictionary<string, object> row)
        {
            pendingMenu.Items.Clear();
            if (row == null || Str(row, "interruption_id") == null || Str(row, "thread_id") == null) return false;
            // Show me what happens' made-up task: nothing is offered on it (v0.6.11).
            if (IsDemo(row)) return false;
            bool idle = busy == 0;
            ToolStripMenuItem postpone = pendingMenu.Branch(S("menu.postpone", "Postpone"));
            for (int i = 0; i < PostponePresets.Length; i++)
            {
                string preset = PostponePresets[i];
                postpone.DropDownItems.Add(new ToolStripMenuItem(S("postpone." + preset, PostponeEnglish[i]), null,
                                                                 delegate { Postpone(row, preset); }));
            }
            // v0.6.11: last in the same menu, after a line - the person's own postponement taken away, back to
            // what the schedule says (Retry now never shortens one).
            postpone.DropDownItems.Add(new ToolStripSeparator());
            var unpostpone = new ToolStripMenuItem(S("menu.unpostpone", "Don't postpone"), null, delegate { Unpostpone(row); });
            unpostpone.Enabled = CanUnpostpone(row, idle, Now());
            postpone.DropDownItems.Add(unpostpone);
            postpone.Enabled = CanPostpone(row, idle);
            pendingMenu.Items.Add(postpone);
            var release = new ToolStripMenuItem(S("action.continue", "Let it continue"), null, delegate { ReleaseHold(row); });
            release.Enabled = CanRelease(row, idle);
            pendingMenu.Items.Add(release);
            pendingMenu.Items.Add(new ToolStripSeparator());
            ToolStripMenuItem tiers = pendingMenu.Branch(S("menu.tier", "How this conversation resumes"));
            string own = Str(row, "tier");
            var standing = new ToolStripMenuItem(S("choice.tier_default", "As in Settings ({tier})", "tier",
                                                   TierLabel(DefaultTier())), null, delegate { SetTier(row, null); });
            standing.Checked = own == null;
            tiers.DropDownItems.Add(standing);
            foreach (string tier in TierOrder)
            {
                string chosen = tier;
                var item = new ToolStripMenuItem(TierLabel(tier), null, delegate { SetTier(row, chosen); });
                item.Checked = own == tier;
                tiers.DropDownItems.Add(item);
            }
            tiers.Enabled = idle && !Equals(Get(row, "terminal"), true);
            pendingMenu.Items.Add(tiers);
            // Whether the project its conversation is filed under may resume without a person, or is held for one.
            var always = new ToolStripMenuItem(S("menu.project_always", "Let this project resume"), null,
                                               delegate { ProjectRule(row, true); });
            always.Enabled = tiers.Enabled;
            pendingMenu.Items.Add(always);
            var never = new ToolStripMenuItem(S("menu.project_never", "Hold this project for me"), null,
                                              delegate { ProjectRule(row, false); });
            never.Enabled = tiers.Enabled;
            pendingMenu.Items.Add(never);
            // v0.6.11: a message for this conversation alone, written here and nowhere else - last, after a line.
            pendingMenu.Items.Add(new ToolStripSeparator());
            var message = new ToolStripMenuItem(S("menu.conversation_message", "Message for this conversation..."), null,
                                                delegate { EditConversationMessage(row); });
            message.Enabled = idle;
            pendingMenu.Items.Add(message);
            // v0.6.16-beta.3: words added once to this task's next continuation, after the conversation's message - and,
            // when it has some, taking them away.
            bool worded = HasOnceWords(row);
            var once = new ToolStripMenuItem(worded ? S("menu.once_words_change", "Change words for this time...")
                                                    : S("menu.once_words_add", "Add words for this time..."), null,
                                             delegate { EditOnceWords(row); });
            once.Enabled = CanAddOnceWords(row, idle);
            pendingMenu.Items.Add(once);
            if (worded)
            {
                var unsay = new ToolStripMenuItem(S("menu.once_words_remove", "Remove words for this time"), null,
                                                  delegate { SaveOnceWords(null, row, null); });
                unsay.Enabled = idle;
                pendingMenu.Items.Add(unsay);
            }
            return true;
        }

        /// The row the menu is for, as it opens: the one a double-click opened it on, else - opened by the right button -
        /// the row under the pointer, else - from the keyboard - the chosen row; then filled for it (FillRowMenu).
        private bool PrepareRowMenu()
        {
            Dictionary<string, object> task;
            if (menuRow != null) task = menuRow;
            else if (menuByMouse)
            {
                Point at = pendingList.PointToClient(Cursor.Position);
                ListViewItem under = pendingList.GetItemAt(at.X, at.Y);
                task = under == null ? null : under.Tag as Dictionary<string, object>;
            }
            else task = Selected(pendingList);
            menuRow = null;
            menuByMouse = false;
            return FillRowMenu(task);
        }

        /// v0.6.19 (the owner, 2026-10-23): a double left-click on a row opens the same menu a right click does, at the
        /// pointer, for the row double-clicked - which becomes the chosen one, as a right click makes it. On empty space
        /// (`under` null) nothing opens. A window no one sees (the audits) fills the menu and shows nothing.
        private bool OpenRowMenu(ListViewItem under, Point at)
        {
            var task = under == null ? null : under.Tag as Dictionary<string, object>;
            if (task == null) return false;
            foreach (ListViewItem other in pendingList.Items)
                if (other != under && other.Selected) other.Selected = false;
            under.Selected = true;
            under.Focused = true;
            menuRow = task;
            if (auditing) return PrepareRowMenu();
            pendingMenu.Show(pendingList, at);
            return true;
        }

        /// Lets the project of the task's conversation resume, or holds it for a person (v0.6.11). Letting it resume
        /// can let automation run again, so it asks first, naming the conversation; holding it only holds more back.
        private void ProjectRule(Dictionary<string, object> row, bool always)
        {
            if (always && !Confirm(Named("confirm.project_always",
                                         "Let the project of \"{name}\" resume? Its tasks may then be sent without asking you, as Settings allow. Nothing is sent now.", row),
                                   S("menu.project_always", "Let this project resume")))
                return;
            string key = Str(row, "interruption_id");
            CallAsync("project-rule", RowArgument(row, ",\"always\":" + (always ? "true" : "false")),
                      delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                int held = (int)Number(Map(reply, "result"), "held");
                pendingNoteFor = key;
                pendingNoteText = always
                    ? S("result.project_always", "Tasks of this project may resume without asking you, as Settings allow.")
                    : S("result.project_never", "Tasks of this project wait for you from now on.") +
                      (held > 0 ? " " + S("result.tier_held", "Now waiting for you: {n}", "n", held) : "");
                ShowPendingNote();
                RefreshAfterChange();
            });
        }

        private string TierLabel(string tier)
        {
            int index = Array.IndexOf(TierOrder, tier);
            return S("choice." + tier, index < 0 ? tier : TierEnglish[index]);
        }

        /// The tier a conversation without one of its own has: Settings' default, as the status last read it.
        private string DefaultTier()
        {
            var settings = snapshot == null ? null : Map(Map(snapshot, "status"), "settings");
            string tier = Str(settings, "default_tier");
            return Array.IndexOf(TierOrder, tier) < 0 ? "automatic" : tier;
        }

        private static string RowArgument(Dictionary<string, object> row, string extra)
        {
            return "{\"interruption_id\":" + Json.Escape(Str(row, "interruption_id")) + ",\"thread_id\":" +
                   Json.Escape(Str(row, "thread_id")) + (extra ?? "") + "}";
        }

        /// Postpones exactly the task the menu was opened on. It only ever holds it back, so it asks nothing.
        private void Postpone(Dictionary<string, object> row, string preset)
        {
            string key = Str(row, "interruption_id");
            CallAsync("postpone", RowArgument(row, ",\"preset\":" + Json.Escape(preset)), delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                pendingNoteFor = key;
                pendingNoteText = S("result.postponed", "Postponed until {time}. Nothing is sent before then.", "time",
                                    ClockTime(Number(Map(reply, "result"), "not_before")));
                ShowPendingNote();
                RefreshAfterChange();
            });
        }

        /// Lets exactly the held task the menu was opened on continue. It lets automation run again, so it asks
        /// first, naming the conversation, as switching a conversation back on does.
        private void ReleaseHold(Dictionary<string, object> row)
        {
            if (!Confirm(Named("confirm.release",
                               "Let \"{name}\" continue? Nothing is sent now; every check still applies.", row),
                         S("action.continue", "Let it continue")))
                return;
            string key = Str(row, "interruption_id");
            CallAsync("release-hold", RowArgument(row, null), delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                pendingNoteFor = key;
                pendingNoteText = S("result.released", "It may continue now. Every safety check still applies.");
                ShowPendingNote();
                RefreshAfterChange();
            });
        }

        /// How much the task's conversation asks before it resumes: a tier of its own, or null for Settings'.
        /// One that asks less than the conversation does now asks first; one that asks more holds what waits.
        private void SetTier(Dictionary<string, object> row, string tier)
        {
            string now = Str(row, "tier") ?? DefaultTier(), next = tier ?? DefaultTier();
            if (Array.IndexOf(TierOrder, next) < Array.IndexOf(TierOrder, now) &&
                !Confirm(S("confirm.tier", "Change how \"{name}\" resumes to \"{tier}\"? It asks you less before a continuation is sent. Nothing is sent now. A task already waiting for you still needs Let it continue.",
                           "tier", TierLabel(next)).Replace("{name}", Mirror.Embed(Conversation(row))),
                         TierLabel(next)))
                return;
            string key = Str(row, "interruption_id");
            CallAsync("thread-tier", "{\"thread_id\":" + Json.Escape(Str(row, "thread_id")) + ",\"tier\":" +
                      (tier == null ? "null" : Json.Escape(tier)) + ",\"interruption_id\":" + Json.Escape(key) + "}",
                      delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                int held = (int)Number(Map(reply, "result"), "held");
                if (held > 0)
                {
                    pendingNoteFor = key;
                    pendingNoteText = S("result.tier_held", "Now waiting for you: {n}", "n", held);
                    ShowPendingNote();
                }
                RefreshAfterChange();
            });
        }

        private void CancelSelected()
        {
            var row = Selected(pendingList);
            if (row == null) return;
            if (!ConfirmCarefully(Named("confirm.cancel",
                               "Stop recovering \"{name}\"? A continuation already running in Antigravity is not stopped.", row),
                         S("action.cancel", "Cancel")))
                return;
            Send("cancel", IdArgument(row));
        }

        private void ResetSelected()
        {
            var row = Selected(historyList);
            if (row == null) return;
            if (!Confirm(Named("confirm.reset",
                               "Give \"{name}\" its attempts back? It waits and is checked again; nothing is sent now.", row),
                         S("action.reset_budget", "Give attempts back")))
                return;
            CallAsync("reset-budget", IdArgument(row), delegate(Dictionary<string, object> reply)
            {
                Report(reply);
                string notice = BudgetResetNotice(reply,
                    S("history.reset_done", "Attempts given back. Nothing was sent."),
                    S("history.reset_thread_off", "Automatic recovery is off for this conversation; switch it on before recovery can run."));
                if (notice != null)
                    Tell(notice);
                RefreshAfterChange();
            });
        }

        internal static string BudgetResetNotice(Dictionary<string, object> reply, string restored, string threadOff)
        {
            if (!Ok(reply)) return null;
            var result = Map(reply, "result");
            if (result == null) return null;
            return restored + (string.IsNullOrEmpty(Str(result, "note")) ? ""
                              : Environment.NewLine + Environment.NewLine + threadOff);
        }

        private void ToggleThread(ListView list)
        {
            var row = Selected(list);
            if (row == null) return;
            bool on = ThreadOn(row);
            // Turning it off cancels its waiting recoveries: asked carefully.
            if (!(on ? (Func<string, string, bool>)ConfirmCarefully : Confirm)(on ? Named("confirm.thread_off",
                                    "Turn automatic recovery off for \"{name}\"? Its waiting recoveries are cancelled.", row)
                            : Named("confirm.thread_on",
                                    "Turn automatic recovery back on for \"{name}\"? Nothing is sent now; every check still applies.", row),
                         on ? S("action.thread_off", "Turn off for this conversation")
                            : S("action.thread_on", "Turn on for this conversation")))
                return;
            string thread = Json.Escape(Str(row, "thread_id"));
            if (on) Send("cancel-thread", "{\"thread_id\":" + thread + "}");
            else Send("thread-enabled", "{\"thread_id\":" + thread + ",\"enabled\":true}");
        }

        /// The Auto-resume box on one row: automatic recovery on or off for that exact task.
        private void ToggleAutoResume(Dictionary<string, object> row)
        {
            if (row == null || busy > 0 || IsDemo(row)) return;
            string id = Str(row, "interruption_id"), thread = Str(row, "thread_id");
            if (id == null || thread == null) return;
            bool enable = !ThreadOn(row);
            // Off only ever reduces what runs, so it happens at once. On asks first, naming the
            // conversation, exactly as the button beside the list does.
            if (enable && !Confirm(Named("confirm.thread_on",
                                         "Turn automatic recovery back on for \"{name}\"? Nothing is sent now; every check still applies.", row),
                                   S("action.thread_on", "Turn on for this conversation")))
            {
                if (resumeFeel != null) resumeFeel.Held(null);
                return;
            }
            // A question asked first had the keys and the pointer: the switch is not held any more.
            if (enable && resumeFeel != null) resumeFeel.Held(null);
            // v0.6.23 (the second round's F7): while the answer is awaited the switch fades halfway into its row, as the popup's
            // does (ListSwitchFeel); the knob moves only once the list has been read again.
            CallAsync("interruption-recovery", "{\"interruption_id\":" + Json.Escape(id) + ",\"thread_id\":" +
                      Json.Escape(thread) + ",\"enabled\":" + (enable ? "true" : "false") + "}",
                      delegate(Dictionary<string, object> reply)
                      {
                          if (resumeFeel != null) resumeFeel.Awaiting(id, false);
                          Report(reply);
                          RefreshAfterChange();
                      });
            if (resumeFeel != null) resumeFeel.Awaiting(id, true);
        }

        private void CancelAll()
        {
            if (busy > 0 || pendingList.Items.Count == 0) return;
            if (!ConfirmCarefully(S("confirm.cancel_all",
                           "Stop every pending recovery? Anything already handed to Antigravity is not taken back."),
                         S("action.cancel_all", "Cancel all")))
                return;
            CallAsync("cancel-all", null, delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                var result = Map(reply, "result");
                pendingNoteFor = BulkNote;
                pendingNoteText = S("result.cancel_all", "Cancelled: {n}", "n", (int)Number(result, "cancelled"));
                ShowPendingNote();
                RefreshAfterChange();
            });
        }

        /// Reconcile Desktop evidence and ask the watcher for one quota reading for the waiting recoveries.
        private void Rescan()
        {
            if (busy > 0 || pendingList.Items.Count == 0) return;
            if (!Confirm(S("desktop.rescan.confirm",
                           "Check the Desktop history of each waiting recovery and read Antigravity's quota once for recoveries waiting for a quota reset? A recovery is retired when the history proves you continued the conversation or its delivery marker is already there. A recovery whose limit has lifted goes through every check. Nothing is sent now."),
                         S("action.rescan", "Rescan")))
                return;
            CallAsync("rescan", null, delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply))
                {
                    Report(reply);
                    RefreshAfterChange();
                    return;
                }
                var result = Map(reply, "result");
                pendingNoteFor = BulkNote;
                pendingNoteText = RescanNote(S("result.rescan",
                    "Retired: {retired} \u00B7 Rechecked: {rechecked} \u00B7 Unresolved: {unresolved} \u00B7 Changed meanwhile: {changed}"),
                    result);
                var evidence = new List<string>();
                foreach (var item in Items(result, "records") ?? new List<object>())
                {
                    var found = item as Dictionary<string, object>;
                    if (Str(found, "outcome") != "unresolved") continue;
                    string reason = S("desktop.rescan.reason." + Str(found, "reason"),
                                      S("desktop.rescan.reason.unreadable", "Conversation evidence is unreadable."));
                    if (!evidence.Contains(reason)) evidence.Add(reason);
                }
                if (evidence.Count > 0) pendingNoteText += " " + string.Join(" ", evidence);
                string check = Str(result, "usage_check");
                rescanNoteText = pendingNoteText;
                rescanAskedAt = check == "asked" ? Now() : 0;
                rescanUsageNote = RescanUsageText(check, Number(result, "usage_asked"));
                // The advanced edition: with early_reset on, this reading counts as one of its two (AdvancedEarly.cs).
                if (check == "asked")
                {
                    UsageAsked();
                }
                ShowPendingNote();
                RefreshAfterChange();
            });
        }

        /// What a Rescan's click did about Antigravity's usage, in words: reading it now for so many, the watcher not running, or
        /// why nothing was read (NotCheckedText) - nothing where nothing waits for a usage reset.
        internal string RescanUsageText(string check, double asked)
        {
            if (string.IsNullOrEmpty(check)) return null;
            if (check == "asked")
                return S("rescan.usage_asked", "Reading Antigravity's usage once now for the recoveries waiting for a usage reset ({n}).")
                    .Replace("{n}", Mirror.Embed(Count(asked)));
            if (check == "not_running")
                return S("retry.not_running", "The watcher is not running, so usage was not checked. It waits for the reset Antigravity gave.");
            return NotCheckedText(check);
        }

        /// What the reading a Rescan asked for said, once the watcher has made it: the newest reading a Rescan asked for, at
        /// or after the click, of any row the snapshot's Pending or History holds - one reading answers them all - or null before it.
        internal string RescanReadText(double since)
        {
            if (snapshot == null || since <= 0) return null;
            double at = 0;
            string read = null;
            var rows = new List<object>(Items(snapshot, "pending") ?? new List<object>());
            rows.AddRange(Items(snapshot, "history") ?? new List<object>());
            foreach (object listed in rows)
            {
                var row = listed as Dictionary<string, object>;
                var check = Map(row, "usage_check");
                if (check == null || Str(check, "source") != "rescan" || !(Get(check, "at") is double)) continue;
                if (Str(check, "read") == "not_checked" || Number(check, "at") < since || Number(check, "at") <= at) continue;
                at = Number(check, "at");
                read = Str(check, "read");
            }
            if (read == null) return null;
            string time = ClockTime(at);
            return read == "available"
                ? S("rescan.read_available", "Usage read at {time}: available. Each recovery it lifted goes on through every check.", "time", time)
                : read == "still_limited"
                ? S("rescan.read_limited", "Usage read at {time}: still limited. They wait for the reset Antigravity gave.", "time", time)
                : S("rescan.read_unknown", "Usage read at {time}: whether it is available could not be told. Nothing changed.", "time", time);
        }

        /// The rescan's result line: each of its four counts in its place, each read by its own name and written as Count writes it (DashboardCompat.cs). Pure.
        internal static string RescanNote(string template, Dictionary<string, object> result)
        {
            return template
                .Replace("{retired}", Mirror.Embed(Count(Number(result, "retired"))))
                .Replace("{rechecked}", Mirror.Embed(Count(Number(result, "rechecked"))))
                .Replace("{unresolved}", Mirror.Embed(Count(Number(result, "unresolved"))))
                .Replace("{changed}", Mirror.Embed(Count(Number(result, "changed"))));
        }

        /// What the watcher is doing, as the header's status light shows it: the light of the header's word
        /// (ActivityWord), and a light that is off - grey, as it was until v0.6.3 - for a watcher that is not
        /// running or not known to be, beside the word that asks for attention (HeaderLight).
        ///
        /// Pure, so the rule can be checked without a window.
        internal static string Activity(Dictionary<string, object> status, List<object> pending, double now)
        {
            return HeaderLight(status, pending, ActivityWord(status, pending, now));
        }

        /// The header's word, activity.<word> in the catalog, for what the window read (v0.6.10).
        ///
        /// The rule every header keeps - the popup's (ui/popup/model.activity) and the Codex panel's (panel.js
        /// activity) too - and tests/data/light_states.json holds all three to it: until v0.6.10 three hand-written
        /// copies told one moment three ways. A watcher that is not running, or not known to be, asks for
        /// attention; so does one that runs but is not well (AttentionCause); then a pause; then a continuation
        /// sent into Codex, or being followed or taken back out of it; then a task that has come due, which this
        /// window, redrawn every second, is checking; then anything else waiting; and a running watcher with
        /// nothing to do is monitoring. With no pending list - it could not be read - the status's own counts say
        /// what it would have, so a list that cannot be read is never shown as nothing to do.
        internal static string ActivityWord(Dictionary<string, object> status, List<object> pending, double now)
        {
            if (status == null || !Equals(Get(status, "watcher_running"), true)) return "attention";
            if (AttentionCause(status, pending) != null) return "attention";
            if (!Equals(Get(status, "enabled"), true)) return "paused";
            bool waiting = Number(status, "pending") > 0, due = false, recovering = false;
            var codes = Map(status, "codes");
            if (codes != null)
                foreach (KeyValuePair<string, object> code in codes)
                    if (Moving(code.Key) && code.Value is double && (double)code.Value > 0) recovering = true;
            if (pending != null)
                foreach (object entry in pending)
                {
                    var row = entry as Dictionary<string, object>;
                    if (row == null) continue;
                    waiting = true;
                    if (Moving(Str(row, "code")))
                    {
                        recovering = true;
                        continue;
                    }
                    object eligible = Get(row, "eligible_at");
                    if (eligible is double && (double)eligible <= now) due = true;
                }
            if (recovering) return "recovering";
            if (due) return "checking";
            return waiting ? "waiting" : "monitoring";
        }

        /// The status light for a header's word: the word's own, except that a watcher not known to be running is a
        /// light that is off, grey and still, whatever the word beside it asks (tray_popup.light_for, panel.js
        /// lightFor). A light that moves says the product is running; amber is for a watcher that runs and is not well.
        internal static string HeaderLight(Dictionary<string, object> status, List<object> pending, string word)
        {
            return KnownRunning(status, pending) ? word : "idle";
        }

        /// The header's light while an action is in flight (v0.6.20, the owner's decision of 2026-10-28: a light that does
        /// not move while work runs reads as broken or idle): the working light the installer shows for its run,
        /// "checking", over the light the watcher's state gives - except a watcher not known to be running (idle) or one
        /// that needs a person (attention), whose light is true whatever the window is doing. One rule for every action
        /// the window counts in `busy` (SetBusy: Retry now, Rescan, the advanced page's calls, ...).
        internal static string BusyLight(string light, bool working)
        {
            return working && light != "idle" && light != "attention" ? "checking" : light;
        }

        /// Whether what was read says the watcher runs: the status says so, and no row is held for a watcher that is
        /// not running (engine_unavailable) - the two are read a moment apart, and the row is believed until the next
        /// read settles it, so the dot is not a moving light beside "Watcher not running" (tray_popup.watcher_known_running).
        internal static bool KnownRunning(Dictionary<string, object> status, List<object> pending)
        {
            if (!Equals(Get(status, "watcher_running"), true)) return false;
            if (pending != null)
                foreach (object entry in pending)
                {
                    var row = entry as Dictionary<string, object>;
                    if (row != null && HasOverlay(row, "engine_unavailable")) return false;
                }
            return true;
        }

        /// The header's headline, in the window's own words as it has always said them: "Watcher status unknown" when
        /// nothing says whether the watcher runs, "Watcher not running" when it does not - or a row is held for it not
        /// running (KnownRunning) - and otherwise "Watching for interruptions" or "Automatic recovery paused". v0.6.10
        /// put the panel's and the popup's activity word here for a while (Monitoring, Waiting, ...) and gave that back.
        internal static string Headline(Dictionary<string, object> strings, Dictionary<string, object> status,
                                        List<object> pending)
        {
            object running = Get(status, "watcher_running");
            if (running == null) return Said(strings, "status.unknown", "Watcher status unknown");
            if (!KnownRunning(status, pending)) return Said(strings, "status.not_running", "Watcher not running");
            return Equals(Get(status, "enabled"), true) ? Said(strings, "status.watching", "Watching for interruptions")
                                                        : Said(strings, "status.paused", "Automatic recovery paused");
        }

        /// Why a watcher that runs needs a person, or null when it does not: an older watcher still owns the state, it
        /// has stopped ticking, the engine is not supported or failed its checks here - or a row is held for one of
        /// those (tray_popup.ATTENTION_OVERLAYS), which the list, read a moment after the status, can know first. In
        /// this order, and the rows in theirs, as panel.js attentionCause.
        internal static string AttentionCause(Dictionary<string, object> status, List<object> pending)
        {
            var watcher = Map(status, "watcher");
            if (Equals(Get(status, "upgrade_pending"), true)) return "upgrade_pending";
            if (Equals(Get(watcher, "ticking"), false)) return "watcher_not_ticking";
            string engine = Str(watcher, "engine_state");
            if (engine == "incompatible") return "compatibility_blocked";
            if (engine == "failed_here") return "compatibility_failed_here";
            // v0.6.26: the watcher's own judge found that recovery cannot work here (domain/public.py self_check).
            if (Blocked(watcher) != null) return "codex_changed";
            if (pending != null)
                foreach (object entry in pending)
                {
                    var row = entry as Dictionary<string, object>;
                    if (row == null) continue;
                    foreach (string held in HeldFor)
                        if (HasOverlay(row, held)) return held;
                }
            // v0.6.20: and last, a record held for a person (overlay `held`): nothing is sent for it until they let it
            // continue, so the header asks for their attention (tray_popup.HELD_OVERLAY, panel.js attentionCause).
            if (pending != null)
                foreach (object entry in pending)
                {
                    var row = entry as Dictionary<string, object>;
                    if (row != null && HasOverlay(row, "held")) return "held";
                }
            return null;
        }

        /// The overlays that hold a record for something only a person can put right, in the order AttentionCause
        /// names them (tray_popup.ATTENTION_OVERLAYS).
        private static readonly string[] HeldFor =
            { "compatibility_blocked", "compatibility_failed_here", "engine_unavailable", "watcher_not_ticking", "app_server_unmatched",
              "codex_changed" };

        /// v0.6.26: the word of the watcher's own judge that recovery cannot work here (domain/public.py WORDS) - as
        /// "recovery_blocked:relay_refuses" - or null (tray_popup._blocked, panel.js blockedWord).
        internal static string Blocked(Dictionary<string, object> watcher)
        {
            string word = Str(Map(watcher, "self_check"), "blocked");
            return word != null && (word.StartsWith("recovery_blocked:", StringComparison.Ordinal) ||
                                    word.StartsWith("detection_blocked:", StringComparison.Ordinal)) ? word : null;
        }

        /// A public code of a record already handed to Codex, or being followed or taken back out of it
        /// (tray_popup.MOVING_CODES): every pending record that is not waiting.
        private static bool Moving(string code)
        {
            return code == "submission_claimed" || code == "submitted" || code == "withdrawing" || code == "turn_running" ||
                   code == "turn_finishing";
        }

        /// The facts under the headline, in the window's own format as it has always had it - two facts, most
        /// consequential first: whether anything can be recovered, then what is waiting on it ("Automatic recovery is
        /// on · 2 recoveries pending", "Nothing will be recovered until it is running · Nothing pending"), in `strings`,
        /// the catalog the window was served. One thing changed in v0.6.10 and stays: a watcher that runs but is not
        /// well never shows "Automatic recovery is on" - the first fact names why instead, in the words the Codex panel
        /// names it in (panel.js heroFacts; tests/test_light_parity.py): an older watcher still owning the state, a
        /// Codex version not supported, checks that failed on this computer, or "Watcher not responding".
        internal static List<string> HeroFacts(Dictionary<string, object> strings, Dictionary<string, object> status,
                                               List<object> pending)
        {
            int count = (int)Number(status, "pending");
            string waiting = count == 0 ? Said(strings, "status.pending_none", "Nothing pending")
                           : count == 1 ? Said(strings, "status.pending_one", "1 recovery pending")
                           : Said(strings, "status.pending_many", "{n} recoveries pending")
                                 .Replace("{n}", Mirror.Embed(count.ToString(CultureInfo.InvariantCulture)));
            string recovery;
            string cause = KnownRunning(status, pending) ? AttentionCause(status, pending) : null;
            if (!KnownRunning(status, pending))
                recovery = Said(strings, "status.recovery_idle", "Nothing will be recovered until it is running");
            else if (cause == "upgrade_pending")
                recovery = Said(strings, "diag.upgrade_pending",
                                "An older watcher still owns the state; finish by restarting the watcher");
            else if (cause == "compatibility_blocked")
                recovery = Said(strings, "overlay.compatibility_blocked", "Antigravity version not supported");
            else if (cause == "compatibility_failed_here")
                recovery = Said(strings, "overlay.compatibility_failed_here", "Antigravity checks failed on this computer");
            else if (cause == "held")
                recovery = Said(strings, "popup.held", "Waiting for you to let it continue");
            else if (cause == "app_server_unmatched")
                recovery = Said(strings, "overlay.app_server_unmatched", "Desktop app relay not matched");
            else if (cause == "codex_changed")
                recovery = Said(strings, "overlay.codex_changed", "Antigravity changed; recovery cannot work here");
            else if (cause != null)
                recovery = Said(strings, "status.not_responding", "Watcher not responding");
            else
                recovery = Equals(Get(status, "enabled"), true)
                           ? Said(strings, "status.recovery_on", "Automatic recovery is on")
                           : Said(strings, "status.recovery_paused", "Automatic recovery is paused");
            return new List<string> { recovery, waiting };
        }

        /// A word from `strings`, as S says it, for the pure functions that are handed the catalog.
        private static string Said(Dictionary<string, object> strings, string key, string fallback)
        {
            object value;
            if (strings != null && strings.TryGetValue(key, out value) && value is string && ((string)value).Length > 0)
                return (string)value;
            return fallback;
        }

        /// What the notification-area icon shows for the watcher the window read, as the status-light word its state
        /// is made from (v0.6.5): the taskbar button's, which TaskbarMark maps as the icon does (Brand.Mark.IconState,
        /// tray.ICON_FOR_LIGHT).
        ///
        /// The icon's own rule, not the header light's (Activity), and kept apart from the one rule the headers share
        /// (tests/data/light_states.json, v0.6.10) on purpose: a failure nobody has seen is red here and in no header
        /// (standard J14), and a list that was read decides here without the status's counts. tray.icon_state is ICON_FOR_LIGHT of
        /// tray_popup.snapshot_activity: the tick's snapshot of the store (tray.snapshot_from) - a pause, then any
        /// record sent or being followed, then any waiting - with, while its popup is open, the popup's word that a
        /// person must act (tray_popup.icon_attention, the icon's own rule and not the header's word). The window
        /// reads what that popup reads, get_status and list_pending, and reads it now, so this is the icon with its
        /// popup open. With no list the status's counts of the store's
        /// records by public code say the same (status.codes). Where no icon of this version can be showing, it is the
        /// header light's word: grey with no watcher running or none known to be, and needing a person while an older
        /// watcher still owns the state. Pure, so tests/test_gui_v065_taskbar.py holds it to tray.py's own code.
        internal static string TrayActivity(Dictionary<string, object> status, List<object> pending, double now)
        {
            if (status == null || !Equals(Get(status, "watcher_running"), true)) return "idle";
            // v0.6.8: a certain failure nobody has seen yet is red on the icon (tray.icon_state), and so it is here.
            if (Equals(Get(status, "failure_unseen"), true)) return "failed";
            // v0.6.20: a sending nobody has confirmed, unseen, is amber on the icon and here (tray._unconfirmed_unseen).
            if (Equals(Get(status, "unconfirmed_unseen"), true)) return "attention";
            if (Equals(Get(status, "upgrade_pending"), true)) return "attention";
            var watcher = Map(status, "watcher");
            if (Equals(Get(watcher, "ticking"), false) || Str(watcher, "engine_state") == "incompatible" ||
                Str(watcher, "engine_state") == "failed_here" || Blocked(watcher) != null)      // v0.6.26
                return "attention";
            if (pending != null)
                foreach (object entry in pending)
                {
                    var row = entry as Dictionary<string, object>;
                    // tray_popup.ATTENTION_OVERLAYS: a record held for one of the above, or for a watcher not running.
                    if (row != null && (HasOverlay(row, "compatibility_blocked") || HasOverlay(row, "compatibility_failed_here") ||
                                        HasOverlay(row, "engine_unavailable") ||
                                        HasOverlay(row, "watcher_not_ticking") ||
                                        HasOverlay(row, "app_server_unmatched") ||      // #58's follow-up
                                        HasOverlay(row, "codex_changed") ||             // v0.6.26
                                        HasOverlay(row, "held")))      // v0.6.20: waiting for a person
                        return "attention";
                }
            object enabled;
            if (status.TryGetValue("enabled", out enabled) && (enabled == null || Equals(enabled, false))) return "paused";
            bool waiting = false, due = false, running = false;
            if (pending != null)
                foreach (object entry in pending)
                {
                    var row = entry as Dictionary<string, object>;
                    if (row == null) continue;
                    if (!WaitingCode(Str(row, "code")))
                    {
                        running = true;
                        continue;
                    }
                    waiting = true;
                    double eligible = Number(row, "eligible_at");
                    if (eligible > 0 && eligible <= now) due = true;
                }
            else
            {
                var codes = Map(status, "codes");
                if (codes != null)
                    foreach (KeyValuePair<string, object> code in codes)
                    {
                        if (!(code.Value is double) || (double)code.Value <= 0) continue;
                        if (WaitingCode(code.Key)) waiting = true;
                        else running = true;
                    }
            }
            if (running) return "recovering";
            if (due) return "checking";
            return waiting ? "waiting" : "monitoring";
        }

        /// A pending record's public code that means it waits (machine.WAITING_CODES): every other pending record has
        /// been sent into Codex, or is being followed or taken back out of it.
        private static bool WaitingCode(string code)
        {
            return code == "waiting_reset" || code == "waiting_usage" || code == "waiting_thread" || code == "scheduled" ||
                   code == "failed_retryable";
        }

        /// The taskbar button told what the window read (TrayActivity), wherever the header light is told. A failure is
        /// seen the moment this window is in front (v0.6.8): it is acknowledged, not shown red to somebody already
        /// looking at the Dashboard, and the clock asks again every second, so bringing the window forward is enough.
        private void TellTaskbar(Dictionary<string, object> status, List<object> pending, double now)
        {
            if (status != null && (Equals(Get(status, "failure_unseen"), true) || Equals(Get(status, "unconfirmed_unseen"), true)) &&
                !auditing && ActiveForm == this)
            {
                AcknowledgeFailure();
                status = new Dictionary<string, object>(status);
                status["failure_unseen"] = false;
                status["unconfirmed_unseen"] = false;
            }
            if (taskbar != null) taskbar.Follow(TrayActivity(status, pending, now));
        }

        private bool acknowledging, acknowledged, readingFailure;
        private int acknowledgedAt;
        // However an acknowledgement went, the next is at least this far behind it: a write Windows refuses, or a
        // failure the file cannot yet cover, is asked about again, never in a loop.
        private const int AcknowledgeEveryMs = 10000;

        /// Tells the watcher's side the failure was seen (control.acknowledge_failure), one call at a time and at most
        /// every AcknowledgeEveryMs, and then reads again, so the next snapshot no longer says it.
        private void AcknowledgeFailure()
        {
            if (acknowledging || (acknowledged && unchecked(Environment.TickCount - acknowledgedAt) < AcknowledgeEveryMs))
                return;
            acknowledging = true;
            acknowledged = true;
            acknowledgedAt = Environment.TickCount;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                try { bridge.Call("failure-seen", null); }
                catch (Exception) { }
                MethodInvoker done = delegate
                {
                    acknowledging = false;
                    if (currentPage == "settings" || snapshot == null) RefreshFailure();
                    else RefreshAfterChange();
                };
                try
                {
                    if (IsHandleCreated && !IsDisposed) BeginInvoke(done);
                    else acknowledging = false;
                }
                catch (Exception) { acknowledging = false; }
            });
        }

        /// Whether a failure is unseen, from the status alone: where the clock reads no snapshot (the Settings page) or
        /// has none yet. Only that one answer is taken - into the snapshot the clock tells the button from, or to the
        /// button directly - so nothing on the page, and no edit on it, is touched.
        private void RefreshFailure()
        {
            if (readingFailure || auditing) return;
            readingFailure = true;
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                Dictionary<string, object> reply = null;
                try { reply = bridge.Call("status", null); }
                catch (Exception) { reply = null; }
                MethodInvoker apply = delegate
                {
                    readingFailure = false;
                    var status = Ok(reply) ? reply["status"] as Dictionary<string, object> : null;
                    if (status == null) return;
                    var held = snapshot != null ? Map(snapshot, "status") : null;
                    if (held != null)
                    {
                        held["failure_unseen"] = Equals(Get(status, "failure_unseen"), true);
                        held["unconfirmed_unseen"] = Equals(Get(status, "unconfirmed_unseen"), true);
                    }
                    else TellTaskbar(status, null, Now());
                };
                try
                {
                    if (IsHandleCreated && !IsDisposed) BeginInvoke(apply);
                    else readingFailure = false;
                }
                catch (Exception) { readingFailure = false; }
            });
        }

        /// The selected task's safety checks, as the watcher last recorded them.
        private void ShowExplain()
        {
            if (explainList == null) return;
            var row = Selected(pendingList);
            var rows = new List<string[]>();
            if (row == null)
            {
                explainAsOf.Text = "";
                explainList.SetRows(rows, S("explain.none_selected", "Select a task to see why it is waiting."));
                return;
            }
            // v0.6.19: a row of the edition's own is no recovery and has no checks; it says what it is waiting for.
            if (EditionRow(row))
            {
                explainAsOf.Text = "";
                explainList.SetRows(rows, Str(row, RowSaidKey) ?? "");
                return;
            }
            var gates = Map(row, "gates");
            double at = Number(row, "gates_at");
            // Said once: either when the checks were last run, or - in the list's own place -
            // that they have not been run yet.
            explainAsOf.Text = gates == null || at <= 0 ? "" : S("explain.as_of", "Last checked {time}", "time", Ago(at));
            if (gates != null)
                foreach (string name in GateOrder)
                {
                    var result = Items(gates, name);
                    string code = result != null && result.Count > 0 ? Convert.ToString(result[0], CultureInfo.InvariantCulture) : "UNKNOWN";
                    string word = code == "PASS" ? S("gate.result.pass", "OK")
                                : code == "WAIT" ? S("gate.result.wait", "Waiting")
                                : code == "BLOCK" ? S("gate.result.block", "Blocked")
                                : S("gate.result.unknown", "Unknown");
                    // v0.6.11: a wait a person set, or quiet hours, says until when; a hold says who it waits for.
                    string reason = result != null && result.Count > 1 ? Convert.ToString(result[1], CultureInfo.InvariantCulture) : null;
                    if (code == "WAIT" && reason == "postponed" && Number(row, "not_before") > 0)
                        word = S("explain.postponed", "Postponed until {time}", "time", ClockTime(Number(row, "not_before")));
                    else if (code == "WAIT" && reason == "quiet_hours" && Number(row, "next_retry_at") > 0)
                        word = S("explain.quiet_hours", "Quiet hours until {time}", "time", ClockTime(Number(row, "next_retry_at")));
                    else if (code == "WAIT" && reason == "held")
                        word = S("explain.held", "Waiting for you");
                    // v0.6.11: Wait for an internet connection - what Windows reports, never a test of its own.
                    else if (code == "WAIT" && reason == "offline")
                        word = S("explain.offline", "No internet (Windows reports)");
                    rows.Add(new[] { S("gate." + name, name.Replace('_', ' ')), word, code });
                }
            explainList.SetRows(rows, S("explain.not_checked", "Not checked yet"),
                                WithOnceWords(row, WithUsage(row, ExplainNote(row, gates)),
                                              S("explain.once_words", "Words for this time go with its next continuation, once.")));
        }

        /// v0.6.11: under a usage limit's checks, what the watcher last read of Antigravity's usage, with its age - and first,
        /// when a weekly limit is what it waits for, the day and time that one resets. Any other task's note is as it was.
        ///
        /// v0.6.19 (the owner's decision of 2026-10-24): this panel is the one place on Pending that says the usage
        /// readings. After the watcher's last reading, the one a person's Retry now or Rescan asked for this recovery,
        /// with who asked it (UsageReadText) - and, in the advanced edition, early_reset's own (UsageNoted). The note under
        /// the buttons says only what a click just did.
        private string WithUsage(Dictionary<string, object> row, string note)
        {
            if (Str(row, "category") != "usage_limit" || snapshot == null) return note;
            var reading = Map(Map(Map(snapshot, "status"), "watcher"), "usage");
            var said = new List<string>();
            if (!string.IsNullOrEmpty(note)) said.Add(note);
            string weekly = WeeklyBlock(reading, Str(row, "blocked_pool")), line = UsageLine(reading);
            if (weekly != null)
            {
                said.Add(weekly);
                said.Add(S("usage.weekly_credit", "If your account has a banked reset, you can use it in Antigravity to refill the quota now."));
            }
            if (line != null) said.Add(line);
            string asked = UsageReadText(Map(row, "usage_check"));
            if (asked != null) said.Add(asked);
            UsageNoted(row, said);
            return said.Count == 0 ? null : string.Join("\n", said.ToArray());
        }

        /// The reading a person's Retry now or Rescan asked for this recovery (the row's `usage_check`), led by the button
        /// that asked it - "Retry now · Usage checked at 23:31: still limited. ..." - or null where none was asked.
        internal string UsageReadText(Dictionary<string, object> check)
        {
            string text = UsageCheckText(check);
            if (text == null) return null;
            string by = Str(check, "source") == "rescan" ? S("action.rescan", "Rescan") : S("action.retry_now", "Retry now");
            return by + " \u00B7 " + text;
        }

        /// v0.6.11: the sentence under the checks. Observe only's "would have been sent", or why the first check that
        /// did not pass stops it, in words; nothing when every check passed or no words are known for the reason.
        private string ExplainNote(Dictionary<string, object> row, Dictionary<string, object> gates)
        {
            double would = Number(row, "would_send_at");
            if (would > 0)
                return S("explain.would_send", "Every check but Observe only passed at {time}: it would have been sent then. Nothing was sent.",
                         "time", ClockTime(would));
            if (gates == null) return null;
            // Under observe only, what else stops it says more than observe only does, and it is said first.
            string observed = null;
            foreach (string name in GateOrder)
            {
                var result = Items(gates, name);
                string code = result != null && result.Count > 0 ? Convert.ToString(result[0], CultureInfo.InvariantCulture) : "UNKNOWN";
                if (code == "PASS") continue;
                string reason = result != null && result.Count > 1 ? Convert.ToString(result[1], CultureInfo.InvariantCulture) : null;
                if (reason == "observe_only" && observed == null) { observed = reason; continue; }
                // v0.6.11: a hold a guard or a long sleep put on it says what it found, not only that it waits - and
                // (v0.6.20) another account signed in, the advanced edition's account switch's hold.
                string hold = Str(row, "hold");
                if (reason == "held" && (hold == "workspace_changed" || hold == "context_cost" || hold == "after_sleep" ||
                                         hold == "account_changed"))
                    return S("why." + hold, null);
                return reason == null ? null : S("why." + reason, null);
            }
            return observed == null ? null : S("why." + observed, null);
        }

        private void TogglePause()
        {
            if (shownEnabled.HasValue)
            {
                SetEnabled(!shownEnabled.Value);
                return;
            }
            // No status has been read yet, or the last read failed, and the button then
            // shows "Pause recovery" only because it has to show something. So the state is
            // read first rather than guessed: pressing "Pause recovery" must never turn
            // recovery on, and if it is already paused there is nothing to do.
            CallAsync("status", null, delegate(Dictionary<string, object> reply)
            {
                var status = Ok(reply) ? Map(reply, "status") : null;
                if (status == null)
                {
                    Tell(S("status.unavailable", "Status unavailable"));
                    return;
                }
                bool enabled = Equals(Get(status, "enabled"), true);
                shownEnabled = enabled;
                UpdateToggle();
                if (enabled) SetEnabled(false);
            });
        }

        private void SetEnabled(bool enable)
        {
            // Pausing never asks: it only reduces what happens. Turning recovery back on does.
            if (enable && !Confirm(S("confirm.resume", "Turn automatic recovery back on?"),
                                   S("action.resume", "Resume recovery"))) return;
            Send("enabled", enable ? "{\"enabled\":true}" : "{\"enabled\":false}");
        }

        private void ClearHistory()
        {
            // v0.6.19 (the owner's decision of 2026-10-24): one Clear history, which the advanced edition widens to the
            // completed messages History lists beside the recoveries.
            bool handled = false;
            ClearHistoryPressed(ref handled);
            if (handled) return;
            if (!ConfirmCarefully(S("confirm.clear", "Hide finished recoveries from the history? Nothing is deleted, and recoveries that may still change stay visible."),
                         S("action.clear_history", "Clear history"))) return;
            Send("clear-history", null);
        }

        // A statistics read for its own sake: the clock, a page switch, F5.
        private void LoadStatistics()
        {
            LoadStatistics(false);
        }

        // A read after the period changed. An answer already in flight is for the period
        // before it, so it is thrown away and a new read made.
        private void LoadStatistics(bool afterChange)
        {
            // One read at a time. Without this the clock queues another every five
            // seconds whether or not the last one has answered, and a bridge that is
            // slow - every call a fresh interpreter once the long-lived one is given up -
            // leaves a growing pile of them waiting on its lock.
            if (period == null) return;
            if (loadingStats)
            {
                if (afterChange) { statsAgain = true; statsToken++; }
                return;
            }
            loadingStats = true;
            statsAgain = false;
            var choice = period.SelectedItem as Choice;
            string argument = choice == null || choice.Value.Length == 0 ? "{}" : "{\"days\":" + choice.Value + "}";
            int mine = ++statsToken;
            // Not through CallAsync: reading numbers is not an action, and must not grey out
            // every button of the window each time the page refreshes.
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                Dictionary<string, object> reply;
                try { reply = bridge.Call("statistics", argument); }
                catch (Exception) { reply = null; }
                MethodInvoker apply = delegate
                {
                    loadingStats = false;
                    if (statsAgain)
                    {
                        statsAgain = false;
                        LoadStatistics(false);
                        return;
                    }
                    if (mine != statsToken) return;
                    // v0.6.23: written with the pages' layout held, and laid out once after (HoldPages).
                    List<Control> held = HoldPages();
                    try
                    {
                        if (Ok(reply)) ApplyStatistics(Map(reply, "result"));
                        else MarkStatisticsUnavailable();
                    }
                    finally
                    {
                        // The skeleton: the first numbers written, or the read's failure - the wait is over.
                        // And where writing them threw, too - the bars and their timer stop.
                        statsSkeleton.End();
                        LayOutHeld(held);
                    }
                };
                try { if (IsHandleCreated && !IsDisposed) BeginInvoke(apply); }
                catch (Exception) { loadingStats = false; statsAgain = false; }
            });
        }

        private void MarkStatisticsUnavailable()
        {
            // The same rule as the Overview: a number that could not be read is shown as
            // unknown, never as the answer to a different question - the period before
            // this one, or a week whose figures are no longer being read.
            if (chart == null) return;
            foreach (Label label in new[] { statsDetected, statsSent, statsRecovered, statsSuccess,
                                            statsWait, statsRecover, statsRetry, statsKinds })
                label.Text = "-";
            chart.Bars.Clear();
            chart.EmptyText = S("pending.unavailable", "This cannot be read right now");
            chart.Font = Font;
            chart.Height = chart.RowHeight() + Px(4);
            chart.Describe();
            chart.Invalidate();
        }

        private void ApplyStatistics(Dictionary<string, object> stats)
        {
            var outcomes = Map(stats, "outcomes");
            statsDetected.Text = ((int)Number(stats, "interruptions_detected")).ToString(CultureInfo.CurrentCulture);
            statsSent.Text = ((int)Number(stats, "continuations_submitted")).ToString(CultureInfo.CurrentCulture);
            statsRecovered.Text = ((int)Number(outcomes, "recovered")).ToString(CultureInfo.CurrentCulture);
            statsSuccess.Text = Rate(stats);
            object wait = Get(stats, "median_wait_seconds");
            object recover = Get(stats, "median_recovery_seconds");
            statsWait.Text = wait is double ? Duration((double)wait) : "-";
            statsRecover.Text = recover is double ? Duration((double)recover) : "-";
            statsRetry.Text = ((int)Number(stats, "retry_now_requests")).ToString(CultureInfo.CurrentCulture);
            var kinds = Map(stats, "by_category");
            var parts = new List<string>();
            if (kinds != null)
                foreach (var pair in kinds)
                    parts.Add(S("field.recover_" + pair.Key, pair.Key) + " " +
                              Whole(pair.Value).ToString(CultureInfo.CurrentCulture));
            // One kind per line: a wrapped list breaks Korean inside a word.
            statsKinds.Text = parts.Count == 0 ? "-" : string.Join(Environment.NewLine, parts.ToArray());
            // Each outcome's part in the success rate, as the store's one rule gives it: the bar's colour.
            var groups = new Dictionary<string, string>();
            var said = Map(stats, "outcome_groups");
            if (said != null)
                foreach (var pair in said) groups[pair.Key] = pair.Value as string;
            chart.Bars.Clear();
            if (outcomes != null)
                foreach (var pair in outcomes)
                {
                    int count = Whole(pair.Value);
                    string group;
                    groups.TryGetValue(pair.Key, out group);
                    if (count > 0) chart.Bars.Add(new OutcomeChart.Bar(S("code." + pair.Key, pair.Key), count, group));
                }
            // Most common first, and as tall as its bars rather than a fixed box.
            chart.Bars.Sort(delegate(OutcomeChart.Bar a, OutcomeChart.Bar b)
            {
                int order = b.Value.CompareTo(a.Value);
                return order != 0 ? order : string.CompareOrdinal(a.Key, b.Key);
            });
            chart.EmptyText = S("stats.none", "Nothing yet");
            chart.Font = Font;
            chart.Height = Math.Max(1, chart.Bars.Count) * chart.RowHeight() + Px(4);
            chart.Changed();
            chart.Describe();
            chart.Invalidate();
        }

        private void ShowTimeline(ListView list)
        {
            var row = Selected(list);
            if (row == null || IsDemo(row)) return;
            CallAsync("timeline", IdArgument(row), delegate(Dictionary<string, object> reply)
            {
                if (!Ok(reply)) { Report(reply); return; }
                OpenTimeline(row, Items(Map(reply, "result"), "events"), Items(Map(reply, "result"), "receipts"));
            });
        }

        private void OpenTimeline(Dictionary<string, object> row, List<object> events, List<object> receipts)
        {
            using (Form dialog = BuildTimeline(row, events, receipts)) dialog.ShowDialog(this);
        }

        /// The Timeline dialog for `row`'s `events`, and after them what delivery showed of each continuation
        /// (v0.6.11, `receipts`), built and not shown - OpenTimeline shows it, LayoutAudit measures it.
        private Form BuildTimeline(Dictionary<string, object> row, List<object> events, List<object> receipts)
        {
            {
                var dialog = new SoftDialog();
                dialog.Text = S("timeline.title", "Timeline") + " - " + Conversation(row);
                dialog.Font = Font;
                dialog.BackColor = Canvas;
                dialog.ForeColor = Ink;
                // In the window's theme, title bar and all.
                Soft.DialogBar(dialog);
                dialog.StartPosition = FormStartPosition.CenterParent;
                dialog.ClientSize = new Size(Px(640), Px(420));
                dialog.MinimizeBox = false;
                dialog.ShowInTaskbar = false;
                var view = List(S("timeline.title", "Timeline"),
                                Col(S("timeline.col_time", "Time"), 140),
                                Col(S("timeline.col_event", "Event"), 250),
                                Col(S("timeline.col_detail", "Detail"), 220));
                // v0.6.20: in the font it is drawn in from the start. Its cells are measured below (MeasureCells) before it
                // is on the dialog, and until then a list has Windows' default font - Gulim on a Korean Windows, at
                // whatever size Windows made it when the session began - so the columns shared the dialog's width by
                // widths no cell is drawn at, and differently from one machine to the next.
                view.Font = Font;
                // v0.6.20 (the final's live acceptance, A10): every line at its time - what delivery showed of a continuation
                // among the events around it, as the dialog reads, oldest first. They were listed after every event, so a
                // turn seen starting at 10:07 stood under the 10:14 and 10:15 events.
                var lines = new List<ListViewItem>();
                var times = new List<double>();
                if (events != null)
                {
                    foreach (object entry in events)
                    {
                        var item = entry as Dictionary<string, object>;
                        if (item == null) continue;
                        string code = Str(item, "code") ?? "other";
                        var line = new ListViewItem(Mirror.Embed(When(Number(item, "at"))));
                        line.SubItems.Add(S("event." + code, code));
                        // The state it moved to, in the words the lists use. The engine's reason
                        // codes are not shown: they are a closed vocabulary for logs and tools,
                        // and a translated label for each would say no more than the state does.
                        string to = Str(item, "to_code");
                        line.SubItems.Add(to == null ? "" : S("code." + to, to.Replace('_', ' ')));
                        lines.Add(line);
                        times.Add(Number(item, "at"));
                    }
                }
                if (receipts != null)
                {
                    foreach (object entry in receipts)
                    {
                        var receipt = entry as Dictionary<string, object>;
                        string kind = Str(receipt, "kind");
                        if (kind != "seen" && kind != "uncertain" && kind != "queued") continue;
                        var line = new ListViewItem(Mirror.Embed(When(Number(receipt, "at"))));
                        line.SubItems.Add(S("receipt." + kind, kind));
                        line.SubItems.Add("");
                        lines.Add(line);
                        times.Add(Number(receipt, "at"));
                    }
                }
                foreach (int index in InTimeOrder(times)) view.Items.Add(lines[index]);
                // Each column's widest cell, so the columns share the dialog's width by what they hold (FitColumns).
                MeasureCells(view);
                // On History's card, on the soft scroll bar, as the lists in the window are (DialogListCard).
                dialog.Controls.Add(DialogListCard(view));
                // v0.6.24-beta.2: nothing to answer, so no Close of its own (the owner, 2026-11-16) - the title row's X
                // closes it, and Escape does whatever has the focus, the list included, which is where the focus is when
                // the dialog opens.
                dialog.KeyPreview = true;
                dialog.KeyDown += delegate(object sender, KeyEventArgs e)
                {
                    if (e.KeyCode == Keys.Escape) { e.Handled = true; dialog.Close(); }
                };
                timelineList = view;
                return dialog;
            }
        }

        /// The order the Timeline lists its lines in (v0.6.20): by `times`, oldest first, lines of one time in the order they
        /// came - the events, oldest first as the journal gives them, then what delivery showed. A line with no time (0)
        /// stays after the line before it.
        internal static List<int> InTimeOrder(List<double> times)
        {
            var order = new List<int>();
            var keys = new List<double>();
            double last = 0;
            for (int i = 0; i < times.Count; i++)
            {
                double at = times[i] > 0 ? times[i] : last;
                last = at;
                // After every line at its time or before it: a stable order, without System.Linq (not referenced).
                int place = keys.Count;
                while (place > 0 && keys[place - 1] > at) place--;
                keys.Insert(place, at);
                order.Insert(place, i);
            }
            return order;
        }

        // The last Timeline dialog's list, for LayoutAudit.
        private ListView timelineList;
    }
}
