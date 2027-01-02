"""The Rust workflow covers every workspace member with one blocking test part."""
from collections import Counter
from pathlib import Path
import re
import tomllib
import unittest

ROOT = Path(__file__).resolve().parents[1]
RUST = ROOT / "rust"
WORKFLOW = ROOT / ".github/workflows/rust.yml"


def running(source):
    return "\n".join(line for line in source.splitlines()
                     if not line.lstrip().startswith("#"))


def members():
    workspace = tomllib.loads((RUST / "Cargo.toml").read_text("utf-8"))["workspace"]
    manifests = {path / "Cargo.toml" for pattern in workspace["members"]
                 for path in RUST.glob(pattern) if (path / "Cargo.toml").is_file()}
    excluded = {path / "Cargo.toml" for pattern in workspace.get("exclude", [])
                for path in RUST.glob(pattern)}
    return Counter(tomllib.loads(path.read_text("utf-8"))["package"]["name"]
                   for path in manifests - excluded)


def parts(source):
    return re.findall(r'(?m)^          - part: ([\w-]+)\n'
                      r'            packages: "([^"]*)"', running(source))


class RustWorkflowTests(unittest.TestCase):
    def setUp(self):
        self.source = running(WORKFLOW.read_text("utf-8"))

    def step(self, name):
        match = re.search(r"(?m)^      - name: " + re.escape(name) + r"\n"
                          r"([\s\S]*?)(?=^      - |\Z)", self.source)
        self.assertIsNotNone(match, name)
        return match[1]

    def test_release_verification(self):
        release = self.source.split("\n  release-check:\n")[1].split("\n  live-setup:\n")[0]
        for word in ("workflow_dispatch", "inputs.release_check", "github.event.before",
                     "git --no-optional-locks diff --quiet --no-renames", "rust/product/**",
                     "rust/crates/*/build.rs", "rust/crates/*/src/**", "rust/base/src/**",
                     "rust/Cargo.lock", "rust/base/src/rust/Cargo.lock",
                     ".github/workflows/rust.yml", "needs.release-paths.outputs.required == 'true'"):
            self.assertIn(word, self.source)
        for word in ("timeout-minutes: 90", "persist-credentials: false", "fetch-depth: 0",
                     "cargo fetch --locked --manifest-path base/src/rust/Cargo.toml",
                     "python -B product/release.py --edition standard",
                     "python -B product/test_release.py --rebuild target/b",
                     "python -B product/test_release.py --compare target/b/rust/target/standard-release/dist",
                     "python -B product/test_notices.py", "actions/upload-artifact@", "retention-days: 7",
                     "if-no-files-found: error", "path: rust/target/standard-release/dist/"):
            self.assertIn(word, release)
        self.assertNotIn("continue-on-error", release)
        self.assertNotIn("actions/cache/save", release)
        self.assertIn("CARGO_HOME=$env:RUNNER_TEMP/aar-cargo", release)
        self.assertIn("scratch/$key", release)
        self.assertIn("type: boolean", self.source)
        self.assertIn("default: false", self.source)
        self.assertIn("github.event_name == 'workflow_dispatch' && inputs.release_check", self.source)
        self.assertIn('echo "run=$run" >> "$GITHUB_OUTPUT"', self.source)

    def test_live_setup(self):
        self.assertIn("python -B product/test_live_setup.py", self.step("Check live setup guard"))
        job = self.source.split("\n  live-setup:\n")[1]
        for text in ("needs: release-check", "if: needs.release-check.result == 'success'",
                     "runs-on: windows-latest", "timeout-minutes: 40", "persist-credentials: false",
                     "actions/download-artifact@", "name: standard-verification", "path: rust/target/built",
                     "working-directory: rust", "if: failure()", "actions/upload-artifact@",
                     "path: rust/target/live-setup/", "retention-days: 7"):
            self.assertIn(text, job)
        self.assertNotIn("GITHUB_TOKEN", job)
        self.assertNotIn("Isolate", job)
        self.assertNotIn("continue-on-error", job)
        self.assertNotRegex(job, r"(?i)expand-archive|extractall|RUNNER_ENVIRONMENT\s*[:=]|GITHUB_ACTIONS\s*[:=]")
        # Google's own installer, by its digest, unpacked and never started.
        desktop = self.step("Unpack Google's signed desktop program")
        for text in ("https://storage.googleapis.com/antigravity-public/", "Get-FileHash -Algorithm SHA256",
                     "-ne\n              '51FB9863B2837C00D2D2C636AF2FA8D2EA643C8157FBBB4D0095CB8B27864210') { throw",
                     "7z e $file", "-otarget/desktop-fixture", "Get-AuthenticodeSignature"):
            self.assertIn(text, desktop)
        self.assertNotRegex(desktop, r"Start-Process|& ")
        self.assertLess(job.index(desktop), job.index("product/live_setup.py --archive"))
        ordered = ("../scripts/release.json", "$release.sha256.'0.1.4'",
                   "https://github.com/$env:GITHUB_REPOSITORY/releases/download/v0.1.4/",
                   "if ($pin -notmatch '^[0-9a-f]{64}$')", "} else {", "Invoke-WebRequest",
                   "Get-FileHash -Algorithm SHA256 -LiteralPath $published", ".Hash -ne $pin",
                   "throw 'Published Standard v0.1.4 SHA-256 mismatch'",
                   "python -B product/live_setup.py --archive $zip.FullName "
                   "--setup $exe.FullName --published $published", "throw 'Missing Standard v0.1.4 pin'",
                   "if ($LASTEXITCODE -ne 0) { throw 'Live setup failed or refused the account' }")
        for text in ordered:
            self.assertIn(text, job)
            job = job.split(text, 1)[1]

    def test_triggers(self):
        self.assertRegex(self.source, r'(?m)^    branches: \[dev, "wip/rust\*"\]$')
        self.assertIn('  pull_request:\n    paths:\n      - "rust/**"', self.source)
        for trigger in ("workflow_dispatch", "workflow_call"):
            self.assertRegex(self.source, rf"(?m)^  {trigger}:$")
        for path in ("src/**", "advanced/**", "scripts/**", "antigravity-plugin/**",
                     "tests/**", ".github/workflows/rust.yml", ".gitattributes"):
            self.assertIn(f'- "{path}"', self.source)

    def test_permissions_and_actions(self):
        self.assertEqual(re.findall(r"(?m)^[ \t]*permissions:.*$", self.source),
                         ["permissions:"])
        self.assertRegex(self.source, r"(?m)^permissions:\n  contents: read$")
        self.assertNotRegex(self.source, r"(?m)^\s*[\w-]+:\s*write\s*$")
        self.assertNotIn("secrets.", self.source)
        refs = re.findall(r"(?m)^\s*(?:- )?uses: ([^\s#]+)", self.source)
        self.assertTrue(refs)
        for ref in refs:
            self.assertRegex(ref, r"^actions/(checkout|setup-python|download-artifact|upload-artifact|cache/(restore|save))@[0-9a-f]{40}$")
        self.assertEqual(self.source.count("persist-credentials: false"), 4)
        self.assertIn("ref: ${{ inputs.ref || github.sha }}", self.source)
        self.assertIn("fetch-depth: 0", self.source)

    def test_contexts_exist_where_they_are_read(self):
        """GitHub refuses the whole file, before any job, over a context a key does not have. `env:` of the file and of
        a job are read before there is a runner (docs: contexts, "Context availability")."""
        common = {"github", "inputs", "vars", "secrets"}
        for path in sorted(WORKFLOW.parent.glob("*.yml")):
            source = running(path.read_text("utf-8"))
            for indent, allowed in (("", common), ("    ", common | {"needs", "strategy", "matrix"})):
                for block in re.findall(rf"(?m)^{indent}env:\n((?:{indent}  .*\n)+)", source):
                    for said in re.findall(r"\$\{\{(.*?)\}\}", block):
                        said = re.sub(r"'[^']*'", "", said)
                        for name in re.findall(r"(?<![.\w-])([a-z]+)\.", said):
                            with self.subTest(path.name, said=said.strip()):
                                self.assertIn(name, allowed)

    def test_every_member_runs_once(self):
        rows = parts(self.source)
        self.assertEqual(len(rows), len(set(name for name, _ in rows)))
        actual = Counter()
        for name, packages in rows:
            args = packages.split()
            self.assertEqual(args[::2], ["-p"] * (len(args) // 2), name)
            actual.update(args[1::2])
        self.assertEqual(actual, members())
        self.assertTrue(actual, "the workspace has no named crates")
        self.assertIn("fail-fast: false", self.source)
        self.assertIn("runs-on: windows-latest", self.source)
        self.assertEqual({name for name, args in rows if not args}, {"quality", "core"})
        product = self.step("Product tests")
        self.assertIn("if: matrix.packages != ''", product)
        self.assertIn("cargo test --locked --offline -j 3 --no-fail-fast @selected", product)
        self.assertIn("PACKAGES: ${{ matrix.packages }}", self.source)
        self.assertIn("-- --show-output", product)
        self.assertNotIn("continue-on-error", product)
        self.assertIn("$selected = $env:PACKAGES.Split(", product)

    def test_no_check_may_fail_unnoticed(self):
        self.assertNotIn("continue-on-error:", self.source)
        image = self.step("Image checks (Standard publisher and foreign names)")
        self.assertIn("steps.program-build.outcome == 'success'", image)
        self.assertIn("python -B crates/aar-bin/tests/images.py", image)
        # The images are searched for other products' publishers, so they are built as the Standard release is.
        self.assertIn('AAR_STANDARD_RELEASE: "1"', self.step("Build the programs for Python checks"))
        for name, command in (
            ("Format", "cargo fmt --check"),
            ("Clippy", "cargo clippy --locked --offline -j 3 --workspace --all-targets --no-deps -- -D warnings"),
            ("Build the programs for Python checks", "cargo build --locked --offline -j 3 -p aar-bin -p aar-host"),
            ("Program checks", "python -B crates/aar-bin/tests/programs.py"),
            ("Generated setup, repair and window model", "python -B product/setup/test_stage.py"),
            ("Archive checks", "python -B crates/aar-bin/tests/archive.py"),
            ("Upgrade and return", "python -B crates/aar-bin/tests/upgrade.py $edition @how"),
            ("Shared core under our product names", "cargo test --locked --offline -j 3 --manifest-path base/src/rust/Cargo.toml"),
        ):
            with self.subTest(step=name):
                self.assertIn(command, self.step(name))

    def test_cache_and_locked_fetch(self):
        restore = self.step("Restore crate downloads")
        save = self.step("Save crate downloads")
        for path in ("registry/index", "registry/cache"):
            self.assertIn(path, restore)
            self.assertIn(path, save)
        for lock in ("rust/Cargo.lock", "rust/base/src/rust/Cargo.lock",
                     "rust/rust-toolchain.toml"):
            self.assertIn(lock, restore)
        self.assertNotIn("restore-keys:", restore)
        self.assertNotIn("target", restore)
        self.assertNotIn("target", save)
        self.assertIn("matrix.part == 'quality' && github.event_name == 'push'", save)
        self.assertIn("github.ref_type == 'branch'", save)
        self.assertIn("steps.cache.outputs.cache-primary-key", save)
        fetch = self.step("Fetch the two locked workspaces")
        self.assertIn("cargo fetch --locked\n", fetch)
        self.assertIn("cargo fetch --locked --manifest-path base/src/rust/Cargo.toml", fetch)
        self.assertIn('CARGO_NET_OFFLINE: "true"', self.source)

    def test_scratch_homes_and_core_pin(self):
        isolation = self.step("Isolate test homes")
        for name in ("USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP",
                     "CODEX_HOME", "GEMINI_HOME", "ANTIGRAVITY_HOME",
                     "ANTIGRAVITY_AUTO_RESUME_HOME", "ANTIGRAVITY_AUTO_RESUME_PLUGIN_HOME"):
            self.assertIn(f"'{name}'", isolation)
        self.assertIn("Join-Path $env:CARGO_TARGET_DIR 'scratch'", isolation)
        self.assertIn("HOST_SIGNED_TEST_EXE=$env:SystemRoot/explorer.exe", isolation)
        self.assertIn("--cfg car_product_file", self.source)
        pin = self.step("Check the copied core tree")
        self.assertIn("rev-parse HEAD:rust/base", pin)
        self.assertIn("diff --exit-code HEAD -- base", pin)
        self.assertRegex(pin, r"\$actual -ne '[0-9a-f]{40}'")
        core = self.step("Shared core under our product names")
        for crate, suite in (("car-brand", "second_product"), ("car-policy", "product_file"),
                             ("car-store", "layout_of_this_product"), ("car-config", "product_log"),
                             ("car-control", "product_mcp"), ("car-watcher", "product_start"),
                             ("car-platform", "product_handover"), ("car-bin", "product_handover"),
                             ("car-installer", "product_setup")):
            with self.subTest(crate=crate):
                self.assertRegex(core, rf"'{crate}' = @\([^\n]*'{suite}'")


if __name__ == "__main__":
    unittest.main()
