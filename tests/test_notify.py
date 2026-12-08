"""The detection-time Windows notification and its opt-out button.

The notification is the only control that can be offered at the moment a usage limit
is hit, so it must never be able to *cause* a resume, and never be able to stop the
watcher from working when it fails.
"""
from __future__ import annotations

import contextlib
import io
from pathlib import Path
import subprocess
import sys
import unittest
from unittest.mock import MagicMock, patch

from antigravity_auto_resume import cli, l10n, notify, pwsh, startup
from antigravity_auto_resume.store import Store

THREAD = "0a1b2c3d-0001-7000-8000-000000000001"
INTERRUPTION = "a1" * 32
SRC = str(Path(__file__).resolve().parents[1] / "src")


class CancelUriTests(unittest.TestCase):
    def test_round_trip(self):
        self.assertEqual(notify.parse_cancel_uri(notify.cancel_uri(INTERRUPTION)), INTERRUPTION)

    def test_only_the_cancel_action_is_understood(self):
        # There must be no URI that can start, queue or resume anything.
        for action in ("resume", "send", "queue", "enable", ""):
            uri = "%s:%s?i=%s" % (notify.SCHEME, action, INTERRUPTION)
            with self.subTest(action=action):
                self.assertIsNone(notify.parse_cancel_uri(uri))

    def test_hostile_and_malformed_uris_are_rejected(self):
        cases = [
            "https://example.test/cancel?i=" + INTERRUPTION,      # wrong scheme
            "antigravity-auto-resume:cancel",                            # no id
            "antigravity-auto-resume:cancel?i=",                         # empty id
            "antigravity-auto-resume:cancel?i=" + "z" * 64,             # not hex
            "antigravity-auto-resume:cancel?i=" + "a" * 63,             # too short
            "antigravity-auto-resume:cancel?i=" + "a" * 65,             # too long
            "antigravity-auto-resume:cancel?i=%s&i=%s" % (INTERRUPTION, "b" * 64),   # ambiguous
            "antigravity-auto-resume:cancel?i=../../etc/passwd",
            "", None, 12345,
        ]
        for uri in cases:
            with self.subTest(uri=repr(uri)[:48]):
                self.assertIsNone(notify.parse_cancel_uri(uri))

    def test_uppercase_id_is_accepted_as_the_same_capability(self):
        uri = "%s:cancel?i=%s" % (notify.SCHEME, INTERRUPTION.upper())
        self.assertEqual(notify.parse_cancel_uri(uri), INTERRUPTION)


