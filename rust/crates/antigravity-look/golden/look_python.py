"""Run with python -B and the two source trees on PYTHONPATH."""
from collections import Counter, defaultdict
from pathlib import Path
from unittest.mock import patch
import json
import math
import sqlite3
import stat
import sys
import time

from antigravity_auto_resume.antigravity import AntigravitySource, history, paths, relay, usage, transport
from antigravity_auto_resume.antigravity.source import _first_workspace_path, _row_modified_epoch
from antigravity_auto_resume.compat import desktopdata, probes
from antigravity_auto_resume.domain import pools
from antigravity_auto_resume_advanced.engine.cli_sessions import CliSource
from antigravity_auto_resume_advanced.engine.powertasks import Turns

SINCE = 946684800
USAGE = "antigravity-look --desktop DIR [--cli DIR] [--product DIR] [--plugins DIR] [--programs DIR] --now SECONDS"


def args(words):
    options = {}
    for name, value in zip(words[::2], words[1::2], strict=True):
        if name not in "--desktop --cli --product --plugins --programs --now".split() or name in options:
            raise ValueError
        if not value or value.startswith("--"):
            raise ValueError
        options[name] = float(value) if name == "--now" else Path(value).absolute()
    if "--desktop" not in options or not SINCE <= options.get("--now", 0) <= 4102444800:
        raise ValueError
    return options


def safe(path):
    if not path.is_absolute() or path.drive.startswith("\\") or ".." in path.parts:
        return False
    if paths.is_forbidden_secret_path(path):
        return False
    for part in [*reversed(path.parents), path]:
        try:
            if part.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
                return False
        except FileNotFoundError:
            break
    return True


class JournalError(OSError):
    pass


def mode(path):
    def size(suffix):
        p = Path(str(path) + suffix)
        try:
            m = p.lstat()
        except FileNotFoundError:
            return None
        if not stat.S_ISREG(m.st_mode) or m.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise JournalError
        return m.st_size
    if not safe(path) or size("-journal") is not None:
        raise JournalError
    if not size("-wal"):
        return "?mode=ro&immutable=1"
    if size("-shm") is None:
        raise JournalError
    return "?mode=ro"


def readonly(path):
    path = Path(path)
    db = sqlite3.connect(path.as_uri() + mode(path), uri=True)
    db.row_factory = sqlite3.Row
    db.execute("PRAGMA temp_store=MEMORY")
    db.execute("PRAGMA query_only=ON")
    db.execute("PRAGMA trusted_schema=OFF")
    return db


def program(root, product):
    path = root / "Programs/Antigravity/Antigravity.exe"
    found = path.is_file() if safe(path) else None
    signed = found and probes.signed_desktop(path)
    chosen = probes.find_desktop(running=lambda: [], default=lambda: path if signed else None)
    version = probes.desktop_version(chosen)
    from types import SimpleNamespace
    data = desktopdata._bundled()
    source = "bundled"
    if product and safe(product/"config/desktop-compat.json"):
        selected = desktopdata.desktop_data(SimpleNamespace(desktop_compat_file=product/"config/desktop-compat.json"))
        data, source = selected["data"], selected["source"]
    return dict(found=found, signed=signed, version=bool(version), source=source,
                compat=desktopdata.verdict_for(version, data))


def plugin(root, product):
    # Never follow a path supplied by the sidecar.
    def same(_, other):
        return product is not None and product == other
    with patch.object(paths, "plugins_root", return_value=root), patch.object(Path, "samefile", same):
        return relay.plugin_copy(root, product or root, "standard")["state"]


def flag(value):
    return "yes" if value else "no"


def quota_snapshot(home, cli, now):
    # Let the product select rows and combine stores. Keep only its reset
    # evidence for distinguishing a disagreement from an absent reset.
    limits = defaultdict(list)
    read = usage._conversation_stops

    def observed(folder, cid):
        found = read(folder, cid)
        for pool, value in found.items():
            limits[pool].append(value[:2])
        return found

    if not safe(paths.summaries_db(home)):
        return {}, limits
    extra = (CliSource(cli, home),) if cli and safe(cli) else ()
    with patch.object(usage, "_conversation_stops", observed):
        snapshot = usage.probe_usage(home, now=now, extra_sources=extra)
    return snapshot, limits


