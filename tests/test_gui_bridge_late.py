"""The Dashboard keeps a late helper, never repeats an action, and lets go of closed windows.

* PersistentBridge keeps a helper that is alive and only late, replaces one that ended, answered nonsense or stayed
  silent for five minutes (counting bounded awake slices so PC sleep never counts as silence), logs each replacement
  and late answer to errors.log without arguments or paths, and reads answers on the helper's own thread.
* An action is never repeated on the one-shot bridge when the helper may have carried it out; reads may fall back.
* Disposing a Logs dialog removes its list from the Dashboard's width tables and clears logsList/logsQuery; disposing
  the Dashboard unsubscribes all Application.Idle handlers and its message filter.

Every compiled probe here is windowless: no window is shown, nothing of an installation is read, and no real tool starts.
"""
from __future__ import annotations

import ast
import ctypes
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import unittest

import guiscan

ROOT = Path(__file__).resolve().parents[1]
CSC = Path(os.environ["WINDIR"]) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)

FAKE = r"""
using System;
using System.IO;
using System.Text.RegularExpressions;
using System.Threading;
static class Fake
{
    static void Say(string text)
    {
        string log = Environment.GetEnvironmentVariable("CAR_FAKE_LOG");
        for (int i = 0; i < 100; i++)
        {
            try { File.AppendAllText(log, text + "\n"); return; }
            catch (IOException) { Thread.Sleep(10); }
        }
    }
    static int Main(string[] args)
    {
        int options = 0;
        while (options + 1 < args.Length && args[options] == "-X") options += 2;
        if (options > 0)
        {
            var rest = new string[args.Length - options];
            Array.Copy(args, options, rest, 0, rest.Length);
            args = rest;
        }
        if (Array.IndexOf(args, "serve") < 0)
        {
            string cmd = args.Length > 3 ? args[3] : "";
            Say("once " + cmd);
            if (Array.IndexOf(args, "-") >= 0) Console.In.ReadToEnd();
            Console.Out.Write("{\"ok\":true,\"by\":\"once\"}");
            return 0;
        }
        Say("start");
        string line;
        int count = 0;
        while ((line = Console.In.ReadLine()) != null)
        {
            int id = int.Parse(Regex.Match(line, "\"id\":(\\d+)").Groups[1].Value);
            string name = Regex.Match(line, "\"command\":\"([a-z-]+)\"").Groups[1].Value;
            string mark = Regex.Match(line, "\"mark\":\"([a-z]*)\"").Groups[1].Value;
            Match ms = Regex.Match(line, "\"ms\":(\\d+)");
            Say("serve " + name);
            count++;
            if (ms.Success) Thread.Sleep(int.Parse(ms.Groups[1].Value));
            if (count == 1 && line.Contains("\"slow first\"")) Thread.Sleep(3500);
            if (line.Contains("\"die\"")) return 0;
            if (line.Contains("\"garbage\"")) { Console.Out.Write("nothing anyone can read\n"); Console.Out.Flush(); continue; }
            if (line.Contains("\"wrong\"")) id += 40;
            Console.Out.Write("{\"id\":" + id + ",\"reply\":{\"ok\":true,\"by\":\"serve\",\"said\":\"" + name +
                              "\",\"mark\":\"" + mark + "\",\"count\":" + count + "}}\n");
            Console.Out.Flush();
        }
        return 0;
    }
}
"""