class PowerStopUriTests(unittest.TestCase):
    """v0.6.12: the power action's stop button names one batch by its nonce, and nothing else (A28)."""

    NONCE = "0123456789abcdef"

    def test_round_trip(self):
        uri = notify.power_stop_uri(self.NONCE)
        self.assertEqual(uri, "antigravity-auto-resume:power-stop?n=" + self.NONCE)
        self.assertEqual(notify.parse_power_stop_uri(uri), self.NONCE)

    def test_it_is_no_other_request_and_no_other_request_is_it(self):
        uri = notify.power_stop_uri(self.NONCE)
        self.assertIsNone(notify.parse_cancel_uri(uri))
        self.assertIsNone(notify.parse_open_uri(uri))
        self.assertIsNone(notify.parse_power_stop_uri(notify.cancel_uri(INTERRUPTION)))
        self.assertIsNone(notify.parse_power_stop_uri(notify.open_uri("settings")))
        for action in ("power-start", "power", "power-arm", "sleep", "shutdown"):
            with self.subTest(action=action):
                self.assertIsNone(notify.parse_power_stop_uri("%s:%s?n=%s" % (notify.SCHEME, action, self.NONCE)))

    def test_exactly_one_nonce_of_sixteen_lowercase_hex_digits(self):
        cases = [
            "https://example.test/power-stop?n=" + self.NONCE,
            "antigravity-auto-resume:power-stop",
            "antigravity-auto-resume:power-stop?n=",
            "antigravity-auto-resume:power-stop?n=" + self.NONCE.upper(),
            "antigravity-auto-resume:power-stop?n=" + self.NONCE[:-1],
            "antigravity-auto-resume:power-stop?n=" + self.NONCE + "0",
            "antigravity-auto-resume:power-stop?n=" + "g" * 16,
            "antigravity-auto-resume:power-stop?n=%s&n=%s" % (self.NONCE, "f" * 16),
            "antigravity-auto-resume:power-stop?n=%s&action=shut_down" % self.NONCE,
            "antigravity-auto-resume:power-stop?i=" + INTERRUPTION,
            "", None, 7,
        ]
        for uri in cases:
            with self.subTest(uri=repr(uri)[:60]):
                self.assertIsNone(notify.parse_power_stop_uri(uri))

    def test_the_countdowns_toast_carries_the_stop_and_the_dashboard(self):
        content = notify.power_grace_content("hibernate", 1790000000.0, self.NONCE)
        self.assertEqual(content["uri"], notify.power_stop_uri(self.NONCE))
        self.assertEqual(content["button"], l10n.message("toast_power_stop.hibernate"))
        self.assertEqual(content["more"], [(l10n.message("toast_button_open"), notify.open_uri("settings"))])
        self.assertIn(notify._local_time(1790000000.0), content["title"])
        xml = notify._toast_xml(content["title"], content["body"], content["button"], content["uri"],
                                content["extra"], content["more"])
        self.assertEqual(xml.count("<action "), 2)
        self.assertIn('arguments="antigravity-auto-resume:power-stop?n=%s"' % self.NONCE, xml)

    def test_only_the_countdown_offers_a_stop(self):
        for event in ("power_now", "power_failed", "power_not_met", "power_stopped"):
            with self.subTest(event=event):
                content = notify.power_content(event, {"action": "shut_down"})
                self.assertNotIn("uri", content)
                for _label, target in content.get("more", []):
                    self.assertEqual(target, notify.open_uri("settings"))

    def test_an_action_it_does_not_know_is_said_as_sleep_and_named_nowhere(self):
        self.assertEqual(notify.power_content("power_now", {"action": "format_disk"})["title"],
                         l10n.message("toast_power_now.sleep"))


