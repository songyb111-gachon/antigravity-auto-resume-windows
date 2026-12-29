"""Record real Python 0.1.2 answers for rows 13, 15 and 16 (plugin_files, remove_antigravity_plugin,
plugin_copy, read_relay_seen and RelaySeen). Run with python -B and the reference on PYTHONPATH.
All files live under rust/target/scratch."""
from __future__ import annotations

import contextlib
import io
import json
from pathlib import Path
import shutil
import sys
import tempfile
from unittest import mock

HERE = Path(__file__).resolve()
REPO = HERE.parents[4]
SCRATCH = HERE.parents[3] / "target" / "scratch"
OUTPUT = HERE.parents[1] / "tests" / "golden" / "plugin_relay.json"

sys.path.insert(0, str(REPO / "scripts"))
import plugin_setup as setup  # noqa: E402
from antigravity_auto_resume.antigravity import relay  # noqa: E402


def compact(value) -> str:
    return json.dumps(value, separators=(",", ":"), allow_nan=False)


def record_plugin_files(folder: Path) -> dict:
    out = {}
    for role in ("standard", "advanced"):
        app = folder / f"files_{role}"
        templates = app / "antigravity-plugin"
        templates.mkdir(parents=True)
        src = app / "src"
        src.mkdir()
        if role == "advanced":
            pkg = src / "antigravity_auto_resume_advanced"
            pkg.mkdir()
            (pkg / "__init__.py").write_text("", encoding="utf-8")
        out[role] = list(setup.plugin_files(templates))
    return out


def record_remove_plugin(folder: Path) -> list:
    cases = []

    def make_case(name: str, *, plugin: str | None, data: str | None, held: bool = False):
        root = folder / f"rm_{name}"
        home = root / ".gemini" / "antigravity"
        plugins = root / ".gemini" / "config" / "plugins"
        target = plugins / setup.PLUGIN_NAME
        sibling = plugins / "other-plugin" / "plugin.json"
        cfg = root / ".gemini" / "config" / "config.json"
        for f in (sibling, cfg):
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_text("keep", encoding="utf-8")
        if plugin == "owned":
            target.mkdir(parents=True, exist_ok=True)
            (target / "plugin.json").write_text(
                json.dumps({"name": setup.PLUGIN_NAME, "version": "0.1.2"}), encoding="utf-8"
            )
            (target / "marker.txt").write_text("ours", encoding="utf-8")
        elif plugin == "foreign":
            target.mkdir(parents=True, exist_ok=True)
            (target / "plugin.json").write_text(
                json.dumps({"name": "foreign-plugin", "version": "1.0.0"}), encoding="utf-8"
            )
            (target / "marker.txt").write_text("theirs", encoding="utf-8")
        sd = home / "sidecar_data" / setup.PLUGIN_NAME
        if data == "empty":
            sd.mkdir(parents=True, exist_ok=True)
        elif data == "nonempty":
            sd.mkdir(parents=True, exist_ok=True)
            (sd / "keep.txt").write_text("antigravity", encoding="utf-8")

        out = io.StringIO()
        raised = None
        real_rename = Path.rename

        def hold_rename(self_path, dest):
            if held and self_path == target:
                err = PermissionError("held by Antigravity")
                err.winerror = 32
                raise err
            return real_rename(self_path, dest)

        with contextlib.redirect_stdout(out), mock.patch.object(Path, "rename", hold_rename):
            try:
                setup.remove_antigravity_plugin(target, home)
            except OSError as exc:
                raised = str(exc)

        cases.append({
            "case": name,
            "plugin_after": target.exists(),
            "sidecar_data_after": sd.exists(),
            "sibling_kept": sibling.read_text(encoding="utf-8") == "keep",
            "config_kept": cfg.read_text(encoding="utf-8") == "keep",
            "raised": raised,
            "stdout": out.getvalue().strip(),
        })

    make_case("owned_empty_data", plugin="owned", data="empty")
    make_case("owned_nonempty_data", plugin="owned", data="nonempty")
    make_case("missing_empty_data", plugin=None, data="empty")
    make_case("foreign_empty_data", plugin="foreign", data="empty")
    make_case("held_winerror_32", plugin="owned", data="empty", held=True)
    return cases


