"""Worked here and Send route, on the Antigravity Desktop card in Diagnostics.

Worked here counts what this PC's own recoveries came to on the exact Antigravity Desktop version the card names, from the
records and the log, as the own report places them (ownreport/worked.py): recovered, failed or neither. "None yet" is said
only where nothing was recovered on that version; where the log cannot place a recovery, or its route cannot be told, the
line is "-". It is read by the card and the diagnostics export, and by no tool a model calls and nothing that decides.
Send route says in plain words how a continuation goes: through the plugin this product installs in Antigravity.

The card is driven on the real compiled window, built and never shown, in every language the product ships.
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

import guiscan
import test_own_report as own
from antigravity_auto_resume import controlcli, l10n
from antigravity_auto_resume.control import Control
from antigravity_auto_resume.ownreport import evidence, worked
from test_gui_v0611_access import CSC, POWERSHELL, compile_window, reply, run_probe

ROOT = Path(__file__).resolve().parents[1]
ENGLISH = l10n.catalog("en")
COUNTED = {"state": "counted", "recovered": 7, "failed": 1, "neither": 2, "last_day": "2026-12-01"}
MARKS = dict.fromkeys(map(ord, "\u202a\u202b\u202c\u2066\u2067\u2068\u2069"))  # what a right-to-left window puts round a number
KEYS = ("compat.local", "compat.local.counts", "compat.local.none_yet", "compat.local.meaning", "compat.route", "compat.route.relay")


def line(day, text):
    return "[%s] %s" % (own.time.strftime("%Y-%m-%d %H:%M:%S", own.time.localtime(own.dec(day))), text)


class CountTests(own.Case):
    def answer(self, home, version=own.ENGINE):
        return worked.worked_here(home.paths, version)

    def test_each_version_has_its_own_recoveries_by_the_reports_rule(self):
        home = self.home()
        # A record that was never delivered is neither; one hidden with Clear history is not counted.
        self.assertEqual(self.answer(home), {"state": "counted", "recovered": 1, "failed": 0, "neither": 1,
                                             "last_day": "2026-12-21"})
        self.assertEqual(self.answer(home, own.OLDER), {"state": "counted", "recovered": 1, "failed": 1, "neither": 0,
                                                        "last_day": "2026-12-11"})

    def test_a_version_nothing_was_recovered_on_is_none_yet(self):
        self.assertEqual(self.answer(self.home(rows=[own.record(1, 11)]))["state"], "none_yet")
        self.assertEqual(self.answer(self.home(rows=[]))["state"], "none_yet")
        self.assertEqual(self.answer(self.home(state=False))["state"], "none_yet")

    def test_a_recovery_the_log_cannot_place_is_never_said_as_none(self):
        for name, log in (
                ("no line at all", []),
                ("named first after it", [own.compat_line(own.dec(24), own.ENGINE)]),
                ("another version named next", [own.compat_line(own.dec(20), own.ENGINE), own.compat_line(own.dec(24), own.OLDER)]),
                ("a later start names another first", [line(24, "watcher started (pid 9, state x)"),
                                                     own.compat_line(own.dec(24, 9), own.OLDER),
                                                     own.compat_line(own.dec(25), own.ENGINE)])):
            with self.subTest(name):
                self.assertEqual(self.answer(self.home(rows=[own.record(3, 21)], log=log))["state"], "unavailable")

    def test_a_health_checks_line_is_not_the_watchers_word(self):
        checked = own.compat_line(own.dec(21, 7), own.OLDER).replace("] ", "] (doctor, pid 44) ", 1)
        log = [own.compat_line(own.dec(20), own.ENGINE), checked, checked.replace("21 07", "22 07"),
               own.compat_line(own.dec(24), own.ENGINE)]
        self.assertEqual(self.answer(self.home(rows=[own.record(3, 21)], log=log))["state"], "unavailable")

    def test_a_recovery_whose_route_cannot_be_told_is_never_left_out_of_a_count(self):
        self.assertEqual(self.answer(self.home(advanced=True))["state"], "unavailable")

    def test_no_version_and_no_readable_state_say_nothing(self):
        home = self.home()
        for version in (None, "", "somewhere", 2):
            with self.subTest(version=version):
                self.assertEqual(self.answer(home, version)["state"], "unavailable")
        (home.paths.state_dir / "state.sqlite").write_bytes(b"not a database")
        self.assertEqual(self.answer(home)["state"], "unavailable")

    def test_it_reads_again_only_when_a_file_it_read_has_changed(self):
        home = self.home()
        self.answer(home)
        with patch.object(worked, "_count", side_effect=worked._count) as counted:
            self.answer(home)
            counted.assert_not_called()
            log = home.paths.logs_dir / "auto-resume.log"
            log.write_text(log.read_text(encoding="utf-8") + own.compat_line(own.dec(29), own.ENGINE) + "\n", encoding="utf-8")
            self.answer(home)
            counted.assert_called_once()

    def test_it_writes_nothing(self):
        home = self.home()
        before = home.snapshot()
        self.answer(home)
        self.assertEqual(home.snapshot(), before)

    def test_at_most_the_newest_a_report_holds_are_counted(self):
        with patch.object(evidence, "MAX_RECORDS", 1):
            self.assertEqual(self.answer(self.home(), own.OLDER)["failed"], 1, "the newest of the two")


class ViewTests(own.Case):
    def control(self):
        return Control(self.home().paths)

    def test_the_card_and_the_export_carry_it_and_no_tool_or_polled_status_does(self):
        from antigravity_auto_resume import diagnostics, ownreport
        from antigravity_auto_resume.compat import views
        control = self.control()
        with patch.object(views, "_desktop_now", return_value=(views.probes.DesktopFound(None, views.probes.RUNNING), own.ENGINE)):
            card = controlcli.dispatch(control, "compatibility", {})["compatibility"]
            self.assertEqual((card["local"]["state"], card["local"]["recovered"]), ("counted", 1))
            self.assertEqual(diagnostics._compatibility(control, ownreport.local_for_bundle(control.paths))["local"],
                             card["local"])
            self.assertNotIn("local", diagnostics._compatibility(control))
            # No tool a model calls and no status the window polls asks for it: only the card's commands and the export
            # do (test_nothing_that_decides_reads_it names them), so the view those read has no `local`.
            self.assertNotIn("local", control.desktop_view())

    def test_nothing_that_decides_reads_it(self):
        package = ROOT / "src" / "antigravity_auto_resume"
        readers = sorted(path.relative_to(package).as_posix() for path in package.rglob("*.py")
                         if "worked_here" in path.read_text(encoding="utf-8"))
        self.assertEqual(readers, ["ownreport/__init__.py", "ownreport/worked.py"])
        callers = sorted(path.relative_to(package).as_posix() for path in package.rglob("*.py")
                         if re.search(r"\b(with_local|local_for_bundle)\(", path.read_text(encoding="utf-8")))
        self.assertEqual(callers, ["commands/install.py", "controlcli.py", "ownreport/__init__.py", "ownreport/worked.py"])


PROBE = r"""
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
[Windows.Forms.Application]::SetUnhandledExceptionMode('ThrowException')
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$flags = [Reflection.BindingFlags]'Instance,Static,NonPublic,Public'
$F = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$PB = $assembly.GetType('AntigravityAutoResume.PersistentBridge', $true)
$BT = $assembly.GetType('AntigravityAutoResume.Bridge', $true)
$parse = $assembly.GetType('AntigravityAutoResume.Json', $true).GetMethod('Parse', $flags)
$utf8 = New-Object Text.UTF8Encoding $false
$work = [string]$env:CAR_WORK
function Read-Json([string]$name) { return $parse.Invoke($null, [object[]]@([IO.File]::ReadAllText((Join-Path $work $name), $utf8))) }
function Field($name) { return $F.GetField($name, $flags).GetValue($script:form) }
[string]$nowhere = Join-Path $work 'nowhere'
$make = $F.GetConstructor($flags, $null, [type[]]@($PB, [Collections.Generic.Dictionary[string,object]], [Drawing.Font]), $null)
$palette = $assembly.GetType('AntigravityAutoResume.Palette', $true)
$out = @{ secondary = [int]$palette.GetField('Secondary', $flags).GetValue($null).ToArgb(); cards = @{} }
foreach ($locale in (ConvertFrom-Json $env:CAR_LOCALES)) {
  # A window whose bridge does not exist, never shown (not a top-level window) and audited, so it asks nothing.
  $bridge = $BT.GetConstructor($flags, $null, [type[]]@([string]), $null).Invoke([object[]]@($nowhere))
  $persistent = $PB.GetConstructor($flags, $null, [type[]]@([string], $BT), $null).Invoke([object[]]@($nowhere, $bridge))
  $script:form = $make.Invoke([object[]]@($persistent.PSObject.BaseObject, (Read-Json ('strings-' + $locale + '.json')), [Drawing.SystemFonts]::MessageBoxFont))
  $F.GetField('auditing', $flags).SetValue($script:form, $true)
  $script:form.TopLevel = $false
  $F.GetMethod('BuildCompatibility', $flags).Invoke($script:form, @()) | Out-Null
  foreach ($view in (ConvertFrom-Json $env:CAR_VIEWS)) {
    $shown = if ($view -eq 'lost') { $null } else { Read-Json ($view + '.json') }
    $F.GetField('compatView', $flags).SetValue($script:form, $shown)
    $F.GetMethod('WriteCompatibility', $flags).Invoke($script:form, @()) | Out-Null
    $out.cards[$locale + ':' + $view] = @{ local = (Field 'compatLocal').Text; route = (Field 'compatRoute').Text
      legend = (Field 'compatLegend').Text; word = (Field 'compatWord').Text; reported = (Field 'compatReported').Text
      ink = [int](Field 'compatLocal').ForeColor.ToArgb() }
  }
  if ($locale -eq 'en') { $out.order = @((Field 'compatOverall').Parent.Controls | ForEach-Object { [string]$_.Text }) }
  $script:form.Dispose()
}
[IO.File]::WriteAllText((Join-Path $work 'result.json'), ($out | ConvertTo-Json -Depth 6 -Compress), $utf8)
"""


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(), "needs the in-box compiler and PowerShell")
class CardTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(cls.folder.cleanup)
        work = Path(cls.folder.name)
        exe = compile_window(work)
        base = {"home": r"C:\Users\Example User\.gemini\antigravity", "version": "2.38.0", "version_source": "running",
                "relay": "on", "agy_found": True, "compatibility": "COMPATIBLE",
                "compatibility_data": {"source": "bundled", "sequence": 1}, "reported": {"state": "none_yet"}}
        empty = dict(COUNTED, recovered=0, failed=0, neither=0, last_day=None)
        views = {"absent": base, "counted": dict(base, local=COUNTED),
                 "both": dict(base, local=COUNTED, reported={"state": "reported", "reports": 5, "worked": 3, "failed": 1,
                                                             "neither": 1, "both": 0}),
                 "none_yet": dict(base, local=dict(empty, state="none_yet")),
                 "unavailable": dict(base, local=dict(empty, state="unavailable")),
                 "unknown_word": dict(base, local=dict(COUNTED, state="VERIFIED"))}
        for name, view in views.items():
            (work / (name + ".json")).write_text(json.dumps(view), encoding="utf-8")
        for locale in l10n.LOCALES:
            (work / ("strings-%s.json" % locale)).write_text(json.dumps(reply(locale), ensure_ascii=False), encoding="utf-8")
        cls.answer = run_probe(PROBE, work, 600, CAR_EXE=str(exe), CAR_LOCALES=json.dumps(list(l10n.LOCALES)),
                               CAR_VIEWS=json.dumps(list(views) + ["lost"]))

    def card(self, view, locale="en"):
        return self.answer["cards"]["%s:%s" % (locale, view)]

    def test_the_line_says_counts_none_yet_or_a_dash(self):
        self.assertEqual(self.card("counted")["local"], "recovered 7 \u00b7 failed 1 \u00b7 neither 2")
        self.assertEqual(self.card("none_yet")["local"], "none yet")
        for view in ("absent", "unavailable", "unknown_word", "lost"):
            with self.subTest(view):
                self.assertEqual(self.card(view)["local"], "-")

    def test_the_route_is_the_plugins_relay_and_a_lost_view_has_none(self):
        self.assertEqual(self.card("counted")["route"], "through this product's Antigravity plugin")
        self.assertEqual(self.card("lost")["route"], "-")

    def test_they_stand_under_reported_and_under_the_relay(self):
        order = self.answer["order"]
        names = [ENGLISH[key] for key in ("compat.reported", "compat.local", "desktop.compat")]
        at = order.index(names[0])
        self.assertEqual(order[at:at + 6:2], names)
        at = order.index(ENGLISH["desktop.relay"])
        self.assertEqual(order[at + 2], ENGLISH["compat.route"])

    def test_it_is_muted_and_its_meaning_is_said_only_while_it_counts(self):
        for view in ("counted", "none_yet", "unavailable"):
            with self.subTest(view):
                self.assertEqual(self.card(view)["ink"], self.answer["secondary"])
        self.assertEqual(self.card("counted")["legend"], ENGLISH["compat.local.meaning"])
        self.assertEqual(self.card("both")["legend"].splitlines(),
                         [ENGLISH["compat.reported.meaning"], ENGLISH["compat.local.meaning"]])
        for view in ("absent", "none_yet", "unavailable", "unknown_word", "lost"):
            with self.subTest(view):
                self.assertEqual(self.card(view)["legend"], "")

    def test_it_changes_no_other_word_of_the_card(self):
        for view in ("counted", "none_yet", "unavailable"):
            for key in ("word", "reported"):
                with self.subTest(view=view, key=key):
                    self.assertEqual(self.card(view)[key], self.card("absent")[key])

    def test_every_language_says_both_lines_in_its_own_words(self):
        for locale in l10n.LOCALES:
            table = l10n.catalog(locale)
            with self.subTest(locale):
                said = table["compat.local.counts"]
                for key in ("recovered", "failed", "neither"):
                    said = said.replace("{%s}" % key, str(COUNTED[key]))
                self.assertEqual(self.card("counted", locale)["local"].translate(MARKS), said)
                self.assertEqual(self.card("none_yet", locale)["local"], table["compat.local.none_yet"])
                self.assertEqual(self.card("counted", locale)["route"], table["compat.route.relay"])
                self.assertIn("Antigravity", table["compat.local.meaning"])
                if locale != "en":
                    for key in KEYS:
                        self.assertNotEqual(table[key], ENGLISH[key], "English left: %s" % key)

    def test_the_window_reads_numbers_and_one_word_of_it(self):
        body = guiscan.member_body("SettingsForm", "LocalLine")
        self.assertEqual(set(re.findall(r'(?:Str|Number)\(local, "([a-z_]+)"\)', body)),
                         {"state", "recovered", "failed", "neither"}, "never the day, never a conversation")


if __name__ == "__main__":
    unittest.main()