class ToastPayloadTests(unittest.TestCase):
    def test_text_is_xml_escaped(self):
        xml = notify._toast_xml('a"b&c<d>', "body & more", 'btn"x', "antigravity-auto-resume:cancel?i=1&j=2")
        self.assertNotIn("a\"b&c<d>", xml)
        self.assertIn("&amp;", xml)
        self.assertIn("&lt;d&gt;", xml)

    def test_the_escaping_itself_has_not_moved(self):
        # `saxutils` is imported when a toast is built rather than with the module. Pinned
        # character for character, so that move cannot change what is escaped or which
        # quote an attribute is given.
        xml = notify._toast_xml('a"b&c<d>', "body & more", 'btn"x', "antigravity-auto-resume:cancel?i=1&j=2",
                                extra=("it's <x>",), more=(("both ' and \" ", "u&v"), ("", "dropped")))
        self.assertEqual(xml, (
            '<toast duration="long"><visual><binding template="ToastGeneric">'
            '<text>a"b&amp;c&lt;d&gt;</text><text>it\'s &lt;x&gt;</text><text>body &amp; more</text>'
            '</binding></visual><actions>'
            '<action content=\'btn"x\' activationType="protocol" arguments="antigravity-auto-resume:cancel?i=1&amp;j=2"/>'
            '<action content="both \' and &quot; " activationType="protocol" arguments="u&amp;v"/>'
            '</actions></toast>'))

    def test_button_is_omitted_without_a_uri(self):
        self.assertNotIn("<actions>", notify._toast_xml("t", "b", None, None))
        self.assertNotIn("<actions>", notify._toast_xml("t", "b", "press me", None))

    def test_command_is_the_constant_script_plain_never_encoded_never_shell_text(self):
        """Issue #65: the constant script whole, as the one argument after -Command - never base64 after
        -EncodedCommand, the shape Avast's Behavior Shield blocked - and never through a shell."""
        with patch.object(pwsh, "executable", return_value="powershell.exe"), \
             patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
            self.assertTrue(notify.show("t", "'; Remove-Item C:\\ -Recurse #", button=None, uri=None))
        argv = run.call_args.args[0]
        self.assertEqual(argv, ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command", notify._SCRIPT])
        self.assertFalse(any(part.lower() in ("-encodedcommand", "-enc", "-e", "-ec") for part in argv))
        self.assertIs(run.call_args.kwargs["shell"], False)
        # Nothing user-influenced may appear literally on the command line.
        self.assertFalse(any("Remove-Item" in part for part in argv))

    @staticmethod
    def _embedded_xml(call):
        """Recover the toast document from what was actually handed to PowerShell.

        It travels in the child's environment, not in the script - see pwsh.py. The
        script itself is checked separately to contain no value at all.
        """
        return call.kwargs["env"][pwsh.PREFIX + "XML"]

    def test_never_more_than_three_lines(self):
        """Regression: Windows renders three <text> elements and silently drops a fourth.

        A four-line toast lost its body line, so the notification showed the task name
        and the thread id but never said why it had appeared.
        """
        from xml.etree import ElementTree

        with patch.object(pwsh, "executable", return_value="powershell.exe"),              patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
            notify.scheduled(THREAD, INTERRUPTION, 1788645827.0, "usage_limit",
                             {"name": "A task", "project": "A project", "cwd_basename": "a-repo"})
        root = ElementTree.fromstring(self._embedded_xml(run.call_args))
        lines = [node.text for node in root.findall("./visual/binding/text")]
        self.assertLessEqual(len(lines), notify.MAX_TOAST_LINES)
        self.assertEqual(lines[0], "A task")
        # Asserted against the catalogue, not against a Korean word. The original
        # version of this test passed only on a machine whose Windows display language
        # is Korean, and failed everywhere else - including on CI, where it said the
        # three-line layout had regressed when nothing had.
        expected = l10n.message("toast_usage_at").format(
            time=notify._local_time(1788645827.0))
        self.assertEqual(lines[1], expected)

    def test_the_toast_speaks_whatever_language_is_in_force(self):
        from xml.etree import ElementTree

        for language in l10n.OFFERED:          # a held language is never in force (l10n.HELD)
            with self.subTest(language=language):
                with patch.object(l10n, "preferred_languages", return_value=[language]),                      patch.object(pwsh, "executable", return_value="powershell.exe"),                      patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
                    notify.scheduled(THREAD, INTERRUPTION, None, "usage_limit", {"name": "A task"})
                lines = [node.text for node in
                         ElementTree.fromstring(self._embedded_xml(run.call_args))
                         .findall("./visual/binding/text")]
                self.assertEqual(lines[1], l10n.messages(language)["toast_usage_soon"])
                self.assertLessEqual(len(lines), notify.MAX_TOAST_LINES)

    def test_the_reason_and_the_uuid_both_survive_the_line_limit(self):
        from xml.etree import ElementTree

        for category, identity in (
                ("usage_limit", {"name": "A task", "project": "A project", "cwd_basename": "a-repo"}),
                ("server_5xx", {"name": None, "project": None, "cwd_basename": None})):
            with self.subTest(category=category),                  patch.object(pwsh, "executable", return_value="powershell.exe"),                  patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
                notify.scheduled(THREAD, INTERRUPTION, None, category, identity)
                root = ElementTree.fromstring(self._embedded_xml(run.call_args))
                lines = [node.text for node in root.findall("./visual/binding/text")]
                rendered = " | ".join(lines)
                self.assertLessEqual(len(lines), notify.MAX_TOAST_LINES)
                self.assertIn(THREAD, rendered)                       # identity always shown
                expected = "toast_usage_soon" if category == "usage_limit" else "toast_transient"
                self.assertIn(l10n.message(expected), rendered)      # and always the reason

    def test_the_embedded_document_is_still_valid_xml(self):
        # Regression: the XML was once escaped as if it were an XML *attribute*, which
        # turned its own angle brackets into entities and made every toast fail.
        from xml.etree import ElementTree

        with patch.object(pwsh, "executable", return_value="powershell.exe"),              patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
            notify.show("title", "body", button="press", uri=notify.cancel_uri(INTERRUPTION))
        root = ElementTree.fromstring(self._embedded_xml(run.call_args))
        self.assertEqual(root.tag, "toast")
        action = root.find("./actions/action")
        self.assertEqual(action.get("activationType"), "protocol")
        self.assertEqual(action.get("arguments"), notify.cancel_uri(INTERRUPTION))

    def test_a_quote_in_the_text_cannot_break_out_of_the_script(self):
        from xml.etree import ElementTree

        nasty = "it's ' '' fine'"
        with patch.object(pwsh, "executable", return_value="powershell.exe"),              patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
            notify.show("t", nasty)
        root = ElementTree.fromstring(self._embedded_xml(run.call_args))
        self.assertEqual(root.findall("./visual/binding/text")[1].text, nasty)

    def test_the_script_sent_to_powershell_contains_no_value(self):
        """The toast text is data. It must never reach PowerShell as source code."""
        title = "Bob’s project"
        with patch.object(pwsh, "executable", return_value="powershell.exe"),              patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
            notify.show(title, "body text")
        argv = run.call_args.args[0]
        script = argv[argv.index("-Command") + 1]
        self.assertEqual(script, notify._SCRIPT, "the script must be the constant, unformatted")
        self.assertNotIn("Bob", script)
        self.assertIn(title, self._embedded_xml(run.call_args))

    def test_a_failing_or_missing_powershell_is_not_an_error(self):
        with patch.object(pwsh, "executable", return_value=None):
            self.assertFalse(notify.show("t", "b"))
        with patch.object(pwsh, "executable", return_value="powershell.exe"), \
             patch.object(subprocess, "run", side_effect=OSError("nope")):
            self.assertFalse(notify.show("t", "b"))
        with patch.object(pwsh, "executable", return_value="powershell.exe"), \
             patch.object(subprocess, "run", side_effect=subprocess.TimeoutExpired("ps", 20)):
            self.assertFalse(notify.show("t", "b"))

    def test_no_conversation_content_is_disclosed(self):
        captured = {}
        with patch.object(notify, "show", side_effect=lambda t, b, **k: captured.update(title=t, body=b, **k) or True):
            notify.scheduled(THREAD, INTERRUPTION, 1788645827.0, "usage_limit",
                             {"name": "Retry path work", "project": "example-project", "cwd_basename": "repo"})
        rendered = repr(captured)
        # Labels and the exact UUID, and nothing else about the conversation.
        self.assertEqual(captured["title"], "Retry path work")
        self.assertIn("example-project", rendered)
        self.assertIn(THREAD, rendered)
        self.assertEqual(captured["uri"], notify.cancel_uri(INTERRUPTION))

    def test_missing_reset_time_still_produces_a_message(self):
        with patch.object(notify, "show", return_value=True) as show:
            notify.scheduled(THREAD, INTERRUPTION, None)
        body = show.call_args.args[1]
        self.assertNotIn("{", body)


@unittest.skipUnless(pwsh.executable(), "Windows PowerShell is not available")
class SilentScriptTests(unittest.TestCase):
    """v0.6.5: the history copy kept while the notification card is on screen.

    The real script, run as far as the line that decides - no toast is raised: the part that
    would show it is cut off, and the probe writes down what `SuppressPopup` became.
    """

    PROBE = (notify._SCRIPT.split("[Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier")[0]
             + "\n[System.IO.File]::WriteAllText($env:ANTIGRAVITY_AUTO_RESUME_ARG_OUT, [string]$toast.SuppressPopup)\n")

    def suppressed(self, values):
        import tempfile
        with tempfile.TemporaryDirectory() as folder:
            out = Path(folder) / "suppress.txt"
            code = pwsh.run(self.PROBE, dict(values, OUT=out, AUMID="x"), timeout=60)
            self.assertEqual(code, 0)
            return out.read_text(encoding="utf-8").strip()

    def test_the_probe_stops_before_anything_is_shown(self):
        self.assertNotIn("CreateToastNotifier", self.PROBE)
        self.assertNotIn(".Show(", self.PROBE)

    def test_suppress_popup_is_set_exactly_when_the_copy_is_silent(self):
        self.assertEqual(self.suppressed({"XML": notify._toast_xml("t", "b", silent=True), "SILENT": "1"}), "True")
        self.assertEqual(self.suppressed({"XML": notify._toast_xml("t", "b")}), "False")
        self.assertEqual(self.suppressed({"XML": notify._toast_xml("t", "b"), "SILENT": "yes"}), "False")


class ImportCostTests(unittest.TestCase):
    def test_importing_the_module_does_not_load_xml_sax(self):
        """`xml.sax` brings `urllib.request`, `http.client`, `email` and `ssl` with it.

        Every process that imports the watcher imports this module, and most of them never
        build a toast.
        """
        program = ("import sys\n"
                   "sys.path.insert(0, sys.argv[1])\n"
                   "import antigravity_auto_resume.notify\n"
                   "print(sorted(name for name in sys.modules\n"
                   "             if name == 'xml.sax' or name.startswith('xml.sax.')))\n")
        result = subprocess.run([sys.executable, "-c", program, SRC], capture_output=True,
                                encoding="utf-8", errors="replace", timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.strip(), "[]")


class NotificationIdentityTests(unittest.TestCase):
    """Windows attributes a toast to the sender's AppUserModelID, so the product must
    own one. Measured on Windows 11: delivery works even unregistered, which is why a
    missing registration must never be treated as a reason not to notify."""

    def setUp(self):
        from test_cli import FakeWinreg
        self.fake = FakeWinreg()
        guard = patch.object(startup, "_winreg", return_value=self.fake)
        guard.start()
        self.addCleanup(guard.stop)

    def test_the_transport_sends_under_our_own_identity(self):
        self.assertEqual(notify.aumid(), startup.AUMID)
        self.assertNotEqual(notify.aumid(), notify.LEGACY_POWERSHELL_AUMID)
        self.assertNotIn("powershell", notify.aumid().lower())

    def test_registration_is_idempotent_and_removable(self):
        icon = Path(r"C:\app\icon.ico")
        self.assertTrue(startup.register_aumid(icon))
        self.assertFalse(startup.register_aumid(icon))
        registered = startup.aumid_registration()
        self.assertEqual(registered["DisplayName"], startup.AUMID_DISPLAY_NAME)
        self.assertTrue(registered["IconUri"].endswith("icon.ico"))
        self.assertTrue(startup.unregister_aumid())
        self.assertFalse(startup.unregister_aumid())
        self.assertIsNone(startup.aumid_registration())

    def test_registration_is_confined_to_our_own_key(self):
        startup.register_aumid(Path(r"C:\app\icon.ico"))
        for path in self.fake.keys:
            self.assertTrue(path.startswith(startup.AUMID_KEY.rsplit("\\", 1)[0]), path)
        self.assertIn(startup.AUMID, "".join(self.fake.keys))

    def test_an_unregistered_identity_still_sends(self):
        # Delivery must not depend on the display name being registered.
        self.assertIsNone(startup.aumid_registration())
        with patch.object(pwsh, "executable", return_value="powershell.exe"),              patch.object(subprocess, "run", return_value=MagicMock(returncode=0)) as run:
            self.assertTrue(notify.show("t", "b"))
        self.assertEqual(run.call_args.args[0][-2:], ["-Command", notify._SCRIPT])


class ProtocolRegistrationTests(unittest.TestCase):
    def setUp(self):
        from test_cli import FakeWinreg    # the shared key-tree fake
        self.fake = FakeWinreg()
        guard = patch.object(startup, "_winreg", return_value=self.fake)
        guard.start()
        self.addCleanup(guard.stop)

    def command(self, home=r"C:\proj") -> str:
        return startup.protocol_command_line(Path(home) / "src" / "auto_resume.py", Path(home),
                                             launcher=Path(r"C:\Py\pythonw.exe"))

    def test_register_is_idempotent_and_removable(self):
        command = self.command()
        self.assertTrue(startup.install_protocol(command))
        self.assertFalse(startup.install_protocol(command))
        self.assertEqual(startup.protocol_value(), command)
        self.assertTrue(startup.uninstall_protocol())
        self.assertFalse(startup.uninstall_protocol())
        self.assertIsNone(startup.protocol_value())

    def test_registration_is_confined_to_the_current_user(self):
        startup.install_protocol(self.command())
        for path in self.fake.keys:
            self.assertTrue(path.startswith("Software\\Classes\\" + startup.PROTOCOL_SCHEME)
                            or path == startup.RUN_KEY, path)

    def test_command_carries_the_home_and_only_the_activate_verb(self):
        argv = startup.parse_command(self.command())
        self.assertIn("--home", argv)
        self.assertIn("activate", argv)
        self.assertEqual(argv[-1], "%1")
        for forbidden in ("run", "enable", "queue", "--last"):
            self.assertNotIn(forbidden, argv)

    def test_ownership_decides_whether_uninstall_may_remove_it(self):
        command = self.command(r"C:\proj")
        self.assertTrue(startup.belongs_to(command, Path(r"C:\proj")))
        self.assertFalse(startup.belongs_to(command, Path(r"C:\other")))


class ActivationTests(unittest.TestCase):
    """`activate` is reached from Windows, so its input is untrusted."""

    def _args(self, uri, home):
        args = cli.build_parser().parse_args(["--home", str(home), "--quiet", "activate", uri])
        return args

    def run_activate(self, uri, home):
        out = io.StringIO()
        from antigravity_auto_resume import notifier
        self.delivered = []
        with contextlib.redirect_stdout(out), patch.object(notify, "cancelled", return_value=True),                 patch.object(notifier, "deliver",
                             lambda notice, **kwargs: self.delivered.append((notice, kwargs)) or ("toast", True)):
            code = cli.cmd_activate(self._args(uri, home))
        return code, out.getvalue()

    def setUp(self):
        import tempfile
        self.temp = tempfile.TemporaryDirectory()
        self.home = Path(self.temp.name)
        self.addCleanup(self.temp.cleanup)
        # Registered last so it runs first: an open log handler locks the file on Windows.
        self.addCleanup(self._close)

    @staticmethod
    def _close():
        import logging
        logger = logging.getLogger("antigravity_auto_resume")
        for handler in list(logger.handlers):
            logger.removeHandler(handler)
            handler.close()

    def test_unknown_interruption_cancels_nothing(self):
        with patch.object(Store, "cancel_interruption") as cancel, \
             patch.object(Store, "cancel_thread") as thread_wide:
            code, _ = self.run_activate(notify.cancel_uri("f0" * 32), self.home)
        self.assertEqual(code, cli.EXIT_ERROR)
        cancel.assert_not_called()
        thread_wide.assert_not_called()

    def test_malformed_uri_never_reaches_the_store(self):
        with patch.object(Store, "cancel_interruption") as cancel, \
             patch.object(Store, "cancel_thread") as thread_wide, \
             patch.object(Store, "get") as get:
            code, _ = self.run_activate("antigravity-auto-resume:cancel?i=not-hex", self.home)
        self.assertEqual(code, cli.EXIT_ERROR)
        get.assert_not_called()
        cancel.assert_not_called()
        thread_wide.assert_not_called()

    def test_a_real_record_is_cancelled_by_its_own_interruption_id(self):
        # The button names one interruption, so it stops that task and whatever
        # continues it - not every later interruption in the conversation.
        record = {"thread_id": THREAD, "interruption_id": INTERRUPTION}
        with patch.object(Store, "get", return_value=record), \
             patch.object(Store, "cancel_interruption") as cancel, \
             patch.object(Store, "cancel_thread") as thread_wide:
            code, out = self.run_activate(notify.cancel_uri(INTERRUPTION), self.home)
        self.assertEqual(code, cli.EXIT_OK)
        self.assertEqual(cancel.call_args.args[0], INTERRUPTION)
        self.assertEqual(cancel.call_args.kwargs.get("actor"), "toast")
        thread_wide.assert_not_called()
        self.assertIn(THREAD, out)

    def test_a_cancel_from_a_toast_says_so_as_a_card_s_cancel_does(self):
        """v0.6.16: the notice raised after a toast's cancel is the card route's own (notifier.build_cancelled) - its
        body opens History, and it stays on screen when the person keeps that kind there - as Windows' toast."""
        from antigravity_auto_resume import config, notice_kinds, settings
        record = {"thread_id": THREAD, "interruption_id": INTERRUPTION}
        for chosen, stays in (([], False), (["cancelled"], True)):
            with self.subTest(chosen=chosen):
                settings.update(config.Paths(self.home).settings_file, {notice_kinds.FIELD: chosen})
                with patch.object(Store, "get", return_value=record), patch.object(Store, "cancel_interruption"):
                    code, _ = self.run_activate(notify.cancel_uri(INTERRUPTION), self.home)
                self._close()
                self.assertEqual(code, cli.EXIT_OK)
                self.assertEqual(len(self.delivered), 1)
                notice, options = self.delivered[0]
                self.assertEqual((notice.kind, notice.key, notice.stays), ("cancelled", THREAD, stays))
                self.assertEqual(notice.click, notify.open_uri("history"))
                self.assertEqual(dict(notice.toast_content()).get("launch"), notify.open_uri("history"))
                self.assertEqual(options, {"inbox": None, "setting": False}, "Windows' toast, never a card")

    def test_a_power_stop_goes_through_the_card_branch(self):
        """v0.6.12: a power-stop URI from a toast is handed to notifier.activate, as a card's press is."""
        from antigravity_auto_resume import notifier
        seen = {}

        def activate(uri, **kwargs):
            seen.update(kwargs, uri=uri)
            return "stopped"
        uri = notify.power_stop_uri("0123456789abcdef")
        with patch.object(notifier, "activate", activate),                 patch.object(Store, "cancel_interruption") as cancel:
            code, _ = self.run_activate(uri, self.home)
        self.assertEqual(code, cli.EXIT_OK)
        self.assertEqual(seen["uri"], uri)
        self.assertIsNotNone(seen["control"])
        self.assertTrue(callable(seen["announce"]))
        cancel.assert_not_called()
        with patch.object(notifier, "activate", lambda uri, **kwargs: "ignored"):
            code, _ = self.run_activate(uri, self.home)
        self.assertEqual(code, cli.EXIT_ERROR)


class EngineNotificationTests(unittest.TestCase):
    def harness(self, **kwargs):
        import tempfile
        from test_engine import Harness, T1

        temp = tempfile.TemporaryDirectory()
        harness = Harness(Path(temp.name), **kwargs)
        self.addCleanup(temp.cleanup)
        self.addCleanup(harness.store.close)
        harness.home.fail_usage(T1)
        harness.enable()
        harness.tick()
        return harness, T1

    def test_a_failing_notification_never_blocks_a_resume(self):
        harness, thread = self.harness(notify=MagicMock(side_effect=RuntimeError("toast broke")))
        self.assertIsNotNone(harness.record(thread), "detection must still be recorded")
        self.assertTrue(any(entry[1] == "notification_failed" for entry in harness.logs))

    def test_the_notification_receives_the_exact_interruption(self):
        harness, thread = self.harness()
        record = harness.record(thread)
        self.assertEqual(len(harness.notifications), 1)
        event, detail = harness.notifications[0]
        self.assertEqual(event, "interruption")
        self.assertEqual(detail["thread_id"], record["thread_id"])
        self.assertEqual(detail["interruption_id"], record["interruption_id"])
        self.assertEqual(detail["category"], "usage_limit")

    def test_an_interruption_is_announced_once_however_often_it_is_seen(self):
        harness, thread = self.harness()
        for _ in range(3):
            harness.tick()
        self.assertEqual([event for event, _detail in harness.notifications], ["interruption"])

    def test_every_lifecycle_event_maps_to_a_notification_setting(self):
        # An event the settings cannot govern is an event nobody can turn off.
        from antigravity_auto_resume import engine, settings
        for event in set(engine.NOTIFY_ON_STATE.values()) | {"interruption", "starting"}:
            self.assertIn(event, settings.NOTIFICATION_EVENTS, event)


class NotificationSettingTests(unittest.TestCase):
    def test_messages_exist_in_every_language(self):
        # Compared as sets rather than a hand-kept list: a string added to one language
        # and forgotten in the other is exactly the kind of omission nobody notices
        # until a Korean user gets a KeyError instead of a notification.
        catalogues = [set(l10n.messages(code)) for code in l10n.LOCALES]
        for keys in catalogues[1:]:
            self.assertEqual(keys, catalogues[0])
        for code in l10n.LOCALES:
            for key, value in l10n.messages(code).items():
                self.assertTrue(value.strip(), (code, key))


if __name__ == "__main__":
    unittest.main()