def surface(quota, home, desktop, product, now, cli=None):
    source = CliSource(home, desktop) if desktop else AntigravitySource(home, product_home=product)
    if cli and safe(cli):
        other = CliSource(cli, home)
        source.others = (other,)
        source.extra_home_excludes = (other.excludes_primary,)
    try:
        path = paths.summaries_db(home)
        if not safe(path) or not path.is_file():
            raise OSError
        rows = history.list_conversations(home, ownership=True, include_subagents=True)
        hidden = history.kept_out_of_sight(home)
    except JournalError:
        return dict(whole=False, fault="held_by_another")
    except Exception:
        return dict(whole=False, fault="list_unreadable")
    whole = len(rows) <= 20000
    rows = rows[:20000]
    if desktop:
        rows = [row for row in rows if row.get("app_data_dir") == "antigravity-cli"]
    counts = Counter(dict.fromkeys("listed shown subagents hidden unreadable running queued background transcripts ready waiting reset_unknown disagree".split(), 0))
    by = defaultdict(Counter)
    snapshot, limits = quota
    stops = []
    counts["listed"] = len(rows)
    for row in rows:
        cid = row["conversation_id"]
        child = bool(row["parent_conversation_id"] or row["nesting_depth"])
        counts["subagents"] += child
        counts["hidden"] += cid in hidden
        db = paths.conversation_db(home, cid)
        tx = paths.transcript_full_path(home, cid)
        problem = "unsafe_history"
        try:
            if not safe(db) or not safe(tx):
                raise OSError
            if not child and cid not in hidden and not row["killed"] and (not desktop or source._whole(cid)):
                counts["shown"] += 1
            problem = "summary_unreadable"
            if row["summary_unreadable"]:
                by["app_continues"]["unknown"] += 1
                raise ValueError
            by["app_continues"][flag(row["cut_off"] or row["killed"])] += 1
            counts["running"] += source._conversation_is_running(row, now, SINCE)
            counts["background"] += row["background_task_count"] or 0
            folder = _first_workspace_path(row.get("workspace_uris"))
            by["folder"][flag(folder)] += 1
            head = "unknown"
            if folder and Path(folder).is_relative_to(home) and safe(Path(folder)/".git/HEAD") and (Path(folder)/".git").is_dir():
                digest = history.workspace_head_digest(folder)
                if digest != history.HEAD_UNREADABLE:
                    head = flag(digest != history.HEAD_NONE)
            by["head"][head] += 1
            problem = "database"
            mode(db)
            if not db.is_file():
                raise OSError
            history.read_error_steps(home, cid)
            counts["queued"] += history.count_queued_steps(home, cid, booted=SINCE, summary_modified=_row_modified_epoch(row))
            problem = "transcript"
            parsed = source.read_conversation(cid)
            problem = "no_transcript"
            if not parsed["exists"]:
                raise OSError
            counts["transcripts"] += 1
            by["tokens"][flag(source.task_facts(cid, tokens=True)["tokens"] is not None)] += 1
            problem = "transcript_incomplete"
            if not parsed["complete"]:
                raise ValueError
            problem = "judgment"
            # Give each scan one row so a damaged conversation cannot abort its neighbours.
            source.conversations = lambda include_subagents=False: [row] if include_subagents or not child else []
            for record in source.latest_failures():
                by["kind"][record["category"]] += 1
                by["pool"][record["blocked_pool"]] += 1
                stops.append(record)
                by["progress"][flag(source.turn_progress(cid, record["turn_id"]) is not None)] += 1
            for line in source.passed_over(SINCE, SINCE)["passed"]:
                by["passed"][line["reason"]] += 1
                if not child and not row["killed"] and line["category"] == "unknown" and line["reason"] != "newer_turn":
                    by["unknown_tag"][flag(source.unknown_errors(SINCE))] += 1
            try:
                status = Turns(None, source=source).latest(cid, row).status if not child else None
            except (OSError, AttributeError):
                status = None
            by["turns"][{"inProgress": "running"}.get(status, status or "unknown")] += 1
            by["open"][opened(source, desktop, product, cid)] += 1
            continue
        except JournalError:
            problem = "held_by_another"
        except (OSError, ValueError, RuntimeError, sqlite3.Error):
            pass
        counts["unreadable"] += 1
        by["fault"][problem] += 1
        by["open"][problem] += 1
    nearest = None
    conflicts = {pool for pool, records in limits.items() if records and usage._newest_reset(records) is None}
    for record in stops:
        pool = record["blocked_pool"]
        if pool in conflicts:
            counts["disagree"] += 1
        entry = pools.pool_usage(snapshot, pool,
                                 live_only=bool(desktop) or record["category"] != "usage_limit")
        if entry["available"] is True:
            counts["ready"] += 1
        elif entry["available"] is False and entry["reset_at"] is not None:
            counts["waiting"] += 1
            seconds = math.ceil(entry["reset_at"] - now)
            nearest = seconds if nearest is None else min(seconds, nearest)
        else:
            counts["reset_unknown"] += 1
    if by.get("fault", {}).get("unsafe_history"):
        activity = None
    else:
        # No ambient process inventory, default relay or Restart Manager.
        source._desktop_processes = lambda: None
        if not product or not safe(product/"relay/heartbeat.json"):
            source._desktop_state = lambda: (None, None)
            source._pending_relay_requests = lambda _: None
        from antigravity_auto_resume_advanced.engine import cli_sessions
        with patch.object(cli_sessions.inventory, "resource_users", side_effect=OSError):
            facts = source.activity(now=now, booted=SINCE)
        activity = {name: facts[name] for name in ("running", "queued")}
    return dict(whole=whole, counts=counts, by=by, nearest_seconds=nearest, activity=activity)


