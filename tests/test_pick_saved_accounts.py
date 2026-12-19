"""The version picker cannot request the unported saved-account operation."""
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[1]
BOOTSTRAP = (ROOT / "scripts" / "bootstrap.ps1").read_text(encoding="utf-8")
VERSIONS = (ROOT / "gui" / "DashboardVersions.cs").read_text(encoding="utf-8")
FLOW = (ROOT / "gui" / "InstallerFlow.cs").read_text(encoding="utf-8")


class BootstrapTests(unittest.TestCase):
    def test_there_is_no_parameter_or_forwarding_rule(self):
        self.assertNotIn("DeleteSavedAccounts", BOOTSTRAP)
        self.assertNotIn("DeleteAccountsSince", BOOTSTRAP)
        self.assertIn("if ($plan.Verdict -eq 'change')", BOOTSTRAP)
        self.assertIn("$handed += '-AllowEditionChange'", BOOTSTRAP)


class FlowTests(unittest.TestCase):
    def test_the_flow_has_only_the_edition_confirmation(self):
        self.assertNotIn("OffersAccountDeletion", FLOW)
        self.assertNotIn("SavedAccountsAt", FLOW)
        self.assertIn('switches.Add("-AllowEditionChange")', FLOW)


class SourceTests(unittest.TestCase):
    def test_the_confirmation_does_not_offer_account_deletion(self):
        self.assertNotIn("installer.options.saved_accounts", VERSIONS)
        self.assertNotIn("installer.options.delete_saved_accounts", VERSIONS)
        self.assertIn('S("action.install", "Install"), S("action.not_now", "Not now"));', VERSIONS)

    def test_the_pick_does_not_forward_account_deletion(self):
        self.assertNotIn("DeleteSavedAccounts", VERSIONS)
        self.assertNotIn("pickDeletesAccounts", VERSIONS)
        self.assertIn('"-Pick "', VERSIONS)
