"""A probe's window on a monitor, for the paints Windows gives only there, and never to be seen: the C# it is done with.

A window off every monitor is given no paint, so some probes stand theirs on one, cloaked (DWMWA_CLOAK). A window has one
cloak, though, and the product's own window takes it off once it has painted (WindowCorner.Painted): a probe that cloaked it
before it was shown moved a window onto the desk that was not cloaked any more. So `CloakedMonitor.Enter` is called once the
window has been shown and has painted: it cloaks every window of the process - its corner's companion is a window of its
own - reads the cloaks back (DWMWA_CLOAKED), and moves only if every one is on. From then until `Leave`, a thread looks
every few milliseconds; a window of the process that stands on a monitor without its cloak is put far off at once, and is
named in the answer. A test asserts that answer with `problem`.
"""
from __future__ import annotations

SOURCE = r"""
namespace AntigravityAutoResume
{
    internal static class CloakedMonitor
    {
        private delegate bool Each(System.IntPtr window, System.IntPtr given);
        [System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
        private struct Box { public int Left, Top, Right, Bottom; }
        [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool EnumWindows(Each each, System.IntPtr given);
        [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(System.IntPtr window, out uint process);
        [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool IsWindowVisible(System.IntPtr window);
        [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool GetWindowRect(System.IntPtr window, out Box box);
        [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern System.IntPtr MonitorFromRect(ref Box box, int otherwise);
        [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern bool SetWindowPos(System.IntPtr window, System.IntPtr after, int x, int y, int cx, int cy, int flags);
        [System.Runtime.InteropServices.DllImport("dwmapi.dll")] private static extern int DwmSetWindowAttribute(System.IntPtr window, int attribute, ref int value, int size);
        [System.Runtime.InteropServices.DllImport("dwmapi.dll")] private static extern int DwmGetWindowAttribute(System.IntPtr window, int attribute, out int value, int size);

        private const int Away = -30000, Still = 0x0001 | 0x0004 | 0x0010;       // NOSIZE NOZORDER NOACTIVATE
        private static readonly System.Collections.Generic.List<object> seen = new System.Collections.Generic.List<object>();
        private static System.Threading.Thread watch;
        private static volatile bool watching;

        private static bool Cloaked(System.IntPtr window)
        {
            int value;
            return DwmGetWindowAttribute(window, 14, out value, 4) == 0 && value != 0;      // DWMWA_CLOAKED
        }

        private static System.Collections.Generic.List<System.IntPtr> Mine()
        {
            var found = new System.Collections.Generic.List<System.IntPtr>();
            uint here = (uint)System.Diagnostics.Process.GetCurrentProcess().Id;
            EnumWindows(delegate(System.IntPtr window, System.IntPtr given)
            {
                uint process;
                GetWindowThreadProcessId(window, out process);
                if (process == here) found.Add(window);
                return true;
            }, System.IntPtr.Zero);
            return found;
        }

        // A window of this process that a person could see: shown, with room, on a monitor, and not cloaked. Put far off.
        private static void Look()
        {
            foreach (System.IntPtr window in Mine())
            {
                Box box;
                if (!IsWindowVisible(window) || !GetWindowRect(window, out box) || box.Right <= box.Left || box.Bottom <= box.Top) continue;
                if (MonitorFromRect(ref box, 0) == System.IntPtr.Zero || Cloaked(window)) continue;
                SetWindowPos(window, System.IntPtr.Zero, Away, Away, 0, 0, Still | 0x4000);       // ASYNCWINDOWPOS
                lock (seen) seen.Add(box.Left + "," + box.Top + " " + (box.Right - box.Left) + "x" + (box.Bottom - box.Top));
            }
        }

        private static bool CloakAll()
        {
            foreach (System.IntPtr window in Mine())
            {
                int on = 1;
                DwmSetWindowAttribute(window, 13, ref on, 4);                                // DWMWA_CLOAK
                if (IsWindowVisible(window) && !Cloaked(window)) return false;
            }
            return true;
        }

        /// `form`, shown and painted already, stood on the primary monitor cloaked. False, and left where it was, if any
        /// window of the process could not be cloaked.
        internal static bool Enter(System.Windows.Forms.Form form)
        {
            for (int i = 0; i < 20; i++) { System.Windows.Forms.Application.DoEvents(); System.Threading.Thread.Sleep(10); }
            if (!CloakAll() || !Cloaked(form.Handle)) return false;
            watching = true;
            watch = new System.Threading.Thread(delegate()
            {
                while (watching) { Look(); System.Threading.Thread.Sleep(2); }
            });
            watch.IsBackground = true;
            watch.Start();
            System.Drawing.Point at = System.Windows.Forms.Screen.PrimaryScreen.WorkingArea.Location;
            SetWindowPos(form.Handle, System.IntPtr.Zero, at.X, at.Y, 0, 0, Still);
            if (Cloaked(form.Handle)) return true;
            SetWindowPos(form.Handle, System.IntPtr.Zero, Away, Away, 0, 0, Still);
            lock (seen) seen.Add("the window itself, after its move");
            return false;
        }

        /// Off the monitor again, and every window that was seen on it without its cloak.
        internal static System.Collections.Generic.List<object> Leave(System.Windows.Forms.Form form)
        {
            if (!form.IsDisposed && form.IsHandleCreated) SetWindowPos(form.Handle, System.IntPtr.Zero, Away, Away, 0, 0, Still);
            watching = false;
            if (watch != null) watch.Join(2000);
            lock (seen) return new System.Collections.Generic.List<object>(seen);
        }
    }
}
"""


def problem(answer: dict) -> str | None:
    """What was wrong with a probe's stay on the monitor, from its `cloaked` (Enter) and `uncloaked_on_monitor` (Leave)."""
    if answer.get("uncloaked_on_monitor"):
        return "a probe's window stood on a monitor without its cloak: %s" % answer["uncloaked_on_monitor"]
    if "uncloaked_on_monitor" not in answer:
        return "the probe did not say whether its windows stayed cloaked"
    return None if answer.get("cloaked") else "the probe's window could not be cloaked, so it was not moved onto a monitor"