PROBE = r"""
using System;
using System.Collections;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Reflection;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal static class BridgeLateProbe
    {
        private static string home, log;
        private static PersistentBridge bridge;
        private static readonly StringBuilder lines = new StringBuilder();

        private static void Limits(int reply, int late, int silent)
        {
            PersistentBridge.ReplyMilliseconds = reply;
            PersistentBridge.LateMilliseconds = late;
            PersistentBridge.SilentMilliseconds = silent;
        }

        private static void Scene(string name)
        {
            lines.Append("== ").Append(name).Append('\n');
            log = Path.Combine(home, name + ".log");
            Environment.SetEnvironmentVariable("CAR_FAKE_LOG", log);
            string errors = Path.Combine(home, "logs", "errors.log");
            if (File.Exists(errors)) File.Delete(errors);
            Limits(30000, 60000, 300000);
            bridge = new PersistentBridge(home, new Bridge(home));
            UiFaults.Follow(home, bridge);
        }

        private static string Answer(string command, string argument, bool advanced = false, bool action = false)
        {
            try
            {
                Dictionary<string, object> reply = advanced
                    ? bridge.CallAdvanced(command, argument, action)
                    : bridge.Call(command, argument);
                object by, name, mark, count, code;
                reply.TryGetValue("by", out by);
                reply.TryGetValue("said", out name);
                reply.TryGetValue("mark", out mark);
                reply.TryGetValue("count", out count);
                reply.TryGetValue("error_code", out code);
                return by + "|" + name + "|" + mark + "|" +
                       (count == null ? "" : ((double)count).ToString("0", CultureInfo.InvariantCulture)) + "|" + code;
            }
            catch (Exception error)
            {
                // What the window makes of it (Report says the sentence of the code).
                var told = (Dictionary<string, object>)typeof(SettingsForm).GetMethod(
                    "Failure", BindingFlags.Static | BindingFlags.NonPublic).Invoke(null, new object[] { error });
                object code;
                told.TryGetValue("error_code", out code);
                return error.GetType().Name + (code == null ? "" : ":" + code);
            }
        }

        private static void Ask(string command, string argument, bool advanced = false, bool action = false)
        {
            lines.Append("answer ").Append(Answer(command, argument, advanced, action)).Append('\n');
        }

        private static bool Replaced()
        {
            string errors = Path.Combine(home, "logs", "errors.log");
            return File.Exists(errors) && File.ReadAllText(errors).Contains(" was replaced: ");
        }

        private static void Until(string entry)
        {
            var clock = Stopwatch.StartNew();
            while (clock.ElapsedMilliseconds < 20000)
            {
                try { if (File.Exists(log) && Array.IndexOf(File.ReadAllLines(log), entry) >= 0) return; }
                catch (IOException) { }
                Thread.Sleep(5);
            }
            throw new TimeoutException(entry);
        }

        private static void Done()
        {
            bridge.Stop();
            Thread.Sleep(100);
            foreach (string line in File.Exists(log) ? File.ReadAllLines(log) : new string[0])
                lines.Append("log ").Append(line).Append('\n');
            string errors = Path.Combine(home, "logs", "errors.log");
            foreach (string line in File.Exists(errors) ? File.ReadAllLines(errors) : new string[0])
                if (line.Contains("the helper (bridge serve)"))
                    lines.Append("record ").Append(line).Append('\n');
        }

        private static int Held()
        {
            const BindingFlags any = BindingFlags.Static | BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;
            Type contexts = typeof(Application).GetNestedType("ThreadContext", BindingFlags.NonPublic);
            object context = contexts.GetMethod("FromCurrent", any).Invoke(null, null);
            var idle = (Delegate)contexts.GetField("idleHandler", any).GetValue(context);
            var filters = (ArrayList)contexts.GetField("messageFilters", any).GetValue(context);
            return (idle == null ? 0 : idle.GetInvocationList().Length) + (filters == null ? 0 : filters.Count);
        }

        private static void Ownership()
        {
            const BindingFlags any = BindingFlags.Static | BindingFlags.Instance | BindingFlags.NonPublic | BindingFlags.Public;
            Type formType = typeof(SettingsForm);
            ConstructorInfo ctor = formType.GetConstructor(any, null,
                new[] { typeof(PersistentBridge), typeof(Dictionary<string, object>), typeof(Font) }, null);
            var catalog = new Dictionary<string, object>();
            catalog["language"] = "en";
            catalog["strings"] = new Dictionary<string, object>();

            // 1. Logs dialog disposal removes its ListView from width tables and clears logsList/logsQuery (windowless).
            lines.Append("== logs-dispose\n");
            var pb = new PersistentBridge(home, new Bridge(home));
            try
            {
                using (var form = (Form)ctor.Invoke(new object[] { pb, catalog, SystemFonts.MessageBoxFont }))
                {
                    var cw = (ICollection)formType.GetField("columnWeights", any).GetValue(form);
                    var wc = (ICollection)formType.GetField("wholeColumns", any).GetValue(form);
                    var cell = (ICollection)formType.GetField("cellWidths", any).GetValue(form);
                    int cw0 = cw.Count, wc0 = wc.Count, cell0 = cell.Count;
                    var dialog = (Form)formType.GetMethod("BuildLogs", any).Invoke(form, null);
                    object view = formType.GetField("logsList", any).GetValue(form);
                    formType.GetMethod("MeasureCells", any).Invoke(form, new[] { view });
                    lines.Append("during ")
                         .Append(cw.Count - cw0).Append('|')
                         .Append(wc.Count - wc0).Append('|')
                         .Append(cell.Count - cell0).Append('|')
                         .Append(formType.GetField("logsList", any).GetValue(form) != null).Append('|')
                         .Append(formType.GetField("logsQuery", any).GetValue(form) != null).Append('\n');
                    dialog.Dispose();
                    lines.Append("after ")
                         .Append(cw.Count - cw0).Append('|')
                         .Append(wc.Count - wc0).Append('|')
                         .Append(cell.Count - cell0).Append('|')
                         .Append(formType.GetField("logsList", any).GetValue(form) != null).Append('|')
                         .Append(formType.GetField("logsQuery", any).GetValue(form) != null).Append('\n');
                }
            }
            finally { pb.Stop(); }

            // 2. Dashboard disposal unsubscribes all idle handlers and message filters (windowless).
            lines.Append("== dashboard-dispose\n");
            var pb2 = new PersistentBridge(home, new Bridge(home));
            try
            {
                int before = Held();
                var form = (Form)ctor.Invoke(new object[] { pb2, catalog, SystemFonts.MessageBoxFont });
                formType.GetField("shown", any).SetValue(form, true);
                formType.GetField("auditing", any).SetValue(form, false);
                formType.GetField("pendingSchema", any).SetValue(form, new List<object>());
                formType.GetMethod("PreparePagesLater", any).Invoke(form, null);
                formType.GetMethod("BuildEditorsLater", any).Invoke(form, null);
                EventHandler urgent = delegate { };
                formType.GetField("urgentIdle", any).SetValue(form, urgent);
                Application.Idle += urgent;
                EventHandler screen = delegate { };
                formType.GetField("screenBuildIdle", any).SetValue(form, screen);
                Application.Idle += screen;
                int during = Held();
                form.Dispose();
                int left = Held();
                lines.Append("held ").Append(before).Append('|').Append(during).Append('|').Append(left).Append('\n');
            }
            finally { pb2.Stop(); }
        }

        [STAThread]
        private static int Main(string[] args)
        {
            if (args.Length != 2) return 64;
            home = args[1];
            if (args[0] == "ownership")
            {
                Ownership();
                Console.Out.Write(lines.ToString());
                return 0;
            }
            if (args[0] == "asleep")
            {
                Scene("asleep");
                Limits(2500, 15000, 3000);
                Ask("dashboard", "{\"ms\":5500,\"mark\":\"a\"}");
                Done();
                Console.Out.Write(lines.ToString());
                return 0;
            }
            if (args[0] != "late") return 64;

            Scene("kept");
            Limits(200, 15000, 300000);
            Ask("status", "{\"ms\":1000,\"mark\":\"a\"}");
            Ask("status", "{\"mark\":\"b\"}");
            Done();

            Scene("dead");
            Ask("status", "{\"die\":1}");
            Ask("status", "{\"mark\":\"b\"}");
            Done();

            Scene("action-lost");
            Ask("cancel-all", "{\"die\":1}");
            Ask("status", "{\"mark\":\"b\"}");
            Done();

            Scene("defaults-lost");
            Ask("defaults", "{\"die\":1}");
            Ask("status", "{\"mark\":\"b\"}");
            Done();

            Scene("unreadable");
            Ask("status", "{\"garbage\":1}");
            Ask("status", "{\"wrong\":1}");
            Ask("status", "{\"mark\":\"b\"}");
            Done();

            Scene("other-question");
            Limits(100, 100, 300000);
            Ask("status", "{\"ms\":1200,\"mark\":\"a\"}");
            PersistentBridge.LateMilliseconds = 20000;
            Ask("history", "{\"mark\":\"h\"}");
            PersistentBridge.LateMilliseconds = 100;
            Ask("status", "{\"ms\":1200,\"mark\":\"a\"}");
            PersistentBridge.LateMilliseconds = 20000;
            Ask("status", "{\"mark\":\"c\"}");
            Done();

            Scene("after-an-action");
            Limits(100, 100, 300000);
            Ask("status", "{\"slow first\":1,\"mark\":\"a\"}");
            Ask("cancel-all", "{}");
            PersistentBridge.LateMilliseconds = 60000;
            Ask("status", "{\"slow first\":1,\"mark\":\"a\"}");
            Done();

            Scene("action-late");
            Limits(100, 100, 300000);
            Ask("rescan", "{\"ms\":1200}");
            PersistentBridge.LateMilliseconds = 20000;
            Ask("status", "{\"mark\":\"b\"}");
            Done();

            Scene("silent");
            Limits(100, 100, 2000);
            for (int i = 0; i < 100 && !Replaced(); i++) Answer("dashboard", "{\"ms\":60000}");
            Limits(100, 60000, 300000);
            Ask("dashboard", "{\"mark\":\"b\"}");
            Done();

            Scene("advanced");
            Limits(100, 100, 300000);
            Ask("advanced-list", "{\"ms\":1200}", true, false);
            Ask("advanced-keep-on", "{}", true, true);
            PersistentBridge.LateMilliseconds = 20000;
            Ask("advanced-list", "{\"ms\":1200}", true, false);
            Done();

            Scene("closing");
            var waited = new string[1];
            var beside = new Thread(delegate() { waited[0] = Answer("dashboard", "{\"ms\":60000}"); });
            beside.Start();
            Until("serve dashboard");
            Done();
            beside.Join(5000);
            lines.Append("answer ").Append(waited[0]).Append('\n');

            Console.Out.Write(lines.ToString());
            return 0;
        }
    }
}
"""


