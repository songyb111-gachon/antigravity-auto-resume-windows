"""Edition changes and uninstalls have no saved-account operation.

Account switching has not been ported. Its old installer controls must be
absent, while the normal edition confirmation and state retention remain.
The scratch transition itself is exercised by test_edition_installer.
"""
import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]


def source(path):
    return (ROOT / path).read_text(encoding="utf-8")


class ScriptTests(unittest.TestCase):
    def test_there_is_no_account_deletion_switch_or_forwarding(self):
        installer = source("build/install/install.ps1")
        self.assertNotIn("DeleteSavedAccounts", installer)
        self.assertNotIn("Remove-SavedAccounts", installer)
        self.assertIn("AllowEditionChange", installer)

    def test_uninstall_purges_only_owned_settings_and_logs(self):
        installer = source("build/install/install.ps1")
        self.assertIn("foreach ($dir in @((Join-Path $OwnedHome 'config'), (Join-Path $OwnedHome 'logs')))", installer)
        self.assertNotIn("Join-Path $OwnedHome 'accounts'", installer)
        self.assertNotIn("accounts you saved for switching", installer)


class ScratchTransitionTests(unittest.TestCase):
    def fixture(self, installed, target):
        # Reuse the installer's actual region, isolated from watcher and registry.
        from test_edition_installer import EditionChangeTests, POWERSHELL
        self.assertTrue(POWERSHELL.is_file())
        case = EditionChangeTests()
        case.setUp()
        self.addCleanup(case.doCleanups)
        case.given(installed, target)
        return case

    def test_an_unowned_folder_survives_every_edition_transition(self):
        for installed, target in (("advanced", "standard"), ("standard", "advanced"),
                                  ("standard", "standard"), ("advanced", "advanced")):
            with self.subTest(installed=installed, target=target):
                case = self.fixture(installed, target)
                folder = case.home / "accounts"
                folder.mkdir()
                note = folder / "unrelated.txt"
                note.write_text("the person's file", encoding="utf-8")
                code, said, _ = case.run_region(allow=True)
                self.assertEqual(code, 0, said)
                self.assertEqual(note.read_text(encoding="utf-8"), "the person's file")

    def test_the_standard_installation_does_not_create_an_accounts_folder(self):
        case = self.fixture(None, "standard")
        code, said, _ = case.run_region()
        self.assertEqual(code, 0, said)
        self.assertFalse((case.home / "accounts").exists())

    def test_a_refused_edition_change_leaves_an_unowned_folder_untouched(self):
        case = self.fixture("advanced", "standard")
        folder = case.home / "accounts"
        folder.mkdir()
        note = folder / "unrelated.txt"
        note.write_text("the person's file", encoding="utf-8")
        code, said, _ = case.run_region()
        self.assertEqual(code, 14, said)
        self.assertEqual(note.read_text(encoding="utf-8"), "the person's file")


class FlowTests(unittest.TestCase):
    def test_no_account_state_or_switch_is_exposed(self):
        for path in ("gui/InstallerFlow.cs", "build/setup/SetupWindow.cs", "gui/SettingsRemove.cs"):
            with self.subTest(path):
                text = source(path)
                for name in ("SavedAccountsThere", "SavedAccountsAt", "DeleteSavedAccounts", "OffersAccountDeletion"):
                    self.assertNotIn(name, text)


class WindowTests(unittest.TestCase):
    def test_the_edition_confirmation_has_no_account_controls(self):
        window = source("gui/InstallerWindow.cs")
        self.assertIn('"installer.options.edition_confirm"', window)
        self.assertIn('"installer.options.to_advanced"', window)
        self.assertIn('"installer.options.to_standard"', window)
        self.assertNotIn('"installer.options.saved_accounts"', window)
        self.assertNotIn('"installer.options.delete_saved_accounts"', window)

    def test_the_uninstall_confirmation_has_no_account_controls(self):
        window = source("gui/InstallerWindow.cs")
        self.assertIn('"installer.uninstall.purge"', window)
        self.assertNotIn('"installer.uninstall.saved_accounts"', window)

class WordsTests(unittest.TestCase):
    def test_the_existing_catalogs_are_still_complete(self):
        # The catalog shape is retained for the existing strings endpoint.
        keys = ("installer.options.saved_accounts", "installer.options.delete_saved_accounts")
        catalogs = sorted((ROOT / "src/antigravity_auto_resume/locales").glob("*.json"))
        self.assertEqual(len(catalogs), 22)
        english = json.loads(source("src/antigravity_auto_resume/locales/en.json"))
        for catalog in catalogs:
            words = json.loads(catalog.read_text(encoding="utf-8"))
            for key in keys:
                with self.subTest(locale=catalog.stem, key=key):
                    self.assertTrue(words[key].strip())
                    self.assertNotIn("Codex", words[key])
                    self.assertNotIn("{", words[key])
                    if catalog.stem != "en":
                        self.assertNotEqual(words[key], english[key])

    def test_the_documents_describe_the_unoffered_account_switching(self):
        for path in ("docs/SECURITY.md", "docs/PRIVACY.md"):
            with self.subTest(path):
                text = source(path)
                self.assertIn("Account switching is still outside the offered edition.", text)
                self.assertIn("accounts folder alone", " ".join(text.split()))
