r"""The decisions the window makes about a record, and about a repair.

Both were rows in `docs/FEATURE_MATRIX.md` whose evidence was that somebody had read the
C#. They are decisions rather than drawing: which buttons a record is offered, and which of
five things a repair did. Nothing executed either, so a rule inverted in an edit would have
produced a window that silently never offers Retry now - which a person reads as the
product being stuck, not as a bug - or a repair that reports success for a setup that
rejected its arguments.

The real compiled window is loaded and its real methods are called through reflection,
with synthetic records and, for the repair, real child processes standing in for setup.
"""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
import guiscan

ROOT = Path(__file__).resolve().parents[1]
CSC = Path(os.environ.get("WINDIR", r"C:\Windows")) / "Microsoft.NET" / "Framework64" / "v4.0.30319" / "csc.exe"
POWERSHELL = (Path(os.environ.get("SystemRoot", r"C:\Windows")) / "System32"
              / "WindowsPowerShell" / "v1.0" / "powershell.exe")

# `now` for every case, so "the reset is ahead" and "the reset has passed" are decidable.
NOW = 1000000.0

# name -> (record, whether Retry now is offered, whether attempts can be given back)
RECORDS = {
    # Waiting on a usage reset that has already passed: the case Retry now is for.
    "reset_passed":      ({"code": "waiting_reset", "reset_at": NOW - 60}, True, False),
    # Still ahead, of a usage limit: v0.6.19 (issue #50) Retry now reads usage once there, so it is offered - the
    # click is how a limit that lifted early goes on (the owner, 2026-10-24: beta.2's Retry now could not be clicked).
    "reset_ahead":       ({"code": "waiting_reset", "category": "usage_limit", "reset_at": NOW + 600}, True, False),
    # A reset still ahead of anything else Retry now cannot move, and a button that does nothing is worse than none.
    "reset_ahead_other": ({"code": "waiting_reset", "reset_at": NOW + 600}, False, False),
    # Where the reason it waits is already in view, a reset ahead offers nothing more: paused, the conversation off,
    # held for a person, or a postponement of the person's own still ahead (which Retry now never shortens).
    "reset_ahead_paused": ({"code": "waiting_reset", "category": "usage_limit", "reset_at": NOW + 600,
                            "overlays": ["paused"]}, False, False),
    "reset_ahead_off":   ({"code": "waiting_reset", "category": "usage_limit", "reset_at": NOW + 600,
                           "overlays": ["thread_disabled"]}, False, False),
    "reset_ahead_held":  ({"code": "waiting_reset", "category": "usage_limit", "reset_at": NOW + 600,
                           "overlays": ["held"], "hold": "ask"}, False, False),
    "reset_ahead_postponed": ({"code": "waiting_reset", "category": "usage_limit", "reset_at": NOW + 600,
                               "not_before": NOW + 900}, False, False),
    "reset_unknown":     ({"code": "waiting_usage"}, True, False),
    "waiting_thread":    ({"code": "waiting_thread"}, True, False),
    "scheduled":         ({"code": "scheduled"}, True, False),
    "failed_retryable":  ({"code": "failed_retryable"}, True, False),
    # Consent, in both its forms. Retry now is a request to re-evaluate, never a way past
    # a pause or a conversation somebody switched off.
    "paused":            ({"code": "scheduled", "overlays": ["paused"]}, False, False),
    "thread_off":        ({"code": "scheduled", "overlays": ["thread_disabled"]}, False, False),
    "paused_and_off":    ({"code": "scheduled", "overlays": ["paused", "thread_disabled"]}, False, False),
    # A cancellation is authoritative; nothing is offered that would undo it.
    "cancelled":         ({"code": "scheduled", "cancel_requested": True}, False, False),
    "cancelled_exhausted": ({"code": "exhausted", "cancel_requested": True,
                             "budget_resets_left": 3}, False, False),
    # Not waiting on anything.
    "running":           ({"code": "running"}, False, False),
    "recovered":         ({"code": "recovered"}, False, False),
    "sent_unverified":   ({"code": "sent_unverified"}, False, False),
    # Out of attempts, with resets left and without.
    "exhausted":         ({"code": "exhausted", "budget_resets_left": 2}, False, True),
    "exhausted_spent":   ({"code": "exhausted", "budget_resets_left": 0}, False, False),
    # v0.6.11: held for a person. Retry now would only find it held again.
    "held":              ({"code": "scheduled", "overlays": ["held"], "hold": "ask"}, False, False),
    # v0.6.11: a postponement, or an objection window, still ahead - which Retry now never shortens -
    # and one that has passed, which holds nothing back any more.
    "postponed":         ({"code": "scheduled", "not_before": NOW + 600}, False, False),
    "postponement_over": ({"code": "scheduled", "not_before": NOW - 60}, True, False),
    # A code nothing knows. Fail closed: offer nothing.
    "unknown_code":      ({"code": "something_new"}, False, False),
    "empty":             ({}, False, False),
}