def parse_scenes(text: str) -> dict:
    found, now = {}, None
    for line in text.splitlines():
        if line.startswith("== "):
            now = found[line[3:]] = {"answer": [], "log": [], "record": [], "during": [], "after": [], "held": []}
        elif now is not None:
            kind, _, rest = line.partition(" ")
            now.setdefault(kind, []).append(rest)
    return found


@unittest.skipUnless(CSC.is_file(), "the Dashboard uses the in-box compiler")
class BridgeLateTests(unittest.TestCase):
    READS = {
        "status", "settings", "describe", "pending", "pending-all", "strings", "history", "dashboard",
        "plugin-copy", "state-access", "power-action", "detection-check", "host-app", "own-report",
        "timeline", "statistics", "preview-continuation", "compatibility", "logs", "check-setting",
    }
    # Never on the helper's pipe (tests/test_gui_compat.py), so in neither list.
    ONE_SHOT = {"compat-refresh"}

    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory(prefix="aar-late-")
        cls.addClassCleanup(cls.folder.cleanup)
        cls.work = Path(cls.folder.name)
        cls.home = cls.work / "home"
        (cls.home / "runtime").mkdir(parents=True)
        (cls.home / "app" / "src").mkdir(parents=True)
        (cls.home / "logs").mkdir()
        fake = cls.work / "fake.cs"
        fake.write_text(FAKE, encoding="utf-8")
        for name in ("python.exe", "pythonw.exe"):
            cls.compile(["/out:" + str(cls.home / "runtime" / name), str(fake)])
        probe = cls.work / "probe.cs"
        probe.write_text(PROBE, encoding="utf-8")
        cls.exe = cls.work / "probe.exe"
        cls.compile(["/out:" + str(cls.exe), "/main:AntigravityAutoResume.BridgeLateProbe",
                     "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                     *map(str, guiscan.sources()), str(probe)])
        cls.scenes = parse_scenes(cls.run_probe("late"))
        cls.ownership = parse_scenes(cls.run_probe("ownership"))

    @staticmethod
    def compile(args):
        result = subprocess.run([str(CSC), "/nologo", "/target:exe", "/platform:x64", *args],
                                capture_output=True, timeout=300, creationflags=NO_WINDOW)
        if result.returncode:
            raise AssertionError(result.stdout.decode("utf-8", "replace") + result.stderr.decode("utf-8", "replace"))

    @classmethod
    def run_probe(cls, mode: str) -> str:
        result = subprocess.run([str(cls.exe), mode, str(cls.home)], capture_output=True,
                                encoding="utf-8", errors="replace", timeout=180, creationflags=NO_WINDOW)
        if result.returncode:
            raise AssertionError(result.stdout + result.stderr)
        return result.stdout

    def records(self, name: str) -> list[str]:
        found = []
        for line in self.scenes[name]["record"]:
            match = re.search(r"the helper \(bridge serve\) (.+)", line)
            self.assertIsNotNone(match, line)
            found.append(re.sub(r"\d+\.\d+ s", "S s", match.group(1)))
        return found

    def test_late_answer_keeps_the_helper(self):
        self.assertEqual(self.scenes["kept"]["answer"], ["serve|status|a|1|", "serve|status|b|2|"])
        self.assertEqual(self.scenes["kept"]["log"], ["start", "serve status", "serve status"])
        self.assertEqual(self.records("kept"), ["answered late and was kept (status, S s)"])

    def test_dead_helper_is_replaced_and_read_falls_back(self):
        self.assertEqual(self.scenes["dead"]["answer"], ["once||||", "serve|status|b|1|"])
        self.assertEqual(self.scenes["dead"]["log"], ["start", "serve status", "once status", "start", "serve status"])
        self.assertEqual(self.records("dead"), ["was replaced: closed (status, S s)"])

    def test_lost_action_is_not_repeated(self):
        for scene, cmd in (("action-lost", "cancel-all"), ("defaults-lost", "defaults")):
            with self.subTest(scene):
                self.assertEqual(self.scenes[scene]["answer"], ["NoAnswer:no_answer", "serve|status|b|1|"])
                self.assertEqual(self.scenes[scene]["log"], ["start", "serve " + cmd, "start", "serve status"])
                self.assertEqual(self.records(scene), ["was replaced: closed (%s, S s)" % cmd])

    def test_late_action_is_not_repeated(self):
        self.assertEqual(self.scenes["action-late"]["answer"], ["NoAnswer:no_answer", "serve|status|b|2|"])
        self.assertEqual(self.scenes["action-late"]["log"], ["start", "serve rescan", "serve status"])
        self.assertEqual(self.records("action-late"),
                         ["is late and was kept (rescan, S s)", "answered late and was kept (rescan, S s)"])

    def test_unreadable_and_wrong_id_replace_the_helper(self):
        self.assertEqual(self.scenes["unreadable"]["answer"], ["once||||", "once||||", "serve|status|b|1|"])
        self.assertEqual(self.scenes["unreadable"]["log"],
                         ["start", "serve status", "once status", "start", "serve status", "once status", "start", "serve status"])
        self.assertEqual(self.records("unreadable"),
                         ["was replaced: unreadable (status, S s)", "was replaced: unreadable (status, S s)"])

    def test_late_answer_never_reaches_another_question_or_after_an_action(self):
        self.assertEqual(self.scenes["other-question"]["answer"],
                         ["TimeoutException", "serve|history|h|2|", "TimeoutException", "serve|status|c|4|"])
        self.assertEqual(self.scenes["other-question"]["log"],
                         ["start", "serve status", "serve history", "serve status", "serve status"])
        self.assertEqual(self.scenes["after-an-action"]["answer"],
                         ["TimeoutException", "once||||", "serve|status|a|2|"])
        self.assertEqual(sorted(self.scenes["after-an-action"]["log"]),
                         ["once cancel-all", "serve status", "serve status", "start"])

    def test_silent_helper_is_replaced_once_and_next_answers(self):
        self.assertEqual([line for line in self.scenes["silent"]["log"] if line.startswith("once")], [])
        self.assertEqual(self.scenes["silent"]["log"].count("start"), 2)
        self.assertEqual(self.records("silent").count("was replaced: timeout (dashboard, S s)"), 1,
                         self.scenes["silent"]["record"])
        self.assertEqual(self.scenes["silent"]["answer"], ["serve|dashboard|b|1|"])

    def test_advanced_calls_keep_a_late_helper_and_never_go_one_shot(self):
        self.assertEqual(self.scenes["advanced"]["answer"],
                         ["||||reconnecting", "||||reconnecting", "serve|advanced-list||1|"])
        self.assertEqual(self.scenes["advanced"]["log"], ["start", "serve advanced-list"])

    def test_closing_window_does_not_wait_for_in_flight_call(self):
        self.assertEqual(self.scenes["closing"]["answer"], ["ObjectDisposedException"])
        self.assertEqual(self.scenes["closing"]["log"], ["start", "serve dashboard"])

    def test_pc_sleep_does_not_count_as_silence(self):
        """Suspending the probe past both ReplyMilliseconds and SilentMilliseconds mimics sleep: the helper is kept."""
        log = self.home / "asleep.log"
        probe = subprocess.Popen([str(self.exe), "asleep", str(self.home)], stdin=subprocess.DEVNULL,
                                 stdout=subprocess.PIPE, encoding="utf-8", errors="replace", creationflags=NO_WINDOW)
        try:
            until = time.monotonic() + 60
            while not (log.is_file() and "serve dashboard" in log.read_text(encoding="utf-8")):
                self.assertIsNone(probe.poll(), "the probe ended early")
                self.assertLess(time.monotonic(), until)
                time.sleep(0.01)
            handle = ctypes.c_void_p(int(probe._handle))
            self.assertEqual(ctypes.windll.ntdll.NtSuspendProcess(handle), 0)
            try:
                time.sleep(3.5)
            finally:
                ctypes.windll.ntdll.NtResumeProcess(handle)
            said, _ = probe.communicate(timeout=60)
        finally:
            if probe.poll() is None:
                probe.kill()
            probe.stdout.close()
        scene = parse_scenes(said)["asleep"]
        self.assertEqual(scene["log"], ["start", "serve dashboard"])
        self.assertEqual(scene["answer"], ["serve|dashboard|a|1|"])
        self.assertFalse([line for line in scene["record"] if "replaced" in line], scene["record"])

    def test_error_log_records_carry_no_argument_or_path(self):
        for name, scene in self.scenes.items():
            for line in scene["record"]:
                for forbidden in ("{", "}", "mark", "die", "garbage", "\\", str(self.home)):
                    self.assertNotIn(forbidden, line, (name, line))

    def test_every_standard_command_is_classified(self):
        core = ast.parse((ROOT / "src" / "antigravity_auto_resume" / "controlcli.py").read_text(encoding="utf-8"))
        commands = set()
        for node in core.body:
            if isinstance(node, ast.Assign) and isinstance(node.targets[0], ast.Name):
                if node.targets[0].id in ("PLAIN", "WITH_ARGUMENT"):
                    commands.update(ast.literal_eval(node.value))
        body = guiscan.type_body("PersistentBridge")
        match = re.search(r"string\[\] Actions\s*=\s*\{(.*?)\};", body, re.S)
        self.assertIsNotNone(match)
        actions = set(re.findall(r'"([a-z-]+)"', match.group(1)))
        self.assertNotIn("compat-refresh", actions)
        self.assertIn("defaults", actions)
        self.assertFalse(actions & self.READS)
        self.assertFalse(actions & self.ONE_SHOT)
        self.assertFalse(self.READS & self.ONE_SHOT)
        self.assertEqual(actions | self.READS | self.ONE_SHOT, commands)

    def test_logs_dialog_dispose_releases_dashboard_tables_and_fields(self):
        scene = self.ownership["logs-dispose"]
        self.assertEqual(scene["during"], ["1|1|1|True|True"])
        self.assertEqual(scene["after"], ["0|0|0|False|False"])

    def test_dashboard_dispose_releases_idle_handlers_and_message_filter(self):
        before, during, left = map(int, self.ownership["dashboard-dispose"]["held"][0].split("|"))
        self.assertEqual(during, before + 5, "four idle handlers and one input message filter")
        self.assertEqual(left, before)


if __name__ == "__main__":
    unittest.main()
