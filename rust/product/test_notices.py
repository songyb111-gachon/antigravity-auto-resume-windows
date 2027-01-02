"""Check the release notices and only the extracted installer file operations."""
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import notices

sys.path.insert(0, str(notices.RUST / "crates/aar-bin/tests"))
import archive
import upgrade


def verify(content, crates):
    rows = content.decode("utf8").splitlines()
    for (name, version), expression in crates.items():
        label = f"{name} {version} | {expression} | {notices.CHOICES[expression]}"
        if rows.count(label) != 1:
            raise ValueError("missing or duplicate notice for " + name)


class Notices(unittest.TestCase):
    def setUp(self):
        [self.archive] = (notices.RUST / "target/standard-release/dist").glob("*.zip")
        with zipfile.ZipFile(self.archive) as z:
            self.body = z.read(notices.ENTRY)

    def test_inventory(self):
        crates = notices.packages()
        verify(self.body, crates)
        with self.assertRaisesRegex(ValueError, "unlisted"):
            verify(self.body, {**crates, ("unlisted", "1.0.0"): "MIT"})
        self.assertIn(b"Rust standard library", self.body)
        self.assertIn(b"SQLite", self.body)
        self.assertEqual(self.body.count(b"UNICODE LICENSE V3"), 1)
        self.assertNotIn(str(notices.RUST).encode(), self.body)
        self.assertNotIn(b":\\Users\\", self.body)
        self.assertFalse({"cc", "syn", "serde_derive", "unicode-ident"} & {key[0] for key in crates})

    def test_unreviewed_license(self):
        roots = notices.WORKSPACES["Cargo.toml"]
        rows = [{"name": name, "version": "1", "source": None,
                 "manifest_path": str(notices.RUST / "Cargo.toml")} for name in roots]
        rows.append({"name": "unlisted", "version": "1", "license": "Unknown",
                     "source": "registry+https://github.com/rust-lang/crates.io-index"})
        graph = json.dumps({"packages": rows}).encode()
        tree = "\n".join(row["name"] + " v1" for row in rows).encode()
        with (patch.object(notices, "WORKSPACES", {"Cargo.toml": roots}),
              patch.object(notices, "cargo", side_effect=[graph, tree])):
            with self.assertRaisesRegex(ValueError, "unreviewed license for unlisted"):
                notices.packages()

    def test_license_is_required(self):
        with tempfile.TemporaryDirectory(dir=notices.SCRATCH) as temp:
            directory = Path(temp)
            sums = {"LICENSE": hashlib.sha256(b"expected").hexdigest()}
            (directory / ".cargo-checksum.json").write_bytes(json.dumps({"files": sums}).encode())
            with self.assertRaises(FileNotFoundError):
                notices.read(directory, {"license"})
            (directory / "LICENSE").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "damaged"):
                notices.read(directory, {"license"})

    def test_published_handover(self):
        # archive.published also simulates a version bump. Ask its tagged
        # functions directly so they inspect the unmodified release bytes.
        source = archive.tagged("scripts/bootstrap.ps1").decode("utf-8-sig")
        checks = archive.functions(source, "Read-SetupHandover", "Test-Archive",
                                   "Resolve-SetupProgram", "Get-Edition")
        with tempfile.TemporaryDirectory(dir=notices.SCRATCH) as temp:
            work = Path(temp)
            shutil.copyfile(self.archive, work / "release.zip")
            archive.powershell(work, "\n".join([*checks, r"""
$zip = Join-Path $PSScriptRoot 'release.zip'
$tree = Join-Path $PSScriptRoot 'tree'
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($zip, $tree)
$manifest = Join-Path $tree 'payload/app/plugin/plugin.json'
$version = (Get-Content -LiteralPath $manifest -Raw -Encoding UTF8 | ConvertFrom-Json).version
$hand = Read-SetupHandover $zip $version standard
if (-not $hand.Python) { throw 'Skipped published archive gate' }
Test-Archive $zip $version standard
$null = Resolve-SetupProgram $tree $hand.Setup
if ((Get-Edition (Join-Path $tree 'payload/app/src')) -cne 'standard') { throw 'Edition changed' }
"""]))

    def test_replace_app(self):
        # The same copy, finish and full inventory checks as upgrade.py.
        # No plugin or engine process is needed to exercise app replacement.
        with tempfile.TemporaryDirectory(dir=notices.SCRATCH) as temp:
            root = Path(temp) / "standard"
            with zipfile.ZipFile(self.archive) as z:
                z.extractall(root / "native")
            upgrade.legacy(root, "standard")
            home = root / "installed product"
            shutil.copytree(root / "legacy/payload", home)
            upgrade.put(home / "uninstall/install.ps1", (root / "legacy/install/install.ps1").read_bytes())
            upgrade.put(home / "watcher-launcher.py", b"# old launcher")
            upgrade.data(home, False)
            for native in (True, False):
                actions = []
                upgrade.files(root, native, "copy", lambda _, action, key: actions.append(action))
                self.assertEqual(actions, ["publish"] if native else [])
                if not native:
                    # The old setup's launcher copy is outside the extracted PowerShell steps.
                    shutil.copyfile(home / "app/scripts/watcher_launcher.py", home / "watcher-launcher.py")
                upgrade.files(root, native, "finish")
                upgrade.installed(root, native)
                path = home / "app" / Path(notices.ENTRY).name
                if native:
                    self.assertEqual(path.read_bytes(), self.body)
                else:
                    self.assertFalse(list(home.rglob(path.name)))


if __name__ == "__main__":
    unittest.main()