# v0.6.11, a Pending row's own menu: name -> (Postpone offered, Let it continue offered). Postponing
# only holds a waiting task back further, so a pause or a conversation switched off does not stop it;
# only a held task can be let continue, and nothing cancelled or finished is offered either.
ROW_MENU = {
    "reset_passed": (True, False), "reset_ahead": (True, False), "scheduled": (True, False),
    "paused": (True, False), "thread_off": (True, False), "held": (True, True),
    "cancelled": (False, False), "running": (False, False), "recovered": (False, False),
    "exhausted": (False, False), "unknown_code": (False, False), "empty": (False, False),
}

# The Overview's pending list (v0.6.11): each row, and whether it counts as waiting. A task held for a
# person has no time (domain/public.eligible_at) and still waits; only a row in Codex is running.
COUNTED = (
    ({"code": "scheduled", "eligible_at": NOW - 5}, True),
    ({"code": "scheduled", "overlays": ["held"], "hold": "ask"}, True),
    ({"code": "waiting_reset", "eligible_at": NOW + 600}, True),
    ({"code": "submitted"}, False),
)

# name -> (what the fake setup prints, its exit code, what Repair must call it)
REPAIRS = {
    "done":              ("state: ok", 0, "done"),
    # 2 is "everything done, the watcher was not seen running yet" - but it is also what
    # setup exits with when it rejects an argument it does not know, such as --keep-state
    # on a copy older than this window. So a 2 counts only with the line setup prints when
    # it has finished its work.
    "done_not_yet_seen": ("state: starting", 2, "done"),
    "argument_rejected": ("unrecognized arguments: --keep-state", 2, "failed"),
    "failed":            ("something went wrong", 1, "failed"),
    "silent_failure":    ("", 1, "failed"),
}