def record_plugin_copy(folder: Path) -> list:
    cases = []
    product = folder / "product"
    other = folder / "other_product"
    product.mkdir()
    other.mkdir()

    def write_copy(base: Path, *, plugin_bytes: bytes | None, sidecar_bytes: bytes | None,
                   create_folder: bool = True, file_as_folder: bool = False):
        target = base / "config" / "plugins" / setup.PLUGIN_NAME
        if file_as_folder:
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(b"not a dir")
            return
        if create_folder:
            target.mkdir(parents=True, exist_ok=True)
        if plugin_bytes is not None:
            (target / "plugin.json").write_bytes(plugin_bytes)
        if sidecar_bytes is not None:
            sc = target / "sidecars" / "relay" / "sidecar.json"
            sc.parent.mkdir(parents=True, exist_ok=True)
            sc.write_bytes(sidecar_bytes)

    def sidecar(edition: str | None, home_val) -> bytes:
        env = {}
        if edition is not None:
            env[relay.ENV_RELAY_EDITION] = edition
        if home_val is not ...:
            env[relay.ENV_RELAY_HOME] = home_val
        return json.dumps({"env": env}).encode("utf-8")

    def manifest(name: str = setup.PLUGIN_NAME, version: str = "0.1.2") -> bytes:
        return json.dumps({"name": name, "version": version}).encode("utf-8")

    specs = [
        ("whole_standard_match", ".gemini", manifest(), sidecar("standard", str(product)), "standard", True, False),
        ("whole_standard_mismatch", ".gemini", manifest(), sidecar("standard", str(product)), "advanced", True, False),
        ("whole_advanced_match", ".gemini", manifest(), sidecar("advanced", str(product)), "advanced", True, False),
        ("whole_advanced_mismatch", ".gemini", manifest(), sidecar("advanced", str(product)), "standard", True, False),
        ("other_installation", ".gemini", manifest(), sidecar("standard", str(other)), "standard", True, False),
        ("missing_bound_target", ".gemini", manifest(), sidecar("advanced", str(folder / "gone")), "advanced", True, False),
        ("relative_bound", ".gemini", manifest(), sidecar("standard", "relative\\home"), "standard", True, False),
        ("unc_bound", ".gemini", manifest(), sidecar("standard", "\\\\server\\share\\app"), "standard", True, False),
        ("another_version_010", ".gemini", manifest(version="0.1.0"), sidecar("standard", str(product)), "standard", True, False),
        ("another_version_011", ".gemini", manifest(version="0.1.1"), sidecar("standard", str(product)), "standard", True, False),
        ("another_version_012", ".gemini", manifest(version="0.1.2"), sidecar("advanced", str(product)), "advanced", True, False),
        ("another_version_999", ".gemini", manifest(version="9.9.9"), sidecar("standard", str(product)), "standard", True, False),
        ("missing_plugin", ".gemini", None, None, "standard", False, False),
        ("half_no_sidecar", ".gemini", manifest(), None, "standard", True, False),
        ("half_no_plugin_json", ".gemini", None, sidecar("standard", str(product)), "standard", True, False),
        ("half_no_env", ".gemini", manifest(), b"{}", "standard", True, False),
        ("half_bad_edition", ".gemini", manifest(), sidecar("other", str(product)), "standard", True, False),
        ("foreign_name", ".gemini", manifest(name="foreign"), sidecar("standard", str(product)), "standard", True, False),
        ("foreign_file_as_folder", ".gemini", None, None, "standard", False, True),
        ("unreadable_malformed_plugin", ".gemini", b"{", sidecar("standard", str(product)), "standard", True, False),
        ("unreadable_malformed_sidecar", ".gemini", manifest(), b"{", "standard", True, False),
        ("unreadable_bom_plugin", ".gemini", b"\xef\xbb\xbf" + manifest(), sidecar("standard", str(product)), "standard", True, False),
        ("unreadable_bom_sidecar", ".gemini", manifest(), b"\xef\xbb\xbf" + sidecar("standard", str(product)), "standard", True, False),
        ("unreadable_oversize_sidecar", ".gemini", manifest(), sidecar("standard", str(product)) + b" " * (relay.MAX_RECORD + 10), "standard", True, False),
        ("unreadable_forbidden_codex", ".codex/.gemini", manifest(), sidecar("standard", str(product)), "standard", True, False),
        ("unreadable_forbidden_cookies", "cookies/.gemini", manifest(), sidecar("standard", str(product)), "standard", True, False),
        ("allowed_user_gauthier", "Gauthier/.gemini", manifest(), sidecar("standard", str(product)), "standard", True, False),
    ]
    for name, rel_base, p_bytes, s_bytes, installed, mk_dir, as_file in specs:
        base = folder / f"pc_{name}" / rel_base
        if mk_dir or as_file:
            write_copy(base, plugin_bytes=p_bytes, sidecar_bytes=s_bytes, create_folder=mk_dir, file_as_folder=as_file)
        else:
            (base / "config" / "plugins").mkdir(parents=True, exist_ok=True)
        home = base / "antigravity"
        found = relay.plugin_copy(home, product, installed)
        cases.append({
            "case": name,
            "installed": installed,
            "state": found["state"],
            "copy": found["copy"],
            "matches": found["matches"],
        })
    found_none = relay.plugin_copy(None, product, "standard")
    cases.append({
        "case": "unreadable_home_none",
        "installed": "standard",
        "state": found_none["state"],
        "copy": found_none["copy"],
        "matches": found_none["matches"],
    })
    return cases


