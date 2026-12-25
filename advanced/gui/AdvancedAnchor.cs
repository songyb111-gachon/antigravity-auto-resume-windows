// ADVANCED-EDITION-CODE: in the advanced edition's window, never the standard one's.
//
// Codex Auto Resume - Start the 5-hour window early on the Advanced features page (v0.6.20, window_anchor).
//
// Its card says the reset its last start fixed - "Next reset fixed at 12:20." - under where it stands, while it stands
// on and that reset is still ahead (the status's advanced.window_anchor, engine/anchor.view). Its choices are the
// page's own controls: each time of day a drop-down of Off and every half hour, with Custom... opening the Settings
// page's clock dialog for any minute (a time is held as its minute of the day plus two, Off as 1), and Start right after
// a reset a switch, as every on-or-off choice of the window is; and while it is on with neither a time nor that switch, its card
// says it starts nothing (v0.6.20-beta.4). The request itself is the watcher's: nothing here
// starts it.
//
// C# 5 (the in-box compiler), as the rest of the window.

using System;
using System.Collections.Generic;
using System.Globalization;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        private const string AnchorId = "window_anchor";
        // How far a time of day is shifted to be held as a whole number from 1 (1 itself is off; engine/anchor.py).
        private const int AnchorShift = 2;

        // The last status's window_anchor times (advanced.window_anchor), or null while it is off.
        private Dictionary<string, object> anchorShown;

        // That the watcher running now started without crash restart's supervisor (advanced.crash_restart, v0.6.23).
        private const string CrashId = "crash_restart";
        private Dictionary<string, object> crashShown;

        /// From each snapshot: the reset window_anchor's last start fixed, as the status carries it, or none.
        private void AnchorApplied(Dictionary<string, object> reply)
        {
            anchorShown = Map(Map(Map(reply, "status"), "advanced"), AnchorId);
            crashShown = Map(Map(Map(reply, "status"), "advanced"), CrashId);
        }

        /// What the card shows of it, for ShowAdvancedDetail's "built again only when it changed".
        private string AnchorShownText(Dictionary<string, object> item)
        {
            if (Str(item, "id") == CrashId) return Get(crashShown, "unsupervised") as string ?? "";
            return Str(item, "id") == AnchorId ? (AnchorText() ?? "") + "\n" + (AnchorRetryText() ?? "") : "";
        }

        /// "Next reset fixed at HH:MM." while a fixed reset is ahead, or null.
        private string AnchorText()
        {
            object fixedAt = Get(anchorShown, "fixed_at");
            if (!(fixedAt is double) || (double)fixedAt <= Now()) return null;
            return Word("page.anchor.fixed", "Next reset fixed at {time}.", "time", ClockTime((double)fixedAt));
        }

        /// An occasion a passing failure holds open (v0.6.23): "trying again until HH:MM" while it lasts; or, once the last
        /// one ended with nothing started, that it stopped and when it starts again; or null.
        private string AnchorRetryText()
        {
            object until = Get(anchorShown, "retry_until");
            if (until is double && (double)until > Now())
                return Word("page.anchor.retrying", "It could not start the window just now, and tries again every 5 minutes until {time}.",
                            "time", ClockTime((double)until));
            if (!(Get(anchorShown, "stopped_at") is double)) return null;
            return Word("page.anchor.stopped",
                        "It stopped trying with nothing started. It starts again the next time the 5-hour window runs, or at a time you picked.");
        }

        /// Its lines on the head card, under where it stands: only for window_anchor. The reset its last start fixed, in the
        /// ink, while one is ahead; and, in the accent as every line that asks something of the person is, that it starts
        /// nothing while it is on with no time picked and Start right after a reset off (AnchorNeedsOccasion).
        private void BuildAnchorLine(Dictionary<string, object> item, TableLayoutPanel head)
        {
            if (Str(item, "id") == CrashId && Get(crashShown, "unsupervised") is string)
            {
                Label unsupervised = HelpText(Word("page.crash.unsupervised",
                    "This watcher started without crash restart, because whether that feature is on could not be read at that moment. It applies again from the watcher's next start."));
                unsupervised.ForeColor = Accent;
                unsupervised.Margin = Pad(0, Brand.SpaceS, 0, 0);
                head.Controls.Add(unsupervised);
            }
            if (Str(item, "id") != AnchorId) return;
            string text = AnchorText();
            if (text != null)
            {
                Label line = HelpText(text);
                line.ForeColor = Ink;
                line.Margin = Pad(0, Brand.SpaceS, 0, 0);
                head.Controls.Add(line);
            }
            string retry = AnchorRetryText();
            if (retry != null)
            {
                Label said = HelpText(retry);
                said.ForeColor = Ink;
                said.Margin = Pad(0, Brand.SpaceS, 0, 0);
                head.Controls.Add(said);
            }
            if (!AnchorNeedsOccasion(item)) return;
            Label needs = HelpText(Word("page.anchor.needs_occasion",
                "It starts nothing until you pick a start time or turn on Start right after a reset."));
            needs.ForeColor = Accent;
            needs.Margin = Pad(0, Brand.SpaceS, 0, 0);
            head.Controls.Add(needs);
        }

        /// Whether it is on with no occasion to start a window at: none of its three times of day picked and Start right
        /// after a reset off, as the options the list carries say. A choice the list does not carry is not guessed at.
        private static bool AnchorNeedsOccasion(Dictionary<string, object> item)
        {
            if (Str(item, "id") != AnchorId || Str(item, "state") != StateArmed) return false;
            List<object> options = Items(item, "options");
            if (options == null) return false;
            int times = 0, afterReset = 0;
            foreach (object entry in options)
            {
                var option = entry as Dictionary<string, object>;
                string key = Str(option, "key");
                if (key == null) continue;
                if (IsAnchorTime(key))
                {
                    times++;
                    if (Whole(Get(option, "value")) >= AnchorShift) return false;
                }
                else if (key == "anchor_after_reset")
                {
                    afterReset++;
                    if (AnchorAfterResetOn(option)) return false;
                }
            }
            return times > 0 && afterReset > 0;
        }

        /// Whether Start right after a reset is on in the list's choice: it is, unless a person turned it off - a choice
        /// that carries no value reads as on, the default (registry.py), as the watcher reads it.
        private static bool AnchorAfterResetOn(Dictionary<string, object> option)
        {
            object value = Get(option, "value");
            return value == null || Whole(value) == SwitchOn;
        }

        /// Whether a choice is one of its times of day.
        private static bool IsAnchorTime(string key)
        {
            return key != null && key.StartsWith("anchor_at_", StringComparison.Ordinal);
        }

        /// A time choice's value as the drop-down says it: Off, or HH:MM.
        private string AnchorTimeText(int value)
        {
            if (value < AnchorShift || value > 1439 + AnchorShift) return Word("page.option.off", "Off");
            int minute = value - AnchorShift;
            return (minute / 60).ToString("00", CultureInfo.InvariantCulture) + ":" +
                   (minute % 60).ToString("00", CultureInfo.InvariantCulture);
        }

        /// A held value as the clock dialog starts from ("HH:MM"), or null for Off.
        private static string AnchorClock(string held)
        {
            int value;
            if (held == null || !int.TryParse(held, NumberStyles.None, CultureInfo.InvariantCulture, out value) ||
                value < AnchorShift || value > 1439 + AnchorShift) return null;
            int minute = value - AnchorShift;
            return (minute / 60).ToString("00", CultureInfo.InvariantCulture) + ":" +
                   (minute % 60).ToString("00", CultureInfo.InvariantCulture);
        }

        /// What the clock dialog answered ("HH:MM") as the value a time choice holds, or null for one that is no time.
        private static string AnchorValue(string typed)
        {
            string[] parts = (typed ?? "").Split(':');
            int hour, minute;
            if (parts.Length != 2 || !int.TryParse(parts[0], NumberStyles.None, CultureInfo.InvariantCulture, out hour) ||
                !int.TryParse(parts[1], NumberStyles.None, CultureInfo.InvariantCulture, out minute) ||
                hour > 23 || minute > 59) return null;
            return (hour * 60 + minute + AnchorShift).ToString(CultureInfo.InvariantCulture);
        }
    }
}