PROBE = r"""
$ErrorActionPreference = 'Stop'
$assembly = [Reflection.Assembly]::LoadFile($env:CAR_EXE)
$form = $assembly.GetType('AntigravityAutoResume.SettingsForm', $true)
$flags = [Reflection.BindingFlags]'Static,NonPublic,Public'
$retry = $form.GetMethod('CanRetryNow', $flags)
$give = $form.GetMethod('CanGiveAttemptsBack', $flags)
$repair = $form.GetMethod('RunRepair', $flags)
$postpone = $form.GetMethod('CanPostpone', $flags)
$release = $form.GetMethod('CanRelease', $flags)
foreach ($pair in @(@('CanRetryNow', $retry), @('CanGiveAttemptsBack', $give), @('RunRepair', $repair),
                    @('CanPostpone', $postpone), @('CanRelease', $release))) {
    if (-not $pair[1]) { throw ('SettingsForm has no ' + $pair[0]) }
}
$work = [string]$env:CAR_WORK
$out = @{ retry = @{}; give = @{}; busy = @{}; repair = @{}; postpone = @{}; release = @{} }

# The window's own dictionary shape: string keys, object values.
function To-Row {
    param($source)
    $row = New-Object 'System.Collections.Generic.Dictionary[string,object]'
    foreach ($field in $source.PSObject.Properties) {
        $value = $field.Value
        # Cast every one: PowerShell hands back PSObject wrappers, and the window reads its
        # values with `is double` and `as List<object>`, both of which a wrapper fails. A
        # row of wrappers would answer "no" to every question and look like agreement.
        # Added through the method rather than the indexer: assigning through the indexer
        # can store PowerShell's PSObject wrapper, and the window reads its values with
        # `is double` and `as List<object>`, which a wrapper fails. A row of wrappers
        # answers "no" to every question, which looks like agreement and is not.
        if ($value -is [Array]) {
            $list = New-Object 'System.Collections.Generic.List[object]'
            foreach ($item in $value) { $list.Add([string]$item) }
            $row.Add([string]$field.Name, $list)
        } elseif ($value -is [bool]) {
            $row.Add([string]$field.Name, [bool]$value)
        } elseif ($value -is [string]) {
            $row.Add([string]$field.Name, [string]$value)
        } else {
            # Numbers arrive as the window's bridge delivers them: JSON numbers, doubles.
            $row.Add([string]$field.Name, [double]$value)
        }
    }
    return $row
}

foreach ($case in (ConvertFrom-Json $env:CAR_RECORDS).PSObject.Properties) {
    # Cast at the call: a function's return value is a PSObject wrapping the dictionary,
    # and reflection hands the wrapper to a Dictionary parameter.
    $row = [Collections.Generic.Dictionary[string,object]](To-Row $case.Value)
    $out.retry[$case.Name] = [bool]$retry.Invoke($null, [object[]]@($row, $true, [double]$env:CAR_NOW))
    $out.give[$case.Name] = [bool]$give.Invoke($null, [object[]]@($row, $true))
    # And with the window busy, which is what stops a second click acting on a row the
    # first click already changed.
    $out.busy[$case.Name] = [bool]$retry.Invoke($null, [object[]]@($row, $false, [double]$env:CAR_NOW)) -or
                            [bool]$give.Invoke($null, [object[]]@($row, $false)) -or
                            [bool]$postpone.Invoke($null, [object[]]@($row, $false)) -or
                            [bool]$release.Invoke($null, [object[]]@($row, $false))
    $out.postpone[$case.Name] = [bool]$postpone.Invoke($null, [object[]]@($row, $true))
    $out.release[$case.Name] = [bool]$release.Invoke($null, [object[]]@($row, $true))
}
# No record selected at all.
$out.retry['null'] = [bool]$retry.Invoke($null, [object[]]@($null, $true, [double]$env:CAR_NOW))
$out.give['null'] = [bool]$give.Invoke($null, [object[]]@($null, $true))

# Repair, against real child processes. python is a script that prints and exits; setup is
# the argument it is handed, which this window quotes and passes through.
$python = [string](Join-Path $work 'fake-python.cmd')
foreach ($case in (ConvertFrom-Json $env:CAR_REPAIRS).PSObject.Properties) {
    $lines = @('@echo off', '>"%~dp0repair-arguments.txt" echo %*')
    foreach ($line in ($case.Value[0] -split "`n")) {
        if ($line.Length) { $lines += ('echo ' + $line) }
    }
    $lines += ('exit /b ' + $case.Value[1])
    [IO.File]::WriteAllText($python, ($lines -join "`r`n"), (New-Object Text.ASCIIEncoding))
    $setup = [string](Join-Path $work 'plugin_setup.py')
    [IO.File]::WriteAllText($setup, '# stands in for setup', (New-Object Text.ASCIIEncoding))
    $arguments = [object[]]@($work, $python, $setup, $null, $null)
    $null = $repair.Invoke($null, $arguments)
    $out.repair[$case.Name] = $arguments[3]
}
$out.repairArguments = [IO.File]::ReadAllText((Join-Path $work 'repair-arguments.txt'))

# Nothing to run: this installation is missing the files setup is made of.
$arguments = [object[]]@($work, [string](Join-Path $work 'absent.exe'),
                         [string](Join-Path $work 'plugin_setup.py'), $null, $null)
$null = $repair.Invoke($null, $arguments)
$out.repair['incomplete'] = $arguments[3]

# The installer's own lock is already held by somebody else.
#
# By another process, which is what an installer is. A named mutex is reentrant for the
# thread that owns it, so taking it here and then calling into the window on this same
# thread would be granted again and the case would quietly not be tested.
$holder = Start-Process -PassThru -WindowStyle Hidden -FilePath 'powershell.exe' -ArgumentList @(
    '-NoProfile', '-NonInteractive', '-Command',
    "`$m = New-Object System.Threading.Mutex(`$false, 'Local\AntigravityAutoResume.Install'); " +
    "[void]`$m.WaitOne(0); Start-Sleep -Seconds 30")
try {
    # Ready when this thread can no longer take it.
    $ready = $false
    for ($i = 0; $i -lt 100 -and -not $ready; $i++) {
        Start-Sleep -Milliseconds 100
        $probeGate = New-Object System.Threading.Mutex($false, 'Local\AntigravityAutoResume.Install')
        $got = $false
        try { $got = $probeGate.WaitOne(0) } catch [System.Threading.AbandonedMutexException] { $got = $true }
        if ($got) { $probeGate.ReleaseMutex() } else { $ready = $true }
        $probeGate.Dispose()
    }
    if (-not $ready) { throw 'the holder process never took the installer lock' }
    $lines = @('@echo off', 'echo state: ok', 'exit /b 0')
    [IO.File]::WriteAllText($python, ($lines -join "`r`n"), (New-Object Text.ASCIIEncoding))
    $arguments = [object[]]@($work, $python, [string](Join-Path $work 'plugin_setup.py'), $null, $null)
    $null = $repair.Invoke($null, $arguments)
    $out.repair['busy'] = $arguments[3]
} finally { $holder | Stop-Process -Force -ErrorAction SilentlyContinue }

# A part of the snapshot that came back as an error, and the two labels that result.
$unreadable = $form.GetMethod('Unreadable', $flags)
$show = $form.GetMethod('ShowUnreadable', $flags)
if (-not $unreadable -or -not $show) { throw 'SettingsForm has no Unreadable/ShowUnreadable' }
$out.parts = @{}
foreach ($case in @(
        @('nothing_failed', @()),
        @('pending_failed', @('pending_error')),
        @('history_failed', @('history_error')),
        @('both_failed', @('pending_error', 'history_error')))) {
    [Collections.Generic.Dictionary[string,object]]$reply =
        New-Object 'System.Collections.Generic.Dictionary[string,object]'
    $reply.Add('ok', $true)
    foreach ($key in $case[1]) { $reply.Add([string]$key, 'store is unreadable') }
    $out.parts[$case[0]] = @{
        pending = [bool]$unreadable.Invoke($null, [object[]]@($reply, 'pending'))
        history = [bool]$unreadable.Invoke($null, [object[]]@($reply, 'history'))
    }
}
$out.parts['no_reply'] = @{
    pending = [bool]$unreadable.Invoke($null, [object[]]@($null, 'pending'))
    history = [bool]$unreadable.Invoke($null, [object[]]@($null, 'history'))
}

# A successful budget reset must retain its explanatory note; the generic Send
# handler previously discarded it. Call the real formatter without opening a form.
$notice = $form.GetMethod('BudgetResetNotice', $flags)
$out.reset_notice = @{}
foreach ($case in @(@('restored', $true, $false), @('thread_off', $true, $true), @('failed', $false, $true))) {
    [Collections.Generic.Dictionary[string,object]]$reply = New-Object 'System.Collections.Generic.Dictionary[string,object]'
    [Collections.Generic.Dictionary[string,object]]$result = New-Object 'System.Collections.Generic.Dictionary[string,object]'
    $reply.Add('ok', [bool]$case[1])
    if ($case[2]) { $result.Add('note', 'automatic recovery is off for this conversation') }
    $reply.Add('result', $result)
    $out.reset_notice[$case[0]] = $notice.Invoke($null, [object[]]@($reply, 'Attempts restored. Nothing was sent.', 'Switch this conversation on before recovery can run.'))
}

# And what it actually puts on screen. Real controls, not a form: what matters is the
# text, and that the list is emptied rather than left showing rows nothing is refreshing.
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.ListView]$list = New-Object System.Windows.Forms.ListView
$item = New-Object System.Windows.Forms.ListViewItem('a row from before')
[void]$list.Items.Add($item)
[System.Windows.Forms.Label]$label = New-Object System.Windows.Forms.Label
$label.Text = 'Nothing is waiting'
$label.Visible = $false
$null = $show.Invoke($null, [object[]]@($list, $label, 'This cannot be read right now'))
$out.shown = @{
    rows = $list.Items.Count
    text = $label.Text
    visible = [bool]$label.Visible
}
$list.Dispose()
$label.Dispose()

# The Overview's counts (v0.6.11): waiting by a row's code, so a task held for a person, which has
# no time, is still waiting and never "running in Codex".
$counts = $form.GetMethod('PendingCounts', $flags)
if (-not $counts) { throw 'SettingsForm has no PendingCounts' }
[System.Collections.Generic.List[object]]$pending = New-Object 'System.Collections.Generic.List[object]'
foreach ($source in (ConvertFrom-Json $env:CAR_COUNTS)) {
    $pending.Add([Collections.Generic.Dictionary[string,object]](To-Row $source))
}
# One argument, the list itself: an array literal would hand it over wrapped, or unrolled.
$arguments = New-Object 'object[]' 1
$arguments[0] = $pending
$out.counts = @($counts.Invoke($null, $arguments) | ForEach-Object { [double]$_ })

$out | ConvertTo-Json -Depth 5 -Compress
"""