def record_relay_seen(folder: Path) -> dict:
    read_cases = []
    valid = {
        "format": relay.RELAY_SEEN_FORMAT,
        "code_version": "0.1.2",
        "last_seen_version": "0.1.1",
        "updated_from": "0.1.0",
        "unseen_after_update": True,
    }
    valid_bytes = json.dumps(valid, separators=(",", ":"), sort_keys=True).encode("utf-8")
    raw_specs = [
        ("valid", valid_bytes),
        ("exact_limit", valid_bytes + b" " * (relay.RELAY_SEEN_MAX_BYTES - len(valid_bytes))),
        ("over_limit", valid_bytes + b" " * (relay.RELAY_SEEN_MAX_BYTES - len(valid_bytes) + 1)),
        ("empty", b""),
        ("malformed", b"{"),
        ("bom", b"\xef\xbb\xbf" + valid_bytes),
        ("wrong_format", json.dumps({**valid, "format": "other"}).encode("utf-8")),
        ("array", b"[]"),
        ("null", b"null"),
        ("extra_and_coerced", json.dumps({
            "format": relay.RELAY_SEEN_FORMAT,
            "code_version": "v0.1.2",
            "last_seen_version": "none",
            "updated_from": 123,
            "unseen_after_update": 1,
            "extra": "ignored",
        }).encode("utf-8")),
    ]
    for name, raw in raw_specs:
        path = folder / f"seen_read_{name}.json"
        path.write_bytes(raw)
        read_cases.append({"case": name, "raw_hex": raw.hex() if len(raw) < 256 else None,
                           "size": len(raw), "expected": relay.read_relay_seen(path)})
    missing_path = folder / "seen_read_missing.json"
    read_cases.append({"case": "missing", "raw_hex": None, "size": 0,
                       "expected": relay.read_relay_seen(missing_path)})

    flows = []
    def run_flow(name: str, initial_bytes: bytes | None, runs: list):
        path = folder / f"flow_{name}.json"
        if initial_bytes is not None:
            path.write_bytes(initial_bytes)
        steps_out = []
        for version, looks in runs:
            logs = []
            writes = [0]
            real_write = relay.write_json_atomic

            def spy_write(p, val, prefix):
                writes[0] += 1
                return real_write(p, val, prefix)

            def log_fn(fmt, *args):
                logs.append(fmt % args if args else fmt)

            with mock.patch.object(relay, "write_json_atomic", spy_write):
                tracker = relay.RelaySeen(path, version, log=log_fn)
                run_steps = []
                for relay_on, desktop_open in looks:
                    w_before, l_before = writes[0], len(logs)
                    said = tracker.look(relay_on, desktop_open)
                    disk = path.read_text(encoding="utf-8") if path.is_file() else None
                    run_steps.append({
                        "relay_on": relay_on,
                        "desktop_open": desktop_open,
                        "said": said,
                        "wrote": writes[0] > w_before,
                        "logged": logs[l_before:],
                        "disk": disk,
                    })
                steps_out.append({
                    "version": version,
                    "seen_current": tracker.seen_current,
                    "updated_from": tracker.updated_from,
                    "steps": run_steps,
                })
        flows.append({"case": name, "initial": initial_bytes.decode("utf-8") if initial_bytes else None, "runs": steps_out})

    run_flow("fresh_install", None, [
        ("0.1.2", [(False, False), (False, False), (False, True), (True, True), (True, True), (False, True)]),
    ])
    v011 = (REPO / "rust/fixtures/published/v0.1.1/home-config/relay-seen.json").read_bytes()
    run_flow("update_011_to_012", v011, [
        ("0.1.2", [(False, False), (False, False), (False, True), (False, True)]),
        ("0.1.2", [(False, True), (False, False), (False, True), (True, True), (False, True)]),
    ])
    v010 = (REPO / "rust/fixtures/published/v0.1.0/home-config/relay-seen.json").read_bytes()
    run_flow("two_hop_update_010_011_012", v010, [
        ("0.1.1", [(False, False)]),
        ("0.1.2", [(False, True), (True, True)]),
    ])
    run_flow("unknown_version_never_writes", None, [
        (None, [(False, True), (True, True)]),
        ("none", [(False, True), (True, True)]),
    ])
    run_flow("corrupt_initial_recovered", b"{broken", [
        ("0.1.2", [(False, False), (True, True)]),
    ])
    return {"reads": read_cases, "flows": flows}


