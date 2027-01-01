"""Compare the whole exported document, including the consistency of random aliases."""
import hashlib
import os
import time

from programs import (DESKTOP, HERE, FIXTURE, MARK, PRODUCT, REFERENCE, SCRATCH, Path, child, environment,
                      installation, json, re, shutil, sqlite3, sys, tempfile)


def prepare(home, case):
    config = home / "config"
    config.mkdir()
    shutil.copyfile(FIXTURE / "home-config" / MARK, config / MARK)
    if case == "damaged":
        (config / "settings.json").write_bytes(b'{"custom_message":"private-canary"')
    if case == "history":
        db = sqlite3.connect(config / "state.sqlite")
        db.executescript((FIXTURE / "home-config/state.sql").read_text("utf8").replace("-- PRAGMA ", "PRAGMA "))
        db.execute("INSERT INTO watcher_status (singleton, last_tick_at, engine_state, code_version) "
                   "VALUES (1, 1766999000, 'checked', '0.1.4')")
        db.commit()
        ids = {v for row in db.execute("SELECT interruption_id, thread_id, turn_id, chain_origin_id "
                                       "FROM interruptions") for v in row if v}
        db.close()
        settings = dict(start_with_codex=True, recover_network_transient=False,
                        recover_stream_interrupted=False, custom_message="private-canary",
                        custom_message_stream_interrupted="private-canary",
                        codex_exe=str(home / "private-canary.exe"))
        (config / "settings.json").write_bytes(json.dumps(settings).encode())
        logs = home / "logs"
        logs.mkdir()
        def line(at, text):
            stamp = time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(at))
            return f"[{stamp}] {text}\n"
        known = "compatibility: VERIFIED for Desktop 2.43.1 (bundled data)"
        log = (line(1766991000, "watcher started (pid 11, state enabled)") +
               line(1766991001, known) + line(1767001000, known) +
               str(home / "private-canary.txt") + "\n")
        (logs / "auto-resume.log").write_bytes(log.encode())
        return ids
    return set()


def observe(folder, case, native):
    root = folder / ("rust" if native else "python")
    root.mkdir()
    env = environment(root)
    env["USERNAME"] = "Example User"
    home = Path(env[PRODUCT])
    if case == "history":
        index = Path(env[DESKTOP]) / "conversation_summaries.db"
        sql = json.loads((HERE.parents[1] / "aar-product/tests/facts.json").read_bytes())["sql"]
        db = sqlite3.connect(index)
        db.execute(sql.split(";")[0])
        db.close()
        os.utime(index, (1766991000, 1766991000))
    ids = prepare(home, case)
    cmd = [installation(home)] if native else [sys.executable, "-B", REFERENCE]
    target = home / "bundle.json"
    result = child([*cmd, "diagnostics", "--out", target], root, env)
    assert result.returncode == 0 and not result.stderr, result.stderr[:300]
    text = target.read_text("utf8")
    assert "private-canary" not in text and root.name + "\\\\" + PRODUCT not in text
    assert str(root).replace("\\", "\\\\") not in text
    data = json.loads(text)
    if ids:
        assert {"waiting_reset", "recovered"} <= {r["state"] for r in data["records"]}
        assert not any(i in text for i in ids if len(i) >= 16), "unaliased id"
    return data


def normal(data):
    aliases = {}
    def number(match):
        word = match[0]
        return aliases.setdefault(word, word.split("-")[0] + str(len(aliases)))
    return json.loads(re.sub(r"(?:record|thread)-[a-f0-9]{8}", number, json.dumps(data, sort_keys=True)))


def check(left, right):
    for side in left, right:
        assert side.pop("created_at") > 0
    assert left["system"].pop("python") and right["system"].pop("python") is None
    # AAR_NO_REAL_TOAST keeps the Rust process from asking Windows about notices. The Python may ask, so what it
    # says of them is this PC's and not compared.
    for side in left, right:
        found = side["detection_check"]
        said = found.pop("notices")
        assert set(said) == {"route", "do_not_disturb", "app_allowed"}
        [line] = [line for line in found["lines"] if line.startswith("Notices are shown as ")]
        found["lines"].remove(line)
    assert said == {"route": "toast", "do_not_disturb": None, "app_allowed": None}
    for side in left, right:
        envelope = side["compatibility_report"]
        if side["records"]:
            assert side["status"]["watcher"]["engine_state"] == "checked"
            report = envelope["report"]
            raw = (json.dumps(report, indent=2) + "\n").encode("ascii")
            assert envelope.pop("bytes") == len(raw)
            assert envelope.pop("sha256") == hashlib.sha256(raw).hexdigest()
            assert report.pop("recorded_at")
            assert side["detection_check"]["homes"][0]["readable"] is True
    assert normal(left) == normal(right)


if __name__ == "__main__":
    for case in ("fresh", "history", "damaged"):
        folder = Path(tempfile.mkdtemp(dir=SCRATCH, prefix="bundle-" + case + "-"))
        check(observe(folder, case, False), observe(folder, case, True))
        print(case, "matched")