@unittest.skipUnless(CSC.is_file() and POWERSHELL.is_file(),
                     "needs the in-box compiler and PowerShell")
class DecisionTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        work = Path(cls.folder.name)
        exe = work / "AntigravityAutoResumeSettings.exe"
        subprocess.run([str(CSC), "/nologo", "/target:winexe", "/platform:x64",
                        "/out:" + str(exe), "/reference:System.dll",
                        "/reference:System.Drawing.dll", "/reference:System.Windows.Forms.dll",
                        *[str(path) for path in guiscan.sources()]],
                       check=True, capture_output=True, timeout=300)
        probe = work / "probe.ps1"
        probe.write_text(PROBE, encoding="utf-8")
        result = subprocess.run(
            [str(POWERSHELL), "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass",
             "-File", str(probe)],
            capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=900,
            env=dict(os.environ, CAR_EXE=str(exe), CAR_WORK=str(work), CAR_NOW=str(NOW),
                     CAR_RECORDS=json.dumps({name: record
                                             for name, (record, _, _) in RECORDS.items()}),
                     CAR_REPAIRS=json.dumps({name: [printed, code]
                                             for name, (printed, code, _) in REPAIRS.items()}),
                     CAR_COUNTS=json.dumps([row for row, _ in COUNTED])))
        cls.result = result
        cls.answer = json.loads(result.stdout) if result.returncode == 0 and result.stdout.strip() else {}

    @classmethod
    def tearDownClass(cls):
        cls.folder.cleanup()

    def setUp(self):
        if not self.answer:
            self.fail("the probe did not run: " + (self.result.stderr or self.result.stdout)[-2000:])

    def test_retry_now_is_offered_where_it_would_do_something(self):
        for name, (_, retry, _) in sorted(RECORDS.items()):
            with self.subTest(name):
                self.assertEqual(self.answer["retry"][name], retry)

    def test_attempts_can_be_given_back_only_where_that_could_succeed(self):
        for name, (_, _, give) in sorted(RECORDS.items()):
            with self.subTest(name):
                self.assertEqual(self.answer["give"][name], give)

    def test_a_row_menu_offers_postpone_and_continue_only_where_they_could_succeed(self):
        for name, (postpone, release) in sorted(ROW_MENU.items()):
            with self.subTest(name):
                self.assertEqual((self.answer["postpone"][name], self.answer["release"][name]), (postpone, release))

    def test_nothing_is_offered_while_the_window_is_busy(self):
        """A second click on a button whose first click has not been answered is how a
        person acts twice, or on the row that happened to be selected by then."""
        for name in sorted(RECORDS):
            with self.subTest(name):
                self.assertFalse(self.answer["busy"][name])

    def test_the_overview_counts_a_held_task_as_waiting(self):
        """It counted a row with no time as running in Codex; a held task has none (v0.6.11)."""
        waiting = sum(1 for _, counted in COUNTED if counted)
        self.assertEqual(self.answer["counts"], [waiting, len(COUNTED) - waiting, NOW - 5])

    def test_nothing_is_offered_with_no_record_selected(self):
        self.assertFalse(self.answer["retry"]["null"])
        self.assertFalse(self.answer["give"]["null"])

    def test_repair_says_which_of_the_five_things_happened(self):
        for name, (_, _, outcome) in sorted(REPAIRS.items()):
            with self.subTest(name):
                self.assertEqual(self.answer["repair"][name], outcome)

    def test_repair_puts_the_antigravity_plugin_back_and_keeps_the_choices(self):
        """The installer's repair passes both; without the second a missing plugin stayed missing."""
        self.assertEqual(self.answer["repairArguments"].split()[-3:],
                         ["setup", "--keep-state", "--repair-antigravity-plugin"])

    def test_a_missing_setup_is_an_incomplete_installation_not_a_failure(self):
        """"Setup did not finish" describes the wrong problem: there was nothing to run."""
        self.assertEqual(self.answer["repair"]["incomplete"], "incomplete")

    def test_an_installer_already_running_is_its_own_answer(self):
        """Two processes rewriting the same registrations at once is the one case the
        installer's lock exists for, and "try again shortly" is a different sentence from
        "it failed"."""
        self.assertEqual(self.answer["repair"]["busy"], "busy")


    def test_a_part_that_failed_is_the_only_part_marked_unreadable(self):
        """Each part of the Overview is read on its own, so one failing must not cost the
        others - and must not be reported as the others being empty."""
        self.assertEqual(self.answer["parts"]["nothing_failed"], {"pending": False, "history": False})
        self.assertEqual(self.answer["parts"]["pending_failed"], {"pending": True, "history": False})
        self.assertEqual(self.answer["parts"]["history_failed"], {"pending": False, "history": True})
        self.assertEqual(self.answer["parts"]["both_failed"], {"pending": True, "history": True})

    def test_no_reply_at_all_is_not_a_part_that_failed(self):
        """No snapshot is the whole window's problem, handled by `MarkUnavailable`, and
        not a report that two particular parts came back as errors."""
        self.assertEqual(self.answer["parts"]["no_reply"], {"pending": False, "history": False})

    def test_an_unreadable_list_says_so_and_shows_no_stale_rows(self):
        """The wrong answer here is "Nothing is waiting" over a list nobody could read:
        recoveries may well be waiting, and an older watcher may still be sending them."""
        shown = self.answer["shown"]
        self.assertEqual(shown["rows"], 0, "rows nothing is refreshing were left on screen")
        self.assertEqual(shown["text"], "This cannot be read right now")
        self.assertNotIn("Nothing", shown["text"])
        self.assertTrue(shown["visible"])

    def test_a_budget_reset_explains_when_the_conversation_is_still_off(self):
        self.assertEqual(self.answer["reset_notice"]["thread_off"],
                         "Attempts restored. Nothing was sent.\r\n\r\n"
                         "Switch this conversation on before recovery can run.")
        self.assertEqual(self.answer["reset_notice"]["restored"], "Attempts restored. Nothing was sent.")
        self.assertIsNone(self.answer["reset_notice"]["failed"])

if __name__ == "__main__":
    unittest.main()