def exchange_seen(folder: Path) -> None:
    """Read Rust-written relay-seen files with Python and write Python files for Rust to verify."""
    for name, expected in [
        ("rust_fresh.json", {
            "format": relay.RELAY_SEEN_FORMAT,
            "code_version": "0.1.2",
            "last_seen_version": None,
            "updated_from": None,
            "unseen_after_update": False,
        }),
        ("rust_unseen.json", {
            "format": relay.RELAY_SEEN_FORMAT,
            "code_version": "0.1.2",
            "last_seen_version": "0.1.1",
            "updated_from": "0.1.1",
            "unseen_after_update": True,
        }),
        ("rust_seen.json", {
            "format": relay.RELAY_SEEN_FORMAT,
            "code_version": "0.1.2",
            "last_seen_version": "0.1.2",
            "updated_from": None,
            "unseen_after_update": False,
        }),
    ]:
        got = relay.read_relay_seen(folder / name)
        assert got == expected, f"{name}: {got!r} != {expected!r}"

    # Start from Rust's rust_unseen.json, let Python see the relay on, and write python_seen.json
    py_path = folder / "python_seen.json"
    shutil.copyfile(folder / "rust_unseen.json", py_path)
    tracker = relay.RelaySeen(py_path, "0.1.2")
    assert tracker.updated_from == "0.1.1"
    assert not tracker.seen_current
    assert tracker.look(False, True) == "0.1.1"
    assert tracker.look(True, True) is None
    assert tracker.seen_current

    # Also write a Python unseen file from v0.1.1 fixture for Rust to read
    py_unseen = folder / "python_unseen.json"
    shutil.copyfile(REPO / "rust/fixtures/published/v0.1.1/home-config/relay-seen.json", py_unseen)
    tracker2 = relay.RelaySeen(py_unseen, "0.1.2")
    assert tracker2.look(False, True) == "0.1.1"


def exchange_copy(folder: Path) -> None:
    """Run real Python relay.plugin_copy on the synthetic directories built by Rust."""
    spec = json.loads((folder / "copy_spec.json").read_text(encoding="utf-8"))
    product = Path(spec["product"])
    results = []
    for item in spec["cases"]:
        home = None if item["home"] is None else Path(item["home"])
        got = relay.plugin_copy(home, product, item["installed"])
        results.append({
            "case": item["case"],
            "state": got["state"],
            "copy": got["copy"],
            "matches": got["matches"],
        })
    (folder / "copy_results.json").write_text(compact(results), encoding="utf-8")


def main(folder: Path) -> None:
    result = {
        "plugin_files": record_plugin_files(folder),
        "remove_plugin": record_remove_plugin(folder),
        "plugin_copy": record_plugin_copy(folder),
        "relay_seen": record_relay_seen(folder),
    }
    OUTPUT.write_bytes((compact(result) + "\r\n").encode("utf-8"))
    print(
        f"exported plugin_relay.json: remove={len(result['remove_plugin'])}, "
        f"copy={len(result['plugin_copy'])}, seen_reads={len(result['relay_seen']['reads'])}, "
        f"seen_flows={len(result['relay_seen']['flows'])}"
    )


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--exchange-seen":
        exchange_seen(Path(sys.argv[2]))
    elif len(sys.argv) == 3 and sys.argv[1] == "--exchange-copy":
        exchange_copy(Path(sys.argv[2]))
    else:
        SCRATCH.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=SCRATCH) as temp:
            main(Path(temp))