def opened(source, desktop, product, cid):
    if desktop:
        from types import SimpleNamespace
        from antigravity_auto_resume_advanced.engine.cli_backend import CliBackend
        backend = SimpleNamespace(_run=None, app_identity=lambda: None)
        return {"unknown": "engine_unknown"}[CliBackend.loaded(backend, cid, None)]
    if not product or not safe(product / "relay/heartbeat.json"):
        return "no_relay_folder"
    backend = transport.AntigravityBackend(source.home, product_home=product, quota_reader=object())
    backend.extra_usage_sources = getattr(source, "others", ())
    state = backend.loaded(cid, backend.app_identity())
    return {"loaded": "yes", "notLoaded": "no", "unknown": "loaded_state_unknown"}[state]


def main(options):
    now = options["--now"]
    home = options["--desktop"]
    product = options.get("--product")
    cli = options.get("--cli")
    out = {"format": "antigravity-auto-resume/look/1", "took": {}}

    def part(key, fn):
        started = time.perf_counter()
        try:
            out[key] = fn()
        except (OSError, ValueError, sqlite3.Error):
            out[key] = "unknown"
        out["took"][key] = int((time.perf_counter()-started)*1000)

    with patch.object(history, "_open_readonly", readonly), patch.object(time, "time", return_value=now):
        start = time.perf_counter()
        quota = quota_snapshot(home, cli, now)
        out["took"]["usage"] = int((time.perf_counter()-start)*1000)
        part("desktop", lambda: surface(quota, home, None, product, now, cli))
        if cli:
            part("agy", lambda: surface(quota, cli, home, product, now))
        part("relay", lambda: (relay.relay_status(home=product)[0] if safe(product/"relay/heartbeat.json") else "unknown") if product else "not asked")
        if "--plugins" in options:
            part("plugin", lambda: plugin(options["--plugins"], product))
        if "--programs" in options:
            part("program", lambda: program(options["--programs"], product))
    data = json.dumps(out, sort_keys=True, separators=(",", ":"))
    if len(data) >= 65536:
        sys.exit(1)
    print(data)


if __name__ == "__main__":
    try:
        options = args(sys.argv[1:])
    except ValueError:
        print(USAGE, file=sys.stderr)
        sys.exit(2)
    main(options)
